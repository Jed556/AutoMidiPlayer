//! The desktop owns the activity clock. Neither a hidden webview nor a
//! stale timeout from another attempt can start, stop or unload a worker.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) struct Preferences {
    enabled: bool,
    delay: Duration,
    unload: bool,
    duty: u8,
    background: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self::read(amp_core::settings::defaults::document())
    }
}

impl Preferences {
    pub fn read(settings: &serde_json::Value) -> Self {
        let value = &settings["midiTranscription"];
        Self {
            enabled: value["playbackProtection"].as_bool().unwrap_or(true),
            delay: Duration::from_secs(
                value["resumeDelaySeconds"]
                    .as_u64()
                    .filter(|&n| n < 360_000)
                    .unwrap_or_else(|| {
                        amp_core::settings::defaults::value("/midiTranscription/resumeDelaySeconds")
                    }),
            ),
            unload: value["gameFocus"] == "pauseAndUnload",
            duty: value["backgroundSpeed"]
                .as_u64()
                .filter(|n| (1..=100).contains(n))
                .unwrap_or(25) as u8,
            background: value["paceWhenBackgrounded"] == true,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Activity {
    active: bool,
    ended: Option<Instant>,
}

impl Activity {
    fn update(&mut self, now: Instant, active: bool, pulse: bool) {
        if !active && (self.active || pulse) {
            self.ended = Some(now);
        }
        self.active = active;
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Signals {
    pub preferences: Preferences,
    song: Activity,
    live: Activity,
    taps: u64,
    game_focused: bool,
    background: Option<bool>,
}

impl Signals {
    fn focused(&self) -> bool {
        self.background.map_or(self.game_focused, |away| {
            self.preferences.background && away
        })
    }

    /// Optional work and idle models always yield to a game or live input,
    /// even when the user chose to let a running conversion continue.
    pub fn quiet(&self) -> bool {
        !(self.focused()
            || self.song.active
            || self.live.active
            || [self.live.ended, self.song.ended]
                .into_iter()
                .flatten()
                .any(|at| at.elapsed() < Duration::from_secs(1)))
    }

    pub fn song(&mut self, active: bool) {
        self.song.update(Instant::now(), active, false);
    }

    pub fn live(&mut self, held: bool, taps: u64) {
        // Preserve taps shorter than the input service's polling interval.
        self.live.update(Instant::now(), held, self.taps != taps);
        self.taps = taps;
    }

    pub fn focus(&mut self, game: bool, wayland_background: Option<bool>) {
        self.game_focused = game;
        self.background = wayland_background;
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Routes {
    #[serde(default)]
    pub song: bool,
    #[serde(default)]
    pub live: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Reason {
    Manual,
    Playback,
    Idle,
    Focus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub reason: Option<Reason>,
    pub seconds: Option<u64>,
    pub duty: u8,
    pub unload: bool,
}

#[derive(Default)]
pub(super) struct Policy {
    pub can_pause: bool,
    pub can_resume: bool,
    pub manual: bool,
    pub park: bool,
    pub gpu: bool,
    pub acknowledged: Option<Instant>,
    pub reload: bool,
    song_from: Option<Instant>,
    live_from: Option<Instant>,
}

impl Policy {
    pub fn arm(&mut self, routes: Routes, pause: bool, now: Instant) {
        let since = pause.then_some(now);
        if routes.song {
            self.song_from = since;
        }
        if routes.live {
            self.live_from = since;
        }
    }

    pub fn resume(&mut self, now: Instant) {
        // Manual Continue supersedes an earlier countdown, never actual
        // output or a focused game configured to keep the GPU unloaded.
        self.manual = false;
        // If a second pause wins before the supervisor can signal Continue,
        // the worker is still paused. Restart the warm window in that case.
        self.acknowledged = self.acknowledged.map(|_| now);
        if self.song_from.is_some() {
            self.song_from = Some(now);
        }
        if self.live_from.is_some() {
            self.live_from = Some(now);
        }
    }

    pub fn plan(&self, signals: Signals, now: Instant) -> Plan {
        let prefs = signals.preferences;
        let focused = self.gpu && signals.focused();
        let mut plan = Plan {
            reason: None,
            seconds: None,
            duty: if focused { prefs.duty } else { 100 },
            unload: self.park || self.reload,
        };
        let focus_pause = focused && prefs.unload && self.can_pause && self.can_resume;
        let mut playing = false;
        let mut until = None;
        if prefs.enabled && self.can_pause {
            for (start, activity) in [
                (self.song_from, signals.song),
                (self.live_from, signals.live),
            ] {
                if let Some(start) = start {
                    playing |= activity.active;
                    if let Some(end) = activity.ended.filter(|&end| end >= start) {
                        until = until.max(Some(end + prefs.delay));
                    }
                }
            }
        }
        let remaining = until.filter(|&at| at > now);
        let automatic = playing || remaining.is_some() || focus_pause;
        // The local worker supervisor checks the model timer only after
        // a resumable manual pause has reached a safe checkpoint.
        plan.unload |= self.can_resume && (automatic || self.manual && !signals.quiet());
        plan.reason = if self.manual || self.park {
            Some(Reason::Manual)
        } else if playing {
            Some(Reason::Playback)
        } else if let Some(at) = remaining {
            plan.seconds = Some((at - now).as_secs_f64().ceil() as u64);
            Some(Reason::Idle)
        } else if focus_pause {
            Some(Reason::Focus)
        } else {
            None
        };
        plan
    }
}

#[cfg(test)]
#[path = "protection_tests.rs"]
mod tests;
