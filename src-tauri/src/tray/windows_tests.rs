use super::*;
use windows_sys::{
    w,
    Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, CHANGEFILTERSTRUCT, MSGFLTINFO_ALREADYALLOWED_FORWND,
        MSGFLTINFO_NONE,
    },
};

struct TestWindow(HWND);

impl TestWindow {
    fn new() -> Self {
        // SAFETY: STATIC is a system window class; no pointers are retained.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null(), "{}", std::io::Error::last_os_error());
        Self(hwnd)
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: This test created the window on the current thread.
        unsafe { DestroyWindow(self.0) };
    }
}

fn allow_status(hwnd: HWND, message: u32) -> u32 {
    let mut status = CHANGEFILTERSTRUCT {
        cbSize: std::mem::size_of::<CHANGEFILTERSTRUCT>() as u32,
        ExtStatus: 0,
    };
    // SAFETY: The test owns the window and status is writable.
    assert_ne!(
        unsafe { ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, &mut status) },
        0,
        "{}",
        std::io::Error::last_os_error()
    );
    status.ExtStatus
}

#[test]
fn shell_callback_is_allowed_only_on_the_tray_window() {
    let tray = TestWindow::new();
    let other = TestWindow::new();
    allow_notifications(tray.0).unwrap();
    allow_notifications(tray.0).unwrap(); // Installing twice is safe.

    assert_eq!(
        allow_status(tray.0, WM_USER_TRAYICON),
        MSGFLTINFO_ALREADYALLOWED_FORWND
    );
    assert_eq!(allow_status(other.0, WM_USER_TRAYICON), MSGFLTINFO_NONE);
    assert_eq!(allow_status(tray.0, WM_USER_TRAYICON + 1), MSGFLTINFO_NONE);
}
