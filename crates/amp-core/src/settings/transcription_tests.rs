use super::*;
use serde_json::json;
use std::time::Duration;

#[test]
fn catalog_refresh_intervals_follow_the_saved_setting() {
    assert_eq!(RefreshInterval::default(), RefreshInterval::EveryOpen);
    for (value, seconds) in [
        ("everyOpen", 0),
        ("10min", 600),
        ("hourly", 3_600),
        ("daily", 86_400),
        ("weekly", 604_800),
    ] {
        let mut doc = json!({"midiTranscription":{"catalogRefreshInterval":value}});
        validate_patch(&doc).unwrap();
        normalize(&mut doc);
        let setting = &doc["midiTranscription"]["catalogRefreshInterval"];
        assert_eq!(setting, value);
        let interval = RefreshInterval::from_setting(setting).unwrap();
        assert!(interval.due(None));
        if seconds > 0 {
            assert!(!interval.due(Some(Duration::from_secs(seconds - 1))));
        }
        assert!(interval.due(Some(Duration::from_secs(seconds))));
    }
    let manual = json!({"midiTranscription":{"catalogRefreshInterval":"manual"}});
    validate_patch(&manual).unwrap();
    assert!(!RefreshInterval::Manual.due(None));
    assert!(!RefreshInterval::Manual.due(Some(Duration::MAX)));
    for invalid in [
        json!("launch"),
        json!(false),
        json!(null),
        json!({"daily":null}),
    ] {
        let mut doc = json!({"midiTranscription":{"catalogRefreshInterval":invalid}});
        assert!(validate_patch(&doc).is_err());
        normalize(&mut doc);
        assert_eq!(
            doc["midiTranscription"]["catalogRefreshInterval"],
            "everyOpen"
        );
    }
}

#[test]
fn model_preloading_defaults_on_and_only_accepts_booleans() {
    for value in [json!(null), json!("false"), json!(0), json!({})] {
        let mut doc = json!({"midiTranscription":{"preloadModels":value}});
        assert!(validate_patch(&doc).is_err());
        normalize(&mut doc);
        assert_eq!(doc["midiTranscription"]["preloadModels"], true);
    }
    for enabled in [true, false] {
        let mut doc =
            json!({"midiTranscription":{"preloadModels":enabled,"modelRetention":"immediate"}});
        validate_patch(&doc).unwrap();
        normalize(&mut doc);
        assert_eq!(doc["midiTranscription"]["preloadModels"], enabled);
        assert_eq!(doc["midiTranscription"]["modelRetention"], "immediate");
    }
}

#[test]
fn idle_retention_is_separate_from_playback_resume() {
    for (mode, seconds) in [("adaptive", 120), ("immediate", 0), ("custom", 359_999)] {
        let mut values = json!({"midiTranscription": {
            "modelRetention":mode, "modelRetentionSeconds":seconds, "resumeDelaySeconds": 7
        }});
        validate_patch(&values).unwrap();
        normalize(&mut values);
        let section = &values["midiTranscription"];
        assert_eq!(section["modelRetention"], mode);
        assert_eq!(section["catalogRefreshInterval"], "everyOpen");
        assert_eq!(section["modelRetentionSeconds"], seconds);
        assert_eq!(section["resumeDelaySeconds"], 7);
    }
    for value in [json!(-1), json!(360000), json!(1.5), json!(null)] {
        assert!(
            validate_patch(&json!({"midiTranscription":{"modelRetentionSeconds":value}})).is_err()
        );
    }
    let mut invalid =
        json!({"midiTranscription":{"modelRetention":"forever","modelRetentionSeconds":-1}});
    assert!(validate_patch(&invalid).is_err());
    normalize(&mut invalid);
    assert_eq!(invalid["midiTranscription"]["modelRetention"], "adaptive");
    assert_eq!(invalid["midiTranscription"]["modelRetentionSeconds"], 120);
}

#[test]
fn both_capabilities_validate_independently() {
    for can in [
        "alwaysAsk",
        "keepConverting",
        "pauseConversion",
        "stopConversion",
    ] {
        for cannot in ["alwaysAsk", "keepConverting", "stopConversion"] {
            let mut doc = json!({"midiTranscription": {
                "whenModelCanPause": can, "whenModelCannotPause": cannot,
                "playbackProtection": false, "resumeDelaySeconds": 715
            }});
            validate_patch(&doc).unwrap();
            normalize(&mut doc);
            let prefs = &doc["midiTranscription"];
            assert_eq!(prefs["whenModelCanPause"], can);
            assert_eq!(prefs["whenModelCannotPause"], cannot);
            assert_eq!(prefs["playbackProtection"], false);
            assert_eq!(prefs["resumeDelaySeconds"], 715);
        }
    }
    let mut doc = json!({"midiTranscription": {
        "whenModelCannotPause":"pauseConversion", "whenModelCanPause":"unknown",
        "backgroundSpeed":0, "resumeDelaySeconds":-1
    }});
    assert!(validate_patch(&doc).is_err());
    normalize(&mut doc);
    let prefs = &doc["midiTranscription"];
    assert_eq!(prefs["whenModelCanPause"], "alwaysAsk");
    assert_eq!(prefs["whenModelCannotPause"], "alwaysAsk");
    assert_eq!(prefs["playbackProtection"], true);
    assert_eq!(prefs["resumeDelaySeconds"], 120);
    assert_eq!(prefs["gameFocus"], "throttle");
    assert!(prefs["backgroundSpeed"].is_null());
}
