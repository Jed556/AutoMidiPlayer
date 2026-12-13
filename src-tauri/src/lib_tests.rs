use super::*;

#[test]
fn played_note_diagnostics_require_debug_mode_and_explicit_opt_in() {
    assert!(!played_note_logging_enabled(&serde_json::json!({})));
    assert!(!played_note_logging_enabled(&serde_json::json!({"debugModeEnabled": false, "logPlayedNotes": true})));
    assert!(!played_note_logging_enabled(&serde_json::json!({"debugModeEnabled": true, "logPlayedNotes": false})));
    assert!(played_note_logging_enabled(&serde_json::json!({"debugModeEnabled": true, "logPlayedNotes": true})));
}

#[test]
fn test_shortcut_parsing() {
    assert!("ctrl+alt+space".parse::<Shortcut>().is_ok());
    assert!("ctrl+alt+up".parse::<Shortcut>().is_ok());
    assert!("ctrl+alt+down".parse::<Shortcut>().is_ok());
    assert!("ctrl+alt+left".parse::<Shortcut>().is_ok());
    assert!("ctrl+alt+right".parse::<Shortcut>().is_ok());
    assert!("ctrl+alt+escape".parse::<Shortcut>().is_ok());
    assert!("shift+escape".parse::<Shortcut>().is_ok());
    assert!("ctrl+space".parse::<Shortcut>().is_ok());
    assert!("ctrl+right".parse::<Shortcut>().is_ok());
    assert!("ctrl+left".parse::<Shortcut>().is_ok());
    assert!("ctrl+up".parse::<Shortcut>().is_ok());
    assert!("ctrl+down".parse::<Shortcut>().is_ok());
    assert!("ctrl+alt+f1".parse::<Shortcut>().is_ok());
    assert!("ctrl+alt+a".parse::<Shortcut>().is_ok());
    assert!("ctrl+alt+1".parse::<Shortcut>().is_ok());
    assert!("ctrl+alt+esc".parse::<Shortcut>().is_ok());

    let p1 = HotkeyBindingPayload {
        action: "PlayPause".to_string(),
        label: None,
        key: "Space".to_string(),
        ctrl: true,
        alt: true,
        shift: false,
        meta: false,
    };
    let s1 = format_shortcut_string(&p1).unwrap();
    assert_eq!(s1, "ctrl+alt+space");
    assert!(s1.parse::<Shortcut>().is_ok());

    let p2 = HotkeyBindingPayload {
        action: "Next".to_string(),
        label: None,
        key: "ArrowRight".to_string(),
        ctrl: true,
        alt: true,
        shift: false,
        meta: false,
    };
    let s2 = format_shortcut_string(&p2).unwrap();
    assert_eq!(s2, "ctrl+alt+right");
    assert!(s2.parse::<Shortcut>().is_ok());

    let p3 = HotkeyBindingPayload {
        action: "Panic".to_string(),
        label: None,
        key: "Esc".to_string(),
        ctrl: true,
        alt: true,
        shift: false,
        meta: false,
    };
    let s3 = format_shortcut_string(&p3).unwrap();
    assert_eq!(s3, "ctrl+alt+escape");
    assert!(s3.parse::<Shortcut>().is_ok());

    let p_empty = HotkeyBindingPayload {
        action: "PlayPause".to_string(),
        label: None,
        key: "".to_string(),
        ctrl: false,
        alt: false,
        shift: false,
        meta: false,
    };
    assert!(format_shortcut_string(&p_empty).is_none());
}

#[test]
fn command_hotkeys_and_legacy_settings_are_supported() {
    let mut binding: HotkeyBindingPayload = serde_json::from_value(serde_json::json!({
        "action": "PlayPause", "key": "Space", "ctrl": false, "alt": false, "shift": false
    })).unwrap();
    assert!(!binding.meta);
    binding.meta = true;
    let shortcut = format_shortcut_string(&binding).unwrap();
    assert_eq!(shortcut, "super+space");
    assert!(shortcut.parse::<Shortcut>().is_ok());
    for key in ["KeyA", "Digit2", "BracketLeft", "Backslash", "NumpadAdd", "Equal"] {
        binding.key = key.into();
        assert!(format_shortcut_string(&binding).unwrap().parse::<Shortcut>().is_ok(), "{key}");
    }
}
