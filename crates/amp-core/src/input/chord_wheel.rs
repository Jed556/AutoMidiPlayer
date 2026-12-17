//! Prepare selector/page changes ahead of the musical onset, without sleeping.
use super::{
    config::ChordWheelConfigJson,
    mapping::{parse_key_stroke, KeyStroke},
    simulator::KeyboardOutput,
};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelButton {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelBinding {
    Mouse(WheelButton),
    Key(KeyStroke),
}

/// Parse a strum binding: mouse buttons (`mouseLeft`/`mouseRight`, etc.) or any keyboard stroke.
pub fn parse_wheel_binding(binding: &str) -> Option<WheelBinding> {
    if binding == " " {
        return parse_key_stroke(binding).map(WheelBinding::Key);
    }
    let trimmed = binding.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "mouseleft" | "mouse_left" | "mouse-left" | "lmb" | "leftclick" | "left_click" => {
            Some(WheelBinding::Mouse(WheelButton::Left))
        }
        "mouseright" | "mouse_right" | "mouse-right" | "rmb" | "rightclick" | "right_click" => {
            Some(WheelBinding::Mouse(WheelButton::Right))
        }
        _ => parse_key_stroke(trimmed).map(WheelBinding::Key),
    }
}

#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum StrumDirection {
    #[default]
    Down,
    Up,
}

impl StrumDirection {
    pub fn button(self) -> WheelButton {
        match self {
            Self::Down => WheelButton::Right,
            Self::Up => WheelButton::Left,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
        }
    }
}

#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum GuitarTimbre {
    #[default]
    Clean,
    Distortion,
}

impl GuitarTimbre {
    pub fn from_gm_program(program: u8) -> Self {
        if matches!(program, 29 | 30) {
            Self::Distortion
        } else {
            Self::Clean
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Distortion => "distortion",
        }
    }
}

#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum GuitarTimbreMode {
    #[default]
    Auto,
    Clean,
    Distortion,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChordWheelState {
    pub page: Option<usize>,
    pub selected: Option<usize>,
    pub busy: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timbre: Option<GuitarTimbre>,
    pub timbre_mode: GuitarTimbreMode,
}

enum Stage {
    PageDown,
    PageUp,
    PageWait,
    Move,
    SelectDown,
    SelectUp,
    Ready,
    StrumUp,
}
struct Attack {
    owner: Option<usize>,
    config: ChordWheelConfigJson,
    processes: Vec<String>,
    target_page: usize,
    slot: Option<usize>,
    stage: Stage,
    at: Instant,
    page_delta: isize,
    expired: bool,
}

pub(super) enum WheelTarget {
    Page(usize),
    Selection { index: usize, owner: Option<usize> },
}

pub(super) struct ChordWheelOutput {
    attack: Option<Attack>,
    held: Option<WheelButton>,
    page_key: Option<KeyStroke>,
    page: Option<usize>,
    selected: Option<usize>,
    held_strings: Vec<KeyStroke>,
}

impl Default for ChordWheelOutput {
    fn default() -> Self {
        Self {
            attack: None,
            held: None,
            page_key: None,
            page: Some(0),
            selected: None,
            held_strings: Vec::new(),
        }
    }
}

/// Real-time input budget shared by the arrangement search and the transport.
pub(crate) fn wheel_transition_ms(
    config: &ChordWheelConfigJson,
    index: usize,
    current_page: Option<usize>,
    same_selector: bool,
    switch: bool,
    switch_timbre: bool,
) -> u64 {
    let timbre_ms = if switch_timbre {
        super::simulator::TIMBRE_HOLD_MS + super::simulator::TIMBRE_SETTLE_MS
    } else {
        0
    };
    if same_selector && !switch {
        // Prepare the new owner before entering the transport's final sub-ms wait.
        return if switch_timbre { timbre_ms + 20 } else { 2 };
    }
    let target = index / config.positions.len();
    let pages = current_page.filter(|&page| page < config.page_count && target < config.page_count)
        .map_or(config.page_count.saturating_sub(1), |page| {
            let distance = page.abs_diff(target);
            distance.min(config.page_count - distance)
        });
    let switch_ms = if switch { super::simulator::MODE_HOLD_MS + super::simulator::MODE_SETTLE_MS } else { 0 };
    let slack_ms = 45 + 20 * pages as u64 + 25 * u64::from(switch) + 20 * u64::from(switch_timbre);
    switch_ms + timbre_ms + pages as u64 * u64::from(config.page_hold_ms + config.page_wait_ms)
        + u64::from(config.move_delay_ms + config.select_hold_ms + config.after_select_ms) + slack_ms
}

impl ChordWheelOutput {
    pub fn state(&self) -> ChordWheelState {
        ChordWheelState {
            page: self.page,
            selected: self.selected,
            busy: self.is_active(),
            error: None,
            timbre: None,
            timbre_mode: GuitarTimbreMode::Auto,
        }
    }
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
    pub fn reconcile_in_flight(
        &mut self,
        target_page: usize,
        index: usize,
        owner: Option<usize>,
    ) -> bool {
        let Some(attack) = &mut self.attack else {
            return false;
        };
        let slot = index % attack.config.positions.len();
        if (attack.expired || attack.owner.is_none()) && !matches!(attack.stage, Stage::StrumUp) {
            if attack.target_page == target_page && attack.slot == Some(slot) {
                attack.owner = owner;
                attack.expired = false;
                return true;
            }
            if self.held.is_none() && self.page_key.is_none() && self.held_strings.is_empty() {
                self.attack = None;
            }
        }
        false
    }
    pub fn assume_page(&mut self, page: usize) {
        self.page = Some(page);
        self.selected = None;
    }
    pub fn forget_page(&mut self) {
        self.page = None;
        self.selected = None;
    }
    pub fn retire(&mut self) {
        self.attack = None;
        self.held = None;
        self.page_key = None;
        self.selected = None;
        self.held_strings.clear();
    }
    pub fn preparation_ms(&self, config: &ChordWheelConfigJson, index: usize) -> u64 {
        wheel_transition_ms(config, index, self.page, self.selected == Some(index), false, false)
    }
    pub fn prepare(
        &mut self,
        output: &mut dyn KeyboardOutput,
        config: &ChordWheelConfigJson,
        processes: &[String],
        target: WheelTarget,
        now: Instant,
    ) -> Result<(), String> {
        if self.is_active() {
            return Err("The chord wheel is busy.".into());
        }
        if config.page_count == 1 && self.page != Some(0) {
            self.assume_page(0);
        }
        if self.page.is_none_or(|page| page >= config.page_count) {
            return Err("Set the current game page before resuming chord playback.".into());
        }
        let (index, target_page, owner) = match target {
            WheelTarget::Page(page) => (None, page, None),
            WheelTarget::Selection { index, owner } => {
                (Some(index), index / config.positions.len(), owner)
            }
        };
        if target_page >= config.page_count {
            return Err("Chord wheel page is unavailable.".into());
        }
        if processes.is_empty() {
            return Err("The selected game has no process target for chord playback.".into());
        }
        output.wheel_move(processes, config.strum_position)?;
        let already_selected =
            index.is_some() && self.selected == index && self.page == Some(target_page);
        if !already_selected {
            self.selected = None;
        }
        self.attack = Some(Attack {
            owner,
            config: config.clone(),
            processes: processes.to_vec(),
            target_page,
            slot: index.map(|index| index % config.positions.len()),
            stage: if already_selected {
                Stage::Ready
            } else {
                Stage::PageDown
            },
            at: now,
            page_delta: 0,
            expired: false,
        });
        self.tick(output, now)
    }
    pub fn tick(&mut self, output: &mut dyn KeyboardOutput, now: Instant) -> Result<(), String> {
        let Some(attack) = &mut self.attack else {
            return Ok(());
        };
        if !output.wheel_focused() {
            return Err("The game lost focus; chord playback was paused.".into());
        }
        if now < attack.at {
            return Ok(());
        }
        // Holds and settle intervals are measured from actual dispatch.
        match attack.stage {
            Stage::PageDown | Stage::PageWait => {
                let page = self.page.ok_or("The current game page is unknown")?;
                if page == attack.target_page {
                    if attack.slot.is_none() {
                        self.attack = None;
                        return Ok(());
                    }
                    attack.stage = Stage::Move;
                } else {
                    let count = attack.config.page_count;
                    let forward = (attack.target_page + count - page) % count;
                    let backward = (page + count - attack.target_page) % count;
                    attack.page_delta = if forward <= backward { 1 } else { -1 };
                    let stroke = parse_key_stroke(
                        &attack.config.page_keys[usize::from(attack.page_delta > 0)],
                    )
                    .ok_or("Invalid chord page key")?;
                    self.page_key = Some(stroke);
                    for (key, up) in stroke.press_events() {
                        output.key(key, up)?;
                    }
                    attack.stage = Stage::PageUp;
                    attack.at = now + Duration::from_millis(attack.config.page_hold_ms.into());
                }
            }
            Stage::PageUp => {
                if let Some(stroke) = self.page_key {
                    output.key(stroke.key, true)?;
                }
                self.page_key = None;
                self.page = self.page.map(|page| {
                    (page as isize + attack.page_delta)
                        .rem_euclid(attack.config.page_count as isize) as usize
                });
                attack.stage = Stage::PageWait;
                attack.at = now + Duration::from_millis(attack.config.page_wait_ms.into());
            }
            Stage::Move => {
                output.wheel_move(
                    &attack.processes,
                    attack.config.positions[attack.slot.unwrap()],
                )?;
                attack.stage = Stage::SelectDown;
                attack.at = now + Duration::from_millis(attack.config.move_delay_ms.into());
            }
            Stage::SelectDown => {
                self.held = Some(WheelButton::Left);
                output.wheel_button(WheelButton::Left, false)?;
                attack.stage = Stage::SelectUp;
                attack.at = now + Duration::from_millis(attack.config.select_hold_ms.into());
            }
            Stage::SelectUp => {
                output.wheel_button(WheelButton::Left, true)?;
                self.held = None;
                self.selected = attack
                    .slot
                    .map(|slot| attack.target_page * attack.config.positions.len() + slot);
                attack.stage = Stage::Ready;
                attack.at = now + Duration::from_millis(attack.config.after_select_ms.into());
            }
            Stage::Ready if attack.expired || attack.owner.is_none() => self.attack = None,
            Stage::Ready => {}
            Stage::StrumUp => {
                if let Some(button) = self.held {
                    output.wheel_button(button, true)?;
                    self.held = None;
                }
                for stroke in &self.held_strings { output.key(stroke.key, true)?; }
                self.held_strings.clear();
                self.attack = None;
            }
        }
        Ok(())
    }
    pub fn ready(&self, owner: usize, now: Instant) -> bool {
        self.attack.as_ref().is_some_and(|attack| {
            !attack.expired && attack.owner == Some(owner) && matches!(attack.stage, Stage::Ready) && now >= attack.at
        })
    }
    /// Finish any in-flight physical key release but never play a missed attack late.
    pub fn expire(&mut self, owner: usize) {
        if let Some(attack) = self.attack.as_mut().filter(|a| a.owner == Some(owner)) {
            attack.expired = true;
        }
    }

    pub fn strum_direction(
        &mut self,
        output: &mut dyn KeyboardOutput,
        owner: usize,
        direction: StrumDirection,
        hold_ms: u64,
        now: Instant,
    ) -> Result<(), String> {
        if !self.ready(owner, now) {
            return Err("Chord selection could not finish before the next note. Reduce playback speed or mouse timing.".into());
        }
        let attack = self.attack.as_mut().unwrap();
        let binding = attack
            .config
            .strum_binding(direction)
            .ok_or_else(|| "Invalid strum button binding.".to_string())?;
        match binding {
            WheelBinding::Mouse(button) => {
                output.wheel_move(&attack.processes, attack.config.strum_position)?;
                self.held = Some(button);
                output.wheel_button(button, false)?;
            }
            WheelBinding::Key(stroke) => {
                if !output.wheel_focused() {
                    return Err("The game lost focus; chord playback was paused.".into());
                }
                self.held_strings.push(stroke);
                for (key, up) in stroke.press_events() {
                    output.key(key, up)?;
                }
            }
        }
        attack.stage = Stage::StrumUp;
        attack.at = now + Duration::from_millis(hold_ms.max(1));
        Ok(())
    }
    pub fn cancel(&mut self, output: &mut dyn KeyboardOutput) -> Result<(), String> {
        self.attack = None;
        self.selected = None;
        let mut error = None;
        if let Some(stroke) = self.page_key {
            self.page = None;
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
                self.page_key = None;
            }
        }
        if let Some(button) = self.held {
            match output.wheel_button(button, true) {
                Ok(()) => self.held = None,
                Err(failure) => error = Some(failure),
            }
        }
        self.held_strings.retain(|stroke| {
            let mut failed = false;
            for key in [
                Some(stroke.key),
                stroke.shift.then_some(enigo::Key::Shift),
                stroke.control.then_some(enigo::Key::Control),
            ].into_iter().flatten() {
                if let Err(failure) = output.key(key, true) {
                    error = Some(failure);
                    failed = true;
                }
            }
            failed
        });
        error.map_or(Ok(()), Err)
    }
    pub fn pluck(&mut self, output: &mut dyn KeyboardOutput, owner: usize,
        strokes: &[KeyStroke], hold_ms: u64, now: Instant) -> Result<(), String> {
        if !self.ready(owner, now) { return Err("Fret selection could not finish before the next note. Reduce playback speed or input timing.".into()); }
        if !output.wheel_focused() { return Err("The game lost focus; fret playback was paused.".into()); }
        for &stroke in strokes {
            self.held_strings.push(stroke);
            for (key, up) in stroke.press_events() { output.key(key, up)?; }
        }
        let attack = self.attack.as_mut().unwrap();
        attack.stage = Stage::StrumUp;
        attack.at = now + Duration::from_millis(hold_ms.max(1));
        Ok(())
    }
    pub fn is_active(&self) -> bool {
        self.attack.is_some() || self.held.is_some() || self.page_key.is_some() || !self.held_strings.is_empty()
    }
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let attack = self.attack.as_ref()?;
        match attack.stage {
            Stage::Ready if !attack.expired && attack.owner.is_some() && now >= attack.at => None,
            _ => Some(attack.at),
        }
    }
}

#[cfg(test)]
#[path = "chord_wheel_tests.rs"]
mod tests;
