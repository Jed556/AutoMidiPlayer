use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static TITLE_REQUESTS: AtomicUsize = AtomicUsize::new(0);

#[test]
fn snapshot_never_sends_title_messages_to_own_windows() {
    unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> isize {
        if message == WM_GETTEXT || message == WM_GETTEXTLENGTH {
            TITLE_REQUESTS.fetch_add(1, Ordering::SeqCst);
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }

    unsafe {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "Monitor regression test\0".encode_utf16().collect();
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), title.as_ptr(),
            WS_POPUP | WS_VISIBLE, -32000, -32000, 1, 1,
            std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null(),
        );
        assert!(!hwnd.is_null());
        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, window_proc as *const () as isize);
        TITLE_REQUESTS.store(0, Ordering::SeqCst);

        let windows = snapshot();
        let requests = TITLE_REQUESTS.load(Ordering::SeqCst);
        // Verify that the test window really intercepts the hazardous call.
        GetWindowTextLengthW(hwnd);
        let intercepted = TITLE_REQUESTS.load(Ordering::SeqCst);
        DestroyWindow(hwnd);

        assert_eq!(requests, 0, "snapshot must not synchronously message its UI thread");
        assert!(intercepted > requests);
        assert!(windows.windows.iter().all(|window| window.pid != std::process::id()));
    }
}
