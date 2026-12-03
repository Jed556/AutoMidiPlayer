//! Signed native updates. Packages remain in memory until installation, so a
//! background download can be reused without trusting an on-disk executable.
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use std::time::Duration;
use tauri::{ipc::Channel, AppHandle, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

const RESUME_PROGRESS: u8 = 75;

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResume {
    version: String,
    progress: u8,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResumeMarker {
    version: String,
    created_at: i64,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    phase: &'static str,
    progress: f64,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
}

fn report(channel: &Channel<UpdateProgress>, phase: &'static str, progress: f64) {
    let _ = channel.send(UpdateProgress { phase, progress, downloaded_bytes: 0, total_bytes: None });
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedUpdate {
    version: String,
    downloaded: bool,
}

struct PendingUpdate {
    update: Update,
    bytes: Option<Arc<Vec<u8>>>,
}

#[derive(Default)]
pub struct UpdateState {
    pending: Mutex<Option<PendingUpdate>>,
    busy: AtomicBool,
    install_progress: Mutex<Option<Channel<UpdateProgress>>>,
}

// Never hold the pending-package mutex across a network request or installer.
struct Operation<'a>(&'a AtomicBool);
impl Drop for Operation<'_> {
    fn drop(&mut self) { self.0.store(false, Ordering::Release); }
}
impl UpdateState {
    fn begin(&self) -> Result<Operation<'_>, String> {
        self.busy.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "Another update operation is already running.".to_owned())?;
        Ok(Operation(&self.busy))
    }
}

fn marker_path() -> std::path::PathBuf {
    amp_core::paths::app_data_dir().join("update-resume.json")
}

pub fn load_resume(version: &str) -> Option<UpdateResume> {
    let path = marker_path();
    let marker = std::fs::read(&path).ok()
        .and_then(|bytes| serde_json::from_slice::<ResumeMarker>(&bytes).ok());
    if let Some(marker) = marker {
        if marker_matches(&marker, version, chrono::Utc::now().timestamp()) {
            return Some(UpdateResume { version: marker.version, progress: RESUME_PROGRESS });
        }
    }
    // Failed/cancelled installs and stale markers must not affect a normal launch.
    let _ = std::fs::remove_file(path);
    None
}

fn marker_matches(marker: &ResumeMarker, version: &str, now: i64) -> bool {
    marker.version == version && (0..86_400).contains(&(now - marker.created_at))
}

fn clear_resume_marker() -> Result<(), String> {
    match std::fs::remove_file(marker_path()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

#[tauri::command]
pub fn complete_update(app: AppHandle) -> Result<(), String> {
    clear_resume_marker()?;
    if let Some(state) = app.try_state::<crate::StartupState>() {
        state.lock().map_err(|error| error.to_string())?.update_resume = None;
    }
    Ok(())
}

fn release_endpoint(tag_name: &str) -> Result<String, String> {
    let version = tag_name.trim_start_matches(['v', 'V']);
    if !version.as_bytes().first().is_some_and(u8::is_ascii_digit)
        || !tag_name.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b)) {
        return Err("Invalid update release tag.".into());
    }
    Ok(format!("https://github.com/Jed556/AutoMidiPlayer/releases/download/{tag_name}/latest.json"))
}

#[cfg(windows)]
pub fn prepare_portable_startup() {
    portable::prepare_startup();
}

#[tauri::command]
pub async fn prepare_update(app: AppHandle, state: State<'_, UpdateState>, tag_name: String) -> Result<PreparedUpdate, String> {
    let _operation = state.begin()?;
    #[cfg(windows)]
    if crate::PORTABLE_BUILD {
        portable::ensure_writable(&portable::current_exe_dir()?)?;
    }
    let endpoint = release_endpoint(&tag_name)?;
    let version = tag_name.trim_start_matches(['v', 'V']);
    {
        let pending = state.pending.lock().map_err(|e| e.to_string())?;
        if let Some(pending) = pending.as_ref().filter(|p| p.update.version == version) {
            return Ok(PreparedUpdate { version: pending.update.version.clone(), downloaded: pending.bytes.is_some() });
        }
    }

    let configured_key = option_env!("AMP_UPDATER_PUBLIC_KEY").unwrap_or("").trim();
    let config_key = app.config().plugins.0.get("updater")
        .and_then(|config| config.get("pubkey")).and_then(|key| key.as_str()).unwrap_or("");
    if configured_key.is_empty() && config_key.trim().is_empty() {
        return Err("Signed in-app updates are not configured for this build. Use the release downloads instead.".into());
    }
    let mut builder = app.updater_builder()
        .endpoints(vec![endpoint.parse().map_err(|e| format!("Invalid update endpoint: {e}"))?])
        .map_err(|e| e.to_string())?
        .timeout(Duration::from_secs(20));
    #[cfg(windows)]
    if crate::PORTABLE_BUILD {
        builder = builder.target(portable::TARGET);
    }
    if !configured_key.is_empty() { builder = builder.pubkey(configured_key); }

    let exit_app = app.clone();
    // Preserve Tauri's normal cleanup when overriding its before-exit callback.
    builder = builder.on_before_exit(move || {
        if let Ok(channel) = exit_app.state::<UpdateState>().install_progress.lock() {
            if let Some(channel) = channel.as_ref() { report(channel, "installing", 70.0); }
        }
        exit_app.cleanup_before_exit();
    });
    let mut update = builder.build().map_err(|e| e.to_string())?.check().await
        .map_err(|error| {
            #[cfg(windows)]
            if crate::PORTABLE_BUILD
                && matches!(
                    error,
                    tauri_plugin_updater::Error::TargetNotFound(_)
                        | tauri_plugin_updater::Error::TargetsNotFound(_)
                )
            {
                return "This release does not include a signed portable update package. Update manually using the ZIP on the GitHub release page.".to_owned();
            }
            error.to_string()
        })?
        .ok_or("No newer native update is available for this installation.")?;
    if update.version != version {
        return Err("The signed update manifest does not match the selected release.".into());
    }
    update.timeout = Some(Duration::from_secs(300));
    let result = PreparedUpdate { version: update.version.clone(), downloaded: false };
    *state.pending.lock().map_err(|e| e.to_string())? = Some(PendingUpdate {
        update,
        bytes: None,
    });
    Ok(result)
}

#[tauri::command]
pub async fn download_update(state: State<'_, UpdateState>, on_progress: Channel<UpdateProgress>) -> Result<(), String> {
    let _operation = state.begin()?;
    let update = {
        let pending = state.pending.lock().map_err(|e| e.to_string())?;
        let pending = pending.as_ref().ok_or("Prepare an update before downloading it.")?;
        if pending.bytes.is_some() { return Ok(()); }
        pending.update.clone()
    };
    report(&on_progress, "downloading", 8.0);
    let mut downloaded = 0u64;
    let mut last_report = std::time::Instant::now();
    let bytes = update.download(|chunk, total| {
        downloaded = downloaded.saturating_add(chunk as u64);
        // Downloads may produce thousands of chunks; avoid flooding the webview.
        if last_report.elapsed() >= Duration::from_millis(50) || total == Some(downloaded) {
            let ratio = total.filter(|total| *total > 0).map(|total| (downloaded as f64 / total as f64).min(1.0)).unwrap_or(0.0);
            let _ = on_progress.send(UpdateProgress {
                phase: "downloading", progress: 8.0 + ratio * 47.0,
                downloaded_bytes: downloaded, total_bytes: total,
            });
            last_report = std::time::Instant::now();
        }
    }, || report(&on_progress, "verifying", 58.0)).await.map_err(|e| e.to_string())?;
    // download() verifies the signature before returning. Cache only verified bytes.
    let mut pending = state.pending.lock().map_err(|e| e.to_string())?;
    pending.as_mut().ok_or("The pending update was lost.")?.bytes = Some(Arc::new(bytes));
    Ok(())
}

#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, UpdateState>, on_progress: Channel<UpdateProgress>) -> Result<(), String> {
    let _operation = state.begin()?;
    if cfg!(debug_assertions) {
        return Err("Install updates from a packaged release build, not a development session.".into());
    }
    let (update, bytes) = {
        let pending = state.pending.lock().map_err(|e| e.to_string())?;
        let pending = pending.as_ref().ok_or("No update has been prepared.")?;
        (
            pending.update.clone(),
            pending.bytes.clone().ok_or("Download the update before installing it.")?,
        )
    };
    let marker = ResumeMarker { version: update.version.clone(), created_at: chrono::Utc::now().timestamp() };
    let path = marker_path();
    std::fs::create_dir_all(path.parent().ok_or("Invalid update data directory.")?).map_err(|e| e.to_string())?;
    std::fs::write(&path, serde_json::to_vec(&marker).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;

    // ZIP and tar.gz artifacts are extracted by the native updater. Raw installers
    // skip this phase. "Installing" covers replacement of the application files.
    let archived = bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(&[0x1f, 0x8b]);
    report(&on_progress, if archived { "extracting" } else { "installing" }, if archived { 63.0 } else { 70.0 });
    let install_app = app.clone();
    #[cfg(windows)]
    let progress = on_progress.clone();
    *state.install_progress.lock().map_err(|e| e.to_string())? = Some(on_progress.clone());
    let result = tauri::async_runtime::spawn_blocking(move || {
        // Stop native output and shortcuts before Windows exits directly.
        if let Some(state) = install_app.try_state::<crate::AppState>() { state.engine.stop(); }
        #[cfg(windows)]
        if crate::PORTABLE_BUILD {
            return portable::install(&install_app, &update, bytes.as_slice(), &progress);
        }
        update.install(bytes.as_slice()).map_err(|e| e.to_string())
    }).await.map_err(|e| e.to_string()).and_then(|result| result);
    if let Err(error) = result {
        *state.install_progress.lock().map_err(|e| e.to_string())? = None;
        let _ = clear_resume_marker();
        return Err(error);
    }
    // Windows exits inside install() and the installer relaunches the app.
    report(&on_progress, "restarting", RESUME_PROGRESS as f64);
    app.restart();
}

#[cfg(windows)]
mod portable {
    use super::{report, Update, UpdateProgress, RESUME_PROGRESS};
    use std::collections::HashSet;
    use std::ffi::OsString;
    use std::fs;
    use std::io::{Read, Write};
    use std::os::windows::fs::MetadataExt;
    use std::path::{Component, Path, PathBuf};
    use std::process::{Child, Command};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;
    use tauri::{ipc::Channel, AppHandle};

    pub const TARGET: &str = "windows-x86_64-portable";
    const ARCHIVE_EXE_NAME: &str = "Auto MIDI Player.exe";
    const FINISH_ARG: &str = "--finish-portable-update";
    const STAGING_PREFIX: &str = ".amp-update-staging-";
    const BACKUP_PREFIX: &str = ".amp-update-backup-";
    const WRITE_TEST_PREFIX: &str = ".amp-update-write-test-";
    const MAX_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;
    const MAX_ARCHIVE_ENTRIES: usize = 4096;

    static NEXT_NONCE: AtomicU64 = AtomicU64::new(0);

    fn unique_suffix() -> String {
        format!("{}-{}", std::process::id(), NEXT_NONCE.fetch_add(1, Ordering::Relaxed))
    }

    fn is_link(meta: &fs::Metadata) -> bool {
        meta.file_attributes() & 0x400 != 0 || meta.file_type().is_symlink()
    }

    pub fn current_exe_dir() -> Result<PathBuf, String> {
        let exe = std::env::current_exe().map_err(|e| format!("Unable to locate the running executable: {e}"))?;
        exe.parent().map(Path::to_path_buf).ok_or_else(|| "Unable to locate the portable directory.".to_owned())
    }

    pub fn ensure_writable(dir: &Path) -> Result<(), String> {
        let probe = dir.join(format!("{WRITE_TEST_PREFIX}{}", unique_suffix()));
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
            .map_err(|_| {
                "Cannot update this portable copy in place because its folder is not writable. Move it to a writable folder or update using the ZIP on the GitHub release page.".to_owned()
            })?;
        drop(file);
        let _ = fs::remove_file(&probe);
        Ok(())
    }

    struct DirGuard {
        path: Option<PathBuf>,
    }

    impl DirGuard {
        fn new(path: PathBuf) -> Self {
            Self { path: Some(path) }
        }

        fn disarm(&mut self) {
            self.path = None;
        }
    }

    impl Drop for DirGuard {
        fn drop(&mut self) {
            if let Some(path) = self.path.take() {
                let _ = fs::remove_dir_all(path);
            }
        }
    }

    fn ensure_real_dir_tree(root: &Path, rel: &Path) -> Result<(), String> {
        let mut current = root.to_path_buf();
        for component in rel.components() {
            if let Component::Normal(segment) = component {
                current.push(segment);
                match fs::symlink_metadata(&current) {
                    Ok(meta) => {
                        if is_link(&meta) || !meta.is_dir() {
                            return Err(format!("Unexpected non-directory path during extraction: {}", current.display()));
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        fs::create_dir(&current).map_err(|e| format!("Failed to create {}: {e}", current.display()))?;
                    }
                    Err(error) => return Err(format!("Failed to inspect {}: {error}", current.display())),
                }
            }
        }
        Ok(())
    }

    pub fn extract_and_validate_archive(bytes: &[u8], staging_dir: &Path) -> Result<(), String> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| format!("Invalid portable update archive: {e}"))?;
        if archive.len() > MAX_ARCHIVE_ENTRIES {
            return Err("Portable update archive contains too many entries.".into());
        }

        let mut total_bytes = 0u64;
        for index in 0..archive.len() {
            let entry = archive.by_index(index)
                .map_err(|e| format!("Failed to read portable update entry: {e}"))?;
            if entry.is_symlink() || entry.unix_mode().is_some_and(|mode| (mode & 0o170000) == 0o120000) {
                return Err("Portable update archive contains an unsupported symbolic link.".into());
            }
            let rel = entry.enclosed_name()
                .ok_or_else(|| "Portable update archive contains an unsafe file path.".to_owned())?;
            if rel.as_os_str().is_empty() {
                continue;
            }
            if let Some(first) = rel.components().next() {
                if first.as_os_str().to_string_lossy().to_ascii_lowercase().starts_with(".amp-update-") {
                    return Err("Portable update archive contains a reserved internal path.".into());
                }
            }

            if entry.is_dir() {
                ensure_real_dir_tree(staging_dir, &rel)?;
                continue;
            }

            if let Some(parent) = rel.parent().filter(|p| !p.as_os_str().is_empty()) {
                ensure_real_dir_tree(staging_dir, parent)?;
            }
            let target = staging_dir.join(&rel);
            let mut out = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map_err(|e| format!("Failed to create {}: {e}", rel.display()))?;
            let remaining = MAX_UNCOMPRESSED_BYTES.saturating_sub(total_bytes);
            let mut limited = Read::take(entry, remaining.saturating_add(1));
            let copied = std::io::copy(&mut limited, &mut out)
                .map_err(|e| format!("Failed to extract {}: {e}", rel.display()))?;
            out.flush().map_err(|e| format!("Failed to write {}: {e}", rel.display()))?;
            total_bytes = total_bytes.saturating_add(copied);
            if total_bytes > MAX_UNCOMPRESSED_BYTES {
                return Err("Portable update archive exceeds the maximum supported size.".into());
            }
        }

        let staged_exe = staging_dir.join(ARCHIVE_EXE_NAME);
        let exe_meta = fs::symlink_metadata(&staged_exe)
            .map_err(|_| format!("Portable update archive is missing {ARCHIVE_EXE_NAME}."))?;
        if is_link(&exe_meta) || !exe_meta.is_file() || exe_meta.len() < 2 {
            return Err(format!("Portable update archive contains an invalid {ARCHIVE_EXE_NAME}."));
        }
        let mut magic = [0u8; 2];
        fs::File::open(&staged_exe)
            .and_then(|mut file| file.read_exact(&mut magic))
            .map_err(|e| format!("Failed to validate {ARCHIVE_EXE_NAME}: {e}"))?;
        if &magic != b"MZ" {
            return Err(format!("Portable update archive does not contain a valid Windows executable ({ARCHIVE_EXE_NAME})."));
        }

        let staged_resources = staging_dir.join("resources");
        let resources_meta = fs::symlink_metadata(&staged_resources)
            .map_err(|_| "Portable update archive is missing the resources directory.".to_owned())?;
        if is_link(&resources_meta) || !resources_meta.is_dir() {
            return Err("Portable update archive contains an invalid resources directory.".into());
        }

        Ok(())
    }

    struct SwapItem {
        order: u8,
        name_lower: String,
        staged: PathBuf,
        destination: PathBuf,
        backup: PathBuf,
    }

    pub struct SwapTransaction {
        backup_dir: PathBuf,
        backed_up: Vec<(PathBuf, PathBuf)>,
        installed: Vec<(PathBuf, PathBuf)>,
    }

    fn restore_pairs(pairs: &[(PathBuf, PathBuf)]) {
        for (from, to) in pairs.iter().rev() {
            let _ = fs::rename(from, to);
        }
    }

    impl SwapTransaction {
        pub fn rollback(self) {
            restore_pairs(&self.installed);
            restore_pairs(&self.backed_up);
            let _ = fs::remove_dir_all(&self.backup_dir);
        }
    }

    pub fn swap_in_place(current_exe: &Path, portable_dir: &Path, staging_dir: &Path) -> Result<SwapTransaction, String> {
        let current_exe_name = current_exe.file_name()
            .ok_or_else(|| "Unable to determine the running executable name.".to_owned())?
            .to_os_string();
        let backup_dir = portable_dir.join(format!("{BACKUP_PREFIX}{}", unique_suffix()));
        fs::create_dir_all(&backup_dir)
            .map_err(|e| format!("Failed to prepare portable backup directory: {e}"))?;

        let exe_key = ARCHIVE_EXE_NAME.to_ascii_lowercase();
        let mut items = Vec::new();
        let mut destinations = HashSet::new();

        let entries = fs::read_dir(staging_dir)
            .map_err(|e| {
                let _ = fs::remove_dir_all(&backup_dir);
                format!("Failed to inspect staged portable update: {e}")
            })?;

        for entry in entries {
            let entry = entry.map_err(|e| {
                let _ = fs::remove_dir_all(&backup_dir);
                format!("Failed to read staged portable update entry: {e}")
            })?;
            let name = entry.file_name();
            let name_lower = name.to_string_lossy().to_ascii_lowercase();
            let (order, destination, backup) = if name_lower == exe_key {
                (2u8, current_exe.to_path_buf(), backup_dir.join(&current_exe_name))
            } else if name_lower == "resources" {
                (0u8, portable_dir.join(&name), backup_dir.join(&name))
            } else {
                (1u8, portable_dir.join(&name), backup_dir.join(&name))
            };

            let dest_key = destination.to_string_lossy().to_ascii_lowercase();
            if !destinations.insert(dest_key) {
                let _ = fs::remove_dir_all(&backup_dir);
                return Err(format!("Conflicting portable destination path: {}", destination.display()));
            }
            items.push(SwapItem { order, name_lower, staged: entry.path(), destination, backup });
        }

        items.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.name_lower.cmp(&b.name_lower)));

        for item in &items {
            if let Ok(meta) = fs::symlink_metadata(&item.destination) {
                if is_link(&meta) {
                    let _ = fs::remove_dir_all(&backup_dir);
                    return Err(format!("Cannot replace linked path during portable update: {}", item.destination.display()));
                }
            }
        }

        let mut backed_up = Vec::new();
        for item in &items {
            match fs::symlink_metadata(&item.destination) {
                Ok(_) => {
                    if let Err(error) = fs::rename(&item.destination, &item.backup) {
                        restore_pairs(&backed_up);
                        let _ = fs::remove_dir_all(&backup_dir);
                        return Err(format!(
                            "Failed to prepare {} for update (close any program using it and try again): {error}",
                            item.destination.display()
                        ));
                    }
                    backed_up.push((item.backup.clone(), item.destination.clone()));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    restore_pairs(&backed_up);
                    let _ = fs::remove_dir_all(&backup_dir);
                    return Err(format!("Failed to inspect {}: {error}", item.destination.display()));
                }
            }
        }

        let mut installed = Vec::new();
        for item in &items {
            if let Err(error) = fs::rename(&item.staged, &item.destination) {
                restore_pairs(&installed);
                restore_pairs(&backed_up);
                let _ = fs::remove_dir_all(&backup_dir);
                return Err(format!("Failed to install {}: {error}", item.destination.display()));
            }
            installed.push((item.destination.clone(), item.staged.clone()));
        }

        Ok(SwapTransaction { backup_dir, backed_up, installed })
    }

    pub fn parse_finish_portable_update_pid(args: impl IntoIterator<Item = OsString>) -> Option<u32> {
        let mut iter = args.into_iter();
        while let Some(arg) = iter.next() {
            if arg == FINISH_ARG {
                return iter.next().and_then(|value| value.to_str()?.parse::<u32>().ok());
            }
            if let Some(value) = arg.to_str().and_then(|s| s.strip_prefix("--finish-portable-update=")) {
                return value.parse::<u32>().ok();
            }
        }
        None
    }

    pub fn forwarded_launch_args(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
        let mut forwarded = Vec::new();
        let mut iter = args.into_iter();
        while let Some(arg) = iter.next() {
            if arg == FINISH_ARG {
                let _ = iter.next();
                continue;
            }
            if arg.to_str().is_some_and(|s| s.starts_with("--finish-portable-update=")) {
                continue;
            }
            forwarded.push(arg);
        }
        forwarded
    }

    pub fn spawn_updated_executable(
        exe: &Path,
        current_pid: u32,
        args: impl IntoIterator<Item = OsString>,
    ) -> std::io::Result<Child> {
        let mut command = Command::new(exe);
        command.args(forwarded_launch_args(args));
        command.arg(FINISH_ARG).arg(current_pid.to_string());
        if let Some(dir) = exe.parent() {
            command.current_dir(dir);
        }
        command.spawn()
    }

    pub fn wait_for_process_exit(pid: u32) -> bool {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        // SAFETY: PROCESS_SYNCHRONIZE only permits waiting for exit; the handle is closed before returning.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            return true;
        }
        let _ = unsafe { WaitForSingleObject(handle, 15_000) };
        // SAFETY: `handle` is non-null and owned by this function.
        unsafe { CloseHandle(handle) };
        true
    }

    fn cleanup_update_artifacts(dir: &Path, retry_on_handoff: bool) {
        let attempts = if retry_on_handoff { 6 } else { 1 };
        for attempt in 0..attempts {
            let mut retry_needed = false;
            let Ok(entries) = fs::read_dir(dir) else { return };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                if !name_str.starts_with(STAGING_PREFIX)
                    && !name_str.starts_with(BACKUP_PREFIX)
                    && !name_str.starts_with(WRITE_TEST_PREFIX)
                {
                    continue;
                }
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else { continue };
                if is_link(&meta) {
                    continue;
                }
                let result = if meta.is_dir() {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_file(&path)
                };
                if result.is_err() {
                    retry_needed = true;
                }
            }
            if !retry_needed || attempt + 1 == attempts {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn finish_startup_in(portable_dir: &Path, old_pid: Option<u32>) {
        let waited = old_pid.is_some_and(wait_for_process_exit);
        cleanup_update_artifacts(portable_dir, waited);
    }

    pub fn prepare_startup() {
        if !crate::PORTABLE_BUILD { return; }
        let Ok(portable_dir) = current_exe_dir() else { return };
        let old_pid = parse_finish_portable_update_pid(std::env::args_os().skip(1));
        finish_startup_in(&portable_dir, old_pid);
    }

    pub fn install(
        app: &AppHandle,
        update: &Update,
        bytes: &[u8],
        on_progress: &Channel<UpdateProgress>,
    ) -> Result<(), String> {
        update.verify(bytes).map_err(|e| e.to_string())?;
        let current_exe = std::env::current_exe().map_err(|e| format!("Unable to locate the running executable: {e}"))?;
        let portable_dir = current_exe.parent().ok_or("Unable to locate the portable directory.")?;
        ensure_writable(portable_dir)?;

        let staging_dir = portable_dir.join(format!("{STAGING_PREFIX}{}", unique_suffix()));
        fs::create_dir_all(&staging_dir)
            .map_err(|e| format!("Failed to create portable staging directory: {e}"))?;
        let mut staging_guard = DirGuard::new(staging_dir.clone());

        extract_and_validate_archive(bytes, &staging_dir)?;
        report(on_progress, "installing", 70.0);
        let swap = swap_in_place(&current_exe, portable_dir, &staging_dir)?;
        report(on_progress, "restarting", RESUME_PROGRESS as f64);

        if let Err(error) = spawn_updated_executable(&current_exe, std::process::id(), std::env::args_os().skip(1)) {
            swap.rollback();
            return Err(format!("Failed to launch the updated portable executable (previous version restored): {error}"));
        }

        // std::process::exit skips Drop destructors, so clean up staging explicitly.
        let _ = fs::remove_dir_all(&staging_dir);
        staging_guard.disarm();
        app.cleanup_before_exit();
        std::process::exit(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_requires_the_installed_version_and_a_recent_marker() {
        let marker = ResumeMarker { version: "8.1.0".into(), created_at: 100 };
        assert!(marker_matches(&marker, "8.1.0", 101));
        assert!(!marker_matches(&marker, "8.0.0", 101));
        assert!(!marker_matches(&marker, "8.1.0", 86_500));
        assert!(!marker_matches(&marker, "8.1.0", 99));
    }

    #[test]
    fn releases_cannot_redirect_the_manifest_to_another_host_or_path() {
        assert!(release_endpoint("v8.1.0-beta.1").unwrap().ends_with("/v8.1.0-beta.1/latest.json"));
        for tag in ["", ".", "..", "../other", "v8.1.0?x=y", "https://example.com", "v8.1.0#x"] {
            assert!(release_endpoint(tag).is_err());
        }
    }

    #[test]
    fn operations_are_exclusive_and_failures_release_the_guard() {
        let state = UpdateState::default();
        let operation = state.begin().unwrap();
        assert!(state.begin().is_err());
        drop(operation);
        assert!(state.begin().is_ok());
    }

    #[cfg(windows)]
    mod portable_tests {
        use super::portable::*;
        use std::ffi::OsString;
        use std::fs;
        use std::io::Write;
        use std::os::windows::fs::OpenOptionsExt;
        use std::path::{Path, PathBuf};
        use std::process::Command;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{Duration, Instant};

        static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

        struct TempDir(PathBuf);
        impl TempDir {
            fn new(prefix: &str) -> Self {
                let dir = std::env::temp_dir().join(format!(
                    "amp-portable-{prefix}-{}-{}",
                    std::process::id(),
                    TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
                ));
                fs::create_dir_all(&dir).unwrap();
                Self(dir)
            }
            fn path(&self) -> &Path {
                &self.0
            }
        }
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        fn build_portable_zip(entries: &[(&str, Option<&[u8]>, zip::CompressionMethod)], symlink: Option<(&str, &str)>) -> Vec<u8> {
            let mut buffer = std::io::Cursor::new(Vec::new());
            {
                let mut writer = zip::ZipWriter::new(&mut buffer);
                for (name, content, method) in entries {
                    let options = zip::write::SimpleFileOptions::default().compression_method(*method);
                    if let Some(bytes) = content {
                        writer.start_file(*name, options).unwrap();
                        writer.write_all(bytes).unwrap();
                    } else {
                        writer.add_directory(*name, options).unwrap();
                    }
                }
                if let Some((name, target)) = symlink {
                    let options = zip::write::SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Stored);
                    writer.add_symlink(name, target, options).unwrap();
                }
                writer.finish().unwrap();
            }
            buffer.into_inner()
        }

        #[test]
        fn portable_writability_probe_cleans_up() {
            let temp = TempDir::new("detect");

            ensure_writable(temp.path()).unwrap();
            let leftover: Vec<_> = fs::read_dir(temp.path())
                .unwrap()
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(".amp-update-"))
                .collect();
            assert!(leftover.is_empty());
        }

        #[test]
        fn portable_archive_extraction_validates_payload_and_blocks_unsafe_entries() {
            let valid_bytes = build_portable_zip(
                &[
                    ("Auto MIDI Player.exe", Some(b"MZvalid-portable-binary"), zip::CompressionMethod::Deflated),
                    ("resources/", None, zip::CompressionMethod::Stored),
                    ("resources/soundfonts/test.sf2", Some(b"sf2-data"), zip::CompressionMethod::Deflated),
                ],
                None,
            );
            let valid_stage = TempDir::new("valid-stage");
            extract_and_validate_archive(&valid_bytes, valid_stage.path()).unwrap();
            assert_eq!(fs::read(valid_stage.path().join("Auto MIDI Player.exe")).unwrap(), b"MZvalid-portable-binary");
            assert_eq!(fs::read(valid_stage.path().join("resources/soundfonts/test.sf2")).unwrap(), b"sf2-data");

            let traversal_parent = TempDir::new("traversal");
            let traversal_stage = traversal_parent.path().join("stage");
            fs::create_dir(&traversal_stage).unwrap();
            let traversal_bytes = build_portable_zip(
                &[
                    ("../escape.txt", Some(b"bad"), zip::CompressionMethod::Stored),
                    ("Auto MIDI Player.exe", Some(b"MZexe"), zip::CompressionMethod::Stored),
                    ("resources/file.txt", Some(b"r"), zip::CompressionMethod::Stored),
                ],
                None,
            );
            assert!(extract_and_validate_archive(&traversal_bytes, &traversal_stage).is_err());
            assert!(!traversal_parent.path().join("escape.txt").exists());

            let symlink_bytes = build_portable_zip(
                &[
                    ("Auto MIDI Player.exe", Some(b"MZexe"), zip::CompressionMethod::Stored),
                    ("resources/file.txt", Some(b"r"), zip::CompressionMethod::Stored),
                ],
                Some(("resources/link", "outside")),
            );
            let symlink_stage = TempDir::new("symlink-stage");
            assert!(extract_and_validate_archive(&symlink_bytes, symlink_stage.path()).is_err());

            let bad_exe_bytes = build_portable_zip(
                &[
                    ("Auto MIDI Player.exe", Some(b"not-a-pe-exe"), zip::CompressionMethod::Stored),
                    ("resources/file.txt", Some(b"r"), zip::CompressionMethod::Stored),
                ],
                None,
            );
            let bad_exe_stage = TempDir::new("bad-exe-stage");
            assert!(extract_and_validate_archive(&bad_exe_bytes, bad_exe_stage.path()).is_err());

            let missing_resources_bytes = build_portable_zip(
                &[
                    ("Auto MIDI Player.exe", Some(b"MZexe"), zip::CompressionMethod::Stored),
                ],
                None,
            );
            let missing_resources_stage = TempDir::new("missing-res-stage");
            assert!(extract_and_validate_archive(&missing_resources_bytes, missing_resources_stage.path()).is_err());
        }

        #[test]
        fn portable_swap_preserves_user_files_supports_renamed_exe_and_rolls_back_on_lock() {
            let root = TempDir::new("swap");
            let portable_dir = root.path().join("portable");
            let staging_dir = portable_dir.join(".amp-update-staging-test");
            fs::create_dir_all(portable_dir.join("resources/subdir")).unwrap();
            fs::create_dir_all(portable_dir.join("UserFolder")).unwrap();
            fs::create_dir_all(staging_dir.join("resources")).unwrap();

            let renamed_exe = portable_dir.join("AMP.exe");
            fs::write(&renamed_exe, b"MZold-exe").unwrap();
            fs::write(portable_dir.join("resources/old.sf2"), b"old-sf2").unwrap();
            fs::write(portable_dir.join("resources/subdir/keep.txt"), b"old-sub").unwrap();
            fs::write(portable_dir.join("my-song.mid"), b"user-midi").unwrap();
            fs::write(portable_dir.join("UserFolder/notes.txt"), b"user-notes").unwrap();

            fs::write(staging_dir.join("Auto MIDI Player.exe"), b"MZnew-exe").unwrap();
            fs::write(staging_dir.join("resources/new.sf2"), b"new-sf2").unwrap();

            let tx = swap_in_place(&renamed_exe, &portable_dir, &staging_dir).unwrap();
            assert_eq!(fs::read(&renamed_exe).unwrap(), b"MZnew-exe");
            assert!(!portable_dir.join("Auto MIDI Player.exe").exists());
            assert_eq!(fs::read(portable_dir.join("resources/new.sf2")).unwrap(), b"new-sf2");
            assert!(!portable_dir.join("resources/old.sf2").exists());
            assert_eq!(fs::read(portable_dir.join("my-song.mid")).unwrap(), b"user-midi");
            assert_eq!(fs::read(portable_dir.join("UserFolder/notes.txt")).unwrap(), b"user-notes");

            tx.rollback();
            assert_eq!(fs::read(&renamed_exe).unwrap(), b"MZold-exe");
            assert_eq!(fs::read(portable_dir.join("resources/old.sf2")).unwrap(), b"old-sf2");
            assert_eq!(fs::read(portable_dir.join("resources/subdir/keep.txt")).unwrap(), b"old-sub");
            assert!(!portable_dir.join("resources/new.sf2").exists());
            assert_eq!(fs::read(staging_dir.join("Auto MIDI Player.exe")).unwrap(), b"MZnew-exe");

            let locked = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(portable_dir.join("resources/old.sf2"))
                .unwrap();
            assert!(swap_in_place(&renamed_exe, &portable_dir, &staging_dir).is_err());
            drop(locked);
            assert_eq!(fs::read(&renamed_exe).unwrap(), b"MZold-exe");
            assert_eq!(fs::read(portable_dir.join("resources/old.sf2")).unwrap(), b"old-sf2");
            assert_eq!(fs::read(portable_dir.join("my-song.mid")).unwrap(), b"user-midi");
            let backups: Vec<_> = fs::read_dir(&portable_dir)
                .unwrap()
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(".amp-update-backup-"))
                .collect();
            assert!(backups.is_empty());
        }

        #[test]
        fn portable_launch_args_parse_and_strip_finish_flag() {
            let args = ["--minimized", "--finish-portable-update", "4242", "--song", "test.mid"]
                .map(OsString::from);
            assert_eq!(parse_finish_portable_update_pid(args.clone()), Some(4242));
            assert_eq!(
                forwarded_launch_args(args),
                vec![OsString::from("--minimized"), OsString::from("--song"), OsString::from("test.mid")]
            );
            assert_eq!(
                parse_finish_portable_update_pid([OsString::from("--finish-portable-update=987")]),
                Some(987)
            );
            assert_eq!(
                forwarded_launch_args([OsString::from("--finish-portable-update=987"), OsString::from("--flag")]),
                vec![OsString::from("--flag")]
            );
        }

        #[test]
        fn portable_self_swap_replaces_running_executable_and_cleans_up_on_relaunch() {
            const TEST_NAME: &str = "updates::tests::portable_tests::portable_self_swap_replaces_running_executable_and_cleans_up_on_relaunch";
            const ENV_ZIP: &str = "AMP_PORTABLE_TEST_ZIP";
            const ENV_DONE: &str = "AMP_PORTABLE_TEST_DONE";
            const ENV_OLD_PID: &str = "AMP_PORTABLE_TEST_OLD_PID";

            if let Some(old_pid_val) = std::env::var_os(ENV_OLD_PID) {
                let portable_dir = current_exe_dir().unwrap();
                let old_pid = old_pid_val.to_string_lossy().parse::<u32>().unwrap();
                finish_startup_in(&portable_dir, Some(old_pid));
                let done_path = std::env::var_os(ENV_DONE).unwrap();
                fs::write(done_path, std::process::id().to_string()).unwrap();
                return;
            }

            if let Some(zip_path) = std::env::var_os(ENV_ZIP) {
                let current_exe = std::env::current_exe().unwrap();
                let portable_dir = current_exe_dir().unwrap();
                let bytes = fs::read(zip_path).unwrap();
                let staging_dir = portable_dir.join(format!(".amp-update-staging-{}", std::process::id()));
                fs::create_dir_all(&staging_dir).unwrap();
                extract_and_validate_archive(&bytes, &staging_dir).unwrap();
                let _tx = swap_in_place(&current_exe, &portable_dir, &staging_dir).unwrap();
                let done_path = std::env::var_os(ENV_DONE).unwrap();
                // Rust's libtest harness rejects unknown CLI flags like --finish-portable-update,
                // so pass the old PID via env to re-enter this test in the swapped binary.
                let _child = Command::new(&current_exe)
                    .args(["--exact", TEST_NAME, "--nocapture"])
                    .env_remove(ENV_ZIP)
                    .env(ENV_OLD_PID, std::process::id().to_string())
                    .env(ENV_DONE, done_path)
                    .current_dir(&portable_dir)
                    .spawn()
                    .unwrap();
                fs::remove_dir_all(&staging_dir).unwrap();
                return;
            }

            let root = TempDir::new("self-swap");
            let portable_dir = root.path().join("portable");
            fs::create_dir_all(portable_dir.join("resources")).unwrap();

            let self_exe = std::env::current_exe().unwrap();
            let self_bytes = fs::read(&self_exe).unwrap();
            let target_exe = portable_dir.join("AMP-test.exe");
            fs::write(&target_exe, &self_bytes).unwrap();
            fs::write(portable_dir.join("resources/old.txt"), b"old-resource").unwrap();
            fs::write(portable_dir.join("user-song.mid"), b"user-data").unwrap();

            let zip_bytes = build_portable_zip(
                &[
                    ("Auto MIDI Player.exe", Some(&self_bytes), zip::CompressionMethod::Deflated),
                    ("resources/new.txt", Some(b"new-resource"), zip::CompressionMethod::Deflated),
                ],
                None,
            );
            let zip_path = root.path().join("update.zip");
            let done_path = root.path().join("relaunch.done");
            fs::write(&zip_path, zip_bytes).unwrap();

            let output = Command::new(&target_exe)
                .args(["--exact", TEST_NAME, "--nocapture"])
                .env(ENV_ZIP, &zip_path)
                .env(ENV_DONE, &done_path)
                .current_dir(&portable_dir)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );

            let deadline = Instant::now() + Duration::from_secs(15);
            let child_b_pid = loop {
                if let Ok(text) = fs::read_to_string(&done_path) {
                    if let Ok(pid) = text.trim().parse::<u32>() {
                        break pid;
                    }
                }
                assert!(Instant::now() < deadline, "Relaunched portable executable did not finish startup cleanup in time");
                std::thread::sleep(Duration::from_millis(50));
            };
            assert!(wait_for_process_exit(child_b_pid));

            assert_eq!(fs::read_to_string(portable_dir.join("resources/new.txt")).unwrap(), "new-resource");
            assert!(!portable_dir.join("resources/old.txt").exists());
            assert_eq!(fs::read_to_string(portable_dir.join("user-song.mid")).unwrap(), "user-data");
            let leftovers: Vec<_> = fs::read_dir(&portable_dir)
                .unwrap()
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(".amp-update-"))
                .collect();
            assert!(leftovers.is_empty(), "Unexpected leftover update artifacts: {leftovers:?}");

            // Also verify spawn_updated_executable launches with --finish-portable-update <pid> and strips stale flags.
            let marker_out = root.path().join("spawn-args.txt");
            let system_root = std::env::var_os("SystemRoot").unwrap_or_else(|| OsString::from(r"C:\Windows"));
            let cmd_exe = PathBuf::from(system_root).join("System32").join("cmd.exe");
            let mut child = spawn_updated_executable(
                &cmd_exe,
                7788,
                [
                    OsString::from("/C"),
                    OsString::from(">"),
                    marker_out.as_os_str().to_os_string(),
                    OsString::from("echo"),
                    OsString::from("--finish-portable-update"),
                    OsString::from("1122"),
                ],
            )
            .unwrap();
            assert!(child.wait().unwrap().success());
            let echoed = fs::read_to_string(&marker_out).unwrap();
            assert!(echoed.contains("--finish-portable-update 7788"), "echoed args: {echoed}");
            assert!(!echoed.contains("1122"), "stale handoff pid was not stripped: {echoed}");
        }
    }
}
