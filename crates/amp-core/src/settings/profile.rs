//! The renderer sees one document. Only this boundary decides which file owns each field.
use super::{merge, sections, LibraryDatabase};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};

const STATE: &str = "state.json";
const PENDING: &str = ".amp-profile-upgrade.json";
const GAME_FIELDS: [&str; 3] = ["activeGameId", "selectedInstrumentIds", "selectedLayoutIds"];
const ACCENT_FIELDS: [&str; 3] = ["accentColor", "customAccentColor", "useCustomAccentColor"];
const AUDIO_FIELDS: [&str; 5] = [
    "synthMode",
    "soundFontGapFilling",
    "soundFontOrder",
    "soundFontId",
    "volume",
];

pub fn write_json_atomic(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let parent = path.parent().ok_or("Missing app data directory")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    let temporary = parent.join(format!(".amp-{}.tmp", uuid::Uuid::new_v4()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| format!("Cannot stage {}: {e}", path.display()))?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)?;
        #[cfg(unix)]
        fs::File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(temporary);
        return Err(format!("Cannot save {}: {error}", path.display()));
    }
    Ok(())
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("Cannot parse {}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Cannot read {}: {e}", path.display())),
    }
}

pub(super) fn validate(value: &Value) -> Result<(), String> {
    if !value.is_object() {
        return Err("Expected a JSON object".into());
    }
    sections::validate(value)?;
    for key in ["/game", "/ui/playback", "/_migrations"] {
        if value.pointer(key).is_some_and(|v| !v.is_object()) {
            return Err(format!("Expected an object at {key}"));
        }
    }
    for key in ["/ui/librarySongOrder", "/ui/playback/shuffledSongIds"] {
        if let Some(ids) = value.pointer(key) {
            if !ids
                .as_array()
                .is_some_and(|items| items.iter().all(Value::is_string))
            {
                return Err(format!("Expected song IDs at {key}"));
            }
        }
    }
    Ok(())
}

/// Keep the combined settings API used by the engine and renderer. On a mixed
/// profile, each explicit new value wins, including false, zero and empty lists.
/// Leave unknown fields in their original section for future versions.
pub(super) fn restore_preferences(document: &mut Value) {
    sections::flatten(document);
    restore_game(document);
    restore_accents(document);
    restore_audio_and_input(document);
}

// Resolve existing root-level accents before merging in bundled defaults.
fn restore_accents(document: &mut Value) {
    for key in ACCENT_FIELDS {
        if let Some(value) = document.as_object_mut().unwrap().remove(key) {
            if document["ui"].get(key).is_none() {
                document["ui"][key] = value;
            }
        }
    }
}

fn take(document: &mut Value, section: &str, key: &str) -> Option<Value> {
    let root = document.as_object_mut()?;
    let fields = root.get_mut(section)?.as_object_mut()?;
    let value = fields.remove(key);
    if fields.is_empty() {
        root.remove(section);
    }
    value
}

fn restore_game(document: &mut Value) {
    for key in GAME_FIELDS {
        if let Some(value) = take(document, "game", key) {
            document[key] = value;
        }
    }
}

fn restore_audio_and_input(document: &mut Value) {
    for key in AUDIO_FIELDS {
        if let Some(value) = take(document, "audio", key) {
            document["ui"]["playback"][key] = value;
        }
    }
    if let Some(value) = take(document, "input", "pedalsEnabled") {
        document["ui"]["pedalsEnabled"] = value;
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Files {
    settings: Value,
    pub(super) state: Value,
}

impl Files {
    pub(super) fn load(path: &Path) -> Result<Self, String> {
        let load = |path: &Path| -> Result<Value, String> {
            let value = read(path)?.unwrap_or_else(|| json!({}));
            validate(&value).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(value)
        };
        Ok(Self {
            settings: load(path)?,
            state: load(&path.with_file_name(STATE))?,
        })
    }

    pub(super) fn combined(&self) -> Value {
        let mut document = self.settings.clone();
        merge(&mut document, &self.state);
        restore_preferences(&mut document);
        document
    }

    pub(super) fn split(document: &Value) -> Result<Self, String> {
        let mut files = Self::split_flat(document)?;
        sections::group(&mut files.settings);
        for key in GAME_FIELDS {
            if let Some(value) = files.state.as_object_mut().unwrap().remove(key) {
                files.state["game"][key] = value;
            }
        }
        Ok(files)
    }

    // Also used to recognize the exact output of an interrupted pre-section upgrade.
    pub(super) fn split_flat(document: &Value) -> Result<Self, String> {
        validate(document)?;
        if document.pointer("/ui/librarySongOrder").is_some()
            || document.pointer("/ui/playback/shuffledSongIds").is_some()
        {
            return Err("Song order must be saved through the library or queue".into());
        }
        let mut settings = json!({});
        let mut state = json!({});
        for (key, value) in document.as_object().unwrap() {
            match key.as_str() {
                "ui" => {
                    for (name, item) in value.as_object().unwrap() {
                        match name.as_str() {
                            "animationTiming" | "locale" => settings["ui"][name] = item.clone(),
                            field if ACCENT_FIELDS.contains(&field) => {
                                settings["ui"][name] = item.clone()
                            }
                            "pedalsEnabled" => settings["input"][name] = item.clone(),
                            "playback" => {
                                for (field, v) in item.as_object().unwrap() {
                                    if AUDIO_FIELDS.contains(&field.as_str()) {
                                        settings["audio"][field] = v.clone();
                                    } else {
                                        state["ui"]["playback"][field] = v.clone();
                                    }
                                }
                            }
                            _ => state["ui"][name] = item.clone(),
                        }
                    }
                }
                "audio" | "input" => {
                    for (field, v) in value.as_object().unwrap() {
                        settings[key][field] = v.clone();
                    }
                }
                "onboardingCompleted" | "game" => state[key] = value.clone(),
                key if key.starts_with('_') || GAME_FIELDS.contains(&key) => {
                    state[key] = value.clone()
                }
                _ => settings[key] = value.clone(),
            }
        }
        Ok(Self { settings, state })
    }

    /// A playback checkpoint must not rewrite preferences, and vice versa.
    pub(super) fn save_changes(&self, path: &Path, next: &Self) -> Result<(), String> {
        let preferences_changed = self.settings != next.settings;
        if preferences_changed {
            write_json_atomic(path, &sections::Ordered(&next.settings))?;
        }
        if self.state != next.state {
            if let Err(error) = write_json_atomic(&path.with_file_name(STATE), &next.state) {
                if preferences_changed {
                    write_json_atomic(path, &sections::Ordered(&self.settings))?;
                }
                return Err(error);
            }
        }
        Ok(())
    }
}

/// Only present during an upgrade. The source snapshot survives replacing either file.
/// No normal writers are allowed until the journal has been retired.
#[derive(Serialize, Deserialize, PartialEq)]
struct Upgrade {
    original: Files,
    document: Value,
    database_preferences: Option<Value>,
}

fn take_ids(document: &mut Value, parent: &str, key: &str) -> Result<Option<Vec<String>>, String> {
    let value = document
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .and_then(|fields| fields.remove(key));
    value
        .map(|v| serde_json::from_value(v).map_err(|e| format!("Invalid {key}: {e}")))
        .transpose()
}

impl Upgrade {
    fn install(&self, path: &Path, db: &LibraryDatabase) -> Result<Value, String> {
        let mut document = self.document.clone();
        validate(&document)?;
        restore_game(&mut document);
        restore_audio_and_input(&mut document);
        let songs = take_ids(&mut document, "/ui", "librarySongOrder")?;
        let queue = take_ids(&mut document, "/ui/playback", "shuffledSongIds")?;
        // A journal written before accents moved into ui may already have
        // installed its old settings file. Reconstruct it from the journal.
        let prior = if ACCENT_FIELDS.iter().any(|key| document.get(key).is_some()) {
            let settings = Files::split_flat(&document)?.settings;
            restore_accents(&mut document);
            for key in ACCENT_FIELDS {
                if document["ui"].get(key).is_none() {
                    document["ui"][key] = super::defaults::document()["ui"][key].clone();
                }
            }
            Some(settings)
        } else {
            None
        };
        let flat = Files::split_flat(&document)?;
        // Recognize the exact output of a writer that predates in-app
        // shortcuts or view-specific bindings before filling missing defaults.
        let mut previous_shortcuts = None;
        if sections::IN_APP_SHORTCUTS
            .iter()
            .any(|&key| document.get(key).is_none())
        {
            let mut previous = Files::split(&document)?.settings;
            if document.get("inAppHotkeys").is_none() {
                if let Some(shortcuts) = previous["shortcuts"].as_object_mut() {
                    if let Some(Value::Object(global)) = shortcuts.remove("global") {
                        shortcuts.extend(global);
                    }
                }
            }
            previous_shortcuts = Some(previous);
            for &key in sections::IN_APP_SHORTCUTS {
                if document.get(key).is_none() {
                    document[key] = super::defaults::document()[key].clone();
                }
            }
        }
        let expected = Files::split(&document)?;
        if expected.combined() != document {
            return Err("The settings and state split would lose data".into());
        }
        let current = Files::load(path)?;
        // A previous build may have installed its split settings just before
        // interruption. Accept only that exact layout, never unrelated edits.
        let mut previous_settings = prior.unwrap_or(flat.settings);
        let installed = current.settings == previous_settings;
        restore_audio_and_input(&mut previous_settings);
        if (current.settings != self.original.settings
            && current.settings != expected.settings
            && Some(&current.settings) != previous_shortcuts.as_ref()
            && !installed
            && current.settings != previous_settings)
            || (current.state != self.original.state
                && current.state != expected.state
                && current.state != flat.state)
        {
            return Err(
                "App data changed during an interrupted upgrade. Both versions were kept.".into(),
            );
        }
        let migrating_order = songs.is_some() || queue.is_some();
        let songs = songs.unwrap_or_default();
        let queue = queue.unwrap_or_default();
        if migrating_order {
            db.migrate_storage_order(&songs, &queue)?;
        }
        // Install settings last: the old file still contains the original order and session.
        if current.state != expected.state {
            write_json_atomic(&path.with_file_name(STATE), &expected.state)?;
        }
        if current.settings != expected.settings {
            write_json_atomic(path, &sections::Ordered(&expected.settings))?;
        }
        if Files::load(path)? != expected {
            return Err("Could not verify migrated settings and session state".into());
        }
        if migrating_order {
            db.verify_storage_order(&songs, &queue)?;
        }
        if let Some(saved) = &self.database_preferences {
            db.remove_legacy_app_settings(saved)
                .map_err(|e| e.to_string())?;
        }
        fs::remove_file(path.with_file_name(PENDING)).map_err(|e| e.to_string())?;
        Ok(document)
    }
}

pub(super) fn launch_document(path: &Path) -> Result<Value, String> {
    // An interruption can leave one or both files on the previous version.
    // Use the resolved setup choices without opening SQLite or changing any files.
    if let Some(mut pending) = read::<Upgrade>(&path.with_file_name(PENDING))? {
        validate(&pending.document)?;
        restore_preferences(&mut pending.document);
        return Ok(pending.document);
    }
    Ok(Files::load(path)?.combined())
}

pub(super) fn resume(path: &Path, db: &LibraryDatabase) -> Result<Option<Value>, String> {
    read::<Upgrade>(&path.with_file_name(PENDING))?
        .map(|pending| pending.install(path, db))
        .transpose()
}

pub(super) fn upgrade(
    path: &Path,
    db: &LibraryDatabase,
    original: Files,
    document: Value,
    database_preferences: Option<Value>,
) -> Result<Value, String> {
    validate(&document)?;
    if database_preferences.is_none()
        && original.combined() == document
        && Files::split(&document).is_ok_and(|v| v == original)
    {
        return Ok(document);
    }
    let pending = Upgrade {
        original,
        document,
        database_preferences,
    };
    let journal = path.with_file_name(PENDING);
    write_json_atomic(&journal, &pending)?;
    if read::<Upgrade>(&journal)?.as_ref() != Some(&pending) {
        return Err("Could not verify the app data upgrade snapshot".into());
    }
    pending.install(path, db)
}
