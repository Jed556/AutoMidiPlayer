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
#[path = "key_pages_tests.rs"]
mod tests;
