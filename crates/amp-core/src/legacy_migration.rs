//! Explicit onboarding ownership of legacy files. Startup must never move them.
use std::{fs, io, path::Path};

const COMPLETED: &str = "legacy-migration-completed";

/// Inspect only current app data to decide whether automatic imports are complete.
pub fn is_complete() -> bool {
    is_complete_at(&crate::paths::app_data_dir())
}

/// Clearing current data must not automatically reimport an old installation.
pub fn prevent_reimport() -> io::Result<()> {
    let root = crate::paths::app_data_dir();
    fs::create_dir_all(&root)?;
    fs::write(root.join(COMPLETED), b"complete")
}

pub(crate) fn is_complete_at(root: &Path) -> bool {
    root.join(COMPLETED).is_file()
        || fs::read(root.join("settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|settings| {
                settings
                    .get("onboardingCompleted")
                    .and_then(serde_json::Value::as_bool)
            })
            == Some(true)
}

/// Archive only by explicit opt-in, then suppress automatic legacy imports.
pub fn finish(remove_legacy: bool) -> io::Result<()> {
    finish_at(
        &crate::paths::legacy_data_dir(),
        &crate::paths::app_data_dir(),
        remove_legacy,
    )
}

fn finish_at(source: &Path, current: &Path, remove_legacy: bool) -> io::Result<()> {
    fs::create_dir_all(current)?;
    if remove_legacy {
        match fs::symlink_metadata(source) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            Ok(meta) => {
                if !meta.is_dir() || meta.file_type().is_symlink() {
                    return Err(io::Error::other("Legacy data must be a regular directory"));
                }
                let mut archive = current.join("Legacy");
                if let Ok(meta) = fs::symlink_metadata(&archive) {
                    if !meta.is_dir() || meta.file_type().is_symlink() {
                        return Err(io::Error::other(
                            "Legacy archive must be a regular directory",
                        ));
                    }
                    archive = archive.join(format!("archive-{}", uuid::Uuid::new_v4()));
                }
                // Atomic move preserves all bytes and sidecars before removing the old
                // location. Failure leaves the original intact; no recursive deletion.
                fs::rename(source, archive)?;
            }
        }
    }
    fs::write(current.join(COMPLETED), b"complete")
}

#[cfg(test)]
#[path = "legacy_migration_tests.rs"]
mod tests;
