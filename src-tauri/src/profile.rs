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
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::fs;

    fn library_snapshot(db: &LibraryDatabase) -> Value {
        let mut songs = db.get_all_songs().unwrap();
        for song in &mut songs {
            song.sort_order = None;
        }
        let playlists = db
            .get_playlists()
            .unwrap()
            .into_iter()
            .map(|list| {
                let members: Vec<_> = db
                    .get_playlist_songs(&list.id)
                    .unwrap()
                    .into_iter()
                    .map(|song| song.id)
                    .collect();
                (list, members)
            })
            .collect::<Vec<_>>();
        let queue: Vec<_> = db
            .get_queue_songs()
            .unwrap()
            .into_iter()
            .map(|song| song.id)
            .collect();
        json!({"songs":songs, "playlists":playlists, "queue":queue})
    }

    /// Exercise startup twice on a disposable SQLite backup. The supplied source
    /// directory stays read-only. No player, watcher, hotkey or network service starts.
    #[test]
    #[ignore = "requires a profile snapshot with a self-contained SQLite backup"]
    fn rehearse_profile_upgrade() {
        let source = std::path::PathBuf::from(std::env::var_os("AMP_PROFILE_SNAPSHOT").unwrap());
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in [
            "AutoMidiPlayer.db",
            "settings.json",
            "state.json",
            "telemetry.json",
            "legacy-migration-completed",
            "legacy-migration.json",
            "configuration-state.json",
            "configuration.json",
            ".bundled-defaults.json",
        ] {
            let file = source.join(name);
            if file.is_file() {
                fs::copy(file, root.join(name)).unwrap();
            }
        }
        let path = root.join("settings.json");
        let launch = SettingsStore::read_for_launch(&path).unwrap();
        let old: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let before = fs::metadata(&path).unwrap().len();
        let history = [
            "configuration.json",
            "configuration-state.json",
            ".bundled-defaults.json",
        ]
        .into_iter()
        .find_map(|name| fs::read(root.join(name)).ok());
        let telemetry = fs::read(root.join("telemetry.json")).ok().map(|bytes| {
            serde_json::from_slice::<crate::telemetry::PersistentTelemetryConfig>(&bytes).unwrap()
        });
        let orders = |key| -> Vec<String> {
            old.pointer(key)
                .map(|v| serde_json::from_value(v.clone()).unwrap())
                .unwrap_or_default()
        };
        let songs = orders("/ui/librarySongOrder");
        let shuffled = orders("/ui/playback/shuffledSongIds");
        let db_path = root.join("AutoMidiPlayer.db");
        let counts = LibraryDatabase::inspect_db_counts(&db_path).unwrap();
        let baseline = library_snapshot(&LibraryDatabase::new(Some(db_path.clone())).unwrap());
        assert_eq!(baseline["songs"].as_array().unwrap().len(), counts.0);
        assert_eq!(baseline["playlists"].as_array().unwrap().len(), counts.1);
        for _ in 0..2 {
            defaults_sync::sync_defaults(root, &[]).unwrap();
            let db = LibraryDatabase::new(Some(db_path.clone())).unwrap();
            let store = open(root, &db, &[], &HashMap::new()).unwrap();
            assert!(
                launch == store.get().unwrap(),
                "Settings changed across migration"
            );
            assert!(launch == SettingsStore::read_for_launch(&path).unwrap());
            let prefs: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let ui_fields = [
                "locale",
                "animationTiming",
                "accentColor",
                "customAccentColor",
                "useCustomAccentColor",
            ];
            let style_fields = ["theme", "smoothScrolling", "reducePianoRollEffects"];
            assert_eq!(
                prefs["ui"].as_object().unwrap().len(),
                ui_fields.len() + style_fields.len()
            );
            for field in ui_fields {
                assert!(prefs["ui"][field] == launch["ui"][field]);
                assert!(prefs.get(field).is_none());
            }
            for field in style_fields {
                assert_eq!(prefs["ui"][field], launch[field]);
                assert!(prefs.get(field).is_none());
            }
            for field in [
                "synthMode",
                "soundFontId",
                "soundFontOrder",
                "soundFontGapFilling",
                "volume",
            ] {
                assert!(
                    prefs["audio"][field] == launch["ui"]["playback"][field],
                    "Audio setting changed during migration: {field}"
                );
            }
            assert!(prefs["input"]["pedalsEnabled"] == launch["ui"]["pedalsEnabled"]);
            assert_eq!(prefs["input"]["midiInputPortId"], launch["midiInputPortId"]);
            assert_eq!(prefs["shortcuts"]["global"]["bindings"], launch["hotkeys"]);
            assert_eq!(
                prefs["shortcuts"]["inApp"]["bindings"],
                launch["inAppHotkeys"]
            );
            if !songs.is_empty() || !shuffled.is_empty() {
                db.verify_storage_order(&songs, &shuffled).unwrap();
            }
            if let Some(original) = &history {
                let saved = fs::read(root.join("configuration.json")).unwrap();
                assert!(
                    serde_json::from_slice::<Value>(&saved).unwrap()
                        == serde_json::from_slice::<Value>(original).unwrap()
                );
            }
            if let Some(original) = &telemetry {
                let saved = fs::read(root.join("telemetry.json")).unwrap();
                assert!(
                    &serde_json::from_slice::<crate::telemetry::PersistentTelemetryConfig>(&saved)
                        .unwrap()
                        == original
                );
            }
            assert!(
                library_snapshot(&db) == baseline,
                "Song metadata, playlists or normal queue changed"
            );
            for name in [
                "configuration-state.json",
                "legacy-migration-completed",
                ".amp-profile-upgrade.json",
                ".amp-telemetry-upgrade.json",
            ] {
                assert!(!root.join(name).exists());
            }
        }
        println!(
            "Restored {} songs, {} playlists, {} queued songs, verified {} custom IDs, settings bytes {} -> {}",
            counts.0,
            counts.1,
            baseline["queue"].as_array().unwrap().len(),
            songs.len(),
            before,
            fs::metadata(path).unwrap().len()
        );
    }

    #[test]
    fn upgrade_preserves_originals_on_failure_and_does_not_repeat_on_restart() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("settings.json");
        let old = root.join("legacy-migration-completed");
        let telemetry = root.join("telemetry.json");
        fs::write(&old, b"complete").unwrap();
        fs::write(&telemetry, br#"{"last_opted_out_date":null,"has_shown_first_launch":false,"anonymous_id":"test-id"}"#).unwrap();
        fs::write(root.join("configuration-state.json"), b"{}").unwrap();
        defaults_sync::sync_defaults(root, &[]).unwrap();
        let db = LibraryDatabase::new(Some(root.join("library.db"))).unwrap();
        let load = || open(root, &db, &[], &HashMap::new());
        fs::write(&path, b"invalid").unwrap();
        assert!(load().is_err());
        assert!(old.exists());
        assert!(root.join("configuration-state.json").exists());
        assert_eq!(fs::read(&path).unwrap(), b"invalid");

        let input = json!({"theme":"Light", "onboardingCompleted":true,
            "ui":{"lastViewedPage":"studio","playback":{"volume":0.6,"loopMode":"single"}}});
        fs::write(&path, input.to_string()).unwrap();
        let store = load().unwrap();
        assert!(!old.exists());
        assert!(!root.join("configuration-state.json").exists());
        let read = |name| -> Value {
            serde_json::from_slice(&fs::read(root.join(name)).unwrap()).unwrap()
        };
        assert_eq!(
            read("telemetry.json"),
            json!({
                "lastOptedOutDate": null, "hasShownFirstLaunch":false, "anonymousId":"test-id"
            })
        );
        let marker = read("legacy-migration.json");
        assert_eq!(marker["state"], "complete");
        assert!(marker["finishedAt"].is_string());
        assert_eq!(read("state.json")["ui"]["playback"]["loopMode"], "single");
        assert_eq!(read("settings.json")["audio"]["volume"], 0.6);
        assert_eq!(read("settings.json")["ui"]["theme"], "Light");
        store.update(&json!({"theme":"System"})).unwrap();
        assert_eq!(read("settings.json")["ui"]["theme"], "System");
        drop(store);
        let next = load().unwrap();
        assert_eq!(next.get().unwrap()["theme"], "System");
        next.reset().unwrap();
        let launched = SettingsStore::read_for_launch(&path).unwrap();
        assert_eq!(launched["onboardingCompleted"], true);
        assert_eq!(launched["ui"]["lastViewedPage"], "studio");
        next.clear_data().unwrap();
        assert_eq!(load().unwrap().get().unwrap()["onboardingCompleted"], false);
        assert_eq!(read("legacy-migration.json"), marker);
    }
}
