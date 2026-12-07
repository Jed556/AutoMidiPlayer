use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Emitter, Manager};

pub const SCHEME: &str = "automidiplayer";
pub const EVENT_ADD_SOURCE: &str = "deep-link:add-source";
const MAX_PENDING_URLS: usize = 16;

#[derive(Default)]
pub struct DeepLinkState {
    pending: Mutex<VecDeque<String>>,
}

impl DeepLinkState {
    pub fn push(&self, manifest_url: String) -> bool {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if pending.len() >= MAX_PENDING_URLS || pending.iter().any(|existing| existing == &manifest_url) {
            return false;
        }
        pending.push_back(manifest_url);
        true
    }

    pub fn take_all(&self) -> Vec<String> {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.drain(..).collect()
    }
}

#[tauri::command]
pub fn take_pending_deep_links(state: tauri::State<'_, DeepLinkState>) -> Vec<String> {
    state.take_all()
}

pub fn parse_add_source_url(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw.trim()).ok()?;
    if !url.scheme().eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }
    let host = url.host_str()?;
    if !host.eq_ignore_ascii_case("add-source") {
        return None;
    }
    if !url.path().is_empty() && url.path() != "/" {
        return None;
    }
    let manifest_raw = url
        .query_pairs()
        .find(|(key, value)| key == "url" && !value.trim().is_empty())?
        .1;
    let normalized = crate::discovery::normalize_manifest_url(manifest_raw.as_ref()).ok()?;
    Some(normalized.to_string())
}

pub fn extract_from_args<I, S>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for arg in args.into_iter().skip(1) {
        if let Some(manifest_url) = parse_add_source_url(arg.as_ref()) {
            if seen.insert(manifest_url.clone()) {
                result.push(manifest_url);
            }
        }
    }
    result
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn enqueue_urls<'a, I>(app: &AppHandle, raw_urls: I) -> usize
where
    I: IntoIterator<Item = &'a str>,
{
    let state = app.state::<DeepLinkState>();
    let mut added = 0;
    for raw in raw_urls {
        if let Some(manifest_url) = parse_add_source_url(raw) {
            if state.push(manifest_url) {
                added += 1;
            }
        }
    }
    if added > 0 {
        let _ = app.emit(EVENT_ADD_SOURCE, ());
    }
    added
}

pub fn handle_args<S: AsRef<str>>(app: &AppHandle, args: &[S]) -> usize {
    let state = app.state::<DeepLinkState>();
    let mut added = 0;
    for manifest_url in extract_from_args(args) {
        if state.push(manifest_url) {
            added += 1;
        }
    }
    if added > 0 {
        let _ = app.emit(EVENT_ADD_SOURCE, ());
    }
    added
}

pub fn register_current_executable_in_background() {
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
mod tests {
    use super::*;

    #[test]
    fn parses_valid_and_normalizes_deep_links() {
        assert_eq!(
            parse_add_source_url(
                "automidiplayer://add-source?url=https%3A%2F%2Fexample.com%2Fmanifest.json"
            )
            .as_deref(),
            Some("https://example.com/manifest.json")
        );
        assert_eq!(
            parse_add_source_url(
                "  AutoMidiPlayer://ADD-SOURCE/?foo=bar&url=https%3A%2F%2Fnanomidi.amp.dev%2F  "
            )
            .as_deref(),
            Some("https://nanomidi.amp.dev/manifest.json")
        );
    }

    #[test]
    fn rejects_invalid_or_unsafe_deep_links() {
        let invalid = [
            "https://example.com/manifest.json",
            "javascript:alert(1)",
            "automidiplayer://open?url=https%3A%2F%2Fexample.com%2Fmanifest.json",
            "automidiplayer://add-source/extra?url=https%3A%2F%2Fexample.com%2Fmanifest.json",
            "automidiplayer://user@add-source?url=https%3A%2F%2Fexample.com%2Fmanifest.json",
            "automidiplayer://add-source:8080?url=https%3A%2F%2Fexample.com%2Fmanifest.json",
            "automidiplayer://add-source",
            "automidiplayer://add-source?url=",
            "automidiplayer://add-source?url=http%3A%2F%2Fexample.com%2Fmanifest.json",
            "automidiplayer://add-source?url=https%3A%2F%2F127.0.0.1%2Fmanifest.json",
            "automidiplayer://add-source?url=https%3A%2F%2F192.168.1.10%2Fmanifest.json",
            "automidiplayer://add-source?url=https%3A%2F%2Fuser%3Apass%40example.com%2Fmanifest.json",
            "automidiplayer://add-source?url=https%3A%2F%2Fexample.com%2Fmanifest.json%23frag",
        ];
        for raw in invalid {
            assert_eq!(parse_add_source_url(raw), None, "expected None for {raw}");
        }
    }

    #[test]
    fn extracts_deduplicated_urls_from_args_skipping_argv0() {
        let args = [
            "automidiplayer://add-source?url=https%3A%2F%2Fignored.example.com%2Fmanifest.json",
            "--minimized",
            "automidiplayer://add-source?url=https%3A%2F%2Fone.example.com%2F",
            "automidiplayer://add-source?url=https%3A%2F%2Fone.example.com%2Fmanifest.json",
            "automidiplayer://add-source?url=http%3A%2F%2Finsecure.example.com%2Fmanifest.json",
            "automidiplayer://add-source?url=https%3A%2F%2Ftwo.example.com%2Fmanifest.json",
        ];
        assert_eq!(
            extract_from_args(args),
            vec![
                "https://one.example.com/manifest.json".to_string(),
                "https://two.example.com/manifest.json".to_string(),
            ]
        );
    }

    #[test]
    fn deep_link_state_deduplicates_caps_and_drains() {
        let state = DeepLinkState::default();
        assert!(state.push("https://a.example.com/manifest.json".into()));
        assert!(!state.push("https://a.example.com/manifest.json".into()));
        for i in 1..MAX_PENDING_URLS {
            assert!(state.push(format!("https://{i}.example.com/manifest.json")));
        }
        assert!(!state.push("https://overflow.example.com/manifest.json".into()));

        let drained = state.take_all();
        assert_eq!(drained.len(), MAX_PENDING_URLS);
        assert!(state.take_all().is_empty());
    }

    #[test]
    fn formats_windows_registry_commands_safely() {
        let exe = Path::new(r"C:\Apps\Auto MIDI Player\Auto MIDI Player Portable.exe");
        assert_eq!(
            format_windows_open_command(exe).unwrap(),
            r#""C:\Apps\Auto MIDI Player\Auto MIDI Player Portable.exe" "%1""#
        );
        assert_eq!(
            format_windows_default_icon(exe).unwrap(),
            r#""C:\Apps\Auto MIDI Player\Auto MIDI Player Portable.exe",0"#
        );

        assert!(format_windows_open_command(Path::new("")).is_err());
        assert!(format_windows_open_command(Path::new(r#"C:\bad"path\app.exe"#)).is_err());
        assert!(format_windows_open_command(Path::new("C:\\bad\npath\\app.exe")).is_err());
    }

    #[test]
    fn renders_linux_desktop_entry_with_freedesktop_escaping() {
        let exe = Path::new("/opt/Auto MIDI Player/Auto$MIDI%Player\"\\Bin");
        let entry = render_linux_desktop_entry(exe).unwrap();
        assert!(entry.contains("NoDisplay=true\n"));
        assert!(entry.contains("MimeType=x-scheme-handler/automidiplayer;\n"));
        assert!(entry.contains(
            r#"Exec="/opt/Auto MIDI Player/Auto\$MIDI%%Player\"\\Bin" %u"#
        ));
        assert!(render_linux_desktop_entry(Path::new("/bad\npath")).is_err());
    }

    #[test]
    fn resolves_macos_bundle_root_from_executable() {
        assert_eq!(
            resolve_macos_bundle_path(Path::new(
                "/Users/me/Portable/Auto MIDI Player.app/Contents/MacOS/Auto MIDI Player"
            )),
            Some(PathBuf::from("/Users/me/Portable/Auto MIDI Player.app"))
        );
        assert_eq!(
            resolve_macos_bundle_path(Path::new("/usr/local/bin/auto-midi-player")),
            None
        );
    }
}
