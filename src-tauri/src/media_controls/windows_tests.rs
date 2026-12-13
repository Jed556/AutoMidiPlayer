use super::*;
use std::{cell::RefCell, rc::Rc};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{VK_NEXT, VK_PRIOR},
    WindowsAndMessaging::{CreateWindowExW, DestroyWindow, SendMessageW, WM_KEYDOWN},
};

#[test]
fn webview_media_keys_dispatch_only_initial_keydown() {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_UP,
    };
    for (key, expected) in [
        (VK_MEDIA_PLAY_PAUSE, Action::Toggle),
        (VK_MEDIA_NEXT_TRACK, Action::Next),
        (VK_MEDIA_PREV_TRACK, Action::Previous),
        (VK_MEDIA_STOP, Action::Stop),
    ] {
        assert_eq!(action_for_key(key as u32), Some(expected));
        assert!(is_initial_press(
            COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
            false
        ));
        assert!(is_initial_press(
            COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
            false
        ));
        assert!(!is_initial_press(
            COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
            true
        ));
        assert!(!is_initial_press(COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP, true));
        assert!(!is_initial_press(
            COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_UP,
            false
        ));
    }
    assert_eq!(action_for_key(VK_PRIOR as u32), None);
    assert_eq!(action_for_key(VK_NEXT as u32), None);
    assert_eq!(action_for_key(0x23), None); // End remains navigation.
}

#[test]
fn windows_messages_deliver_media_commands_once_and_leave_page_keys_alone() {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!hwnd.is_null());
    let actions = Rc::new(RefCell::new(Vec::new()));
    let received = actions.clone();
    attach(hwnd, move |action| received.borrow_mut().push(action)).unwrap();
    unsafe {
        for command in [
            APPCOMMAND_MEDIA_PLAY_PAUSE,
            APPCOMMAND_MEDIA_PREVIOUSTRACK,
            APPCOMMAND_MEDIA_NEXTTRACK,
            APPCOMMAND_MEDIA_PLAY,
            APPCOMMAND_MEDIA_PAUSE,
            APPCOMMAND_MEDIA_STOP,
        ] {
            assert_eq!(
                SendMessageW(
                    hwnd,
                    WM_APPCOMMAND,
                    hwnd as usize,
                    ((command | 0x8000) << 16) as isize
                ),
                1
            );
        }
        SendMessageW(hwnd, WM_KEYDOWN, VK_PRIOR as usize, 0);
        SendMessageW(hwnd, WM_KEYDOWN, VK_NEXT as usize, 0);
        DestroyWindow(hwnd);
    }
    assert_eq!(
        *actions.borrow(),
        vec![
            Action::Toggle,
            Action::Previous,
            Action::Next,
            Action::Play,
            Action::Pause,
            Action::Stop
        ]
    );
    assert_eq!(
        Rc::strong_count(&actions),
        1,
        "window destruction must release the callback"
    );
}
