use super::profile::*;
use super::SettingsStore;
use crate::LibraryDatabase;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::PathBuf};

struct Profile {
    root: PathBuf,
}

impl Profile {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("amp-profile-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn database(&self) -> LibraryDatabase {
        LibraryDatabase::new(Some(self.root.join("library.db"))).unwrap()
    }

    fn path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    fn read(&self, name: &str) -> Value {
        serde_json::from_slice(&fs::read(self.root.join(name)).unwrap()).unwrap()
    }

    fn open(&self, db: &LibraryDatabase) -> Result<SettingsStore, String> {
        SettingsStore::open(self.path(), db, &[], &HashMap::new())
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn mixed_profile() -> Value {
    json!({
        "onboardingCompleted": true, "theme": "Light", "telemetryOptIn": false,
        "activeGameId": "game", "selectedLayoutIds":{"game/instrument/mode":"frets"},
        "selectedInstrumentIds":{"game":"instrument"}, "midiInputPortId": "port",
        "ui": {
            "locale": "zh-CN", "libraryWidth": 310, "lastViewedPage":"studio",
            "scrollPositions":{"songs":{"x":0,"y":247}}, "songsSortMode":"custom",
            "librarySongOrder":["b","a"], "studio":{"zoomX":150},
            "playback":{"isShuffled":true, "shuffledSongIds":["a","b"], "activeSongId":"a",
                "positionSeconds":15.25, "loopMode":"all", "volume":0.75,
                "soundFontId":"custom", "synthMode":"raw"}
        }
    })
}

#[test]
fn interrupted_upgrade_resumes_at_each_boundary_and_never_replays_after_success() {
    for phase in 0..=11 {
        let profile = Profile::new();
        let db = profile.database();
        let sql = Connection::open(db.path()).unwrap();
        sql.execute_batch(
            "INSERT INTO Songs (Id, Path) VALUES ('a','a.mid'),('b','b.mid');
            INSERT INTO Queue (SongId, SortOrder) VALUES ('b',0),('a',1);",
        )
        .unwrap();
        let path = profile.path();
        let state = profile.root.join("state.json");
        let journal = profile.root.join(".amp-profile-upgrade.json");
        write_json_atomic(&path, &mixed_profile()).unwrap();
        if phase > 0 {
            // Recreate the actual on-disk boundaries, then start with a new SQLite connection.
            let original = Files::load(&path).unwrap();
            let mut document = SettingsStore::defaults();
            super::merge(&mut document, &mixed_profile());
            if phase >= 10 {
                document.as_object_mut().unwrap().remove("pianoRollHotkeys");
                document.as_object_mut().unwrap().remove("sheetHotkeys");
            }
            if phase == 10 {
                document.as_object_mut().unwrap().remove("inAppHotkeys");
                document
                    .as_object_mut()
                    .unwrap()
                    .remove("inAppHotkeysEnabled");
            }
            if matches!(phase, 6 | 7) {
                // An interrupted build from before the custom accent picker.
                let ui = document["ui"].as_object_mut().unwrap();
                ui.remove("accentColor");
                ui.remove("customAccentColor");
                ui.remove("useCustomAccentColor");
                document["accentColor"] = json!("#123456");
            }
            document["_migrations"]["databasePreferences"] = json!(true);
            write_json_atomic(&journal, &json!({"original":original, "document":document}))
                .unwrap();
            if phase >= 2 {
                db.migrate_storage_order(&["b".into(), "a".into()], &["a".into(), "b".into()])
                    .unwrap();
            }
            if phase >= 3 {
                document["ui"]
                    .as_object_mut()
                    .unwrap()
                    .remove("librarySongOrder");
                document["ui"]["playback"]
                    .as_object_mut()
                    .unwrap()
                    .remove("shuffledSongIds");
                let mut expected = if phase >= 8 {
                    Files::split(&document).unwrap()
                } else {
                    Files::split_flat(&document).unwrap()
                };
                if phase == 8 {
                    // The previous writer grouped settings but kept game selections flat.
                    expected.state = Files::split_flat(&document).unwrap().state;
                }
                write_json_atomic(&state, &expected.state).unwrap();
                if phase >= 4 {
                    let mut settings = serde_json::to_value(expected).unwrap()["settings"].take();
                    if phase == 10 {
                        // The last release installed global shortcuts directly in this section.
                        settings["shortcuts"] = settings["shortcuts"]["global"].take();
                    }
                    if phase == 5 || phase == 7 {
                        // The previous release finished splitting the files but
                        // stopped before removing its journal.
                        let audio = settings.as_object_mut().unwrap().remove("audio").unwrap();
                        let input = settings.as_object_mut().unwrap().remove("input").unwrap();
                        settings["ui"]["playback"] = audio;
                        settings["ui"]["pedalsEnabled"] = input["pedalsEnabled"].clone();
                    }
                    write_json_atomic(&path, &settings).unwrap();
                }
            }
        }
        drop(db);
        let launch = SettingsStore::read_for_launch(&path).unwrap();
        assert_eq!(launch["onboardingCompleted"], true);
        assert!(launch.pointer("/ui/librarySongOrder").is_none());
        let db = profile.database();
        let store = profile.open(&db).unwrap();
        assert_eq!(launch, store.get().unwrap());
        assert!(!journal.exists());
        let prefs = profile.read("settings.json");
        let session = profile.read("state.json");
        if matches!(phase, 6 | 7) {
            assert_eq!(prefs["ui"]["accentColor"], "#123456");
            assert!(prefs.get("accentColor").is_none());
        }
        assert_eq!(prefs["audio"]["volume"], 0.75);
        assert_eq!(prefs["audio"]["synthMode"], "raw");
        assert_eq!(prefs["audio"]["soundFontId"], "custom");
        assert_eq!(prefs["ui"]["locale"], "zh-CN");
        assert_eq!(prefs["input"]["midiInputPortId"], "port");
        assert!(prefs["ui"].get("lastViewedPage").is_none());
        assert!(prefs["ui"].get("playback").is_none());
        assert!(prefs["ui"].get("pedalsEnabled").is_none());
        assert_eq!(session["ui"]["scrollPositions"]["songs"]["y"], 247);
        assert_eq!(session["ui"]["playback"]["positionSeconds"], 15.25);
        assert_eq!(
            session["game"]["selectedLayoutIds"]["game/instrument/mode"],
            "frets"
        );
        assert_eq!(session["game"]["activeGameId"], "game");
        assert_eq!(
            session["game"]["selectedInstrumentIds"]["game"],
            "instrument"
        );
        assert!(session.get("selectedLayoutIds").is_none());
        assert!(session.pointer("/ui/playback/shuffledSongIds").is_none());
        assert!(session.pointer("/ui/librarySongOrder").is_none());
        assert!(session.pointer("/ui/playback/volume").is_none());
        assert!(session.get("theme").is_none());
        let order = |query: &str| sql.query_row(query, [], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(
            order("SELECT Id FROM Songs ORDER BY SortOrder LIMIT 1"),
            "b"
        );
        assert_eq!(
            order("SELECT SongId FROM Queue ORDER BY SortOrder LIMIT 1"),
            "b"
        );
        assert_eq!(
            order("SELECT SongId FROM Queue ORDER BY ShuffleOrder LIMIT 1"),
            "a"
        );

        store.update(&json!({"theme":"System"})).unwrap();
        db.reorder_library(&["a".into(), "b".into()]).unwrap();
        db.clear_queue().unwrap();
        drop(store);
        let next = profile.open(&db).unwrap();
        assert_eq!(next.get().unwrap()["theme"], "System");
        assert_eq!(
            order("SELECT Id FROM Songs ORDER BY SortOrder LIMIT 1"),
            "a"
        );
        assert!(db.get_queue_songs().unwrap().is_empty());
        assert!(next.update(&mixed_profile()).is_err());
    }
}

#[test]
fn flat_game_state_migrates_without_changing_runtime_keys_or_resetting_selections() {
    let profile = Profile::new();
    let db = profile.database();
    let state = profile.root.join("state.json");
    let game = json!({
        "activeGameId": "game",
        "selectedInstrumentIds": {"game":"piano"},
        "selectedLayoutIds": {"game/piano/standard":"keys"}
    });
    write_json_atomic(&state, &game).unwrap();
    let launch = SettingsStore::read_for_launch(&profile.path()).unwrap();
    assert_eq!(profile.read("state.json"), game);
    assert!(launch.get("game").is_none());
    for (key, value) in game.as_object().unwrap() {
        assert_eq!(&launch[key], value);
    }

    let store = profile.open(&db).unwrap();
    assert_eq!(store.get().unwrap(), launch);
    assert_eq!(profile.read("state.json")["game"], game);
    store
        .update(&json!({"ui":{"lastViewedPage":"studio"}}))
        .unwrap();
    let saved = profile.read("state.json");
    let prefs = profile.read("settings.json");
    assert_eq!(saved["game"], game);
    assert!(prefs.get("game").is_none());
    for key in game.as_object().unwrap().keys() {
        assert!(saved.get(key).is_none());
        assert!(prefs.get(key).is_none());
    }
    store.reset().unwrap();
    let reset = store.get().unwrap();
    assert!(reset.get("game").is_none());
    assert_eq!(reset["activeGameId"], "game");
    assert_eq!(profile.read("state.json")["game"], game);
    let reopened = profile.open(&db).unwrap();
    assert_eq!(reopened.get().unwrap(), reset);
    reopened.clear_data().unwrap();
    assert!(profile.read("state.json").get("game").is_none());
    assert_eq!(
        profile.open(&db).unwrap().get().unwrap(),
        SettingsStore::defaults()
    );
}

#[test]
fn mixed_game_state_prefers_explicit_fields_and_preserves_unknown_metadata() {
    let profile = Profile::new();
    let db = profile.database();
    write_json_atomic(
        &profile.root.join("state.json"),
        &json!({
            "activeGameId": "old", "selectedInstrumentIds":{"old":"drums"},
            "selectedLayoutIds":{"new/piano/standard":"keys"},
            "game":{"activeGameId":"new", "selectedInstrumentIds":{}, "future":{"enabled":false}}
        }),
    )
    .unwrap();
    let launch = SettingsStore::read_for_launch(&profile.path()).unwrap();
    assert_eq!(launch["activeGameId"], "new");
    assert_eq!(launch["selectedInstrumentIds"], json!({}));
    assert_eq!(launch["selectedLayoutIds"]["new/piano/standard"], "keys");
    let store = profile.open(&db).unwrap();
    assert_eq!(store.get().unwrap(), launch);
    store
        .update(&json!({"selectedInstrumentIds":{"new":"piano"}}))
        .unwrap();
    let expected = json!({
        "activeGameId":"new", "selectedInstrumentIds":{"new":"piano"},
        "selectedLayoutIds":{"new/piano/standard":"keys"}, "future":{"enabled":false}
    });
    assert_eq!(profile.read("state.json")["game"], expected);
    assert!(profile.read("settings.json").get("game").is_none());
    let reopened = profile.open(&db).unwrap();
    assert_eq!(reopened.get().unwrap(), store.get().unwrap());
    reopened.reset().unwrap();
    assert_eq!(profile.read("state.json")["game"], expected);
}

#[test]
fn game_state_only_contains_selections_that_have_been_made() {
    let profile = Profile::new();
    let db = profile.database();
    let store = profile.open(&db).unwrap();
    assert!(profile.read("state.json").get("game").is_none());
    let selections = json!({"activeGameId":"game","selectedInstrumentIds":{"game":"piano"}});
    store.update(&selections).unwrap();
    assert_eq!(profile.read("state.json")["game"], selections);
    let launch = SettingsStore::read_for_launch(&profile.path()).unwrap();
    assert_eq!(launch, store.get().unwrap());
    assert!(launch.get("selectedLayoutIds").is_none());
}

#[test]
fn macos_permission_history_is_session_state_and_alert_choices_are_settings() {
    let profile = Profile::new();
    let db = profile.database();
    // A previous version only offered the initial permission reminders.
    write_json_atomic(
        &profile.path(),
        &json!({"alerts":{"macosAccessibility":false,"macosScreenRecording":true}}),
    )
    .unwrap();
    let store = profile.open(&db).unwrap();
    let original = store.get().unwrap();
    assert_eq!(original["alerts"]["localTranscription"], true);
    assert_eq!(original["alerts"]["macosAccessibility"], false);
    assert_eq!(original["alerts"]["macosAccessibilityLost"], true);
    assert_eq!(original["alerts"]["macosScreenRecording"], true);
    assert!(original["ui"].get("macosPermissions").is_none());

    store
        .update(&json!({"ui":{"macosPermissions":{"accessibility":true}}}))
        .unwrap();
    store
        .update(&json!({"ui":{"macosPermissions":{"screenRecording":false}}}))
        .unwrap();
    let grants = json!({"accessibility":true,"screenRecording":false});
    let state = profile.read("state.json");
    assert_eq!(state["ui"]["macosPermissions"], grants);
    assert!(state.get("alerts").is_none());

    store
        .update(&json!({"alerts":{"macosAccessibilityLost":false,"localTranscription":false}}))
        .unwrap();
    store
        .update(&json!({"alerts":{"macosAccessibility":true}}))
        .unwrap();
    let settings = profile.read("settings.json");
    assert_eq!(settings["alerts"]["localTranscription"], false);
    assert_eq!(settings["alerts"]["macosAccessibility"], true);
    assert_eq!(settings["alerts"]["macosAccessibilityLost"], false);
    assert_eq!(settings["alerts"]["macosScreenRecording"], true);
    assert!(settings["ui"].get("macosPermissions").is_none());
    assert_eq!(profile.read("state.json"), state);

    drop(store);
    let reopened = profile.open(&db).unwrap();
    let restored = reopened.get().unwrap();
    assert_eq!(restored["ui"]["macosPermissions"], grants);
    assert_eq!(restored["alerts"], settings["alerts"]);
    reopened.reset().unwrap();
    let reset = reopened.get().unwrap();
    assert_eq!(reset["alerts"], SettingsStore::defaults()["alerts"]);
    assert_eq!(reset["alerts"]["macosAccessibilityLost"], true);
    assert_eq!(reset["ui"]["macosPermissions"], grants);
}

#[test]
fn split_profile_keeps_audio_and_pedals_across_launch_edits_and_reset() {
    let profile = Profile::new();
    let db = profile.database();
    let path = profile.path();
    let state = profile.root.join("state.json");
    let audio = json!({
        "synthMode":"raw", "soundFontGapFilling":false, "soundFontId":"piano",
        "soundFontOrder":["piano","legacy","default"], "volume":0.0
    });
    // Start with a complete, separate session. The new settings layout must
    // leave even the formatting of this file untouched.
    profile
        .open(&db)
        .unwrap()
        .update(&json!({"ui":{"playback":{"positionSeconds":31.5}}}))
        .unwrap();
    let session = profile.read("state.json").to_string();
    fs::write(&state, &session).unwrap();
    let original = json!({"ui":{"locale":"zh-CN","animationTiming":0.1,
        "pedalsEnabled":false,"playback":audio}});
    write_json_atomic(&path, &original).unwrap();
    let launch = SettingsStore::read_for_launch(&path).unwrap();
    assert_eq!(profile.read("settings.json"), original);
    let store = profile.open(&db).unwrap();
    assert_eq!(store.get().unwrap(), launch);
    let prefs = profile.read("settings.json");
    assert_eq!(
        prefs["ui"],
        json!({"locale":"zh-CN","animationTiming":0.1,
            "accentColor":SettingsStore::defaults()["ui"]["accentColor"],
            "customAccentColor":null,"useCustomAccentColor":false,
            "theme":"Dark", "smoothScrolling":true, "reducePianoRollEffects":false})
    );
    let mut expected_audio = audio;
    for key in [
        "customSoundFontPaths",
        "gamePreviewFollowNoteTiming",
        "volumeNormalization",
    ] {
        expected_audio[key] = launch[key].clone();
    }
    assert_eq!(prefs["audio"], expected_audio);
    assert_eq!(
        prefs["input"],
        json!({"pedalsEnabled":false,"midiInputPortId":null})
    );
    let compact = prefs.to_string();
    fs::write(&path, &compact).unwrap();
    assert_eq!(SettingsStore::read_for_launch(&path).unwrap(), launch);
    let reopened = profile.open(&db).unwrap();
    assert_eq!(reopened.get().unwrap(), launch);
    assert_eq!(fs::read_to_string(&path).unwrap(), compact);
    reopened
        .update(&json!({"ui":{"pedalsEnabled":true,"playback":{"volume":0.33}}}))
        .unwrap();
    let changed = profile.read("settings.json");
    assert_eq!(changed["audio"]["volume"], 0.33);
    assert_eq!(
        changed["audio"]["soundFontOrder"],
        expected_audio["soundFontOrder"]
    );
    assert_eq!(changed["input"]["pedalsEnabled"], true);
    assert_eq!(changed["ui"], prefs["ui"]);
    let next = profile.open(&db).unwrap();
    assert_eq!(next.get().unwrap()["ui"]["playback"]["volume"], 0.33);
    next.reset().unwrap();
    let reset = profile.read("settings.json");
    let defaults = SettingsStore::defaults();
    assert_eq!(
        reset["input"]["pedalsEnabled"],
        defaults["ui"]["pedalsEnabled"]
    );
    assert_eq!(
        reset["audio"]["volume"],
        defaults["ui"]["playback"]["volume"]
    );
    assert_eq!(fs::read_to_string(state).unwrap(), session);
}

#[test]
fn accents_live_in_ui_preferences_and_survive_switching_and_reopening() {
    let profile = Profile::new();
    let db = profile.database();
    let path = profile.path();
    let old = json!({
        "accentColor":"#314159", "customAccentColor":"#314159", "useCustomAccentColor":true,
        "ui":{"locale":"zh-CN","animationTiming":0.15}
    });
    write_json_atomic(&path, &old).unwrap();
    let launch = SettingsStore::read_for_launch(&path).unwrap();
    assert_eq!(launch["ui"]["accentColor"], "#314159");
    assert_eq!(profile.read("settings.json"), old);
    let store = profile.open(&db).unwrap();
    assert_eq!(store.get().unwrap(), launch);
    let state = profile.read("state.json");
    store
        .update(&json!({"ui":{"accentColor":"#0078D4","useCustomAccentColor":false}}))
        .unwrap();
    let mut prefs = profile.read("settings.json");
    assert_eq!(
        prefs["ui"],
        json!({
            "accentColor":"#0078D4", "customAccentColor":"#314159", "useCustomAccentColor":false,
            "locale":"zh-CN", "animationTiming":0.15,
            "theme":"Dark", "smoothScrolling":true, "reducePianoRollEffects":false
        })
    );
    for field in ["accentColor", "customAccentColor", "useCustomAccentColor"] {
        assert!(prefs.get(field).is_none());
        assert!(state["ui"].get(field).is_none());
    }
    // Explicit new values win even when the old fields are still present.
    prefs["accentColor"] = json!("#FFFFFF");
    prefs["useCustomAccentColor"] = json!(true);
    write_json_atomic(&path, &prefs).unwrap();
    let reopened = profile.open(&db).unwrap();
    assert_eq!(reopened.get().unwrap(), store.get().unwrap());
    reopened.reset().unwrap();
    let reset = profile.read("settings.json");
    assert_eq!(
        reset["ui"]["accentColor"],
        SettingsStore::defaults()["ui"]["accentColor"]
    );
    assert_eq!(reset["ui"]["customAccentColor"], Value::Null);
    assert_eq!(reset["ui"]["useCustomAccentColor"], false);
    assert_eq!(profile.read("state.json"), state);
}

#[test]
fn mixed_layout_prefers_each_new_setting_and_retains_unknown_fields() {
    let profile = Profile::new();
    let db = profile.database();
    let path = profile.path();
    write_json_atomic(
        &path,
        &json!({
            "audio":{"volume":0.0, "soundFontOrder":[], "other":42},
            "input":{"pedalsEnabled":false,"other":17},
            "ui":{"pedalsEnabled":true,"playback":{
                "volume":0.91,"soundFontOrder":["legacy"],"soundFontId":"piano"
            }}
        }),
    )
    .unwrap();
    let launch = SettingsStore::read_for_launch(&path).unwrap();
    assert_eq!(launch["ui"]["playback"]["volume"], 0.0);
    assert_eq!(launch["ui"]["pedalsEnabled"], false);
    let store = profile.open(&db).unwrap();
    assert_eq!(store.get().unwrap(), launch);
    let prefs = profile.read("settings.json");
    assert_eq!(prefs["audio"]["soundFontOrder"], json!([]));
    assert_eq!(prefs["audio"]["soundFontId"], "piano");
    assert_eq!(prefs["audio"]["other"], 42);
    assert_eq!(
        prefs["input"],
        json!({"pedalsEnabled":false,"midiInputPortId":null,"other":17})
    );
    assert_eq!(profile.open(&db).unwrap().get().unwrap(), launch);
    store
        .update(&json!({"audio":{"volume":0.42},"input":{"pedalsEnabled":true}}))
        .unwrap();
    let updated = store.get().unwrap();
    assert_eq!(updated["ui"]["playback"]["volume"], 0.42);
    assert_eq!(updated["ui"]["pedalsEnabled"], true);
    assert_eq!(profile.open(&db).unwrap().get().unwrap(), updated);
}

#[test]
fn previous_shortcuts_become_global_and_only_space_is_bound_for_in_app_transport() {
    let defaults = SettingsStore::defaults();
    let global = json!([{"action":"Next","key":"F9","meta":true}]);
    for previous in [
        json!({"hotkeys":global,"hotkeysEnabled":false,"mouseStopClick":"AnyClick"}),
        json!({"shortcuts":{"bindings":global,"enabled":false,"mouseStopClick":"AnyClick"}}),
    ] {
        let profile = Profile::new();
        let db = profile.database();
        write_json_atomic(&profile.path(), &previous).unwrap();
        let launch = SettingsStore::read_for_launch(&profile.path()).unwrap();
        assert_eq!(profile.read("settings.json"), previous);
        assert_eq!(launch["hotkeys"], global);
        assert_eq!(launch["hotkeysEnabled"], false);
        assert_eq!(launch["mouseStopClick"], "AnyClick");
        assert_eq!(launch["inAppHotkeysEnabled"], true);
        let local = launch["inAppHotkeys"].as_array().unwrap();
        assert_eq!(local.len(), defaults["hotkeys"].as_array().unwrap().len());
        for (index, binding) in local.iter().enumerate() {
            assert_eq!(binding["action"], defaults["hotkeys"][index]["action"]);
            let key = if binding["action"] == "PlayPause" {
                "Space"
            } else {
                ""
            };
            assert_eq!(binding["key"], key);
            for modifier in ["ctrl", "alt", "shift", "meta"] {
                assert_ne!(binding[modifier], true);
            }
        }
        let store = profile.open(&db).unwrap();
        assert_eq!(store.get().unwrap(), launch);
        let saved = profile.read("settings.json");
        assert_eq!(
            saved["shortcuts"],
            json!({
                "global":{"enabled":false,"bindings":global,"mouseStopClick":"AnyClick"},
                "inApp":{"enabled":true,"bindings":local,
                         "pianoRoll":defaults["pianoRollHotkeys"],"sheet":defaults["sheetHotkeys"]}
            })
        );
        assert!(profile.read("state.json").get("shortcuts").is_none());
        assert_eq!(profile.open(&db).unwrap().get().unwrap(), launch);
    }
}

#[test]
fn shortcut_scope_patches_preserve_other_bindings_and_unknown_fields() {
    let profile = Profile::new();
    let db = profile.database();
    let local = json!([{"action":"PlayPause","key":"K"}]);
    write_json_atomic(
        &profile.path(),
        &json!({
            "hotkeysEnabled":true,"inAppHotkeys":[],
            "shortcuts":{
                "enabled":true,"bindings":[{"key":"F4"}],"mouseStopClick":"AnyClick","future":1,
                "global":{"enabled":false,"bindings":[],"other":2},
                "inApp":{"enabled":true,"bindings":local,"more":3}
            }
        }),
    )
    .unwrap();
    let store = profile.open(&db).unwrap();
    let settings = store.get().unwrap();
    assert_eq!(settings["hotkeysEnabled"], false);
    assert_eq!(settings["hotkeys"], json!([]));
    assert_eq!(settings["mouseStopClick"], "AnyClick");
    assert_eq!(settings["inAppHotkeys"], local);
    let state = fs::read(profile.root.join("state.json")).unwrap();
    store
        .update(&json!({"shortcuts":{"inApp":{"enabled":false}}}))
        .unwrap();
    store
        .update(&json!({"shortcuts":{"global":{"bindings":[{"key":"F6"}]}}}))
        .unwrap();
    store.update(&json!({"hotkeysEnabled":true})).unwrap();
    let saved = profile.read("settings.json");
    assert_eq!(
        saved["shortcuts"],
        json!({
            "future":1,
            "global":{"enabled":true,"bindings":[{"key":"F6"}],"mouseStopClick":"AnyClick","other":2},
            "inApp":{"enabled":false,"bindings":local,"more":3,
                     "pianoRoll":settings["pianoRollHotkeys"],"sheet":settings["sheetHotkeys"]}
        })
    );
    assert_eq!(fs::read(profile.root.join("state.json")).unwrap(), state);
    assert_eq!(
        profile.open(&db).unwrap().get().unwrap(),
        store.get().unwrap()
    );
}

#[test]
fn view_hotkeys_upgrade_existing_scopes_and_preserve_explicit_edits_and_empty_lists() {
    let profile = Profile::new();
    let db = profile.database();
    let local = json!([{"action":"PlayPause","key":"K"}]);
    let global = json!({"enabled":false,"bindings":[],"mouseStopClick":"AnyClick"});
    write_json_atomic(
        &profile.path(),
        &json!({"shortcuts":{"inApp":{"enabled":false,"bindings":local},"global":global}}),
    )
    .unwrap();
    let store = profile.open(&db).unwrap();
    let old = store.get().unwrap();
    let defaults = SettingsStore::defaults();
    assert_eq!(old["inAppHotkeysEnabled"], false);
    assert_eq!(old["inAppHotkeys"], local);
    assert_eq!(old["pianoRollHotkeys"], defaults["pianoRollHotkeys"]);
    assert_eq!(old["sheetHotkeys"], defaults["sheetHotkeys"]);
    let before = profile.read("settings.json");
    assert_eq!(
        before["shortcuts"]["inApp"]["pianoRoll"]
            .as_array()
            .unwrap()
            .len(),
        17
    );
    assert_eq!(
        before["shortcuts"]["inApp"]["sheet"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(before.get("pianoRollHotkeys").is_none());
    assert!(before.get("sheetHotkeys").is_none());

    let roll = json!([{"action":"RollStart","key":"A","ctrl":true}]);
    let sheet = json!([{"action":"SheetFitWidth","key":"F","shift":true}]);
    store
        .update(&json!({"pianoRollHotkeys":roll,"sheetHotkeys":sheet}))
        .unwrap();
    let first = profile.read("settings.json");
    assert_eq!(first["shortcuts"]["inApp"]["pianoRoll"], roll);
    assert_eq!(first["shortcuts"]["inApp"]["sheet"], sheet);
    store
        .update(&json!({"sheetHotkeys":sheet,"shortcuts":{"inApp":{"sheet":[]}}}))
        .unwrap();
    let reopened = profile.open(&db).unwrap().get().unwrap();
    assert_eq!(reopened["sheetHotkeys"], json!([]));
    assert_eq!(reopened["pianoRollHotkeys"], roll);
    assert_eq!(reopened["inAppHotkeys"], local);
    assert_eq!(reopened["inAppHotkeysEnabled"], false);
    assert_eq!(profile.read("settings.json")["shortcuts"]["global"], global);
    assert_eq!(
        SettingsStore::read_for_launch(&profile.path()).unwrap(),
        reopened
    );
}

#[test]
fn invalid_inputs_never_overwrite_preferences_or_create_a_recovery_loop() {
    let profile = Profile::new();
    let path = profile.path();
    let db = profile.database();
    for bad in [
        json!({"ui":{"librarySongOrder":["ok",false]}}),
        json!({"ui":{"playback":[]}}),
        json!({"audio":null,"ui":{"playback":{"volume":0.5}}}),
        json!({"input":[],"ui":{"pedalsEnabled":false}}),
        json!({"shortcuts":[], "hotkeysEnabled":false}),
        json!({"shortcuts":{"global":false}}),
        json!({"shortcuts":{"inApp":[]}}),
        json!({"songDefaults":false, "defaultSpeed":2}),
    ] {
        write_json_atomic(&path, &bad).unwrap();
        assert!(profile.open(&db).is_err());
        assert_eq!(profile.read("settings.json"), bad);
        assert!(!profile.root.join(".amp-profile-upgrade.json").exists());
    }
    write_json_atomic(&path, &mixed_profile()).unwrap();
    let bad_game = json!({"game":[], "activeGameId":"game"});
    write_json_atomic(&profile.root.join("state.json"), &bad_game).unwrap();
    assert!(SettingsStore::read_for_launch(&path).is_err());
    assert!(profile.open(&db).is_err());
    assert_eq!(profile.read("state.json"), bad_game);
    assert!(!profile.root.join(".amp-profile-upgrade.json").exists());
    fs::write(profile.root.join("state.json"), b"bad").unwrap();
    assert!(profile.open(&db).is_err());
    assert_eq!(profile.read("settings.json"), mixed_profile());
}

#[test]
fn patches_only_replace_the_file_that_owns_the_changed_value() {
    let profile = Profile::new();
    let db = profile.database();
    let store = profile.open(&db).unwrap();
    for (file, patch) in [
        (
            "settings.json",
            json!({"ui":{"playback":{"positionSeconds":17.5}}}),
        ),
        ("state.json", json!({"ui":{"playback":{"volume":0.35}}})),
    ] {
        let path = profile.root.join(file);
        let compact = profile.read(file).to_string();
        fs::write(&path, &compact).unwrap();
        store.update(&patch).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), compact);
    }
    let next = SettingsStore::read_for_launch(&profile.path()).unwrap();
    assert_eq!(next["ui"]["playback"]["volume"], 0.35);
    assert_eq!(next["ui"]["playback"]["positionSeconds"], 17.5);
}
