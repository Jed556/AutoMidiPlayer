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
