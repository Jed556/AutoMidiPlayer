use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};
use enigo::Key;
use crate::midi::TimedNoteEvent;
use crate::input::KeyStroke;

/// Pair before playback so short notes can be classified at NoteOn, including after seeks.
pub fn note_durations(events: &[TimedNoteEvent]) -> Vec<Option<u64>> {
    let mut durations = vec![None; events.len()];
    let mut pending = HashMap::<(usize, u8, u8), VecDeque<usize>>::new();
    for (index, event) in events.iter().enumerate() {
        let notes = pending.entry((event.track_index, event.channel, event.note)).or_default();
        if event.is_note_on && event.velocity > 0 {
            notes.push_back(index);
        } else if let Some(start) = notes.pop_front() {
            durations[start] = Some(event.time_us.saturating_sub(events[start].time_us));
        }
    }
    durations
}

/// Source notes whose NoteOn was processed before a seek/resume boundary, but
/// whose matching NoteOff has not been processed. Preserve ownership even for
/// skipped taps so their future NoteOff cannot consume a newer note owner.
pub(super) fn pending_note_owners(events: &[TimedNoteEvent], end_index: usize) -> Vec<usize> {
    let mut pending = HashMap::<(usize, u8, u8), VecDeque<usize>>::new();
    for (index, event) in events[..end_index].iter().enumerate() {
        let owners = pending.entry((event.track_index, event.channel, event.note)).or_default();
        if event.is_note_on && event.velocity > 0 {
            owners.push_back(index);
        } else {
            owners.pop_front();
        }
    }
    let mut owners: Vec<_> = pending.into_values().flatten().collect();
    owners.sort_unstable();
    owners
}

pub(super) fn is_tap(hold_notes: bool, threshold_ms: u64, duration_us: Option<u64>, speed: f64) -> bool {
    // Use the same 200ms fallback as Studio for an unpaired MIDI NoteOn.
    // Classify using whole milliseconds after applying playback speed.
    let duration_ms = (duration_us.unwrap_or(200_000) as f64 / 1000.0 / speed).round();
    !hold_notes || duration_ms <= threshold_ms as f64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlapBehavior {
    Hold,
    Retrigger,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum KeyPressAction { Press, Retrigger, Deferred, Ignore }

impl Default for OverlapBehavior {
    fn default() -> Self { crate::settings::defaults::value("/overlapBehavior") }
}

fn default_repress_gap() -> Duration {
    Duration::from_millis(crate::settings::defaults::value("/repressGapMs"))
}

struct PendingPress {
    stroke: KeyStroke,
    at: Instant,
    owners: Vec<usize>,
}

struct HeldNote {
    deadline: Option<Instant>,
    page: Option<usize>,
}

/// Re-pressed keys retain every active note owner. A NoteOff or tap deadline
/// releases the physical key only after all owners finish; ignored overlaps
/// never acquire ownership.
pub(super) struct KeyReleases {
    pressed: HashMap<Key, HashMap<usize, HeldNote>>,
    pending: HashMap<Key, PendingPress>,
    repress_gap: Duration,
}

impl Default for KeyReleases {
    fn default() -> Self {
        Self { pressed: HashMap::new(), pending: HashMap::new(), repress_gap: default_repress_gap() }
    }
}

impl KeyReleases {
    pub fn set_repress_gap_ms(&mut self, ms: u64) {
        self.repress_gap = Duration::from_millis(ms.min(1000));
    }

    pub fn has_pending_presses(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Schedule physical output without sleeping the playback thread. The returned
    /// time is the scheduled press time, also used to start the new note's tap timer.
    pub fn begin_stroke(&mut self, stroke: KeyStroke, owner: usize, now: Instant,
        deadline: Option<Instant>, behavior: OverlapBehavior) -> (KeyPressAction, Instant) {
        self.begin_stroke_on_page(stroke, owner, now, deadline, behavior, None)
    }

    pub fn begin_stroke_on_page(&mut self, stroke: KeyStroke, owner: usize, now: Instant,
        deadline: Option<Instant>, behavior: OverlapBehavior, page: Option<usize>) -> (KeyPressAction, Instant) {
        let action = self.begin_press_on_page(stroke.key, owner, deadline, behavior, page);
        if action != KeyPressAction::Retrigger { return (action, now); }
        let already_pending = self.pending.contains_key(&stroke.key);
        let pending = self.pending.entry(stroke.key).or_insert(PendingPress {
            stroke, at: now + self.repress_gap, owners: Vec::new(),
        });
        // Simultaneous owners share one physical attack; later arrivals must not
        // keep postponing it. Use the latest stroke's modifiers for the attack.
        pending.stroke = stroke;
        if !pending.owners.contains(&owner) { pending.owners.push(owner); }
        let at = pending.at;
        if let Some(deadline) = deadline {
            self.retime(stroke.key, owner, at + deadline.saturating_duration_since(now));
        }
        (if already_pending { KeyPressAction::Deferred } else { action }, at)
    }

    pub fn take_presses(&mut self, now: Instant) -> Vec<(KeyStroke, Vec<usize>)> {
        let mut due = Vec::new();
        self.pending.retain(|key, press| {
            if press.at > now { return true; }
            // Even if the worker wakes late, a tap still gets its full hold time
            // after key-down. Older owners keep their original release times.
            if let Some(owners) = self.pressed.get_mut(key) {
                for owner in &press.owners {
                    if let Some(deadline) = owners.get_mut(owner).and_then(|note| note.deadline.as_mut()) {
                        *deadline += now.saturating_duration_since(press.at);
                    }
                }
                due.push((press.stroke, std::mem::take(&mut press.owners)));
            }
            false
        });
        due
    }

    pub fn begin_press_on_page(&mut self, key: Key, owner: usize, deadline: Option<Instant>, behavior: OverlapBehavior, page: Option<usize>) -> KeyPressAction {
        if behavior == OverlapBehavior::Hold {
            if let Some(owners) = self.pressed.get(&key) {
                // Cross-page key collisions share the same physical key for a different pitch;
                // release and re-press so the new page's note is never swallowed.
                let cross_page = page.is_some()
                    && owners.values().any(|note| note.page.is_some() && note.page != page);
                if !cross_page {
                    return KeyPressAction::Ignore;
                }
            }
        }
        if self.press_on_page(key, owner, deadline, page) { KeyPressAction::Retrigger } else { KeyPressAction::Press }
    }

    pub fn press(&mut self, key: Key, owner: usize, deadline: Option<Instant>) -> bool {
        self.press_on_page(key, owner, deadline, None)
    }

    pub fn press_on_page(&mut self, key: Key, owner: usize, deadline: Option<Instant>, page: Option<usize>) -> bool {
        let owners = self.pressed.entry(key).or_default();
        let was_pressed = !owners.is_empty();
        owners.insert(owner, HeldNote { deadline, page });
        was_pressed
    }

    pub fn note_off(&mut self, key: Key, owner: usize) -> bool {
        if !self.pressed.get(&key).and_then(|owners| owners.get(&owner)).is_some_and(|note| note.deadline.is_none()) { return false; }
        self.cancel_owner(key, owner)
    }

    /// Track muting cancels holds, taps and queued attacks for this owner only.
    /// Return true only when the physical key has no remaining owners.
    pub fn cancel_owner(&mut self, key: Key, owner: usize) -> bool {
        let Some(owners) = self.pressed.get_mut(&key) else { return false };
        if owners.remove(&owner).is_none() { return false; }
        if let Some(press) = self.pending.get_mut(&key) {
            press.owners.retain(|&pending_owner| pending_owner != owner);
        }
        if !owners.is_empty() { return false; }
        self.pressed.remove(&key);
        self.pending.remove(&key);
        true
    }

    pub fn retime(&mut self, key: Key, owner: usize, deadline: Instant) {
        if let Some(note) = self.pressed.get_mut(&key).and_then(|owners| owners.get_mut(&owner)) {
            note.deadline = Some(deadline);
        }
    }

    pub fn take_due(&mut self, now: Instant) -> Vec<Key> {
        let mut due = Vec::new();
        self.pressed.retain(|&key, owners| {
            owners.retain(|_, note| !note.deadline.is_some_and(|at| at <= now));
            if owners.is_empty() { due.push(key); }
            !owners.is_empty()
        });
        self.pending.retain(|key, _| self.pressed.contains_key(key));
        due
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.pressed.values().flat_map(|owners| owners.values().filter_map(|note| note.deadline))
            .chain(self.pending.values().map(|press| press.at)).min()
    }

    pub fn clear(&mut self) { self.pressed.clear(); self.pending.clear(); }
}

#[cfg(test)]
#[path = "note_timing_tests.rs"]
mod tests;
