use super::*;
use crate::windows_shell::tests::TestWindow;
use std::{cell::RefCell, rc::Rc};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MSGFLTINFO_ALREADYALLOWED_FORWND, MSGFLTINFO_NONE,
};

#[test]
fn explorer_messages_are_allowed_only_on_the_elevated_toolbar_window() {
    let elevated = TestWindow::new();
    let normal = TestWindow::new();
    attach(elevated.0, true, |_| {}).unwrap();
    attach(normal.0, false, |_| {}).unwrap();
    let created = unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated").as_ptr()) };
    assert_ne!(created, 0);
    for message in [WM_COMMAND, created] {
        assert_eq!(
            elevated.allow_status(message),
            MSGFLTINFO_ALREADYALLOWED_FORWND
        );
        assert_eq!(normal.allow_status(message), MSGFLTINFO_NONE);
    }
    assert_eq!(elevated.allow_status(SYNC), MSGFLTINFO_NONE);
}

#[test]
fn thumbnail_clicks_dispatch_once_only_while_playback_is_available() {
    let window = TestWindow::new();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let received = actions.clone();
    attach(window.0, true, move |action| {
        received.borrow_mut().push(action)
    })
    .unwrap();
    let click = |id: u32| unsafe {
        SendMessageW(
            window.0,
            WM_COMMAND,
            ((THBN_CLICKED << 16) | id) as usize,
            0,
        )
    };
    click(TOGGLE);
    unsafe { SendMessageW(window.0, SYNC, 2, 0) };
    click(PREVIOUS);
    click(TOGGLE);
    click(NEXT);
    click(12);
    unsafe {
        SendMessageW(window.0, WM_COMMAND, TOGGLE as usize, 0);
        SendMessageW(window.0, SYNC, 0, 0);
    }
    click(NEXT);
    drop(window);
    assert_eq!(
        *actions.borrow(),
        [Action::Previous, Action::Toggle, Action::Next]
    );
    assert_eq!(Rc::strong_count(&actions), 1);
}

#[test]
fn thumbnail_commands_only_dispatch_known_button_clicks() {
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
