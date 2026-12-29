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
mod tests {
    use super::*;

    fn run(at: Instant) -> Policy {
        let mut run = Policy {
            can_pause: true,
            can_resume: true,
            gpu: true,
            ..Default::default()
        };
        run.arm(
            Routes {
                song: true,
                live: true,
            },
            true,
            at,
        );
        run
    }

    #[test]
    fn playback_delay_uses_bundled_default_unless_configured() {
        for seconds in [
            serde_json::Value::Null,
            serde_json::json!(-1),
            serde_json::json!(360_000),
        ] {
            let settings = serde_json::json!({"midiTranscription":{"resumeDelaySeconds":seconds}});
            assert_eq!(Preferences::read(&settings).delay, Duration::from_secs(120));
        }
        let saved = serde_json::json!({"midiTranscription":{"resumeDelaySeconds":300}});
        assert_eq!(Preferences::read(&saved).delay, Duration::from_secs(300));
    }

    #[test]
    fn idle_work_yields_to_focus_playback_and_even_short_midi_taps() {
        let mut signals = Signals::default();
        assert!(signals.quiet());
        signals.focus(true, None);
        assert!(!signals.quiet());
        signals.focus(true, Some(true));
        assert!(signals.quiet());
        signals.preferences.background = true;
        assert!(!signals.quiet());
        signals.focus(false, None);
        signals.song(true);
        assert!(!signals.quiet());
        signals.song(false);
        assert!(!signals.quiet());
        signals.song.ended = Some(Instant::now() - Duration::from_secs(2));
        assert!(signals.quiet());
        signals.live(false, 1);
        assert!(!signals.quiet());
        signals.live(true, 1);
        assert!(!signals.quiet());
    }

    #[test]
    fn rests_taps_manual_pause_and_focus_have_independent_lifetimes() {
        let start = Instant::now();
        let at = |n| start + Duration::from_secs(n);
        let mut s = Signals::default();
        let mut p = run(start);
        s.focus(true, None);
        assert_eq!(p.plan(s, start).duty, 25);
        assert_eq!(p.plan(s, start).reason, None);
        s.song.update(start, true, false);
        assert_eq!(p.plan(s, at(900)).reason, Some(Reason::Playback));
        s.song.update(at(901), false, false);
        assert_eq!(p.plan(s, at(902)).seconds, Some(119));
        s.live.update(at(910), false, true);
        assert_eq!(p.plan(s, at(910)).seconds, Some(120));
        s.live.update(at(911), true, false);
        assert_eq!(p.plan(s, at(1500)).reason, Some(Reason::Playback));
        s.live.update(at(1501), false, false);
        s.preferences.unload = true;
        assert_eq!(p.plan(s, at(1620)).seconds, Some(1));
        assert_eq!(p.plan(s, at(1621)).reason, Some(Reason::Focus));
        s.focus(false, None);
        assert_eq!(p.plan(s, at(1620)).reason, Some(Reason::Idle));
        assert_eq!(p.plan(s, at(1621)).reason, None);
        p.manual = true;
        assert_eq!(p.plan(s, at(1620)).reason, Some(Reason::Manual));
        assert_eq!(p.plan(s, at(1622)).reason, Some(Reason::Manual));
    }

    #[test]
    fn manual_pause_still_yields_memory_during_playback_and_game_focus() {
        let start = Instant::now();
        let mut p = run(start);
        p.manual = true;
        p.acknowledged = Some(start);
        let mut s = Signals::default();
        assert!(!p.plan(s, start).unload);
        s.focus(true, None);
        assert!(p.plan(s, start).unload);
        s.focus(false, None);
        s.live.update(start, false, true);
        assert!(p.plan(s, start).unload);
        assert_eq!(
            p.plan(s, start + Duration::from_secs(500)).reason,
            Some(Reason::Manual)
        );
        p.can_resume = false;
        assert!(!p.plan(s, start).unload);
    }

    #[test]
    fn cpu_manual_handoff_and_keep_ignore_unrelated_game_events() {
        let now = Instant::now();
        let mut p = run(now);
        let mut s = Signals::default();
        s.focus(true, Some(true));
        assert_eq!(p.plan(s, now).duty, 100);
        s.preferences.background = true;
        assert_eq!(p.plan(s, now).duty, 25);
        p.gpu = false;
        assert_eq!(p.plan(s, now).duty, 100);
        p.arm(
            Routes {
                song: false,
                live: true,
            },
            false,
            now,
        );
        s.live.update(now, true, true);
        assert_eq!(p.plan(s, now).reason, None);
        s.song.update(now, true, false);
        assert!(p.plan(s, now).unload);
        s.preferences.enabled = false;
        assert_eq!(p.plan(s, now).reason, None);
    }
}
