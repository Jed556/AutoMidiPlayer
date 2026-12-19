use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

struct RecordingTransport {
    events: Mutex<Vec<Event<'static>>>,
    sessions: Mutex<Vec<sentry::protocol::SessionUpdate<'static>>>,
    logs: Mutex<Vec<Log>>,
    flush_succeeds: AtomicBool,
}

impl RecordingTransport {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            events: Mutex::new(Vec::new()),
            sessions: Mutex::new(Vec::new()),
            logs: Mutex::new(Vec::new()),
            flush_succeeds: AtomicBool::new(true),
        })
    }
}

impl sentry::Transport for RecordingTransport {
    fn send_envelope(&self, envelope: sentry::Envelope) {
        for item in envelope.items() {
            match item {
                sentry::protocol::EnvelopeItem::Event(event) => {
                    self.events.lock().unwrap().push((**event).clone());
                }
                sentry::protocol::EnvelopeItem::SessionUpdate(session) => {
                    self.sessions.lock().unwrap().push(session.clone());
                }
                sentry::protocol::EnvelopeItem::ItemContainer(
                    sentry::protocol::ItemContainer::Logs(logs),
                ) => {
                    self.logs.lock().unwrap().extend(logs.iter().cloned());
                }
                _ => {}
            }
        }
    }

    fn flush(&self, _timeout: Duration) -> bool {
        self.flush_succeeds.load(Ordering::SeqCst)
    }
}

fn test_state(drop_events: bool) -> (TelemetryState, Arc<RecordingTransport>) {
    let transport = RecordingTransport::new();
    let mut options = ClientOptions::default();
    options.dsn = Some(SENTRY_DSN.parse().unwrap());
    options.environment = Some(Cow::Borrowed(get_environment()));
    options.server_name = Some(Cow::Borrowed("test-host"));
    options.default_integrations = false;
    options.transport = Some(Arc::new(transport.clone()));
    options.before_send =
        drop_events.then(|| Arc::new(|_: Event<'static>| None) as Arc<_>);
    options.before_send_log = Some(opted_in_before_send_log());
    let client = TelemetryClient::new(options, Some("test-anonymous-id".to_string()));
    client.hub.configure_scope(|scope| scope.set_tag("Opted", "in"));
    (
        TelemetryState {
            client: Some(client),
            last_test_sent_at: None,
        },
        transport,
    )
}

#[test]
fn diagnostic_messages_are_redacted_before_reaching_transport() {
    let (state, transport) = test_state(false);
    state.client.as_ref().unwrap().capture_message(
        r"Could not read C:\Users\Jane Smith\Music\song.mid",
        Level::Error,
    );
    let events = transport.events.lock().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].message.as_deref(), Some(r"Could not read %USERPROFILE%\Music\song.mid"));
}

#[test]
fn test_message_reaches_transport_from_a_different_thread_with_no_current_client() {
    let (mut state, transport) = std::thread::spawn(|| test_state(false)).join().unwrap();
    let command = std::thread::spawn(move || {
        Hub::run(Arc::new(Hub::new(None, Default::default())), || {
            assert!(Hub::current().client().is_none());
            let result = send_test_message_with_state(&mut state).unwrap();
            assert!(result.contains("Event ID:"));
            assert!(result.contains(get_environment()));
            assert!(state.last_test_sent_at.is_some());
            assert!(send_test_message_with_state(&mut state).unwrap_err().contains("cooldown"));
            assert!(Hub::current().client().is_none());
        });
    });
    command.join().unwrap();
    let events = transport.events.lock().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].message.as_deref(), Some("Test Message"));
    assert_eq!(events[0].tags.get("Opted").map(String::as_str), Some("in"));
}

#[test]
fn test_dropped_event_does_not_report_success_or_start_cooldown() {
    let (mut state, transport) = test_state(true);
    assert!(send_test_message_with_state(&mut state).unwrap_err().contains("did not capture"));
    assert!(state.last_test_sent_at.is_none());
    assert!(transport.events.lock().unwrap().is_empty());
}

#[test]
fn test_flush_timeout_does_not_report_success_or_start_cooldown() {
    let (mut state, transport) = test_state(false);
    transport.flush_succeeds.store(false, Ordering::SeqCst);
    assert!(send_test_message_with_state(&mut state).unwrap_err().contains("still pending"));
    assert!(state.last_test_sent_at.is_none());
    transport.flush_succeeds.store(true, Ordering::SeqCst);
    assert!(send_test_message_with_state(&mut state).is_ok());
}

#[test]
fn test_opt_out_and_reenable_use_the_live_client() {
    let (mut state, old_transport) = test_state(false);
    drop(state.client.take());
    assert!(send_test_message_with_state(&mut state).unwrap_err().contains("disabled"));
    let (replacement, new_transport) = test_state(false);
    state.client = replacement.client;
    assert!(send_test_message_with_state(&mut state).is_ok());
    assert!(old_transport.events.lock().unwrap().is_empty());
    assert_eq!(new_transport.events.lock().unwrap().len(), 1);
}

#[test]
fn test_temporary_client_does_not_replace_the_current_hub_client() {
    let (state, _) = test_state(false);
    let hub = state.client.as_ref().unwrap().hub.clone();
    Hub::run(hub, || {
        let original = Hub::current().client().unwrap();
        let (temporary, _) = test_state(false);
        drop(temporary);
        assert!(Arc::ptr_eq(&original, &Hub::current().client().unwrap()));
    });
}

#[test]
fn test_release_tag_format() {
    let tag = get_release_tag();
    assert!(tag.starts_with("auto-midi-player@"));
    assert!(tag.contains('.'));
}

#[test]
fn test_dsn_validity() {
    assert!(SENTRY_DSN.starts_with("https://"));
    assert!(SENTRY_DSN.contains("@"));
    assert!(SENTRY_DSN.contains("sentry.io"));
}

#[test]
fn test_environment() {
    let env = get_environment();
    assert!(env == "debug" || env == "production");
}

#[test]
fn test_is_opt_out_refresh_due() {
    assert!(is_opt_out_refresh_due(None));

    let now = Utc::now();
    let ten_days_ago = now - chrono::Duration::days(10);
    let twenty_nine_days_ago = now - chrono::Duration::days(29);
    let thirty_days_ago = now - chrono::Duration::days(30);
    let sixty_days_ago = now - chrono::Duration::days(60);

    assert!(!is_opt_out_refresh_due(Some(ten_days_ago)));
    assert!(!is_opt_out_refresh_due(Some(twenty_nine_days_ago)));
    assert!(is_opt_out_refresh_due(Some(thirty_days_ago)));
    assert!(is_opt_out_refresh_due(Some(sixty_days_ago)));
}

#[test]
fn test_persistent_telemetry_config_serde() {
    let temp_dir = std::env::temp_dir().join("amp_telemetry_test");
    let _ = fs::create_dir_all(&temp_dir);
    let config_path = temp_dir.join("telemetry.json");

    let cfg = PersistentTelemetryConfig {
        last_opted_out_date: Some(Utc::now()),
        has_shown_first_launch: true,
        anonymous_id: Some("anon-id-123".to_string()),
        opt_out_id: Some(sentry::types::random_uuid()),
        ..Default::default()
    };

    let json = serde_json::to_string(&cfg).unwrap();
    fs::write(&config_path, &json).unwrap();

    let loaded: PersistentTelemetryConfig =
        serde_json::from_str(&fs::read_to_string(&config_path).unwrap()).unwrap();
    assert!(loaded.has_shown_first_launch);
    assert!(loaded.last_opted_out_date.is_some());
    assert_eq!(loaded.anonymous_id.as_deref(), Some("anon-id-123"));

    let without_id = PersistentTelemetryConfig::default();
    let without_id_json = serde_json::to_string(&without_id).unwrap();
    assert!(!without_id_json.contains("anonymousId"));
    assert!(!without_id_json.contains("optOutId"));

    let legacy_json =
        r#"{"last_opted_out_date":"2026-11-17T15:54:48.680689Z","has_shown_first_launch":true}"#;
    let legacy_loaded: PersistentTelemetryConfig = serde_json::from_str(legacy_json).unwrap();
    assert!(legacy_loaded.last_opted_out_date.is_some());
    assert!(legacy_loaded.has_shown_first_launch);
    assert!(legacy_loaded.anonymous_id.is_none());

    let _ = fs::remove_dir_all(temp_dir);
}

#[test]
fn telemetry_upgrade_preserves_identifiers_and_timing_before_any_reporting() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let original = serde_json::json!({
        "last_opted_out_date": "2026-11-17T15:54:48.680689Z",
        "has_shown_first_launch": false,
        "anonymous_id": "existing-id",
        "opt_out_id": "11111111-2222-4333-8444-555555555555",
        "futureField": { "retain": true }
    });
    write_json_atomic(&root.join(CONFIG), &original).unwrap();
    migrate_config(root).unwrap();
    assert_eq!(read_document(&root.join(UPGRADE)).unwrap(), Some(original));
    let converted = read_document(&root.join(CONFIG)).unwrap().unwrap();
    assert_eq!(converted, serde_json::json!({
        "lastOptedOutDate": "2026-11-17T15:54:48.680689Z",
        "hasShownFirstLaunch": false,
        "anonymousId": "existing-id",
        "optOutId": "11111111-2222-4333-8444-555555555555",
        "futureField": { "retain": true }
    }));
    migrate_config(root).unwrap();
    finish_config_migration(root).unwrap();
    migrate_config(root).unwrap();
    finish_config_migration(root).unwrap();
    assert_eq!(read_document(&root.join(CONFIG)).unwrap(), Some(converted));
    assert!(!root.join(UPGRADE).exists());
}

#[test]
fn telemetry_upgrade_recovers_a_staged_input_and_never_generates_optional_ids() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    migrate_config(root).unwrap();
    assert!(!root.join(CONFIG).exists());
    let input = serde_json::json!({"last_opted_out_date": null, "has_shown_first_launch": true});
    write_json_atomic(&root.join(UPGRADE), &input).unwrap();
    migrate_config(root).unwrap();
    let converted = serde_json::json!({"lastOptedOutDate": null, "hasShownFirstLaunch": true});
    assert_eq!(read_document(&root.join(CONFIG)).unwrap(), Some(converted.clone()));
    let newer = serde_json::json!({"lastOptedOutDate": null, "hasShownFirstLaunch": false});
    write_json_atomic(&root.join(CONFIG), &newer).unwrap();
    assert!(finish_config_migration(root).is_err());
    assert!(migrate_config(root).is_err());
    assert_eq!(read_document(&root.join(CONFIG)).unwrap(), Some(newer));
    assert_eq!(read_document(&root.join(UPGRADE)).unwrap(), Some(input));
    write_json_atomic(&root.join(CONFIG), &converted).unwrap();
    finish_config_migration(root).unwrap();
}

#[test]
fn invalid_telemetry_does_not_get_replaced_with_defaults() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    for invalid in ["{", r#"{"has_shown_first_launch":"true"}"#,
        r#"{"has_shown_first_launch":true,"hasShownFirstLaunch":false}"#,
        r#"{"has_shown_first_launch":true,"opt_out_id":"invalid"}"#] {
        fs::write(root.join(CONFIG), invalid).unwrap();
        assert!(migrate_config(root).is_err());
        assert!(!root.join(UPGRADE).exists());
        assert_eq!(fs::read_to_string(root.join(CONFIG)).unwrap(), invalid);
    }
}

#[test]
fn opt_out_log_includes_opt_out_id_and_strips_device_and_contact_details() {
    let transport = RecordingTransport::new();
    let mut options = build_opt_out_options();
    options.transport = Some(Arc::new(transport.clone()));

    let id = sentry::types::random_uuid();
    send_opt_out_with_options(options, id);

    assert!(transport.events.lock().unwrap().is_empty());
    assert!(transport.sessions.lock().unwrap().is_empty());

    let logs = transport.logs.lock().unwrap();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].level, LogLevel::Info);
    assert_eq!(logs[0].body, "Telemetry opted out");
    assert_eq!(
        logs[0]
            .attributes
            .get("event.name")
            .and_then(|attr| attr.0.as_str()),
        Some("telemetry.opted_out")
    );
    assert_eq!(
        logs[0]
            .attributes
            .get("sentry.environment")
            .and_then(|attr| attr.0.as_str()),
        Some(get_environment())
    );
    assert_eq!(
        logs[0]
            .attributes
            .get("opted")
            .and_then(|attr| attr.0.as_str()),
        Some("out")
    );
    assert_eq!(
        logs[0]
            .attributes
            .get("distribution")
            .and_then(|attr| attr.0.as_str()),
        Some(logging::get_distribution_type())
    );
    assert!(!logs[0].attributes.contains_key("sentry.release"));
    assert!(!logs[0].attributes.contains_key("server.address"));
    assert_eq!(
        logs[0].attributes.get("user.id").and_then(|attr| attr.0.as_str()),
        Some(id.to_string().as_str())
    );
    assert!(!logs[0].attributes.contains_key("user.name"));
    assert!(!logs[0].attributes.contains_key("user.email"));
    assert!(!logs[0].attributes.contains_key("os.name"));
    assert!(!logs[0].attributes.contains_key("os.version"));
    assert!(!logs[0].attributes.contains_key("os.arch"));
}

#[test]
fn app_started_sends_structured_log_without_creating_issue_event() {
    let (state, transport) = test_state(false);
    let client = state.client.as_ref().unwrap();
    client.track_app_started();
    assert!(client.guard.flush(Some(Duration::from_secs(2))));

    assert!(transport.events.lock().unwrap().is_empty());

    let logs = transport.logs.lock().unwrap();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].level, LogLevel::Info);
    assert_eq!(logs[0].body, "App started");
    assert_eq!(
        logs[0]
            .attributes
            .get("event.name")
            .and_then(|attr| attr.0.as_str()),
        Some("app.started")
    );
    assert_eq!(
        logs[0]
            .attributes
            .get("opted")
            .and_then(|attr| attr.0.as_str()),
        Some("in")
    );
    assert_eq!(
        logs[0]
            .attributes
            .get("distribution")
            .and_then(|attr| attr.0.as_str()),
        Some(logging::get_distribution_type())
    );
    assert_eq!(
        logs[0]
            .attributes
            .get("os.name")
            .and_then(|attr| attr.0.as_str()),
        Some(std::env::consts::OS)
    );
    assert_eq!(
        logs[0]
            .attributes
            .get("os.arch")
            .and_then(|attr| attr.0.as_str()),
        Some(std::env::consts::ARCH)
    );
    assert_eq!(
        logs[0]
            .attributes
            .get("user.id")
            .and_then(|attr| attr.0.as_str()),
        Some("test-anonymous-id")
    );
    assert_eq!(
        logs[0]
            .attributes
            .get("sentry.environment")
            .and_then(|attr| attr.0.as_str()),
        Some(get_environment())
    );
    assert!(!logs[0].attributes.contains_key("server.address"));
}

#[test]
fn playback_started_sends_structured_log_with_game_instrument_mode_and_ids() {
    let (state, transport) = test_state(false);
    let client = state.client.as_ref().unwrap();

    let game_event = PlaybackMetricEvent {
        game: "Genshin Impact".to_string(),
        instrument: "windsong-lyre".to_string(),
        mode: "game",
        song_key: Some("song-abc".to_string()),
        song_name: Some("River".into()),
        song_artist: Some("A & B".into()),
    };
    let listen_event = PlaybackMetricEvent {
        game: "Sky".to_string(),
        instrument: "piano".to_string(),
        mode: "listen",
        song_key: Some("song-xyz".to_string()),
        song_name: Some("River".into()),
        song_artist: Some("A & B".into()),
    };

    client.track_playback_started(&game_event);
    client.track_playback_started(&game_event);
    client.track_playback_started(&listen_event);
    assert!(client.guard.flush(Some(Duration::from_secs(2))));

    assert!(transport.events.lock().unwrap().is_empty());

    let logs = transport.logs.lock().unwrap();
    assert_eq!(logs.len(), 3);

    for log in logs.iter() {
        assert_eq!(log.level, LogLevel::Info);
        assert_eq!(log.body, "Playback started");
        assert_eq!(
            log.attributes.get("event.name").and_then(|a| a.0.as_str()),
            Some("playback.started")
        );
        assert_eq!(
            log.attributes.get("opted").and_then(|a| a.0.as_str()),
            Some("in")
        );
        assert_eq!(
            log.attributes.get("distribution").and_then(|a| a.0.as_str()),
            Some(logging::get_distribution_type())
        );
        assert_eq!(
            log.attributes.get("os.name").and_then(|a| a.0.as_str()),
            Some(std::env::consts::OS)
        );
        assert_eq!(
            log.attributes.get("os.arch").and_then(|a| a.0.as_str()),
            Some(std::env::consts::ARCH)
        );
        assert_eq!(
            log.attributes.get("user.id").and_then(|a| a.0.as_str()),
            Some("test-anonymous-id")
        );
        assert_eq!(
            log.attributes
                .get("sentry.environment")
                .and_then(|a| a.0.as_str()),
            Some(get_environment())
        );
        assert!(!log.attributes.contains_key("server.address"));
    }

    assert_eq!(
        logs[0].attributes.get("game").and_then(|a| a.0.as_str()),
        Some("Genshin Impact")
    );
    assert_eq!(
        logs[0]
            .attributes
            .get("instrument")
            .and_then(|a| a.0.as_str()),
        Some("windsong-lyre")
    );
    assert_eq!(
        logs[0].attributes.get("mode").and_then(|a| a.0.as_str()),
        Some("game")
    );

    for (key, expected) in [
        ("song.name", "River"),
        ("song.artist", "A & B"),
        ("instrument.id", "windsong-lyre"),
        ("instrument.name", "Windsong Lyre"),
    ] {
        assert_eq!(logs[0].attributes.get(key).and_then(|a| a.0.as_str()), Some(expected));
    }

    let song_id_0 = logs[0]
        .attributes
        .get("song.id")
        .and_then(|a| a.0.as_str())
        .expect("song.id should be present");
    let song_id_1 = logs[1]
        .attributes
        .get("song.id")
        .and_then(|a| a.0.as_str())
        .expect("song.id should be present");
    let song_id_2 = logs[2]
        .attributes
        .get("song.id")
        .and_then(|a| a.0.as_str())
        .expect("song.id should be present");
    assert!(!song_id_0.is_empty());
    assert_ne!(song_id_0, "song-abc");
    assert_eq!(song_id_0, song_id_1);
    assert_ne!(song_id_0, song_id_2);

    assert_eq!(
        logs[2].attributes.get("game").and_then(|a| a.0.as_str()),
        Some("Sky")
    );
    assert_eq!(
        logs[2]
            .attributes
            .get("instrument")
            .and_then(|a| a.0.as_str()),
        Some("piano")
    );
    assert_eq!(
        logs[2].attributes.get("mode").and_then(|a| a.0.as_str()),
        Some("listen")
    );
}

#[test]
fn playback_tracker_deduplicates_pause_resume_and_tracks_mode_and_song_changes() {
    let mut tracker = PlaybackTelemetryTracker::new(false);
    assert!(tracker
        .set_target(
            Some("Genshin Impact".to_string()),
            Some("windsong-lyre".to_string())
        )
        .is_none());
    assert!(tracker.on_song_loaded("song-1".to_string(), " River ", "A & B").is_none());

    let play_ev = tracker.on_playing().expect("initial play should emit");
    assert_eq!(
        play_ev,
        PlaybackMetricEvent {
            game: "Genshin Impact".to_string(),
            instrument: "windsong-lyre".to_string(),
            mode: "game",
            song_key: Some("song-1".to_string()),
            song_name: Some("River".into()),
            song_artist: Some("A & B".into()),
        }
    );

    // Pause -> resume does not double-count.
    tracker.on_paused();
    assert!(tracker.on_playing().is_none());

    // Switching to listen mode mid-play records a listen-mode play, toggling back in same run does not re-emit.
    let listen_ev = tracker
        .set_listen_mode(true)
        .expect("listen mode switch while playing should emit");
    assert_eq!(listen_ev.mode, "listen");
    assert!(tracker.set_listen_mode(false).is_none());

    // Stop resets the run so next play emits again.
    tracker.on_stopped();
    assert!(tracker.on_playing().is_some());

    // Finish also resets the run.
    tracker.on_finished();
    assert!(tracker.on_playing().is_some());

    // Loading a new song while already playing emits immediately for the new song.
    let skip_ev = tracker
        .on_song_loaded("song-2".to_string(), "Next", "")
        .expect("song change while playing should emit");
    assert_eq!(skip_ev.song_name.as_deref(), Some("Next"));
    assert!(skip_ev.song_artist.is_none());
    assert_eq!(skip_ev.song_key.as_deref(), Some("song-2"));

    // Loading a song while stopped defers emission until play.
    tracker.on_stopped();
    assert!(tracker
        .on_song_loaded("song-3".to_string(), r"C:\Users\Jane Smith\private.mid", "/home/alice")
        .is_none());
    let deferred_ev = tracker.on_playing().expect("deferred play should emit");
    assert!(deferred_ev.song_name.is_none() && deferred_ev.song_artist.is_none());
    assert_eq!(deferred_ev.song_key.as_deref(), Some("song-3"));
}

#[test]
fn ensure_anonymous_id_generates_and_reuses_uuid_v4() {
    let stored = Mutex::new(PersistentTelemetryConfig::default());
    let mut save_count = 0usize;

    let first_id = ensure_anonymous_id_with(
        || stored.lock().unwrap().clone(),
        |cfg| {
            *stored.lock().unwrap() = cfg.clone();
            save_count += 1;
        },
    );
    let parsed = sentry::types::Uuid::parse_str(&first_id).expect("valid UUID");
    assert_eq!(parsed.get_version(), Some(sentry::types::UuidVersion::Random));
    assert_eq!(save_count, 1);
    assert_eq!(stored.lock().unwrap().anonymous_id.as_deref(), Some(first_id.as_str()));

    let reused_id = ensure_anonymous_id_with(
        || stored.lock().unwrap().clone(),
        |cfg| {
            *stored.lock().unwrap() = cfg.clone();
            save_count += 1;
        },
    );
    assert_eq!(reused_id, first_id);
    assert_eq!(save_count, 1);

    stored.lock().unwrap().anonymous_id = Some("   ".to_string());
    let regenerated_id = ensure_anonymous_id_with(
        || stored.lock().unwrap().clone(),
        |cfg| {
            *stored.lock().unwrap() = cfg.clone();
            save_count += 1;
        },
    );
    let parsed_regenerated = sentry::types::Uuid::parse_str(&regenerated_id).expect("valid UUID");
    assert_eq!(
        parsed_regenerated.get_version(),
        Some(sentry::types::UuidVersion::Random)
    );
    assert_eq!(save_count, 2);
}

#[test]
fn opted_in_client_attaches_anonymous_user_id_without_pii() {
    let (state, transport) = test_state(false);
    state
        .client
        .as_ref()
        .unwrap()
        .capture_message("Unhandled playback error", Level::Error);

    let events = transport.events.lock().unwrap();
    assert_eq!(events.len(), 1);
    let user = events[0].user.as_ref().expect("user context should be set");
    assert_eq!(user.id.as_deref(), Some("test-anonymous-id"));
    assert!(user.email.is_none());
    assert!(user.username.is_none());
    assert!(user.ip_address.is_none());
}

#[test]
fn opted_in_client_attaches_distinct_id_to_auto_session() {
    let transport = RecordingTransport::new();
    let mut options = ClientOptions::default();
    options.dsn = Some(SENTRY_DSN.parse().unwrap());
    options.release = Some(Cow::Borrowed("auto-midi-player@test"));
    options.environment = Some(Cow::Borrowed(get_environment()));
    options.auto_session_tracking = true;
    options.default_integrations = false;
    options.send_default_pii = false;
    options.transport = Some(Arc::new(transport.clone()));

    let client = TelemetryClient::new(options, Some("test-anonymous-id".to_string()));
    drop(client);

    let sessions = transport.sessions.lock().unwrap();
    assert!(!sessions.is_empty());
    assert!(sessions
        .iter()
        .all(|s| s.distinct_id.as_deref() == Some("test-anonymous-id")));
}

#[test]
fn disable_telemetry_reports_first_opt_out_and_skips_duplicate_within_30_days() {
    let state = Mutex::new(TelemetryState {
        client: None,
        last_test_sent_at: None,
    });
    let stored = Mutex::new(PersistentTelemetryConfig::default());
    let mut opt_out_count = 0usize;

    // First-run onboarding opt-out: no live client yet, no prior opt-out timestamp.
    let reported = disable_telemetry_with(
        &state,
        || stored.lock().unwrap().clone(),
        |cfg| *stored.lock().unwrap() = cfg.clone(),
        |_| opt_out_count += 1,
    );
    assert!(reported);
    assert_eq!(opt_out_count, 1);
    assert!(stored.lock().unwrap().last_opted_out_date.is_some());

    // Subsequent startup sync within 30 days should not send a duplicate opt-out event.
    let reported_again = disable_telemetry_with(
        &state,
        || stored.lock().unwrap().clone(),
        |cfg| *stored.lock().unwrap() = cfg.clone(),
        |_| opt_out_count += 1,
    );
    assert!(!reported_again);
    assert_eq!(opt_out_count, 1);

    // Explicitly toggling telemetry off from an active client always reports opt-out.
    let (active_state, _) = test_state(false);
    *state.lock().unwrap() = active_state;
    let reported_toggle = disable_telemetry_with(
        &state,
        || stored.lock().unwrap().clone(),
        |cfg| *stored.lock().unwrap() = cfg.clone(),
        |_| opt_out_count += 1,
    );
    assert!(reported_toggle);
    assert_eq!(opt_out_count, 2);
    assert!(state.lock().unwrap().client.is_none());
}

#[test]
fn monthly_opt_out_reuses_a_separate_installation_id() {
    let opted_in = sentry::types::random_uuid();
    let mut config = PersistentTelemetryConfig {
        anonymous_id: Some(opted_in.to_string()),
        ..Default::default()
    };
    let mut sent = Vec::new();
    for _ in 0..2 {
        let saved = serde_json::to_string(&config).unwrap();
        assert!(report_opt_out_with(
            false,
            || serde_json::from_str(&saved).unwrap(),
            |updated| config = updated.clone(),
            |id| sent.push(id),
        ));
        config.last_opted_out_date = Some(Utc::now() - chrono::Duration::days(31));
    }
    assert_ne!(sent[0], opted_in);
    assert_eq!(sent[0], sent[1]);
    assert_eq!(config.opt_out_id, Some(sent[0]));
}
