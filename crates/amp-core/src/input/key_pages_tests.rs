use super::*;
use enigo::Key;

struct RecordingOutput {
    events: Vec<(Key, bool)>,
}

impl RecordingOutput {
    fn new() -> Self {
        Self { events: Vec::new() }
    }
}

impl KeyboardOutput for RecordingOutput {
    fn key(&mut self, key: Key, up: bool) -> Result<(), String> {
        self.events.push((key, up));
        Ok(())
    }
}

fn bpsr_pages(mode: KeyPageMode, wrap: bool) -> ResolvedKeyPages {
    let pages = vec![
        InstrumentPageJson { id: "f1".into(), name: "F1".into(), slot: Some(0), keys: vec![vec![Some(21)]] },
        InstrumentPageJson { id: "f2".into(), name: "F2".into(), slot: Some(1), keys: vec![vec![Some(48)]] },
        InstrumentPageJson { id: "f3".into(), name: "F3".into(), slot: Some(2), keys: vec![vec![Some(84)]] },
    ];
    let config = KeyPagesConfigJson {
        mode,
        direct_keys: vec!["F1".into(), "F2".into(), "F3".into()],
        page_keys: Some([",".into(), ".".into()]),
        cycle_key: None,
        wrap,
        page_hold_ms: 20,
        page_wait_ms: 25,
    };
    ResolvedKeyPages::from_config(&pages, Some(1), &config).unwrap()
}

fn key(binding: &str) -> Key {
    parse_key_stroke(binding).unwrap().key
}

#[test]
fn direct_mode_switches_and_recovers_from_unknown_page() {
    let cfg = bpsr_pages(KeyPageMode::Direct, false);
    let mut out = RecordingOutput::new();
    let mut pager = KeyPageOutput::default();
    pager.forget_page();
    let t0 = Instant::now();

    pager.begin(&mut out, &cfg, 2, false, t0).unwrap();
    assert_eq!(out.events, [(Key::F3, false)]);
    assert!(pager.is_active());

    pager.tick(&mut out, t0 + Duration::from_millis(19)).unwrap();
    assert_eq!(out.events.len(), 1);
    pager.tick(&mut out, t0 + Duration::from_millis(20)).unwrap();
    assert_eq!(out.events, [(Key::F3, false), (Key::F3, true)]);
    assert_eq!(pager.state().page, Some(2));
    assert!(pager.is_active(), "must still honor page_wait_ms settle");

    pager.tick(&mut out, t0 + Duration::from_millis(44)).unwrap();
    assert!(pager.is_active());
    pager.tick(&mut out, t0 + Duration::from_millis(45)).unwrap();
    assert!(!pager.is_active());
}

#[test]
fn forced_direct_sync_presses_key_even_when_already_on_target_page() {
    let cfg = bpsr_pages(KeyPageMode::Direct, false);
    let mut out = RecordingOutput::new();
    let mut pager = KeyPageOutput::default();
    pager.assume_page(1);
    let t0 = Instant::now();

    pager.begin(&mut out, &cfg, 1, true, t0).unwrap();
    pager.tick(&mut out, t0 + Duration::from_millis(20)).unwrap();
    pager.tick(&mut out, t0 + Duration::from_millis(45)).unwrap();
    assert_eq!(out.events, [(Key::F2, false), (Key::F2, true)]);
    assert_eq!(pager.state().page, Some(1));
    assert!(!pager.is_active());
}

#[test]
fn relative_clamped_mode_steps_twice_from_f1_to_f3() {
    let cfg = bpsr_pages(KeyPageMode::Relative, false);
    let mut out = RecordingOutput::new();
    let mut pager = KeyPageOutput::default();
    pager.assume_page(0);
    let t0 = Instant::now();

    assert_eq!(cfg.transition_ms(Some(0), 2, false), 90);
    pager.begin(&mut out, &cfg, 2, false, t0).unwrap();
    pager.tick(&mut out, t0 + Duration::from_millis(20)).unwrap();
    assert_eq!(pager.state().page, Some(1));
    pager.tick(&mut out, t0 + Duration::from_millis(45)).unwrap();
    pager.tick(&mut out, t0 + Duration::from_millis(65)).unwrap();
    assert_eq!(pager.state().page, Some(2));
    pager.tick(&mut out, t0 + Duration::from_millis(90)).unwrap();
    assert!(!pager.is_active());
    assert_eq!(
        out.events,
        [
            (key("."), false),
            (key("."), true),
            (key("."), false),
            (key("."), true),
        ]
    );
}

#[test]
fn relative_wrapped_mode_takes_shortest_path_and_cancel_releases_held_key() {
    let cfg = bpsr_pages(KeyPageMode::Relative, true);
    let mut out = RecordingOutput::new();
    let mut pager = KeyPageOutput::default();
    pager.assume_page(0);
    let t0 = Instant::now();

    assert_eq!(cfg.transition_ms(Some(0), 2, false), 45);
    pager.begin(&mut out, &cfg, 2, false, t0).unwrap();
    assert_eq!(out.events, [(key(","), false)]);
    pager.cancel(&mut out).unwrap();
    assert_eq!(out.events, [(key(","), false), (key(","), true)]);
    assert_eq!(pager.state().page, None);
    assert!(!pager.is_active());
}

#[test]
fn lv2_slots_align_direct_keys_to_page_slot() {
    let pages = vec![
        InstrumentPageJson { id: "f2".into(), name: "F2".into(), slot: Some(1), keys: vec![vec![Some(48)]] },
        InstrumentPageJson { id: "f3".into(), name: "F3".into(), slot: Some(2), keys: vec![vec![Some(84)]] },
    ];
    let config = KeyPagesConfigJson {
        mode: KeyPageMode::Direct,
        direct_keys: vec!["F1".into(), "F2".into(), "F3".into()],
        page_keys: Some([",".into(), ".".into()]),
        cycle_key: None,
        wrap: false,
        page_hold_ms: 20,
        page_wait_ms: 25,
    };
    let cfg = ResolvedKeyPages::from_config(&pages, Some(0), &config).unwrap();
    assert_eq!(cfg.direct_keys[0].unwrap().key, Key::F2);
    assert_eq!(cfg.direct_keys[1].unwrap().key, Key::F3);
    assert_eq!(cfg.default_page, 0);
}

#[test]
fn cycle_key_toggles_two_pages_and_wraps_forward_across_three_pages() {
    let two_pages = vec![
        InstrumentPageJson { id: "s1".into(), name: "Style 1".into(), slot: Some(0), keys: vec![vec![Some(60)]] },
        InstrumentPageJson { id: "s2".into(), name: "Style 2".into(), slot: Some(1), keys: vec![vec![Some(65)]] },
    ];
    let cycle_cfg = KeyPagesConfigJson {
        mode: KeyPageMode::Relative,
        direct_keys: Vec::new(),
        page_keys: None,
        cycle_key: Some("t".into()),
        wrap: true,
        page_hold_ms: 20,
        page_wait_ms: 25,
    };
    assert!(cycle_cfg.is_valid());
    let resolved_two = ResolvedKeyPages::from_config(&two_pages, Some(0), &cycle_cfg).unwrap();
    assert_eq!(resolved_two.relative_step(0, 1), Some((1, 1)));
    assert_eq!(resolved_two.relative_step(1, 0), Some((1, 1)));
    assert_eq!(resolved_two.all_key_strokes().collect::<Vec<_>>(), vec![parse_key_stroke("t").unwrap()]);

    let mut out = RecordingOutput::new();
    let mut pager = KeyPageOutput::default();
    pager.assume_page(0);
    let t0 = Instant::now();
    pager.begin(&mut out, &resolved_two, 1, false, t0).unwrap();
    pager.tick(&mut out, t0 + Duration::from_millis(20)).unwrap();
    pager.tick(&mut out, t0 + Duration::from_millis(45)).unwrap();
    assert_eq!(pager.state().page, Some(1));
    assert_eq!(out.events, [(key("t"), false), (key("t"), true)]);

    let t1 = t0 + Duration::from_millis(50);
    pager.begin(&mut out, &resolved_two, 0, false, t1).unwrap();
    pager.tick(&mut out, t1 + Duration::from_millis(20)).unwrap();
    pager.tick(&mut out, t1 + Duration::from_millis(45)).unwrap();
    assert_eq!(pager.state().page, Some(0));
    assert_eq!(out.events, [(key("t"), false), (key("t"), true), (key("t"), false), (key("t"), true)]);

    let three_pages = vec![
        InstrumentPageJson { id: "s1".into(), name: "Style 1".into(), slot: Some(0), keys: vec![vec![Some(60)]] },
        InstrumentPageJson { id: "s2".into(), name: "Style 2".into(), slot: Some(1), keys: vec![vec![Some(65)]] },
        InstrumentPageJson { id: "s3".into(), name: "Style 3".into(), slot: Some(2), keys: vec![vec![Some(70)]] },
    ];
    let resolved_three = ResolvedKeyPages::from_config(&three_pages, Some(0), &cycle_cfg).unwrap();
    assert_eq!(resolved_three.relative_step(0, 2), Some((1, 2)));
    assert_eq!(resolved_three.relative_step(2, 0), Some((1, 1)));
    assert_eq!(resolved_three.transition_ms(Some(0), 2, false), 90);
    assert_eq!(resolved_three.transition_ms(Some(2), 0, false), 45);

    let mut out3 = RecordingOutput::new();
    let mut pager3 = KeyPageOutput::default();
    pager3.assume_page(0);
    pager3.begin(&mut out3, &resolved_three, 2, false, t0).unwrap();
    pager3.tick(&mut out3, t0 + Duration::from_millis(20)).unwrap();
    pager3.tick(&mut out3, t0 + Duration::from_millis(45)).unwrap();
    pager3.tick(&mut out3, t0 + Duration::from_millis(65)).unwrap();
    pager3.tick(&mut out3, t0 + Duration::from_millis(90)).unwrap();
    assert_eq!(pager3.state().page, Some(2));
    assert_eq!(out3.events, [(key("t"), false), (key("t"), true), (key("t"), false), (key("t"), true)]);
}

#[test]
fn key_pages_validation_accepts_cycle_key_only_and_rejects_invalid_cycle_key() {
    let valid = KeyPagesConfigJson {
        mode: KeyPageMode::Relative,
        direct_keys: Vec::new(),
        page_keys: None,
        cycle_key: Some("t".into()),
        wrap: true,
        page_hold_ms: 20,
        page_wait_ms: 25,
    };
    assert!(valid.is_valid());

    let invalid = KeyPagesConfigJson {
        cycle_key: Some("NotARealKey".into()),
        ..valid.clone()
    };
    assert!(!invalid.is_valid());

    let empty = KeyPagesConfigJson {
        cycle_key: None,
        ..valid
    };
    assert!(!empty.is_valid());
}
