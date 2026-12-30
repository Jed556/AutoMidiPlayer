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
