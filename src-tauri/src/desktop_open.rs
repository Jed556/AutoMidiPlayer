//! Open browser links and local paths with the desktop's native handler.
use std::{path::Path, process::Command};

#[derive(Clone, Copy)]
enum Platform { Windows, Macos, Linux }

#[cfg(not(windows))]
fn platform() -> Platform {
    if cfg!(windows) { Platform::Windows }
    else if cfg!(target_os = "macos") { Platform::Macos }
    else { Platform::Linux }
}

fn url_command(target: Platform, url: &str) -> Result<Command, String> {
    let url = reqwest::Url::parse(url).map_err(|error| format!("Invalid URL: {error}"))?;
    if !matches!(url.scheme(), "https" | "http") || url.host_str().is_none() {
        return Err("Only HTTP and HTTPS browser links can be opened.".into());
    }
    let mut command = match target {
        Platform::Windows => {
            let mut command = Command::new("rundll32");
            command.arg("url.dll,FileProtocolHandler");
            command
        }
        Platform::Macos => Command::new("open"),
        Platform::Linux => Command::new("xdg-open"),
    };
    command.arg(url.as_str());
    Ok(command)
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub fn macos_accessibility_granted() -> bool {
    amp_core::input::simulator::accessibility_granted()
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub fn macos_screen_recording_granted() -> bool {
    crate::process_monitor::screen_recording_granted()
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub fn request_macos_screen_recording() -> bool {
    crate::process_monitor::request_screen_recording()
}

#[cfg(any(target_os = "macos", test))]
fn accessibility_settings_command() -> Command {
    let mut command = Command::new("/usr/bin/open");
    command.arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
    command
}

#[cfg(any(target_os = "macos", test))]
fn screen_recording_settings_command() -> Command {
    let mut command = Command::new("/usr/bin/open");
    command.arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture");
    command
}

#[cfg(target_os = "macos")]
fn open_privacy_settings(mut command: Command) -> Result<(), String> {
    let status = command.status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("System Settings exited with {status}")) }
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub async fn open_macos_accessibility_settings() -> Result<(), String> {
    open_privacy_settings(accessibility_settings_command())
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub async fn open_macos_screen_recording_settings() -> Result<(), String> {
    open_privacy_settings(screen_recording_settings_command())
}

fn path_command(target: Platform, path: &Path) -> Result<Command, String> {
    if path.as_os_str().is_empty() { return Err("A path is required.".into()); }
    // xdg-open does not support a leading '-' filename. An absolute path also
    // prevents macOS open from interpreting a relative filename as an option.
    let path = std::path::absolute(path).map_err(|error| format!("Invalid path: {error}"))?;
    let mut command = Command::new(match target {
        Platform::Windows => "explorer",
        Platform::Macos => "open",
        Platform::Linux => "xdg-open",
    });
    command.arg(path);
    Ok(command)
}

#[cfg(not(windows))]
fn spawn(mut command: Command) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command.spawn().map_err(|error| format!("Failed to open desktop handler: {error}"))?;
    Ok(())
}

#[cfg(not(windows))]
pub fn open_url(url: &str) -> Result<(), String> {
    spawn(url_command(platform(), url)?)
}

/// The caller creates missing directories before invoking the desktop handler.
#[cfg(not(windows))]
pub fn open_path(path: &Path) -> Result<(), String> {
    std::fs::metadata(path).map_err(|error| format!("Cannot open path: {error}"))?;
    spawn(path_command(platform(), path)?)
}

#[cfg(test)]
#[path = "desktop_open_tests.rs"]
mod tests;
