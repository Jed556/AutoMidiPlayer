use amp_core::settings::SettingsStore;
use amp_core::{KeyboardLayoutJson, LibraryDatabase, LoadedGameBundle};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::PathBuf, sync::Arc};

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("amp_preferences_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }
    fn db(&self) -> LibraryDatabase {
        LibraryDatabase::new(Some(self.root.join("library.db"))).unwrap()
    }
    fn open(&self, db: &LibraryDatabase) -> Result<SettingsStore, String> {
        let game: LoadedGameBundle = serde_json::from_value(json!({
            "config": {"id": "Genshin Impact", "displayName": "Genshin Impact"},
            "folderPath": "Games/Genshin Impact", "instruments": [{"id": "djem-djem-drum", "name": "Djem Djem Drum", "supportedLayouts": ["Drums"]}],
        })).unwrap();
        let layout: KeyboardLayoutJson =
            serde_json::from_value(json!({"id": "drums", "name": "QWERTY (Drums)", "keys": []}))
                .unwrap();
        SettingsStore::open(
            self.root.join("settings.json"),
            db,
            &[game],
            &HashMap::from([("drums".into(), layout)]),
        )
    }
    fn config(&self, values: &[(&str, &str)]) -> String {
        let entries = values
            .iter()
            .map(|(name, value)| {
                format!("<{name} serializeAs=\"String\"><value>{value}</value></{name}>")
            })
            .collect::<String>();
        let xml = format!("<?xml version=\"1.0\"?><configuration><userSettings>{entries}</userSettings></configuration>");
        fs::write(self.root.join("user.config"), &xml).unwrap();
        xml
    }
    fn old_preferences(&self, value: Value) {
        let conn = Connection::open(self.root.join("library.db")).unwrap();
        conn.execute_batch("CREATE TABLE AppSettings (Key TEXT PRIMARY KEY, Value TEXT NOT NULL, UpdatedAt TEXT NOT NULL)").unwrap();
        conn.execute(
            "INSERT INTO AppSettings VALUES ('renderer', ?1, '2026-10-30')",
            [value.to_string()],
        )
        .unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn portable_config_imports_preferences_selections_and_session_without_changing_library_records() {
    let f = Fixture::new();
    let db = f.db();
    let conn = Connection::open(f.root.join("library.db")).unwrap();
    conn.execute(
        "INSERT INTO Songs (Id, Path, Title) VALUES ('SONG-A', 'song.mid', 'Keep song')",
        [],
    )
    .unwrap();
    let original = f.config(&[
        ("MidiFolder", r"C:\MIDI &amp; Tracks"),
        ("AppTheme", "-1"),
        ("KeyboardPressDelayMs", "50"),
        ("DefaultSongTranspose", "0"),
        ("DefaultSongMergeMilliseconds", "100"),
        ("DefaultSongHoldNotes", "False"),
        ("DefaultSongSpeed", "1.5"),
        ("IncludeBetaUpdates", "True"),
        ("CacheMaxSizeMB", "0"),
        ("CacheAutoCleanInterval", "2"),
        ("UpdateCheckFrequency", "4"),
        ("HasShownFirstLaunch", "True"),
        ("ActiveGenshin", "True"),
        ("GenshinLocation", "GenshinImpact.exe"),
        (
            "SelectedInstrumentByGame",
            r#"{"Genshin Impact":"Genshin Impact:Djem Djem Drum"}"#,
        ),
        ("SelectedLayoutName", "QWERTY (Drums)"),
        ("LastViewedPage", "Studio"),
        ("QueueSongIds", "song-a,missing,song-a"),
        ("CurrentSongId", "song-a"),
        ("CurrentSongPosition", "8.5104884"),
        ("QueueLoopMode", "2"),
        ("QueueShuffle", "True"),
        ("UseSpeakers", "True"),
        ("HotkeyPlayPause", "3|18"),
        ("HotkeyNext", "3|25"),
        ("HotkeyPrevious", "3|23"),
        ("HotkeySpeedUp", "3|24"),
        ("HotkeySpeedDown", "3|26"),
        ("HotkeyPanic", "3|13"),
        ("FutureLegacyOption", "Keep me"),
    ]);
    let store = f.open(&db).unwrap();
    let settings = store.get().unwrap();
    for (key, value) in [
        ("midiFolder", json!(r"C:\MIDI & Tracks")),
        ("theme", json!("System")),
        ("keyPressDelayMs", json!(50)),
        ("defaultTranspose", json!("Ignore")),
        ("defaultMergeToleranceMs", json!(100)),
        ("defaultHoldNotes", json!(false)),
        ("defaultSpeed", json!(1.5)),
        ("includeBetaUpdates", json!(true)),
        ("cacheMaxSizeMb", json!(0)),
        ("cacheAutoClean", json!("monthly")),
        ("updateCheckFrequency", json!("launch")),
        ("onboardingCompleted", json!(false)),
    ] {
        assert_eq!(settings[key], value, "{key}");
    }
    assert_eq!(settings["activeGameId"], "Genshin Impact");
    assert_eq!(store.active_game_id().unwrap().as_deref(), Some("Genshin Impact"));
    assert_eq!(
        settings["selectedInstrumentIds"]["Genshin Impact"],
        "djem-djem-drum"
    );
    assert_eq!(
        settings["selectedLayoutIds"]["Genshin Impact/djem-djem-drum"],
        "drums"
    );
    assert_eq!(
        settings["gameLocations"]["Genshin Impact"],
        "GenshinImpact.exe"
    );
    assert_eq!(settings["ui"]["lastViewedPage"], "studio");
    assert_eq!(settings["ui"]["playback"]["activeSongId"], "SONG-A");
    assert_eq!(settings["ui"]["playback"]["positionSeconds"], 8.5104884);
    assert_eq!(settings["ui"]["playback"]["loopMode"], "single");
    assert_eq!(
        settings["hotkeys"][0],
        json!({"action": "PlayPause", "label": "Play / Pause", "key": "Space", "ctrl": true, "alt": true, "shift": false})
    );
    assert_eq!(db.get_queue_songs().unwrap()[0].id, "SONG-A");
    assert_eq!(db.get_queue_songs().unwrap().len(), 1);
    assert_eq!(
        db.get_all_songs().unwrap()[0].title.as_deref(),
        Some("Keep song")
    );
    assert_eq!(
        fs::read_to_string(f.root.join("user.config")).unwrap(),
        original
    );
    let saved: Value =
        serde_json::from_slice(&fs::read(f.root.join("state.json")).unwrap()).unwrap();
    assert_eq!(saved["_legacyUserConfig"]["FutureLegacyOption"], "Keep me");
    assert!(settings.get("_legacyUserConfig").is_none());
}

#[test]
fn database_preferences_move_to_json_and_existing_json_wins_over_both_sources() {
    let f = Fixture::new();
    let db = f.db();
    f.old_preferences(json!({"theme": "Dark", "repressGapMs": 45, "ui": {"studio": {"zoomX": 300}, "locale": "zh-CN"}}));
    f.config(&[("AppTheme", "0"), ("KeyboardPressDelayMs", "50")]);
    fs::write(
        f.root.join("settings.json"),
        json!({"keyPressDelayMs": 70, "ui": {"locale": "en-US"}}).to_string(),
    )
    .unwrap();
    let store = f.open(&db).unwrap();
    let mut expected = SettingsStore::defaults();
    expected["theme"] = json!("Light");
    expected["keyPressDelayMs"] = json!(70);
    expected["repressGapMs"] = json!(45);
    expected["ui"]["studio"]["zoomX"] = json!(300);
    expected["ui"]["locale"] = json!("en-US");
    assert_eq!(store.get().unwrap(), expected);
    assert_eq!(db.legacy_app_settings().unwrap(), None);
    // Neither restarting nor resetting should reimport a stale user.config.
    store.update(&json!({"theme": "System"})).unwrap();
    assert_eq!(f.open(&db).unwrap().get().unwrap()["theme"], "System");
    store.reset().unwrap();
    let mut reset = SettingsStore::defaults();
    reset["ui"]["studio"]["zoomX"] = json!(300);
    assert_eq!(f.open(&db).unwrap().get().unwrap(), reset);
}

#[test]
fn grouped_preferences_win_over_flat_copies_and_keep_session_data_separate() {
    let f = Fixture::new();
    let path = f.root.join("settings.json");
    let session = json!({
        "scrollPositions": {"settings:content": {"x": 0, "y": 5209}},
        "selectedPlaylistId": "favorites", "songsSortDirection": "desc", "songsSortMode": "artist",
        "studio": {"sidebarTab": "settings", "zoomX": 95, "zoomY": 11, "displayMode": "Transpose",
                   "isLockedToPlayhead": false}, "studioSidebarCollapsed": true
    });
    let mut mixed = json!({
        "hotkeysEnabled": true, "hotkeys": [{"action": "PlayPause"}],
        "shortcuts": {"enabled": false, "bindings": []},
        "repressGapMs": 75, "player": {"repressGapMs": 0, "futureOption": 42},
        "midiFolder": "old", "locations": {"midiFolder": ""},
        "theme": "Light", "accentColor": "#FFFFFF", "futureSection": {"flag": true},
        "ui": {"theme": "System", "accentColor": "#314159", "customAccentColor": "#314159",
               "useCustomAccentColor": true}
    });
    for (key, value) in session.as_object().unwrap() {
        mixed["ui"][key] = value.clone();
    }
    let bytes = serde_json::to_vec(&mixed).unwrap();
    fs::write(&path, &bytes).unwrap();
    let launch = SettingsStore::read_for_launch(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(!f.root.join("state.json").exists());
    assert_eq!(launch["hotkeysEnabled"], false);
    assert_eq!(launch["hotkeys"], json!([]));
    assert_eq!(launch["repressGapMs"], 0);
    assert_eq!(launch["midiFolder"], "");
    assert_eq!(launch["theme"], "System");

    let db = f.db();
    let store = f.open(&db).unwrap();
    assert_eq!(store.get().unwrap(), launch);
    let state: Value =
        serde_json::from_slice(&fs::read(f.root.join("state.json")).unwrap()).unwrap();
    let prefs: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (key, value) in session.as_object().unwrap() {
        assert_eq!(&state["ui"][key], value, "{key}");
        assert!(prefs["ui"].get(key).is_none(), "{key}");
    }
    for key in ["accentColor", "customAccentColor", "useCustomAccentColor"] {
        assert_eq!(prefs["ui"][key], mixed["ui"][key]);
        assert!(state["ui"].get(key).is_none());
        assert!(prefs.get(key).is_none());
    }
    for key in [
        "hotkeysEnabled",
        "hotkeys",
        "repressGapMs",
        "midiFolder",
        "theme",
    ] {
        assert!(prefs.get(key).is_none(), "{key}");
    }
    store
        .update(&json!({"gameLocations":{"a":"first"}}))
        .unwrap();
    store
        .update(&json!({"locations":{"gameLocations":{"b":"second"}}}))
        .unwrap();
    store.update(&json!({"defaultSpeed": 1.5})).unwrap();
    let edited: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(edited["songDefaults"]["speed"], 1.5);
    assert_eq!(
        edited["locations"]["gameLocations"],
        json!({"a":"first","b":"second"})
    );
    assert_eq!(edited["player"]["futureOption"], 42);
    assert_eq!(edited["futureSection"], mixed["futureSection"]);
    assert_eq!(f.open(&db).unwrap().get().unwrap(), store.get().unwrap());
}

#[test]
fn cleanup_only_removes_verified_renderer_preferences() {
    let f = Fixture::new();
    let db = f.db();
    f.old_preferences(json!({"_migrations": false}));
    let conn = Connection::open(db.path()).unwrap();
    conn.execute(
        "INSERT INTO AppSettings VALUES ('other', 'untouched', '2026-10-30')",
        [],
    )
    .unwrap();
    assert!(f.open(&db).is_err());
    assert!(!f.root.join("settings.json").exists());
    assert_eq!(
        db.legacy_app_settings().unwrap(),
        Some(json!({"_migrations":false}))
    );
    conn.execute(
        "UPDATE AppSettings SET Value = ?1 WHERE Key = 'renderer'",
        [json!({"theme": "Light"}).to_string()],
    )
    .unwrap();
    assert_eq!(f.open(&db).unwrap().get().unwrap()["theme"], "Light");
    assert_eq!(db.legacy_app_settings().unwrap(), None);
    assert_eq!(
        conn.query_row("SELECT Value FROM AppSettings", [], |row| row
            .get::<_, String>(0))
            .unwrap(),
        "untouched"
    );
}

#[test]
fn invalid_sources_do_not_destroy_the_database_or_an_existing_settings_file() {
    let f = Fixture::new();
    let db = f.db();
    f.old_preferences(json!({"volume": 42}));
    fs::write(
        f.root.join("user.config"),
        "<configuration><userSettings><MidiFolder>",
    )
    .unwrap();
    assert!(f.open(&db).is_err());
    assert_eq!(db.legacy_app_settings().unwrap().unwrap()["volume"], 42);
    assert!(!f.root.join("settings.json").exists());
    fs::remove_file(f.root.join("user.config")).unwrap();
    fs::write(f.root.join("settings.json"), "bad json").unwrap();
    assert!(f.open(&db).is_err());
    assert_eq!(
        fs::read_to_string(f.root.join("settings.json")).unwrap(),
        "bad json"
    );
    assert!(db.legacy_app_settings().unwrap().is_some());
}

#[test]
fn standard_dotnet_xml_cdata_and_invalid_typed_values_are_handled_without_guessing() {
    let f = Fixture::new();
    let db = f.db();
    fs::write(f.root.join("user.config"), r#"<configuration><userSettings><AutoMidiPlayer.Properties.Settings>
        <setting name="MidiFolder" serializeAs="String"><value><![CDATA[C:\MIDI & Songs]]></value></setting>
        <setting name="DefaultSongSpeed" serializeAs="String"><value>NaN</value></setting>
        <setting name="KeyboardPressDelayMs" serializeAs="String"><value>-1</value></setting>
        <setting name="AutoCheckUpdates" serializeAs="String"><value>maybe</value></setting>
        </AutoMidiPlayer.Properties.Settings></userSettings></configuration>"#).unwrap();
    let mut expected = SettingsStore::defaults();
    expected["midiFolder"] = json!(r"C:\MIDI & Songs");
    assert_eq!(f.open(&db).unwrap().get().unwrap(), expected);
}

#[test]
fn concurrent_patches_keep_all_changes_in_the_json_file() {
    let f = Fixture::new();
    let db = f.db();
    let store = Arc::new(f.open(&db).unwrap());
    let handles = (0..8)
        .map(|i| {
            let store = store.clone();
            std::thread::spawn(move || {
                store
                    .update(&json!({"ui": {format!("test{i}"): i}}))
                    .unwrap();
            })
        })
        .collect::<Vec<_>>();
    for thread in handles {
        thread.join().unwrap();
    }
    let saved = f.open(&db).unwrap().get().unwrap();
    for i in 0..8 {
        assert_eq!(saved["ui"][format!("test{i}")], i);
    }
    assert!(store.update(&json!({"_migrations": null})).is_err());
}

#[test]
fn archived_game_and_layout_selections_can_resolve_after_preferences_were_already_imported() {
    let f = Fixture::new();
    let db = f.db();
    f.config(&[
        ("ActiveGenshin", "True"),
        (
            "SelectedInstrumentByGame",
            r#"{"Genshin Impact":"Genshin Impact:Djem Djem Drum"}"#,
        ),
        ("SelectedLayoutName", "QWERTY (Drums)"),
    ]);
    let first =
        SettingsStore::open(f.root.join("settings.json"), &db, &[], &HashMap::new()).unwrap();
    assert!(first.get().unwrap().get("activeGameId").is_none());
    assert_eq!(first.active_game_id().unwrap(), None);
    let resolved = f.open(&db).unwrap().get().unwrap();
    assert_eq!(resolved["activeGameId"], "Genshin Impact");
    assert_eq!(
        resolved["selectedInstrumentIds"]["Genshin Impact"],
        "djem-djem-drum"
    );
    assert_eq!(
        resolved["selectedLayoutIds"]["Genshin Impact/djem-djem-drum"],
        "drums"
    );
}

#[test]
fn explicit_legacy_settings_import_works_after_clear_data_without_automatic_reimport() {
    let f = Fixture::new();
    let db = f.db();
    let store = f.open(&db).unwrap();
    store.clear_data().unwrap();
    let original = f.config(&[
        ("MidiFolder", r"C:\Legacy MIDIs"),
        ("KeyboardPressDelayMs", "65"),
        ("DefaultSongSpeed", "1.5"),
    ]);
    drop(store);

    // Clear Data retains import markers; opening the app cannot restore old preferences.
    let store = f.open(&db).unwrap();
    assert_eq!(store.get().unwrap(), SettingsStore::defaults());
    // The explicit migration command can still map and import the retained file.
    let raw = amp_core::settings::legacy::read(&f.root.join("user.config")).unwrap();
    let imported = amp_core::settings::legacy::map(&raw, &[], &HashMap::new(), &db).unwrap();
    store.update(&imported).unwrap();
    assert_eq!(store.get().unwrap()["midiFolder"], r"C:\Legacy MIDIs");
    assert_eq!(store.get().unwrap()["keyPressDelayMs"], 65);
    assert_eq!(store.get().unwrap()["defaultSpeed"], 1.5);
    assert_eq!(
        fs::read_to_string(f.root.join("user.config")).unwrap(),
        original
    );
    assert!(store.get().unwrap().get("_migrations").is_none());
}

#[test]
fn missing_legacy_settings_use_app_defaults_and_are_written_to_json() {
    let f = Fixture::new();
    let db = f.db();
    f.config(&[
        ("DefaultSongHoldNotes", "False"),
        ("KeyboardPressDelayMs", "50"),
    ]);
    let store = f.open(&db).unwrap();
    let settings = store.get().unwrap();
    let defaults = SettingsStore::defaults();
    assert_eq!(settings["overlapBehavior"], "retrigger");
    assert_eq!(settings["repressGapMs"], 20);
    assert_eq!(settings["defaultTapThresholdMs"], 0);
    assert_eq!(
        settings["ui"]["animationTiming"],
        defaults["ui"]["animationTiming"]
    );
    // Actual legacy values still override defaults, including false and zero.
    assert_eq!(settings["defaultHoldNotes"], false);
    assert_eq!(settings["keyPressDelayMs"], 50);
    let saved: Value =
        serde_json::from_slice(&fs::read(f.root.join("settings.json")).unwrap()).unwrap();
    let sections = [
        "player",
        "audio",
        "input",
        "shortcuts",
        "songDefaults",
        "midiSources",
        "midiTranscription",
        "ui",
        "system",
        "updates",
        "locations",
        "storage",
        "crashReporting",
        "alerts",
        "debug",
    ];
    let contents = fs::read_to_string(f.root.join("settings.json")).unwrap();
    let ordered: Vec<_> = contents
        .lines()
        .filter_map(|line| {
            line.strip_prefix("  \"")?
                .split_once('"')
                .map(|(key, _)| key)
        })
        .collect();
    assert_eq!(ordered, sections);
    assert_eq!(saved.as_object().unwrap().len(), sections.len());
    assert_eq!(saved["player"]["repressGapMs"], 20);
    assert_eq!(saved["songDefaults"]["holdNotes"], false);
    assert_eq!(
        saved["shortcuts"]["global"]["bindings"],
        defaults["hotkeys"]
    );
    assert_eq!(
        saved["shortcuts"]["inApp"]["bindings"],
        defaults["inAppHotkeys"]
    );
    assert_eq!(saved["midiSources"], defaults["midiSources"]);
    assert_eq!(
        saved["midiTranscription"],
        json!({
            "processingDevice":"auto","cpuThreads":null,"playbackProtection":true,
            "whenModelCanPause":"alwaysAsk","whenModelCannotPause":"alwaysAsk",
            "resumeDelaySeconds":120,"gameFocus":"throttle","backgroundSpeed":null,
            "paceWhenBackgrounded":false,"modelRetention":"adaptive","modelRetentionSeconds":120,
            "catalogRefreshInterval":"everyOpen","preloadModels":true
        })
    );
    store.update(&json!({"midiTranscription":{"processingDevice":"cpu","cpuThreads":4}})).unwrap();
    store.update(&json!({"midiTranscription":{"catalogRefreshInterval":"weekly"}})).unwrap();
    store
        .update(&json!({"midiTranscription":{"preloadModels":false}}))
        .unwrap();
    store.update(&json!({"midiTranscription":{"modelRetention":"custom","modelRetentionSeconds":95}})).unwrap();
    let reopened = f.open(&db).unwrap();
    let mut expected = saved["midiTranscription"].clone();
    expected["processingDevice"] = json!("cpu");
    expected["cpuThreads"] = json!(4);
    expected["catalogRefreshInterval"] = json!("weekly");
    expected["preloadModels"] = json!(false);
    expected["modelRetention"] = json!("custom");
    expected["modelRetentionSeconds"] = json!(95);
    assert_eq!(reopened.get().unwrap()["midiTranscription"], expected);
    store.update(&json!({"repressGapMs": 75})).unwrap();
    assert_eq!(f.open(&db).unwrap().get().unwrap()["repressGapMs"], 75);
}

#[test]
fn saved_transcription_choices_survive_reopening_until_reset() {
    let f = Fixture::new();
    let db = f.db();
    let store = f.open(&db).unwrap();
    store.update(&json!({"midiTranscription":{
        "whenModelCanPause":"pauseConversion","resumeDelaySeconds":300
    }})).unwrap();
    let reopened = f.open(&db).unwrap();
    let saved = reopened.get().unwrap();
    assert_eq!(saved["midiTranscription"]["whenModelCanPause"], "pauseConversion");
    assert_eq!(saved["midiTranscription"]["resumeDelaySeconds"], 300);
    reopened.reset().unwrap();
    let reset = f.open(&db).unwrap().get().unwrap();
    assert_eq!(reset["midiTranscription"]["whenModelCanPause"], "alwaysAsk");
    assert_eq!(reset["midiTranscription"]["whenModelCannotPause"], "alwaysAsk");
    assert_eq!(reset["midiTranscription"]["resumeDelaySeconds"], 120);
}

#[test]
fn playback_choices_persist_in_one_section_and_malformed_values_recover_on_open() {
    let f = Fixture::new();
    let db = f.db();
    let store = f.open(&db).unwrap();
    let path = f.root.join("settings.json");
    for can in ["alwaysAsk", "keepConverting", "pauseConversion", "stopConversion"] {
        for cannot in ["alwaysAsk", "keepConverting", "stopConversion"] {
            store.update(&json!({"midiTranscription":{"whenModelCanPause":can}})).unwrap();
            store.update(&json!({"midiTranscription":{"whenModelCannotPause":cannot}})).unwrap();
            let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let reopened = f.open(&db).unwrap().get().unwrap();
            assert_eq!(saved["midiTranscription"], reopened["midiTranscription"]);
            assert_eq!(saved["midiTranscription"]["whenModelCanPause"], can);
            assert_eq!(saved["midiTranscription"]["whenModelCannotPause"], cannot);
            assert_eq!(saved["midiTranscription"]["resumeDelaySeconds"], 120);
            assert_eq!(saved["midiTranscription"]["playbackProtection"], true);
            assert!(saved["alerts"].get("whenModelCanPause").is_none());
            assert!(saved["alerts"].get("whenModelCannotPause").is_none());
        }
    }
    assert!(store.update(&json!({"midiTranscription":{"whenModelCannotPause":"pauseConversion"}})).is_err());
    let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    saved["midiTranscription"]["whenModelCanPause"] = json!(false);
    saved["midiTranscription"]["whenModelCannotPause"] = json!("pauseConversion");
    saved["midiTranscription"]["backgroundSpeed"] = json!(37);
    fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let repaired = f.open(&db).unwrap().get().unwrap();
    assert_eq!(repaired["midiTranscription"]["whenModelCanPause"], "alwaysAsk");
    assert_eq!(repaired["midiTranscription"]["whenModelCannotPause"], "alwaysAsk");
    assert_eq!(repaired["midiTranscription"]["backgroundSpeed"], 37);
}
