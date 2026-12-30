//! Open the desktop profile before automatic saves, MIDI source seeding or telemetry.
//! Configuration review already ran on the splash screen, before opening SQLite.
use crate::telemetry;
use amp_core::{
    input::defaults_sync, legacy_migration, settings::SettingsStore, KeyboardLayoutJson,
    LibraryDatabase, LoadedGameBundle,
};
use std::{collections::HashMap, path::Path};

pub(super) fn open(
    root: &Path,
    db: &LibraryDatabase,
    games: &[LoadedGameBundle],
    layouts: &HashMap<String, KeyboardLayoutJson>,
) -> Result<SettingsStore, String> {
    telemetry::migrate_config(root)?;
    legacy_migration::migrate_marker(root)?;
    let store = SettingsStore::open(root.join("settings.json"), db, games, layouts)?;

    // Each cleanup is safe to repeat. Never re-import the old files if cleanup was interrupted.
    defaults_sync::retire_old_manifests(root)?;
    legacy_migration::retire_marker(root)?;
    telemetry::finish_config_migration(root)?;
    Ok(store)
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
