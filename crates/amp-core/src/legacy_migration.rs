//! The explicit legacy setup step has a separate outcome from finishing onboarding.
use crate::settings::write_json_atomic;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const OLD_MARKER: &str = "legacy-migration-completed";
const RESULT: &str = "legacy-migration.json";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Complete,
    Failed,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Record {
    state: Outcome,
    finished_at: String,
}

fn read_record(root: &Path) -> Result<Option<Record>, String> {
    let path = root.join(RESULT);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
        Ok(meta) if !meta.is_file() => return Err(format!("{RESULT} must be a regular file")),
        Ok(_) => {}
    }
    let bytes = fs::read(path).map_err(|e| format!("Cannot read {RESULT}: {e}"))?;
    let record: Record = serde_json::from_slice(&bytes).map_err(|e| format!("Invalid {RESULT}: {e}"))?;
    DateTime::parse_from_rfc3339(&record.finished_at)
        .map_err(|e| format!("Invalid finishedAt in {RESULT}: {e}"))?;
    Ok(Some(record))
}

fn save_record(root: &Path, record: Record) -> Result<(), String> {
    write_json_atomic(&root.join(RESULT), &record)?;
    if read_record(root)?.as_ref() != Some(&record) {
        return Err(format!("Failed to verify {RESULT}"));
    }
    Ok(())
}

fn old_marker(root: &Path) -> Result<Option<fs::Metadata>, String> {
    let path = root.join(OLD_MARKER);
    let meta = match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
        Ok(meta) => meta,
    };
    if !meta.is_file() || fs::read(path).map_err(|e| e.to_string())? != b"complete" {
        return Err(format!("Invalid {OLD_MARKER}"));
    }
    Ok(Some(meta))
}

/// Convert the old marker before automatic imports. Its mtime is the only
/// estimate available for when the legacy setup choice was recorded.
pub fn migrate_marker(root: &Path) -> Result<(), String> {
    if read_record(root)?.is_none() {
        if let Some(meta) = old_marker(root)? {
            let time = meta.modified().map_err(|e| format!("Cannot date {OLD_MARKER}: {e}"))?;
            save_record(root, Record {
                state: Outcome::Complete,
                finished_at: DateTime::<Utc>::from(time).to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
            })?;
        }
    }
    Ok(())
}

/// Leave the old input available until all profile upgrade checks pass.
pub fn retire_marker(root: &Path) -> Result<(), String> {
    if old_marker(root)?.is_some() {
        if read_record(root)?.is_none() {
            return Err(format!("Cannot retire {OLD_MARKER} without {RESULT}"));
        }
        fs::remove_file(root.join(OLD_MARKER)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Clearing the library suppresses automatic imports independently of the
/// last attempt, which can still say "failed" or be absent.
pub fn is_complete() -> bool {
    is_complete_at(&crate::paths::app_data_dir())
}

pub(crate) fn is_complete_at(root: &Path) -> bool {
    let complete = match read_record(root) {
        Ok(Some(record)) => record.state == Outcome::Complete,
        Ok(None) => matches!(old_marker(root), Ok(Some(_))),
        Err(_) => false,
    };
    complete || ["state.json", "settings.json"].iter().any(|name| {
        fs::read(root.join(name)).ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|doc| {
                doc["onboardingCompleted"] == true || doc["_migrations"]["userConfig"] == true
            })
    })
}

/// Run even when the choice is Start Fresh or no old installation was found.
pub fn run_step<T>(
    remove_legacy: bool,
    import: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    run_step_at(
        &crate::paths::legacy_data_dir(),
        &crate::paths::app_data_dir(),
        remove_legacy,
        import,
    )
}

fn run_step_at<T>(
    source: &Path,
    current: &Path,
    remove_legacy: bool,
    import: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    fs::create_dir_all(current).map_err(|e| e.to_string())?;
    read_record(current)?;
    let mut archived = None;
    let result = import().and_then(|value| {
        if remove_legacy {
            archived = archive(source, current).map_err(|e| e.to_string())?;
        }
        Ok(value)
    });
    let record = Record {
        state: if result.is_ok() { Outcome::Complete } else { Outcome::Failed },
        finished_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
    };
    if let Err(error) = save_record(current, record) {
        if let Some(archive) = archived {
            fs::rename(&archive, source).map_err(|e| {
                format!("{error}. Legacy data remains in {}: {e}", archive.display())
            })?;
        }
        return Err(match result {
            Ok(_) => error,
            Err(cause) => format!("{cause}. Cannot record migration failure: {error}"),
        });
    }
    result
}

/// Only move the source directory after every import has succeeded.
fn archive(source: &Path, current: &Path) -> io::Result<Option<PathBuf>> {
    match fs::symlink_metadata(source) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
        Ok(meta) if !meta.is_dir() || meta.file_type().is_symlink() => {
            return Err(io::Error::other("Legacy data must be a regular directory"));
        }
        Ok(_) => {}
    }
    let mut archive = current.join("Legacy");
    if let Ok(meta) = fs::symlink_metadata(&archive) {
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(io::Error::other("Legacy archive must be a regular directory"));
        }
        archive = archive.join(format!("archive-{}", uuid::Uuid::new_v4()));
    }
    fs::rename(source, &archive)?;
    Ok(Some(archive))
}

#[cfg(test)]
#[path = "legacy_migration_tests.rs"]
mod tests;
