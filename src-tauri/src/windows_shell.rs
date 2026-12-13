//! Window messages from Explorer when the player runs as Administrator.
use std::ptr;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
    UI::WindowsAndMessaging::{ChangeWindowMessageFilterEx, MSGFLT_ALLOW},
};

pub(super) fn is_elevated() -> bool {
    let mut token = ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut returned_len = 0u32;
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned_len,
        )
    };
    unsafe {
        CloseHandle(token);
    }
    ok != 0 && elevation.TokenIsElevated != 0
}

pub(super) fn allow_messages(hwnd: HWND, messages: &[u32]) -> std::io::Result<()> {
    for &message in messages {
        // SAFETY: The caller owns this live window. Limit the UIPI exception
        // to the receiving window.
        if unsafe { ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, ptr::null_mut()) } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "windows_shell_tests.rs"]
pub(super) mod tests;
