//! Song-only note preparation. The source MIDI and its control events remain unchanged.
use std::collections::{HashMap, VecDeque};

use crate::{
    input::{
        mapping::{ChordBinding, ChordPad},
        GuitarTimbre,
    },
    midi::TimedNoteEvent,
};

#[path = "arrangement.rs"]
mod arrangement;
pub(super) use arrangement::{pad_voicing, plan_guitar, plan_pad_accompaniment, GuitarPlanStart};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteProcessingSettings {
    pub merge_notes: bool,
    pub merge_tolerance_ms: u64,
    pub chord_detection_milliseconds: u64,
}

impl Default for NoteProcessingSettings {
    fn default() -> Self {
        Self {
            merge_notes: crate::settings::defaults::value("/defaultMergeNotes"),
            merge_tolerance_ms: crate::settings::defaults::value("/defaultMergeToleranceMs"),
            chord_detection_milliseconds: crate::settings::defaults::value("/defaultChordDetectionMilliseconds"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ChordNote {
    pub chord_id: usize,
    pub binding: ChordBinding,
    /// Only the first NoteOn presses the pad. Every other member is suppressed.
    pub trigger: bool,
    pub timbre: Option<GuitarTimbre>,
    /// An exact MIDI chord uses the configured tap duration in game-timed previews.
    pub exact_match: bool,
}

/// Both sides of each pair use the same FIFO identity as the playback engine.
/// Unpaired MIDI events deliberately have no partner and are never removed.
fn partners(events: &[TimedNoteEvent]) -> Vec<Option<usize>> {
    let mut partners = vec![None; events.len()];
    let mut pending = HashMap::<(usize, u8, u8), VecDeque<usize>>::new();
    for (index, event) in events.iter().enumerate() {
        let pending = pending.entry((event.track_index, event.channel, event.note)).or_default();
        if event.is_note_on && event.velocity > 0 {
            pending.push_back(index);
        } else if let Some(start) = pending.pop_front() {
            partners[start] = Some(index);
            partners[index] = Some(start);
        }
    }
    partners
}

/// Merge complete, same-pitch notes within each original track and MIDI channel.
/// The first attack and furthest release survive; attack velocities are averaged
/// as in legacy. All surviving events retain their source order and timestamps.
pub(super) fn merge_notes(events: &[TimedNoteEvent], tolerance_ms: u64) -> Vec<TimedNoteEvent> {
    let partners = partners(events);
    let mut notes = HashMap::<(usize, u8, u8), Vec<(usize, usize)>>::new();
    for (index, event) in events.iter().enumerate() {
        if event.is_note_on && event.velocity > 0 {
            if let Some(end) = partners[index] {
                notes.entry((event.track_index, event.channel, event.note)).or_default().push((index, end));
            }
        }
    }
    let mut keep = vec![true; events.len()];
    let mut velocities = HashMap::new();
    let tolerance_us = tolerance_ms.saturating_mul(1000);
    for notes in notes.values() {
        let mut cursor = 0;
        while cursor < notes.len() {
            let (first, mut last) = notes[cursor];
            let mut velocity = u64::from(events[first].velocity);
            let mut count = 1;
            cursor += 1;
            while cursor < notes.len() {
                let (start, end) = notes[cursor];
                if events[start].time_us > events[last].time_us.saturating_add(tolerance_us) {
                    break;
                }
                keep[start] = false;
                velocity += u64::from(events[start].velocity);
                count += 1;
                if (events[end].time_us, end) >= (events[last].time_us, last) {
                    keep[last] = false;
                    last = end;
                } else {
                    keep[end] = false;
                }
                cursor += 1;
            }
            if count > 1 {
                velocities.insert(first, (velocity / count) as u8);
            }
        }
    }
    events.iter().enumerate().filter_map(|(index, event)| {
        if !keep[index] { return None; }
        let mut event = event.clone();
        if let Some(velocity) = velocities.get(&index) { event.velocity = *velocity; }
        Some(event)
    }).collect()
}

fn pitch_classes(notes: impl IntoIterator<Item = u8>) -> u16 {
    notes.into_iter().fold(0, |mask, pitch| mask | (1 << (pitch % 12)))
}

/// Plan pad replacement without modifying events used by the synthesizer or UI.
/// Chord membership spans enabled tracks, but only note starts within the first
/// member's tolerance form a group. Transposition/markers are evaluated at that
/// shared start time, matching legacy's chord-time interpretation.
pub(super) fn detect_chords<F, G>(
    events: &[TimedNoteEvent],
    pads: &[ChordPad],
    tolerance_ms: u64,
    enabled: F,
    transform: G,
) -> Vec<Option<ChordNote>>
where
    F: Fn(usize, &TimedNoteEvent) -> bool,
    G: Fn(u8, u64) -> Option<u8>,
{
    let mut result = vec![None; events.len()];
    if pads.is_empty() { return result; }
    let partners = partners(events);
    let candidates: Vec<_> = events.iter().enumerate().filter_map(|(index, event)| {
        (event.is_note_on && event.velocity > 0 && partners[index].is_some() && enabled(index, event))
            .then_some(index)
    }).collect();
    let pad_masks: Vec<_> = pads.iter().map(|pad| pitch_classes(pad.pitch_classes.iter().copied())).collect();
    let tolerance_us = tolerance_ms.saturating_mul(1000);
    let mut cursor = 0;
    let mut chord_id = 0;
    while cursor < candidates.len() {
        let first = cursor;
        let start_us = events[candidates[first]].time_us;
        cursor += 1;
        while cursor < candidates.len()
            && events[candidates[cursor]].time_us <= start_us.saturating_add(tolerance_us) {
            cursor += 1;
        }
        let members = &candidates[first..cursor];
        if members.len() < 2 { continue; }
        let Some(transformed) = members.iter().map(|index| transform(events[*index].note, start_us))
            .collect::<Option<Vec<_>>>() else { continue };
        // Octave folding can put an accompaniment voice below the source bass.
        // Keep the original voice ordering when choosing a slash chord.
        let bass = members.iter().zip(&transformed).min_by_key(|(index, _)| events[**index].note)
            .map(|(_, pitch)| pitch % 12);
        let mask = pitch_classes(transformed);
        let Some(pad) = pad_masks.iter().enumerate()
            .filter(|(index, pad_mask)| **pad_mask == mask && mask != 0
                && pads[*index].bass_pitch_class.is_none_or(|pitch| Some(pitch) == bass))
            .max_by_key(|(index, _)| (pads[*index].bass_pitch_class.is_some(), std::cmp::Reverse(*index)))
            .map(|(index, _)| index) else { continue };
        for (member, &index) in members.iter().enumerate() {
            let assignment = ChordNote { chord_id, binding: pads[pad].binding, trigger: member == 0, timbre: None, exact_match: true };
            result[index] = Some(assignment);
            result[partners[index].expect("Complete candidate note")] = Some(ChordNote { trigger: false, ..assignment });
        }
        chord_id += 1;
    }
    result
}

#[cfg(test)]
#[path = "note_processing_tests.rs"]
mod tests;
