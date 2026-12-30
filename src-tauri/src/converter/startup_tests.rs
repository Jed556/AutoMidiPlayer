use super::*;
use serde_json::json;

fn idle() -> Idle {
    Idle {
        worker: WorkerSession::new(Arc::default()),
        finished: Instant::now(),
        model: Selection {
            model_id: "medium".into(),
            sha256: "b".repeat(64),
        },
        switch_at: None,
        unused: false,
    }
}

#[test]
fn adaptive_keeps_the_model_until_a_full_minute_away_and_silent() {
    let mut timer = Retention::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    assert!(!timer.expired(start, at(59)));
    assert!(timer.expired(start, at(60)));
    timer.update(true, false, start);
    assert!(!timer.expired(start, at(900)));
    timer.update(true, true, at(910));
    timer.update(false, true, at(920));
    assert!(!timer.expired(start, at(1800)));
    timer.update(false, false, at(1810));
    timer.update(false, false, at(1850));
    assert!(!timer.expired(start, at(1869)));
    assert!(timer.expired(start, at(1870)));
    timer.update(true, false, at(1871));
    timer.update(false, false, at(1872));
    timer.update(false, true, at(1931));
    timer.update(false, false, at(1932));
    assert!(!timer.expired(start, at(1991)));
    assert!(timer.expired(start, at(1992)));
    assert!(!timer.expired(at(2000), at(2059)));
    assert!(timer.expired(at(2000), at(2060)));
}

#[test]
fn fixed_deadlines_apply_even_while_reviewing_and_ignore_playback_resume() {
    let mut timer = Retention::default();
    let start = Instant::now();
    timer.update(true, true, start);
    timer.configure(&json!({"midiTranscription":{
        "modelRetention":"custom", "modelRetentionSeconds":47, "resumeDelaySeconds":300
    }}));
    assert!(!timer.expired(start, start + Duration::from_secs(46)));
    assert!(timer.expired(start, start + Duration::from_secs(47)));
    timer.configure(&json!({"midiTranscription":{"modelRetention":"immediate"}}));
    assert!(timer.expired(start, start));
    timer.configure(&json!({}));
    assert!(!timer.expired(start, start + Duration::from_secs(500)));
}

#[test]
fn only_the_latest_opening_can_preload_after_switch_grace() {
    let previous = idle();
    let start = previous.finished;
    let original = previous.model.clone();
    let other = Selection {
        model_id: "other".into(),
        sha256: "c".repeat(64),
    };
    let open = || {
        Some(Opening {
            draft_id: None,
            version_id: None,
        })
    };
    let mut state = State::default();
    state.selected = Some(original.clone());
    state.idle = Some(previous);
    state.retention.update(true, false, start);
    state.hint(Some(other.clone()), open(), start);
    let stale = state.opening.clone().unwrap();
    assert_eq!(
        state.idle.as_ref().unwrap().switch_at,
        Some(start + SWITCH_GRACE)
    );
    state.hint(Some(original), open(), start + Duration::from_secs(2));
    assert!(!state.requested(&stale));
    assert!(state.idle.as_ref().unwrap().switch_at.is_none());
    let next = start + Duration::from_secs(3);
    state.hint(Some(other.clone()), open(), next);
    let latest = state.opening.clone().unwrap();
    let retired = state
        .trim(next + SWITCH_GRACE, false, false, false)
        .unwrap();
    assert!(retired.switch_at.is_some());
    assert!(state.requested(&latest));
    assert_eq!(state.selected, Some(other));
    assert!(state.idle.is_none());
    state.trim(next + SWITCH_GRACE, true, false, false);
    assert!(!state.requested(&latest));
}

#[test]
fn unused_preload_expires_in_a_minute_even_when_visible_or_listening() {
    for fixed in [None, Some(Duration::ZERO), Some(Duration::from_secs(300))] {
        let mut state = State::default();
        let mut model = idle();
        model.unused = true;
        let start = model.finished;
        state.retention.fixed = fixed;
        state.retention.update(true, true, start);
        state.idle = Some(model);
        assert!(state
            .trim(start + Duration::from_secs(59), false, false, false)
            .is_none());
        assert!(state
            .trim(start + Duration::from_secs(60), false, false, false)
            .is_some());
    }
}

#[test]
fn leaving_or_disabling_preloading_releases_only_unused_models() {
    for unused in [true, false] {
        let cache = Startup::default();
        cache.configure(&json!({}));
        cache.visibility(true);
        let park = || {
            let mut model = idle();
            model.unused = unused;
            cache.state.lock().unwrap().idle = Some(model);
        };
        park();
        cache.visibility(false);
        assert_eq!(cache.idle_reused().is_none(), unused);
        cache.visibility(true);
        park();
        cache.configure(&json!({"midiTranscription":{"preloadModels":false}}));
        assert_eq!(cache.idle_reused().is_none(), unused);
        cache.configure(&json!({}));
        park();
        cache.configure(&json!({"midiTranscription":{"processingDevice":"cpu"}}));
        assert!(cache.idle_reused().is_none());
    }
}

#[test]
fn unused_preloads_yield_to_selection_pressure_and_game_activity() {
    for (game, pressure) in [(true, false), (false, true), (false, false)] {
        let mut state = State::default();
        let mut model = idle();
        model.unused = true;
        let now = model.finished;
        state.retention.update(true, false, now);
        state.selected = Some(model.model.clone());
        state.idle = Some(model);
        if game || pressure {
            assert!(state.trim(now, game, pressure, false).is_some());
        } else {
            assert!(state.select(None, now).is_some());
        }
        assert!(state.idle.is_none());
    }
}

#[test]
fn changing_settings_does_not_restart_the_countdown() {
    let cache = Startup::default();
    let configure = |mode: &str, secs, device: &str| {
        cache.configure(&json!({"midiTranscription":{
            "modelRetention":mode, "modelRetentionSeconds":secs, "processingDevice":device
        }}))
    };
    configure("custom", 60u64, "auto");
    let mut model = idle();
    model.finished -= Duration::from_secs(15);
    cache.state.lock().unwrap().idle = Some(model);
    configure("custom", 20, "auto");
    assert!(cache.state.lock().unwrap().idle.is_some());
    configure("custom", 10, "auto");
    assert!(cache.state.lock().unwrap().idle.is_none());
    cache.state.lock().unwrap().idle = Some(idle());
    configure("immediate", 60, "auto");
    assert!(cache.state.lock().unwrap().idle.is_none());
    configure("adaptive", 60, "auto");
    cache.state.lock().unwrap().idle = Some(idle());
    configure("adaptive", 60, "cpu");
    assert!(cache.state.lock().unwrap().idle.is_none());
}

#[test]
fn deadlines_memory_and_game_activity_release_only_idle_work() {
    let mut state = State::default();
    for (seconds, game, memory, retired) in [
        (59, false, false, false),
        (60, false, false, true),
        (0, true, false, true),
        (0, false, true, true),
    ] {
        let model = idle();
        let at = model.finished + Duration::from_secs(seconds);
        state.idle = Some(model);
        assert_eq!(state.trim(at, game, memory, false).is_some(), retired);
    }
    let gib = 1024u64.pow(3);
    assert!(low_memory(32 * gib, 2 * gib));
    assert!(low_memory(8 * gib, gib - 1));
    assert!(!low_memory(8 * gib, 2 * gib));
}

#[test]
fn only_reselecting_the_idle_model_cancels_the_switch_grace() {
    let model = idle();
    let start = model.finished;
    let at = |n| start + Duration::from_secs(n);
    let current = model.model.clone();
    let token = Arc::new(AtomicBool::new(false));
    let mut state = State::default();
    state.selected = Some(current.clone());
    state.checking = Some(token.clone());
    state.idle = Some(model);
    state.retention.update(true, true, start);
    let other = Selection {
        model_id: "large".into(),
        sha256: "a".repeat(64),
    };
    assert!(state.select(Some(other.clone()), start).is_none());
    assert!(token.load(Ordering::Acquire));
    assert!(state.trim(at(9), false, false, false).is_none());
    assert!(state.select(Some(current), at(9)).is_none());
    assert!(state.trim(at(80), false, false, false).is_none());
    assert!(state.select(Some(other), at(81)).is_none());
    assert!(state.select(None, at(86)).is_none());
    assert!(state.trim(at(90), false, false, false).is_none());
    assert!(state.trim(at(91), false, false, false).is_some());
}

#[test]
fn managing_other_models_does_not_end_or_extend_the_switch_grace() {
    for action in [Action::Download, Action::Delete] {
        let cache = Startup::default();
        let mut model = idle();
        let start = model.finished;
        model.selection_changed(None, start);
        cache.state.lock().unwrap().idle = Some(model);
        cache.before_request(action, "small", "other");
        let mut state = cache.state.lock().unwrap();
        assert_eq!(
            state.idle.as_ref().unwrap().switch_at,
            Some(start + SWITCH_GRACE)
        );
        assert!(state
            .trim(start + SWITCH_GRACE, false, false, false)
            .is_some());
        state.idle = Some(idle());
        drop(state);
        cache.before_request(action, "medium", "new revision");
        assert!(cache.idle_reused().is_none());
    }
}

#[test]
fn explicit_transcribe_bypasses_the_switch_wait_but_a_running_job_is_not_in_the_cache() {
    let cache = Startup::default();
    let model = idle();
    let current = model.model.clone();
    cache.state.lock().unwrap().idle = Some(model);
    cache.before_request(Action::Convert, "large", "other");
    assert!(cache.idle_reused().is_none());
    let mut model = idle();
    let finished = model.finished;
    model.selection_changed(None, finished);
    assert!(!model.expired(Retention::default(), finished + Duration::from_secs(9)));
    assert!(model.expired(Retention::default(), finished + Duration::from_secs(10)));
    cache.state.lock().unwrap().idle = Some(model);
    cache.before_request(Action::Convert, &current.model_id, &current.sha256);
    assert!(cache.idle_reused().is_some());
    let _active = cache.checkout();
    let mut state = cache.state.lock().unwrap();
    assert!(state.select(None, Instant::now()).is_none());
    assert!(state.idle.is_none());
}
