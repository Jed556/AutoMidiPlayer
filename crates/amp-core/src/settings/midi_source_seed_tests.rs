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
