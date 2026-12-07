pub mod legacy;
pub mod defaults;
pub mod soundfonts;

use crate::{KeyboardLayoutJson, LibraryDatabase, LoadedGameBundle};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Application preferences belong in settings.json; the library DB owns songs,
/// playlists, queue entries, and per-instrument song settings.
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

#[cfg(test)]
#[test]
fn scroll_snapshots_replace_evicted_entries_without_losing_other_preferences() {
    let mut current = json!({ "ui": { "scrollPositions": { "old": {"x": 1, "y": 20} }, "locale": "en-US", "studio": {"zoomX": 80} } });
    merge(&mut current, &json!({ "ui": { "scrollPositions": { "new": {"x": 2, "y": 30} }, "studio": {"zoomY": 16} } }));
    assert!(current["ui"]["scrollPositions"].get("old").is_none());
    assert_eq!(current["ui"]["scrollPositions"]["new"]["y"], 30);
    assert_eq!(current["ui"]["locale"], "en-US");
    assert_eq!(current["ui"]["studio"], json!({"zoomX": 80, "zoomY": 16}));
}

fn public_settings(mut document: Value) -> Value {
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
        match fs::read(path) {
            Ok(bytes) => {
                let saved: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                if !saved.is_object() {
                    return Err("settings.json must contain an object".into());
                }
                merge(&mut settings, &saved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
        seed_midi_sources_in_value(&mut settings, preset_ids);
        Ok(public_settings(settings))
    }

    pub fn open(
        path: PathBuf,
        db: &LibraryDatabase,
        games: &[LoadedGameBundle],
        layouts: &HashMap<String, KeyboardLayoutJson>,
    ) -> Result<Self, String> {
        let existing: Value = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| format!("Cannot read {}: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
            Err(e) => return Err(e.to_string()),
        };
        if !existing.is_object() {
            return Err("settings.json must contain an object".into());
        }
        if existing
            .get("_migrations")
            .is_some_and(|value| !value.is_object())
        {
            return Err("settings.json migration metadata must contain an object".into());
        }
        let mut document = existing.clone();
        let mut inherited = Self::defaults();
        let database_preferences = db
            .legacy_app_settings()
            .map_err(|e| e.to_string())?
            .unwrap_or_else(|| json!({}));
        merge(&mut inherited, &database_preferences);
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
        if importing {
            inherited["_migrations"]["userConfig"] = json!(true);
        }
        if resolve_selections {
            inherited["_migrations"]["userConfigSelections"] = json!(true);
        }
        inherited["_migrations"]["databasePreferences"] = json!(true);
        let changed = inherited != document;
        document = inherited;
        let store = Self {
            path,
            document: Mutex::new(document),
        };
        if changed || !store.path.is_file() {
            let current = store.document.lock().map_err(|e| e.to_string())?;
            store.persist(&current)?;
        }
        // The file has been flushed and atomically installed before removing
        // the old table. A crash between these operations is safe to retry.
        db.remove_legacy_app_settings().map_err(|e| e.to_string())?;
        Ok(store)
    }

    pub fn get(&self) -> Result<Value, String> {
        let settings = self.document.lock().map_err(|e| e.to_string())?.clone();
        Ok(public_settings(settings))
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
        let mut current = self.document.lock().map_err(|e| e.to_string())?;
        let mut next = current.clone();
        merge(&mut next, patch);
        self.persist(&next)?;
        *current = next;
        Ok(())
    }

    pub fn seed_midi_sources(&self, preset_ids: &[&str]) -> Result<bool, String> {
        let mut current = self.document.lock().map_err(|e| e.to_string())?;
        let mut next = current.clone();
        if !seed_midi_sources_in_value(&mut next, preset_ids) {
            return Ok(false);
        }
        self.persist(&next)?;
        *current = next;
        Ok(true)
    }

    pub fn reset(&self) -> Result<(), String> {
        let mut current = self.document.lock().map_err(|e| e.to_string())?;
        let mut next = Self::defaults();
        for (key, value) in current.as_object().unwrap() {
            if key.starts_with('_') {
                next[key] = value.clone();
            }
        }
        if let Some(migrations) = next.get_mut("_migrations").and_then(Value::as_object_mut) {
            migrations.remove("seededMidiSources");
        }
        self.persist(&next)?;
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
        self.persist(&next)?;
        *current = next;
        Ok(())
    }

    fn persist(&self, document: &Value) -> Result<(), String> {
        let parent = self
            .path
            .parent()
            .ok_or("Settings path requires a parent directory")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let temporary = parent.join(format!(".settings-{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| -> Result<(), String> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
                .map_err(|e| e.to_string())?;
            serde_json::to_writer_pretty(&mut file, document).map_err(|e| e.to_string())?;
            file.write_all(b"\n")
                .and_then(|_| file.sync_all())
                .map_err(|e| e.to_string())?;
            drop(file);
            fs::rename(&temporary, &self.path)
                .map_err(|e| format!("Cannot save {}: {e}", self.path.display()))
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

#[cfg(test)]
mod midi_source_seed_tests {
    use super::*;
    use crate::LibraryDatabase;

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{prefix}_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn open_store(dir: &Path) -> SettingsStore {
        let db = LibraryDatabase::new(Some(dir.join("library.db"))).unwrap();
        SettingsStore::open(dir.join("settings.json"), &db, &[], &HashMap::new()).unwrap()
    }

    #[test]
    fn seeds_defaults_tracks_updates_respects_removal_and_reseeds_on_reset() {
        let dir = temp_dir("amp_midi_source_seed");
        let store = open_store(&dir);

        assert!(store.seed_midi_sources(&["nanomidi"]).unwrap());
        let public = store.get().unwrap();
        assert_eq!(public["midiSources"], json!([{ "id": "nanomidi", "enabled": true }]));
        assert!(public.get("_migrations").is_none());

        // User disables nanomidi and adds a custom source; updating with a new preset appends only the new one.
        store
            .update(&json!({
                "midiSources": [
                    { "id": "nanomidi", "enabled": false },
                    { "id": "custom-1", "enabled": true, "custom": {} }
                ]
            }))
            .unwrap();
        assert!(store.seed_midi_sources(&["nanomidi", "second-preset"]).unwrap());
        assert_eq!(
            store.get().unwrap()["midiSources"],
            json!([
                { "id": "nanomidi", "enabled": false },
                { "id": "custom-1", "enabled": true, "custom": {} },
                { "id": "second-preset", "enabled": true }
            ])
        );

        // User removes nanomidi; subsequent launches/updates must not re-add it.
        store.update(&json!({ "midiSources": [{ "id": "second-preset", "enabled": true }] })).unwrap();
        assert!(!store.seed_midi_sources(&["nanomidi", "second-preset"]).unwrap());
        assert_eq!(
            store.get().unwrap()["midiSources"],
            json!([{ "id": "second-preset", "enabled": true }])
        );

        // Resetting preferences or clearing data clears seededMidiSources so defaults re-seed cleanly.
        store.reset().unwrap();
        assert!(store.seed_midi_sources(&["nanomidi"]).unwrap());
        assert_eq!(store.get().unwrap()["midiSources"], json!([{ "id": "nanomidi", "enabled": true }]));

        store.update(&json!({ "midiSources": [] })).unwrap();
        store.clear_data().unwrap();
        assert!(store.seed_midi_sources(&["nanomidi"]).unwrap());
        assert_eq!(store.get().unwrap()["midiSources"], json!([{ "id": "nanomidi", "enabled": true }]));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn launch_settings_include_unseeded_defaults_without_persisting_or_leaking_migrations() {
        let dir = temp_dir("amp_midi_source_launch");
        let path = dir.join("settings.json");

        let fresh = SettingsStore::read_for_launch_with_midi_sources(&path, &["nanomidi"]).unwrap();
        assert_eq!(fresh["midiSources"], json!([{ "id": "nanomidi", "enabled": true }]));
        assert!(fresh.get("_migrations").is_none());
        assert!(!path.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
