use super::*;

#[test]
fn portal_shortcuts_use_xdg_modifiers_and_xkb_keysyms() {
    for (native, expected) in [
        ("ctrl+alt+space", "CTRL+ALT+space"),
        ("super+shift+KeyA", "SHIFT+LOGO+a"),
        ("ctrl+BracketLeft", "CTRL+bracketleft"),
        ("alt+Numpad0", "ALT+KP_0"),
        ("ctrl+NumpadAdd", "CTRL+KP_Add"),
        ("ctrl+Enter", "CTRL+Return"),
        ("ctrl+PageDown", "CTRL+Next"),
        ("ctrl+Backspace", "CTRL+BackSpace"),
        ("alt+F24", "ALT+F24"),
        ("AudioVolumeUp", "XF86AudioRaiseVolume"),
    ] {
        assert_eq!(portal_trigger(&native.parse().unwrap()).unwrap(), expected);
    }
}
