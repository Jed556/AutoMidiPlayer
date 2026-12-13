use super::*;
use crate::windows_shell::tests::TestWindow;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
};
use windows_sys::Win32::UI::Shell::DROPFILES;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GWL_EXSTYLE, MSGFLTINFO_ALREADYALLOWED_FORWND, WS_EX_ACCEPTFILES,
};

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
                assert_eq!(win.allow_status(msg), MSGFLTINFO_ALREADYALLOWED_FORWND);
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {}
        Err(err) => panic!("Unexpected ChangeWindowMessageFilterEx failure: {err}"),
    }
}
