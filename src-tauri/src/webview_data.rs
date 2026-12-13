use std::{fs, io, path::Path};
use tauri::utils::config::{AppDirectoriesOverride, Config};

/// Run before Tauri creates any windows or initializes WebView2.
pub fn prepare(config: &mut Config) -> io::Result<()> {
    let root = amp_core::paths::app_data_dir();
    let local_data = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Missing AppData directory"))?;
    migrate(&Path::new(&local_data).join(&config.identifier), &root)?;
    // Covers every window and Tauri's app path APIs, rather than just the main webview.
    config.app.app_directories_override = Some(AppDirectoriesOverride::Root(root));
    Ok(())
}

fn directory_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            use std::os::windows::fs::MetadataExt;
            // Junctions and other reparse points must not redirect a profile move.
            if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("Expected an unlinked directory: {}", path.display()),
                ));
            }
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn migrate(legacy_root: &Path, root: &Path) -> io::Result<()> {
    if !directory_exists(legacy_root)? {
        return Ok(());
    }
    let source = legacy_root.join("EBWebView");
    if directory_exists(&source)? {
        directory_exists(root)?;
        if let Some(parent) = root.parent() {
            directory_exists(parent)?;
        }
        let destination = root.join("EBWebView");
        let destination = if directory_exists(&destination)? {
            // Never merge Chromium databases or replace a newer profile. Preserve the
            // entire old profile separately if both locations have already been used.
            let mut index = 0u32;
            loop {
                let name = if index == 0 {
                    "EBWebView.legacy.bak".to_owned()
                } else {
                    format!("EBWebView.legacy.{index}.bak")
                };
                let backup = root.join(name);
                match fs::symlink_metadata(&backup) {
                    Err(error) if error.kind() == io::ErrorKind::NotFound => break backup,
                    Err(error) => return Err(error),
                    Ok(_) => index += 1,
                }
            }
        } else {
            destination
        };
        fs::create_dir_all(root)?;
        // One rename keeps the profile intact and fails safely if another instance
        // still holds it open. Do not start a fresh profile after migration failure.
        fs::rename(&source, destination)?;
    }
    // Leave unrelated contents alone; only remove an empty identifier directory.
    match fs::remove_dir(legacy_root) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "webview_data_tests.rs"]
mod tests;
