//! Non-blocking keyboard-only page switching state machine.
use super::{
    config::{InstrumentPageJson, KeyPageMode, KeyPagesConfigJson},
    mapping::{parse_key_stroke, KeyStroke},
    simulator::KeyboardOutput,
};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyPageState {
    pub page: Option<usize>,
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedKeyPages {
    pub page_count: usize,
    pub default_page: usize,
    pub page_slots: Vec<usize>,
    pub mode: KeyPageMode,
    pub direct_keys: Vec<Option<KeyStroke>>,
    pub page_keys: Option<[KeyStroke; 2]>,
    pub cycle_key: Option<KeyStroke>,
    pub wrap: bool,
    pub page_hold_ms: u16,
    pub page_wait_ms: u16,
}

impl ResolvedKeyPages {
    pub fn from_config(
        pages: &[InstrumentPageJson],
        default_page: Option<usize>,
        config: &KeyPagesConfigJson,
    ) -> Option<Self> {
        if pages.is_empty() || !config.is_valid() {
            return None;
        }
        let page_slots: Vec<usize> = pages
            .iter()
            .enumerate()
            .map(|(index, page)| page.slot.unwrap_or(index))
            .collect();
        let parsed_direct: Vec<Option<KeyStroke>> = config
            .direct_keys
            .iter()
            .map(|binding| parse_key_stroke(binding))
            .collect();
        let direct_keys: Vec<Option<KeyStroke>> = page_slots
            .iter()
            .map(|&slot| parsed_direct.get(slot).copied().flatten())
            .collect();
        let page_keys = config.page_keys.as_ref().and_then(|pair| {
            Some([parse_key_stroke(&pair[0])?, parse_key_stroke(&pair[1])?])
        });
        let cycle_key = config.cycle_key.as_deref().and_then(parse_key_stroke);
        let page_count = pages.len();
        let default_page = default_page.filter(|&p| p < page_count).unwrap_or(0);
        Some(Self {
            page_count,
            default_page,
            page_slots,
            mode: config.mode,
            direct_keys,
            page_keys,
            cycle_key,
            wrap: config.wrap,
            page_hold_ms: config.page_hold_ms,
            page_wait_ms: config.page_wait_ms,
        })
    }

    pub fn uses_direct(&self, target: usize) -> bool {
        self.mode == KeyPageMode::Direct
            && self.direct_keys.get(target).copied().flatten().is_some()
    }

    pub fn relative_step(&self, current: usize, target: usize) -> Option<(isize, usize)> {
        if current >= self.page_count || target >= self.page_count {
            return None;
        }
        if current == target {
            return Some((0, 0));
        }
        if self.page_keys.is_some() {
            if !self.wrap {
                let delta = if target > current { 1 } else { -1 };
                return Some((delta, target.abs_diff(current)));
            }
            let forward = (target + self.page_count - current) % self.page_count;
            let backward = (current + self.page_count - target) % self.page_count;
            return if forward <= backward {
                Some((1, forward))
            } else {
                Some((-1, backward))
            };
        }
        if self.cycle_key.is_some() {
            let forward = (target + self.page_count - current) % self.page_count;
            return Some((1, forward));
        }
        None
    }

    pub fn transition_ms(&self, current: Option<usize>, target: usize, force_direct: bool) -> u64 {
        if target >= self.page_count {
            return 0;
        }
        if current == Some(target) && !force_direct {
            return 0;
        }
        let step_ms = u64::from(self.page_hold_ms) + u64::from(self.page_wait_ms);
        if self.uses_direct(target) {
            return step_ms;
        }
        let steps = current
            .and_then(|page| self.relative_step(page, target))
            .map(|(_, count)| count)
            .unwrap_or_else(|| self.page_count.saturating_sub(1));
        steps as u64 * step_ms
    }

    pub fn all_key_strokes(&self) -> impl Iterator<Item = KeyStroke> + '_ {
        self.direct_keys
            .iter()
            .flatten()
            .copied()
            .chain(self.page_keys.into_iter().flatten())
            .chain(self.cycle_key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    KeyDown,
    KeyUp,
    Wait,
}

struct Transition {
    config: ResolvedKeyPages,
    target_page: usize,
    force_direct: bool,
    stage: Stage,
    at: Instant,
    step_delta: isize,
}

pub(super) struct KeyPageOutput {
    transition: Option<Transition>,
    held_key: Option<KeyStroke>,
    page: Option<usize>,
}

impl Default for KeyPageOutput {
    fn default() -> Self {
        Self {
            transition: None,
            held_key: None,
            page: Some(0),
        }
    }
}

impl KeyPageOutput {
    pub fn state(&self) -> KeyPageState {
        KeyPageState {
            page: self.page,
            busy: self.is_active(),
            error: None,
        }
    }

    pub fn assume_page(&mut self, page: usize) {
        self.page = Some(page);
    }

    pub fn forget_page(&mut self) {
        self.page = None;
    }

    pub fn retire(&mut self) {
        self.transition = None;
        self.held_key = None;
    }

    pub fn is_active(&self) -> bool {
        self.transition.is_some() || self.held_key.is_some()
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.transition.as_ref().map(|t| t.at)
    }

    pub fn begin(
        &mut self,
        output: &mut dyn KeyboardOutput,
        config: &ResolvedKeyPages,
        target_page: usize,
        force_direct: bool,
        now: Instant,
    ) -> Result<(), String> {
        if self.is_active() {
            return Err("A keyboard page switch is already in progress.".into());
        }
        if target_page >= config.page_count {
            return Err("Requested keyboard page is unavailable.".into());
        }
        if self.page == Some(target_page) && !force_direct {
            return Ok(());
        }
        if !config.uses_direct(target_page)
            && self.page.is_none_or(|page| page >= config.page_count)
        {
            return Err("Set the current game page before resuming paged playback.".into());
        }
        self.transition = Some(Transition {
            config: config.clone(),
            target_page,
            force_direct,
            stage: Stage::KeyDown,
            at: now,
            step_delta: 0,
        });
        self.tick(output, now)
    }

    pub fn tick(&mut self, output: &mut dyn KeyboardOutput, now: Instant) -> Result<(), String> {
        loop {
            let Some(t) = self.transition.as_mut() else {
                return Ok(());
            };
            if now < t.at {
                return Ok(());
            }
            match t.stage {
                Stage::KeyDown => {
                    if !t.force_direct && self.page == Some(t.target_page) {
                        self.transition = None;
                        return Ok(());
                    }
                    let stroke = if t.config.uses_direct(t.target_page) {
                        t.step_delta = 0;
                        t.force_direct = false;
                        t.config.direct_keys[t.target_page]
                            .ok_or("Direct page key is unavailable.")?
                    } else {
                        let page = self
                            .page
                            .ok_or("The current game page is unknown.")?;
                        if page == t.target_page {
                            self.transition = None;
                            return Ok(());
                        }
                        let (delta, _) = t
                            .config
                            .relative_step(page, t.target_page)
                            .ok_or("Page key navigation is unavailable.")?;
                        let stroke = if let Some(keys) = t.config.page_keys {
                            keys[usize::from(delta > 0)]
                        } else {
                            t.config
                                .cycle_key
                                .ok_or("Page key navigation is unavailable.")?
                        };
                        t.step_delta = delta;
                        stroke
                    };
                    self.held_key = Some(stroke);
                    for (key, up) in stroke.press_events() {
                        output.key(key, up)?;
                    }
                    t.stage = Stage::KeyUp;
                    t.at = now + Duration::from_millis(u64::from(t.config.page_hold_ms));
                }
                Stage::KeyUp => {
                    if let Some(stroke) = self.held_key {
                        output.key(stroke.key, true)?;
                    }
                    self.held_key = None;
                    if t.step_delta == 0 {
                        self.page = Some(t.target_page);
                    } else {
                        let count = t.config.page_count as isize;
                        self.page = self
                            .page
                            .map(|p| (p as isize + t.step_delta).rem_euclid(count) as usize);
                    }
                    t.stage = Stage::Wait;
                    t.at = now + Duration::from_millis(u64::from(t.config.page_wait_ms));
                }
                Stage::Wait => {
                    if self.page == Some(t.target_page) {
                        self.transition = None;
                        return Ok(());
                    }
                    t.stage = Stage::KeyDown;
                }
            }
        }
    }

    pub fn cancel(&mut self, output: &mut dyn KeyboardOutput) -> Result<(), String> {
        let was_relative = self
            .transition
            .as_ref()
            .is_some_and(|t| t.step_delta != 0 || !t.config.uses_direct(t.target_page));
        self.transition = None;
        let mut error = None;
        if let Some(stroke) = self.held_key {
            if was_relative {
                self.page = None;
            }
            for key in [
                Some(stroke.key),
                stroke.shift.then_some(enigo::Key::Shift),
                stroke.control.then_some(enigo::Key::Control),
            ]
            .into_iter()
            .flatten()
            {
                if let Err(failure) = output.key(key, true) {
                    error = Some(failure);
                }
            }
            if error.is_none() {
                self.held_key = None;
            }
        }
        error.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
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
}
