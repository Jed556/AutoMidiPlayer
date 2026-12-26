use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use sysinfo::{ProcessRefreshKind, System, UpdateKind};

#[cfg(target_os = "linux")]
#[path = "process_monitor/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "process_monitor/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "process_monitor/windows.rs"]
mod platform;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod platform {
    pub(super) fn snapshot() -> super::WindowSnapshot {
        super::WindowSnapshot::default()
    }
    pub fn focus_window_by_pid(_: u32) -> bool {
        false
    }
}
pub use platform::focus_window_by_pid;
#[cfg(target_os = "macos")]
pub(crate) use platform::{foreground_pid, request_screen_recording, screen_recording_granted};

/// Native live input does not depend on renderer process-status subscriptions.
#[cfg(not(target_os = "macos"))]
pub(crate) fn foreground_pid() -> Option<u32> { platform::snapshot().foreground_pid }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameProcessTarget {
    pub id: String,
    pub display_name: String,
    pub process_names: Vec<String>,
    #[serde(default)]
    pub window_names: Vec<String>,
}

impl From<&amp_core::LoadedGameBundle> for GameProcessTarget {
    fn from(bundle: &amp_core::LoadedGameBundle) -> Self {
        Self {
            id: bundle.config.id.clone(),
            display_name: bundle.config.display_name.clone(),
            process_names: bundle.config.process_names.clone(),
            window_names: bundle.config.window_names.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStatusPayload {
    pub id: String,
    pub is_running: bool,
    pub is_focused: bool,
    pub pid: Option<u32>,
    pub requires_manual_focus: bool,
}

#[derive(Default)]
struct WindowSnapshot {
    foreground_pid: Option<u32>,
    // An empty window list alone must never disable a profile's title check.
    title_access_denied: bool,
    windows: Vec<GameWindow>,
}
struct GameWindow {
    pid: u32,
    title: String,
}
struct ProcessIdentity {
    pid: u32,
    names: Vec<String>,
}

pub struct ProcessMonitor {
    system: System,
    targets: Vec<GameProcessTarget>,
    locations: HashMap<String, String>,
}

impl ProcessMonitor {
    pub fn new(targets: Vec<GameProcessTarget>) -> Self {
        Self {
            system: System::new().expect("Failed to initialize process monitor"),
            targets,
            locations: HashMap::new(),
        }
    }

    pub fn set_targets(&mut self, targets: Vec<GameProcessTarget>) {
        self.targets = targets;
    }

    pub fn set_locations(&mut self, settings: &serde_json::Value) {
        self.locations = settings
            .get("gameLocations")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        // Resolve application bundles when preferences change, rather than
        // reading their metadata on every process-status poll.
        #[cfg(not(windows))]
        for location in self.locations.values_mut() {
            *location = normalize_game_location(location);
        }
    }

    /// Reuse configured aliases and executable preferences for native game input.
    pub fn process_names_for_game(&self, game_id: &str) -> Vec<String> {
        let Some(target) = self.targets.iter().find(|target| target.id == game_id) else { return Vec::new() };
        let mut names = target.process_names.clone();
        #[cfg(windows)]
        let location = self.locations.get(&target.id);
        #[cfg(not(windows))]
        let location = self.locations.get(&target.display_name).or_else(|| self.locations.get(&target.id));
        if let Some(location) = location { names.push(location.clone()); }
        names
    }

    pub fn check_statuses(&mut self) -> Vec<GameStatusPayload> {
        // Linux's comm name is truncated to 15 bytes. Read exe and argv[0] too
        // for long native executable names and Wine/Proton executable paths.
        self.system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_exe(UpdateKind::OnlyIfNotSet)
                .with_cmd(UpdateKind::OnlyIfNotSet),
        );
        let processes: Vec<_> = self
            .system
            .processes()
            .iter()
            .map(|(pid, process)| {
                let mut names = vec![normalize_executable(&process.name().to_string_lossy())];
                if let Some(exe) = process.exe() {
                    names.push(normalize_executable(&exe.to_string_lossy()));
                }
                if let Some(command) = process.cmd().first() {
                    names.push(normalize_executable(&command.to_string_lossy()));
                }
                ProcessIdentity {
                    pid: pid.as_u32(),
                    names,
                }
            })
            .collect();
        #[cfg(target_os = "macos")]
        let windows = platform::snapshot(&self.targets);
        #[cfg(not(target_os = "macos"))]
        let windows = platform::snapshot();
        self.targets
            .iter()
            .map(|target| {
                #[cfg(windows)]
                let location = self.locations.get(&target.id);
                // Settings use display names. Retain ID-keyed preferences
                // written by older clients and custom integrations.
                #[cfg(not(windows))]
                let location = self.locations.get(&target.display_name)
                    .or_else(|| self.locations.get(&target.id));
                status_for_target(
                    target,
                    location.map(String::as_str),
                    &processes,
                    &windows,
                )
            })
            .collect()
    }
}

fn normalize_executable(value: &str) -> String {
    let name = value
        .trim()
        .trim_matches('"')
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

#[cfg(not(windows))]
fn normalize_game_location(value: &str) -> String {
    let path = value.trim().trim_matches('"').trim_end_matches(['/', '\\']);
    let name = normalize_executable(path);
    let Some(bundle_name) = name.strip_suffix(".app") else { return name };
    #[cfg(target_os = "macos")]
    if let Some(executable) = platform::bundle_executable(std::path::Path::new(path)) {
        return normalize_executable(&executable.to_string_lossy());
    }
    // Also support portable preferences and unavailable bundles whose binary
    // uses the conventional bundle name.
    bundle_name.to_owned()
}

fn status_for_target(
    target: &GameProcessTarget,
    location: Option<&str>,
    processes: &[ProcessIdentity],
    windows: &WindowSnapshot,
) -> GameStatusPayload {
    let mut names: Vec<_> = target
        .process_names
        .iter()
        .map(|name| normalize_executable(name))
        .collect();
    // Old installed profiles used the Windows file description. Keep them working
    // without rewriting users' config files.
    if names.iter().any(|name| name == "roblox game client") {
        names.extend(["robloxplayerbeta".into(), "robloxplayer".into()]);
    }
    if let Some(location) = location {
        #[cfg(windows)]
        names.push(normalize_executable(location));
        #[cfg(not(windows))]
        names.push(normalize_game_location(location));
    }
    names.retain(|name| !name.is_empty());
    let titles: Vec<_> = target
        .window_names
        .iter()
        .map(|name| name.trim().to_lowercase())
        .filter(|name| !name.is_empty())
        .collect();
    let pid = processes
        .iter()
        .filter(|process| {
            process.names.iter().any(|name| names.contains(name))
                && (windows.title_access_denied
                    || titles.is_empty()
                    || windows.windows.iter().any(|window| {
                        window.pid == process.pid
                            && titles.contains(&window.title.trim().to_lowercase())
                    }))
        })
        .map(|process| process.pid)
        // Prefer the focused instance; otherwise choose a stable PID.
        .min_by_key(|pid| (Some(*pid) != windows.foreground_pid, *pid));
    GameStatusPayload {
        id: target.id.clone(),
        is_running: pid.is_some(),
        is_focused: pid.is_some() && pid == windows.foreground_pid,
        pid,
        requires_manual_focus: crate::midi_input::is_wayland(),
    }
}

#[cfg(test)]
#[path = "process_monitor_tests.rs"]
mod tests;
