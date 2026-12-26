use super::{GameProcessTarget, GameWindow, WindowSnapshot};
use core_foundation::{
    array::{CFArray, CFArrayRef},
    base::{CFType, TCFType},
    dictionary::CFDictionary,
    number::CFNumber,
    string::CFString,
    bundle::CFBundle,
    url::CFURL,
};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};

/// Core Foundation handles both XML and binary Info.plist files, including
/// bundles whose displayed directory name differs from CFBundleExecutable.
pub(super) fn bundle_executable(path: &std::path::Path) -> Option<std::path::PathBuf> {
    let bundle = CFBundle::new(CFURL::from_path(path, true)?)?;
    bundle.executable_url()?.to_path().filter(|path| path.is_file())
}
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGWindowListCopyWindowInfo(options: u32, relative_to_window: u32) -> CFArrayRef;
}

pub(crate) fn screen_recording_granted() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Only call for an explicit user action. Polling must never request access.
pub(crate) fn request_screen_recording() -> bool {
    screen_recording_granted() || unsafe { CGRequestScreenCaptureAccess() }
}

/// The live MIDI focus check runs every 50 ms and needs only the frontmost PID.
pub(crate) fn foreground_pid() -> Option<u32> {
    autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .and_then(|app| u32::try_from(app.processIdentifier()).ok())
            .filter(|pid| *pid != 0)
    })
}

pub(super) fn snapshot(targets: &[GameProcessTarget]) -> WindowSnapshot {
    let mut snapshot = WindowSnapshot {
        foreground_pid: foreground_pid(),
        ..Default::default()
    };
    if !targets.iter().any(|target| !target.window_names.is_empty()) {
        return snapshot;
    }
    if !screen_recording_granted() {
        snapshot.title_access_denied = true;
        return snapshot;
    }
    autoreleasepool(|_| {
        // All windows, including minimized ones, excluding desktop elements.
        let raw = unsafe { CGWindowListCopyWindowInfo(1 << 4, 0) };
        if raw.is_null() {
            return snapshot;
        }
        let windows: CFArray<CFDictionary<CFString, CFType>> =
            unsafe { TCFType::wrap_under_create_rule(raw) };
        let pid_key = CFString::new("kCGWindowOwnerPID");
        let title_key = CFString::new("kCGWindowName");
        let layer_key = CFString::new("kCGWindowLayer");
        for window in windows.iter() {
            let layer = window
                .find(&layer_key)
                .and_then(|v| v.downcast::<CFNumber>())
                .and_then(|v| v.to_i64());
            if layer != Some(0) {
                continue;
            }
            let pid = window
                .find(&pid_key)
                .and_then(|v| v.downcast::<CFNumber>())
                .and_then(|v| v.to_i64())
                .and_then(|pid| u32::try_from(pid).ok())
                .filter(|pid| *pid != 0);
            let title = window
                .find(&title_key)
                .and_then(|v| v.downcast::<CFString>())
                .map(|v| v.to_string());
            if let (Some(pid), Some(title)) = (pid, title) {
                snapshot.windows.push(GameWindow { pid, title });
            }
        }
        snapshot
    })
}

pub fn focus_window_by_pid(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    autoreleasepool(|_| {
        let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else {
            return false;
        };
        #[allow(deprecated)]
        app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps)
    })
}

#[cfg(test)]
#[path = "macos_tests.rs"]
mod tests;
