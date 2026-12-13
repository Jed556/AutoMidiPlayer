use super::*;
use windows_sys::{
    w,
    Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, CHANGEFILTERSTRUCT},
};

pub(crate) struct TestWindow(pub(crate) HWND);

impl TestWindow {
    pub(crate) fn new() -> Self {
        // A hidden system window keeps the test independent of the live player.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                ptr::null(),
                0,
                0,
                0,
                1,
                1,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        assert!(!hwnd.is_null(), "{}", std::io::Error::last_os_error());
        Self(hwnd)
    }

    pub(crate) fn allow_status(&self, message: u32) -> u32 {
        let mut status = CHANGEFILTERSTRUCT {
            cbSize: std::mem::size_of::<CHANGEFILTERSTRUCT>() as u32,
            ExtStatus: 0,
        };
        assert_ne!(
            unsafe { ChangeWindowMessageFilterEx(self.0, message, MSGFLT_ALLOW, &mut status) },
            0,
            "{}",
            std::io::Error::last_os_error()
        );
        status.ExtStatus
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

#[test]
fn is_elevated_executes_without_error() {
    let _ = is_elevated();
}
