use amp_core::{
    input::{
        config_scan::{scan_games_checked, scan_layouts_checked},
        simulator::KeyboardOutput,
    },
    parse_key_stroke, GameConfig, InstrumentConfigJson, KeyPageMode, KeyPageState, KeyboardLayout,
    KeyboardLayoutJson, NoteKeyMapping, OutputKey, OverlapBehavior, ParsedMidi, PlaybackEngine,
    PlaybackStatus, PlayerEvent, TempoMap, TimedNoteEvent,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

static KEY_PAGE_TEST_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq)]
struct KeyEvent {
    key: OutputKey,
    up: bool,
}

struct RecordingOutput {
    events: Arc<Mutex<Vec<KeyEvent>>>,
}

impl KeyboardOutput for RecordingOutput {
    fn key(&mut self, key: OutputKey, up: bool) -> Result<(), String> {
        self.events.lock().unwrap().push(KeyEvent { key, up });
        Ok(())
    }
}

fn note_pair(start_us: u64, end_us: u64, note: u8) -> Vec<TimedNoteEvent> {
    vec![
        TimedNoteEvent {
            time_us: start_us,
            note,
            velocity: 100,
            is_note_on: true,
            channel: 0,
            track_index: 0,
        },
        TimedNoteEvent {
            time_us: end_us,
            note,
            velocity: 0,
            is_note_on: false,
            channel: 0,
            track_index: 0,
        },
    ]
}

fn key(binding: &str) -> OutputKey {
    parse_key_stroke(binding).unwrap().key
}

fn bpsr_mapping(relative_only: bool) -> NoteKeyMapping {
    let game: GameConfig = serde_json::from_str(include_str!(
        "../../../src-tauri/resources/defaults/Games/Blue Protocol Star Resonance/game.json"
    ))
    .unwrap();
    let inst: InstrumentConfigJson = serde_json::from_str(include_str!(
        "../../../src-tauri/resources/defaults/Games/Blue Protocol Star Resonance/Instruments/Pianos/PianoLv4.json"
    ))
    .unwrap();
    let mut layout: KeyboardLayoutJson = serde_json::from_str(include_str!(
        "../../../src-tauri/resources/defaults/KeyboardLayouts/BPSR_QWERTY_Piano.json"
    ))
    .unwrap();
    if relative_only {
        layout.key_pages.as_mut().unwrap().mode = KeyPageMode::Relative;
    }
    NoteKeyMapping::new(KeyboardLayout::Chromatic36)
        .with_key_pages(&inst, &layout)
        .with_pedal_bindings(&layout)
        .with_game_target(&game)
}

fn build_song(mut events: Vec<TimedNoteEvent>) -> ParsedMidi {
    events.sort();
    let duration_us = events.iter().map(|e| e.time_us).max().unwrap_or(0) + 100_000;
    ParsedMidi {
        title: "test".into(),
        events,
        control_events: Vec::new(),
        tracks: Vec::new(),
        duration_us,
        tempo_map: TempoMap::new(480, &[]),
        ppqn: 480,
        bpm: 120.0,
        key_signatures: Vec::new(),
        guitar_pro: None,
    }
}

struct Harness {
    engine: PlaybackEngine,
    events: Arc<Mutex<Vec<KeyEvent>>>,
    page_states: Arc<Mutex<Vec<KeyPageState>>>,
    _serial: MutexGuard<'static, ()>,
}

impl Harness {
    fn new(events: Vec<TimedNoteEvent>, relative_only: bool, hold_notes: bool) -> Self {
        let serial = KEY_PAGE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let page_states = Arc::new(Mutex::new(Vec::new()));
        let states_cb = Arc::clone(&page_states);
        let mapping = bpsr_mapping(relative_only);
        let song = build_song(events);
        let engine = PlaybackEngine::new(Some(song), mapping, true, None, move |ev| {
            if let PlayerEvent::KeyPageChanged(state) = ev {
                states_cb.lock().unwrap().push(state);
            }
        });
        engine.set_keyboard_output(Some(Box::new(RecordingOutput {
            events: Arc::clone(&recorded),
        })));
        engine.set_note_timing(hold_notes, 50);
        engine.set_hold_delay_ms(15);
        engine.set_repress_gap_ms(15);
        Self {
            engine,
            events: recorded,
            page_states,
            _serial: serial,
        }
    }

    fn wait_until_stopped(&self) {
        let deadline = Instant::now() + Duration::from_secs(6);
        while self.engine.get_status() == PlaybackStatus::Playing {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for playback stop; events: {:?}; page_states: {:?}",
                self.events.lock().unwrap(),
                self.page_states.lock().unwrap(),
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn events(&self) -> Vec<KeyEvent> {
        self.events.lock().unwrap().clone()
    }
}

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn bundled_bpsr_configs_scan_cleanly_and_resolve_all_lv1_to_lv4_mappings() {
    let temp = unique_temp_dir("amp_bpsr_scan");
    let defaults = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/defaults");
    copy_dir(
        &defaults.join("KeyboardLayouts"),
        &temp.join("KeyboardLayouts"),
    );
    copy_dir(
        &defaults.join("Games/Blue Protocol Star Resonance"),
        &temp.join("Games/Blue Protocol Star Resonance"),
    );

    let (layouts, layout_issues) = scan_layouts_checked(&temp.join("KeyboardLayouts"));
    assert!(layout_issues.is_empty(), "layout issues: {layout_issues:?}");
    let (games, game_issues) = scan_games_checked(&temp.join("Games"));
    assert!(game_issues.is_empty(), "game issues: {game_issues:?}");
    let bpsr = games.iter().find(|g| g.config.id == "BPSR").unwrap();
    assert_eq!(bpsr.instruments.len(), 4);

    let layout = layouts.get("bpsr_qwerty_piano").unwrap();
    let lv4 = bpsr.instruments.iter().find(|i| i.id == "bpsr-piano-lv4").unwrap();
    let mapping = NoteKeyMapping::new(KeyboardLayout::Chromatic36)
        .with_key_pages(lv4, layout)
        .with_pedal_bindings(layout);
    assert_eq!(mapping.pitch_range(), (21, 108));
    assert_eq!(mapping.playable_notes().len(), 88);
    assert_eq!(mapping.note_page(21), Some(0)); // A0 on F1
    assert_eq!(mapping.get_key(21), Some(key("n")));
    assert_eq!(mapping.note_page(48), Some(1)); // C3 on F2
    assert_eq!(mapping.get_key(48), Some(key("z")));
    assert_eq!(mapping.get_key(80), Some(key("["))); // G#5
    assert_eq!(mapping.get_key(82), Some(key("]"))); // A#5
    assert_eq!(mapping.note_page(108), Some(2)); // C8 on F3
    assert_eq!(mapping.get_key(108), Some(key("q")));
    assert_eq!(
        mapping.pedal_bindings(),
        &[Some(parse_key_stroke("space").unwrap()), None, None]
    );

    let _ = fs::remove_dir_all(temp);
}

#[test]
fn direct_mode_syncs_initial_page_and_arpeggiates_cross_page_chords_and_lookahead() {
    let mut events = Vec::new();
    // Simultaneous C2 (page 0 / F1) + E4 (page 1 / F2) at t=0 while starting on F2:
    // E4 should strike first on F2, then switch to F1 and strike C2.
    events.extend(note_pair(0, 120_000, 36));
    events.extend(note_pair(0, 120_000, 64));
    // Later note at t=350ms on F3 (C8 = 108, key q) should pre-switch via F3.
    events.extend(note_pair(350_000, 420_000, 108));

    let h = Harness::new(events, false, true);
    h.engine.request_play().recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
    h.wait_until_stopped();

    let evs = h.events();
    let presses: Vec<OutputKey> = evs.iter().filter(|e| !e.up).map(|e| e.key).collect();
    // Initial direct sync presses F2, then E4 ('d'), switches to F1, plays C2 ('q'), then F3, plays C8 ('q').
    assert_eq!(
        presses,
        vec![OutputKey::F2, key("d"), OutputKey::F1, key("q"), OutputKey::F3, key("q")]
    );
    // Every pressed key must be released.
    for k in [OutputKey::F2, key("d"), OutputKey::F1, key("q"), OutputKey::F3] {
        let downs = evs.iter().filter(|e| e.key == k && !e.up).count();
        let ups = evs.iter().filter(|e| e.key == k && e.up).count();
        assert_eq!(downs, ups, "unbalanced key events for {k:?}");
    }
}

#[test]
fn relative_mode_steps_twice_between_f1_and_f3() {
    let mut events = Vec::new();
    // Start manually synced to F1 (0): C2 (36 on F1) -> C8 (108 on F3).
    events.extend(note_pair(0, 80_000, 36));
    events.extend(note_pair(300_000, 380_000, 108));

    let h = Harness::new(events, true, true);
    h.engine.set_key_page(0, false).unwrap();
    h.engine.request_play().recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
    h.wait_until_stopped();

    let presses: Vec<OutputKey> = h.events().iter().filter(|e| !e.up).map(|e| e.key).collect();
    assert_eq!(presses, vec![key("q"), key("."), key("."), key("q")]);
}

#[test]
fn cross_page_physical_key_collision_retriggers_even_under_hold_overlap() {
    let mut events = Vec::new();
    // Hold C3 (48 on F2, key 'z') for 500ms while striking C6 (84 on F3, also key 'z') at 200ms.
    events.extend(note_pair(0, 500_000, 48));
    events.extend(note_pair(200_000, 350_000, 84));

    let h = Harness::new(events, false, true);
    h.engine.set_overlap_behavior(OverlapBehavior::Hold);
    h.engine.request_play().recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
    h.wait_until_stopped();

    let evs = h.events();
    let z_events: Vec<bool> = evs.iter().filter(|e| e.key == key("z")).map(|e| e.up).collect();
    // Press C3 (down), release before C6 retrigger (up), press C6 (down), release (up).
    assert_eq!(z_events, vec![false, true, false, true]);
}

#[test]
fn staccato_cross_page_note_with_early_note_off_still_taps_and_releases() {
    let mut events = Vec::new();
    // Simultaneous F2 note (E4 = 64) and ultra-short 10ms F1 note (C2 = 36) whose NoteOff arrives before F1 settles.
    events.extend(note_pair(0, 100_000, 64));
    events.extend(note_pair(0, 10_000, 36));

    let h = Harness::new(events, false, true);
    h.engine.request_play().recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
    h.wait_until_stopped();

    let evs = h.events();
    let q_events: Vec<bool> = evs.iter().filter(|e| e.key == key("q")).map(|e| e.up).collect();
    assert_eq!(q_events, vec![false, true]);
}

#[test]
fn cycle_key_switches_pages_forward_and_wraps_during_playback() {
    let _serial = KEY_PAGE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let inst: InstrumentConfigJson = serde_json::from_str(
        r#"{
            "id": "paged-cycle-test",
            "name": "Paged Cycle Test",
            "defaultPage": 0,
            "pages": [
                { "id": "p1", "name": "Page 1", "slot": 0, "keys": [[60]] },
                { "id": "p2", "name": "Page 2", "slot": 1, "keys": [[65]] }
            ],
            "keyboardLayouts": ["paged_cycle_layout"]
        }"#,
    )
    .unwrap();
    let layout: KeyboardLayoutJson = serde_json::from_str(
        r#"{
            "id": "paged_cycle_layout",
            "name": "Cycle Layout",
            "keys": ["f"],
            "keyPages": {
                "mode": "relative",
                "cycleKey": "t",
                "wrap": true,
                "pageHoldMs": 20,
                "pageWaitMs": 25
            }
        }"#,
    )
    .unwrap();
    let mapping = NoteKeyMapping::new(KeyboardLayout::Diatonic21).with_key_pages(&inst, &layout);

    let mut events = Vec::new();
    events.extend(note_pair(0, 80_000, 60)); // Page 0: F
    events.extend(note_pair(200_000, 280_000, 65)); // Page 1: T then F
    events.extend(note_pair(420_000, 500_000, 60)); // Page 0: T (wraps) then F
    let song = build_song(events);

    let recorded = Arc::new(Mutex::new(Vec::new()));
    let page_states = Arc::new(Mutex::new(Vec::<KeyPageState>::new()));
    let states_cb = Arc::clone(&page_states);
    let engine = PlaybackEngine::new(Some(song), mapping, true, None, move |ev| {
        if let PlayerEvent::KeyPageChanged(state) = ev {
            states_cb.lock().unwrap().push(state);
        }
    });
    engine.set_keyboard_output(Some(Box::new(RecordingOutput {
        events: Arc::clone(&recorded),
    })));
    engine.set_note_timing(true, 50);
    engine.set_hold_delay_ms(15);
    engine.set_repress_gap_ms(15);

    engine
        .request_play()
        .recv_timeout(Duration::from_secs(2))
        .unwrap()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(6);
    while engine.get_status() == PlaybackStatus::Playing {
        assert!(Instant::now() < deadline, "timed out waiting for cycle playback");
        std::thread::sleep(Duration::from_millis(5));
    }

    let evs = recorded.lock().unwrap().clone();
    let presses: Vec<OutputKey> = evs.iter().filter(|e| !e.up).map(|e| e.key).collect();
    assert_eq!(presses, vec![key("f"), key("t"), key("f"), key("t"), key("f")]);

    for k in [key("f"), key("t")] {
        let downs = evs.iter().filter(|e| e.key == k && !e.up).count();
        let ups = evs.iter().filter(|e| e.key == k && e.up).count();
        assert_eq!(downs, ups, "unbalanced key events for {k:?}");
    }

    let pages: Vec<Option<usize>> = page_states.lock().unwrap().iter().map(|s| s.page).collect();
    assert!(pages.contains(&Some(0)));
    assert!(pages.contains(&Some(1)));
}
