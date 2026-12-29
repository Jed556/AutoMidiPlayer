use super::*;
use serde_json::json;

#[test]
fn independent_preferences_default_to_not_hiding() {
    assert!(!should_hide(&json!({}), "minimizeToTray", true, false));
    assert!(!should_hide(&json!({}), "closeToTray", true, false));
    let settings = json!({ "minimizeToTray": false, "closeToTray": true });
    assert!(!should_hide(&settings, "minimizeToTray", true, false));
    assert!(should_hide(&settings, "closeToTray", true, false));
}

#[test]
fn explicit_exit_and_unavailable_tray_never_hide_the_window() {
    let settings = json!({ "minimizeToTray": true, "closeToTray": true });
    for key in ["minimizeToTray", "closeToTray"] {
        assert!(!should_hide(&settings, key, false, false));
        assert!(!should_hide(&settings, key, true, true));
    }
}

#[test]
fn completing_a_close_after_restore_does_not_hide_the_window_twice() {
    let settings = json!({ "closeToTray": true });
    let to_tray = should_hide(&settings, "closeToTray", true, false);
    assert_eq!(
        after_flush(false, to_tray, true),
        CloseAction::AlreadyHidden
    );
    assert_eq!(after_flush(false, to_tray, false), CloseAction::Hide);
    assert_eq!(after_flush(true, to_tray, true), CloseAction::Restore);
}

#[test]
fn a_handled_tray_close_cannot_suppress_exit_or_a_failed_save() {
    let settings = json!({ "closeToTray": true });
    for (available, exiting) in [(true, true), (false, false)] {
        let to_tray = should_hide(&settings, "closeToTray", available, exiting);
        assert_eq!(after_flush(false, to_tray, true), CloseAction::Destroy);
        assert_eq!(after_flush(true, to_tray, true), CloseAction::Restore);
    }
}
