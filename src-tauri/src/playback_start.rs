//! A Wayland portal cannot identify the foreground game. Keep song output
//! stopped while AMP owns focus, and make the handoff cancellable.
#[cfg(any(target_os = "linux", test))]
pub fn wait_for_handoff(
    mut app_focused: impl FnMut() -> bool,
    mut cancelled: impl FnMut() -> bool,
    timeout: std::time::Duration,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    let mut unfocused_since = None;
    loop {
        if cancelled() { return Err("Playback request cancelled.".into()); }
        if app_focused() {
            unfocused_since = None;
        } else if unfocused_since.get_or_insert_with(std::time::Instant::now).elapsed()
            >= std::time::Duration::from_millis(150) {
            // Let focus events settle after the portal dialog closes before
            // treating a transient dialog focus loss as a game handoff.
            return Ok(());
        }
        if started.elapsed() >= timeout {
            return Err("Switch to the game before starting playback on Wayland.".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(test)]
#[path = "playback_start_tests.rs"]
mod tests;
