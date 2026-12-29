pub mod legacy;
pub mod defaults;
pub mod soundfonts;
mod profile;
mod sections;
mod transcription;
pub use profile::write_json_atomic;
use profile::Files;

use crate::{KeyboardLayoutJson, LibraryDatabase, LoadedGameBundle};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Serialize all writers, including native MIDI and SoundFont updates. The in-memory
/// document is shared by callers; its two disk projections have independent lifetimes.
pub struct SettingsStore {
    path: PathBuf,
    document: Mutex<Value>,
}

pub(crate) fn merge(target: &mut Value, patch: &Value) {
    if let (Some(target), Some(patch)) = (target.as_object_mut(), patch.as_object()) {
        for (key, value) in patch {
            // Position snapshots are bounded collections; merging evicted keys back
            // would make them grow forever despite the renderer's size limit.
            if key != "scrollPositions" && value.is_object() && target.get(key).is_some_and(Value::is_object) {
                merge(target.get_mut(key).unwrap(), value);
            } else {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

fn public_settings(mut document: Value) -> Value {
    transcription::normalize(&mut document);
    document
        .as_object_mut()
        .unwrap()
        .retain(|key, _| !key.starts_with('_'));
    document
}

pub fn seed_midi_sources_in_value(document: &mut Value, preset_ids: &[&str]) -> bool {
    let mut seeded: Vec<String> = document
        .pointer("/_migrations/seededMidiSources")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let Some(root) = document.as_object_mut() else {
        return false;
    };
    if !root.get("midiSources").is_some_and(Value::is_array) {
        root.insert("midiSources".into(), json!([]));
    }
    let sources = root
        .get_mut("midiSources")
        .and_then(Value::as_array_mut)
        .unwrap();

    let mut changed = false;
    for &preset_id in preset_ids {
        if seeded.iter().any(|id| id == preset_id) {
            continue;
        }
        let already_present = sources
            .iter()
            .any(|entry| entry.get("id").and_then(Value::as_str) == Some(preset_id));
        if !already_present {
            sources.push(json!({ "id": preset_id, "enabled": true }));
        }
        seeded.push(preset_id.to_string());
        changed = true;
    }

    if changed {
        if !root.get("_migrations").is_some_and(Value::is_object) {
            root.insert("_migrations".into(), json!({}));
        }
        if let Some(migrations) = root.get_mut("_migrations").and_then(Value::as_object_mut) {
            migrations.insert("seededMidiSources".into(), json!(seeded));
        }
    }

    changed
}

impl SettingsStore {
    pub fn defaults() -> Value {
        defaults::document().clone()
    }

    pub fn default_path() -> PathBuf {
        crate::paths::app_data_dir().join("settings.json")
    }

    /// Read preferences for setup without opening the library or running migrations.
    /// Match `get`: internal metadata must never be echoed back in settings updates.
    pub fn read_for_launch(path: &Path) -> Result<Value, String> {
        Self::read_for_launch_with_midi_sources(path, &[])
    }

    pub fn read_for_launch_with_midi_sources(
        path: &Path,
        preset_ids: &[&str],
    ) -> Result<Value, String> {
        let mut settings = Self::defaults();
        merge(&mut settings, &profile::launch_document(path)?);
        // Setup may echo this snapshot after the native migration has finished.
        settings["ui"].as_object_mut().unwrap().remove("librarySongOrder");
        settings["ui"]["playback"].as_object_mut().unwrap().remove("shuffledSongIds");
        seed_midi_sources_in_value(&mut settings, preset_ids);
        Ok(public_settings(settings))
    }

    pub fn open(
        path: PathBuf,
        db: &LibraryDatabase,
        games: &[LoadedGameBundle],
        layouts: &HashMap<String, KeyboardLayoutJson>,
    ) -> Result<Self, String> {
        if let Some(document) = profile::resume(&path, db)? {
            return Ok(Self { path, document: Mutex::new(document) });
        }
        let files = Files::load(&path)?;
        let existing = files.combined();
        let mut inherited = Self::defaults();
        let database_preferences = db.legacy_app_settings().map_err(|e| e.to_string())?;
        if let Some(saved) = &database_preferences {
            profile::validate(saved).map_err(|e| format!("Invalid AppSettings preferences: {e}"))?;
            let mut preferences = saved.clone();
            profile::restore_preferences(&mut preferences);
            merge(&mut inherited, &preferences);
        }
        let mut legacy_values = existing
            .get("_legacyUserConfig")
            .cloned()
            .and_then(|raw| serde_json::from_value::<BTreeMap<String, String>>(raw).ok());
        let config_path = path.with_file_name("user.config");
        let imported = existing
            .get("_migrations")
            .and_then(|m| m.get("userConfig"))
            .and_then(Value::as_bool)
            == Some(true);
        let legacy_complete = path
            .parent()
            .is_some_and(crate::legacy_migration::is_complete_at);
        let importing = !imported && !legacy_complete && config_path.is_file();
        if importing {
            let raw = legacy::read(&config_path)?;
            // The legacy file seeds the new preferences; an existing settings.json
            // always wins. Rewrite-only settings from the DB are retained as well.
            merge(&mut inherited, &legacy::map(&raw, games, layouts, db)?);
            db.import_legacy_queue(
                raw.get("QueueSongIds")
                    .map(String::as_str)
                    .unwrap_or_default(),
            )
            .map_err(|e| e.to_string())?;
            inherited["_legacyUserConfig"] = json!(raw);
            legacy_values = Some(raw);
            inherited["_migrations"]["userConfig"] = json!(true);
        }
        // Config IDs are case-insensitive. Resolve archived selections once
        // layouts are available, including settings.json files imported earlier.
        let resolve_selections = !games.is_empty()
            && !layouts.is_empty()
            && existing
                .pointer("/_migrations/userConfigSelections")
                .and_then(Value::as_bool)
                != Some(true)
            && legacy_values.is_some();
        if resolve_selections {
            merge(
                &mut inherited,
                &legacy::selections(legacy_values.as_ref().unwrap(), games, layouts),
            );
        }
        merge(&mut inherited, &existing);
        transcription::normalize(&mut inherited);
        if importing {
            inherited["_migrations"]["userConfig"] = json!(true);
        }
        if resolve_selections {
            inherited["_migrations"]["userConfigSelections"] = json!(true);
        }
        inherited["_migrations"]["databasePreferences"] = json!(true);
        let document = profile::upgrade(&path, db, files, inherited, database_preferences)?;
        Ok(Self {
            path,
            document: Mutex::new(document),
        })
    }

    pub fn get(&self) -> Result<Value, String> {
        let settings = self.document.lock().map_err(|e| e.to_string())?.clone();
        Ok(public_settings(settings))
    }

    /// The native foreground poll needs one selection, not a copy of the
    /// whole profile and all source and layout preferences every 50 ms.
    pub fn active_game_id(&self) -> Result<Option<String>, String> {
        let document = self.document.lock().map_err(|e| e.to_string())?;
        Ok(document.get("activeGameId").and_then(Value::as_str).map(str::to_owned))
    }

    pub fn update(&self, patch: &Value) -> Result<(), String> {
        if !patch.is_object()
            || patch
                .as_object()
                .unwrap()
                .keys()
                .any(|key| key.starts_with('_'))
        {
            return Err("Settings must be an object without reserved keys".into());
        }
        // Normalize before merging so a partial section patch (such as one
        // game's location) keeps the other entries in the runtime map.
        profile::validate(patch)?;
        transcription::validate_patch(patch)?;
        let mut patch = patch.clone();
        profile::restore_preferences(&mut patch);
        let mut current = self.document.lock().map_err(|e| e.to_string())?;
        let mut next = current.clone();
        merge(&mut next, &patch);
        self.persist(&current, &next)?;
        *current = next;
        Ok(())
    }

    pub fn seed_midi_sources(&self, preset_ids: &[&str]) -> Result<bool, String> {
        let mut current = self.document.lock().map_err(|e| e.to_string())?;
        let mut next = current.clone();
        if !seed_midi_sources_in_value(&mut next, preset_ids) {
            return Ok(false);
        }
        self.persist(&current, &next)?;
        *current = next;
        Ok(true)
    }

    pub fn reset(&self) -> Result<(), String> {
        let mut current = self.document.lock().map_err(|e| e.to_string())?;
        let mut next = Self::defaults();
        merge(&mut next, &Files::split_flat(&current)?.state);
        if let Some(migrations) = next.get_mut("_migrations").and_then(Value::as_object_mut) {
            migrations.remove("seededMidiSources");
        }
        self.persist(&current, &next)?;
        *current = next;
        Ok(())
    }

    /// Unlike resetting preferences, clearing data also discards archived legacy
    /// settings. Retain migration markers so old files cannot silently return.
    pub fn clear_data(&self) -> Result<(), String> {
        let mut current = self.document.lock().map_err(|e| e.to_string())?;
        let mut next = Self::defaults();
        next["_migrations"] = current.get("_migrations").cloned().unwrap_or_else(|| json!({}));
        next["_migrations"]["userConfig"] = json!(true);
        next["_migrations"]["userConfigSelections"] = json!(true);
        if let Some(migrations) = next.get_mut("_migrations").and_then(Value::as_object_mut) {
            migrations.remove("seededMidiSources");
        }
        self.persist(&current, &next)?;
        *current = next;
        Ok(())
    }

    fn persist(&self, current: &Value, next: &Value) -> Result<(), String> {
        Files::split(current)?.save_changes(&self.path, &Files::split(next)?)
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod profile_tests;
#[cfg(test)]
mod midi_source_seed_tests;
