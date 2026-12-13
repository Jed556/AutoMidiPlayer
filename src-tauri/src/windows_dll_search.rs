use windows_sys::Win32::System::LibraryLoader::{
    SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

/// Exclude the executable directory, working directory, and PATH from implicit
/// runtime DLL searches before initializing Tauri, WebView2, or audio devices.
/// Our native dependencies are statically linked or provided by Windows;
/// components such as WebView2 can still load DLLs by their explicit paths.
pub fn restrict_to_system_directory() -> std::io::Result<()> {
    // SAFETY: This process-wide policy takes only a constant flag and is set
    // before application initialization starts any worker threads.
    if unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
#[path = "windows_dll_search_tests.rs"]
mod tests;
