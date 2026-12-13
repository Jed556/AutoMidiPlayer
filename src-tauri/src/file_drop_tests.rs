use super::*;
use std::os::windows::ffi::OsStrExt;
use windows_sys::w;
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
};
use windows_sys::Win32::UI::Shell::DROPFILES;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CHANGEFILTERSTRUCT, CreateWindowExW, DestroyWindow, GWL_EXSTYLE, GetWindowLongPtrW,
    MSGFLTINFO_ALREADYALLOWED_FORWND, WS_EX_ACCEPTFILES,
};

struct TestWindow(HWND);

impl TestWindow {
    fn new() -> Self {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        assert!(!hwnd.is_null(), "{}", std::io::Error::last_os_error());
        Self(hwnd)
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

fn allow_status(hwnd: HWND, message: u32) -> u32 {
    let mut status = CHANGEFILTERSTRUCT {
        cbSize: std::mem::size_of::<CHANGEFILTERSTRUCT>() as u32,
        ExtStatus: 0,
    };
    assert_ne!(
        unsafe { ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, &mut status) },
        0,
        "{}",
        std::io::Error::last_os_error()
    );
    status.ExtStatus
}

#[test]
fn accept_files_style_is_set_on_window() {
    let win = TestWindow::new();
    unsafe {
        DragAcceptFiles(win.0, 1);
    }

    let ex_style = unsafe { GetWindowLongPtrW(win.0, GWL_EXSTYLE) } as u32;
    assert_ne!(ex_style & WS_EX_ACCEPTFILES, 0);
}

#[test]
fn extract_dropped_paths_reads_unicode_hdrop_entries() {
    let expected = ["C:\\MIDIs\\Song One.mid", "D:\\音乐\\曲目.midi"];
    let mut wide = Vec::<u16>::new();
    for path in expected {
        wide.extend(std::ffi::OsStr::new(path).encode_wide());
        wide.push(0);
    }
    wide.push(0);

    let header_size = std::mem::size_of::<DROPFILES>();
    let total_bytes = header_size + wide.len() * std::mem::size_of::<u16>();
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes) };
    assert!(!hmem.is_null(), "{}", std::io::Error::last_os_error());

    let locked = unsafe { GlobalLock(hmem) } as *mut u8;
    assert!(!locked.is_null(), "{}", std::io::Error::last_os_error());

    unsafe {
        ptr::write(
            locked.cast::<DROPFILES>(),
            DROPFILES {
                pFiles: header_size as u32,
                pt: POINT { x: 12, y: 34 },
                fNC: 0,
                fWide: 1,
            },
        );
        ptr::copy_nonoverlapping(
            wide.as_ptr(),
            locked.add(header_size).cast::<u16>(),
            wide.len(),
        );
        GlobalUnlock(hmem);
    }

    let extracted = unsafe { extract_dropped_paths(hmem as HDROP) };
    unsafe {
        GlobalFree(hmem);
    }
    assert_eq!(extracted, expected);
}

#[test]
fn file_drop_messages_are_allowed_when_token_permits_filter_changes() {
    let win = TestWindow::new();
    match allow_file_drop_messages(win.0) {
        Ok(()) => {
            for msg in [WM_DROPFILES, WM_COPYDATA, WM_COPYGLOBALDATA] {
                assert_eq!(allow_status(win.0, msg), MSGFLTINFO_ALREADYALLOWED_FORWND);
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {}
        Err(err) => panic!("Unexpected ChangeWindowMessageFilterEx failure: {err}"),
    }
}

#[test]
fn is_elevated_executes_without_error() {
    let _ = is_elevated();
}
