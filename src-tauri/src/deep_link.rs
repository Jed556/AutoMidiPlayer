use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Emitter, Manager};

pub const SCHEME: &str = "automidiplayer";
const EVENT_PENDING: &str = "deep-link:pending";
const MAX_PENDING_URLS: usize = 16;

// The renderer gets validated destinations, never raw launch arguments or
// authorization callbacks. A model link carries no download or job controls.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DeepLink {
    AddSource { url: String },
    AddModel { url: String, model: Option<String> },
    SelectModel { model: String },
}

#[derive(Default)]
pub struct DeepLinkState {
    pending: Mutex<VecDeque<DeepLink>>,
}

impl DeepLinkState {
    fn enqueue<'a>(&self, urls: impl IntoIterator<Item = &'a str>) -> usize {
        let mut added = 0;
        for raw in urls {
            crate::discovery::auth::receive_callback(raw);
            if parse(raw).is_some_and(|link| self.push(link)) {
                added += 1;
            }
        }
        added
    }

    fn push(&self, link: DeepLink) -> bool {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if pending.len() >= MAX_PENDING_URLS || pending.contains(&link) {
            return false;
        }
        pending.push_back(link);
        true
    }

    fn take_all(&self) -> Vec<DeepLink> {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.drain(..).collect()
    }
}

#[tauri::command]
pub fn take_pending_deep_links(state: tauri::State<'_, DeepLinkState>) -> Vec<DeepLink> {
    state.take_all()
}

fn parse(raw: &str) -> Option<DeepLink> {
    let raw = raw.trim();
    let url = reqwest::Url::parse(raw).ok()?;
    if !url.scheme().eq_ignore_ascii_case(SCHEME)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !matches!(url.path(), "" | "/")
    {
        return None;
    }
    let host = url.host_str()?;
    if host.eq_ignore_ascii_case("add-source") {
        let input = url
            .query_pairs()
            .find(|(key, value)| key == "url" && !value.trim().is_empty())?
            .1;
        let url = crate::discovery::normalize_manifest_url(&input).ok()?;
        return Some(DeepLink::AddSource { url: url.into() });
    }
    if !host.eq_ignore_ascii_case("add-model")
        || url.fragment().is_some()
        || raw.len() > 8192
        || raw.chars().any(char::is_control)
    {
        return None;
    }

    // Reject ambiguous destinations, including paths normalized away by URL parsing.
    let route = raw.split_once('?')?.0;
    if !route
        .strip_suffix('/')
        .unwrap_or(route)
        .eq_ignore_ascii_case("automidiplayer://add-model")
    {
        return None;
    }
    let mut address = None;
    let mut model = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "url"
                if address.is_none()
                    && !value.contains(char::is_control)
                    && !value.contains(char::REPLACEMENT_CHARACTER) =>
            {
                address = Some(value)
            }
            "model" if model.is_none() && amp_core::transcription::catalog::valid_id(&value) => {
                model = Some(value.into_owned());
            }
            _ => return None,
        }
    }
    crate::converter::model_link(&address?, model)
}

pub fn enqueue_urls<'a>(app: &AppHandle, raw_urls: impl IntoIterator<Item = &'a str>) -> usize {
    let added = app.state::<DeepLinkState>().enqueue(raw_urls);
    if added > 0 {
        let _ = app.emit(EVENT_PENDING, ());
    }
    added
}

fn launch_urls<S: AsRef<str>>(args: &[S]) -> impl Iterator<Item = &str> {
    args.iter().skip(1).map(AsRef::as_ref)
}

pub fn handle_args<S: AsRef<str>>(app: &AppHandle, args: &[S]) -> usize {
    enqueue_urls(app, launch_urls(args))
}

pub fn register_current_executable_in_background() {
    // A throwaway HOME does not isolate Windows URL handlers or macOS Launch Services.
    if std::env::var("AMP_SKIP_PROTOCOL_REGISTRATION").as_deref() == Ok("1") {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("deep-link-register".into())
        .spawn(|| {
            if let Err(error) = register_current_executable() {
                log::warn!("Unable to register {SCHEME}:// protocol handler: {error}");
            }
        });
}

fn validate_windows_path(exe: &Path) -> Result<String, String> {
    let exe_str = exe
        .to_str()
        .ok_or_else(|| "Executable path is not valid UTF-8".to_string())?;
    if exe_str.is_empty()
        || exe_str
            .chars()
            .any(|c| matches!(c, '\0' | '\r' | '\n' | '"'))
    {
        return Err("Executable path contains unsupported characters".into());
    }
    Ok(exe_str.to_string())
}

#[allow(dead_code)]
fn format_windows_open_command(exe: &Path) -> Result<String, String> {
    let exe_str = validate_windows_path(exe)?;
    Ok(format!("\"{exe_str}\" \"%1\""))
}

#[allow(dead_code)]
fn format_windows_default_icon(exe: &Path) -> Result<String, String> {
    let exe_str = validate_windows_path(exe)?;
    Ok(format!("\"{exe_str}\",0"))
}

#[allow(dead_code)]
fn escape_freedesktop_exec_arg(value: &str) -> Result<String, String> {
    if value.is_empty() || value.chars().any(|c| matches!(c, '\0' | '\r' | '\n')) {
        return Err("Executable path contains unsupported control characters".into());
    }
    let mut escaped = String::with_capacity(value.len() + 4);
    escaped.push('"');
    for ch in value.chars() {
        match ch {
            '\\' | '"' | '`' | '$' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            '%' => escaped.push_str("%%"),
            _ => escaped.push(ch),
        }
    }
    escaped.push('"');
    Ok(escaped)
}

#[allow(dead_code)]
fn render_linux_desktop_entry(exe: &Path) -> Result<String, String> {
    let exe_str = exe
        .to_str()
        .ok_or_else(|| "Executable path is not valid UTF-8".to_string())?;
    let exec_arg = escape_freedesktop_exec_arg(exe_str)?;
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Auto MIDI Player URL Handler\n\
         Exec={exec_arg} %u\n\
         StartupNotify=false\n\
         NoDisplay=true\n\
         MimeType=x-scheme-handler/{SCHEME};\n"
    ))
}

#[allow(dead_code)]
fn resolve_macos_bundle_path(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let bundle_dir = contents_dir.parent()?;
    if bundle_dir.extension()?.to_str()? != "app" {
        return None;
    }
    Some(bundle_dir.to_path_buf())
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn set_hkcu_sz(subkey: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    let subkey_wide = to_wide_null(subkey);
    let name_wide = name.map(to_wide_null);
    let value_wide = to_wide_null(value);
    let value_bytes = std::mem::size_of_val(value_wide.as_slice())
        .try_into()
        .map_err(|_| "Registry string is too long".to_string())?;

    let mut key: HKEY = std::ptr::null_mut();
    let create_status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey_wide.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        )
    };
    if create_status != ERROR_SUCCESS {
        return Err(format!(
            "RegCreateKeyExW failed for '{subkey}' (error {create_status})"
        ));
    }

    let name_ptr = name_wide
        .as_ref()
        .map_or(std::ptr::null(), |wide| wide.as_ptr());
    let set_status = unsafe {
        RegSetValueExW(
            key,
            name_ptr,
            0,
            REG_SZ,
            value_wide.as_ptr().cast::<u8>(),
            value_bytes,
        )
    };
    let close_status = unsafe { RegCloseKey(key) };

    if set_status != ERROR_SUCCESS {
        return Err(format!(
            "RegSetValueExW failed for '{subkey}' (error {set_status})"
        ));
    }
    if close_status != ERROR_SUCCESS {
        return Err(format!(
            "RegCloseKey failed for '{subkey}' (error {close_status})"
        ));
    }
    Ok(())
}

#[cfg(windows)]
pub fn register_current_executable() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let icon = format_windows_default_icon(&exe)?;
    let command = format_windows_open_command(&exe)?;

    let root = format!("Software\\Classes\\{SCHEME}");
    let default_icon = format!("{root}\\DefaultIcon");
    let open_command = format!("{root}\\shell\\open\\command");

    set_hkcu_sz(&root, None, "URL:Auto MIDI Player Protocol")?;
    set_hkcu_sz(&root, Some("URL Protocol"), "")?;
    set_hkcu_sz(&default_icon, None, &icon)?;
    set_hkcu_sz(&open_command, None, &command)?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn register_current_executable() -> Result<(), String> {
    use std::process::Command;

    const DESKTOP_FILENAME: &str = "com.jed556.automidiplayer-url-handler.desktop";
    let mime_type = format!("x-scheme-handler/{SCHEME}");

    let exe = match std::env::var_os("APPIMAGE") {
        Some(path) if !path.is_empty() && Path::new(&path).is_file() => PathBuf::from(path),
        _ => std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?,
    };

    let data_home = match std::env::var_os("XDG_DATA_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => {
            let home = std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .ok_or_else(|| "Neither XDG_DATA_HOME nor HOME is set".to_string())?;
            PathBuf::from(home).join(".local/share")
        }
    };

    let apps_dir = data_home.join("applications");
    let desktop_path = apps_dir.join(DESKTOP_FILENAME);
    let content = render_linux_desktop_entry(&exe)?;

    let changed = match std::fs::read_to_string(&desktop_path) {
        Ok(existing) => existing != content,
        Err(_) => true,
    };

    if changed {
        std::fs::create_dir_all(&apps_dir)
            .map_err(|e| format!("Failed to create {}: {e}", apps_dir.display()))?;
        std::fs::write(&desktop_path, &content)
            .map_err(|e| format!("Failed to write {}: {e}", desktop_path.display()))?;
    }

    let current_default = Command::new("xdg-mime")
        .args(["query", "default", &mime_type])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());

    if changed || current_default.as_deref() != Some(DESKTOP_FILENAME) {
        let status = Command::new("xdg-mime")
            .args(["default", DESKTOP_FILENAME, &mime_type])
            .status()
            .map_err(|e| format!("Failed to run xdg-mime: {e}"))?;
        if !status.success() {
            return Err(format!("xdg-mime exited with {status}"));
        }
        let _ = Command::new("update-desktop-database")
            .arg(&apps_dir)
            .status();
    }

    Ok(())
}

#[cfg(target_os = "macos")]
pub fn register_current_executable() -> Result<(), String> {
    use std::process::Command;

    const LSREGISTER: &str =
        "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let Some(bundle_path) = resolve_macos_bundle_path(&exe) else {
        return Ok(());
    };
    if !Path::new(LSREGISTER).is_file() {
        return Ok(());
    }
    let status = Command::new(LSREGISTER)
        .arg("-f")
        .arg(&bundle_path)
        .status()
        .map_err(|e| format!("Failed to run lsregister: {e}"))?;
    if !status.success() {
        return Err(format!("lsregister exited with {status}"));
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn register_current_executable() -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
#[path = "deep_link_tests.rs"]
mod tests;
