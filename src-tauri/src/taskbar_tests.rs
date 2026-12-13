use super::*;
#[test]
fn thumbnail_commands_only_dispatch_known_button_clicks() {
    use crate::media_controls::Action;
    for (id, action) in [
        (PREVIOUS, Action::Previous),
        (TOGGLE, Action::Toggle),
        (NEXT, Action::Next),
    ] {
        assert_eq!(
            action_for_click(((THBN_CLICKED as usize) << 16) | id as usize),
            Some(action)
        );
        assert_eq!(action_for_click(id as usize), None);
    }
    assert_eq!(action_for_click(((THBN_CLICKED as usize) << 16) | 12), None);
}

#[test]
fn transport_icons_are_valid_native_resources() {
    for kind in 0..4 {
        let glyph = icon(kind).expect("Create transport icon");
        assert!(!glyph.0.is_invalid());
    }
}
