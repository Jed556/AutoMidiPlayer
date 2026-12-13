//! Arrangement of source attacks for layouts with chord pads or physical guitar strings.
use super::{detect_chords, partners, pitch_classes, ChordNote};
use crate::input::chord_wheel::{wheel_transition_ms, GuitarTimbre, GuitarTimbreMode, StrumDirection};
use crate::input::mapping::{ChordBinding, ChordPad, NoteKeyMapping};
use crate::midi::{ControlEventKind, ParsedMidi, TimedNoteEvent};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy)]
struct SourceNote {
    index: usize,
    off: usize,
    start: u64,
    end: u64,
    track_index: usize,
    original: u8,
    pitch: Option<u8>,
    timbre: GuitarTimbre,
}

fn source_notes(
    song: &ParsedMidi,
    enabled: &impl Fn(usize, &TimedNoteEvent) -> bool,
    transform: &impl Fn(u8, u64) -> Option<u8>,
) -> Vec<SourceNote> {
    let paired = partners(&song.events);
    let mut programs: Vec<(u64, u8, u8)> = song
        .control_events
        .iter()
        .filter_map(|event| match event.kind {
            ControlEventKind::ProgramChange { program } => {
                Some((event.time_us, event.channel, program))
            }
            _ => None,
        })
        .collect();
    programs.sort_by_key(|(time_us, _, _)| *time_us);
    let mut channel_programs = [0u8; 16];
    let mut ctrl_cursor = 0usize;

    song.events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| {
            while ctrl_cursor < programs.len() && programs[ctrl_cursor].0 <= event.time_us {
                let (_, ch, program) = programs[ctrl_cursor];
                if let Some(slot) = channel_programs.get_mut(ch as usize) {
                    *slot = program;
                }
                ctrl_cursor += 1;
            }
            if !event.is_note_on
                || event.velocity == 0
                || event.channel == 9
                || !enabled(index, event)
            {
                return None;
            }
            let off = paired[index]?;
            let program = channel_programs.get(event.channel as usize).copied().unwrap_or(0);
            Some(SourceNote {
                index,
                off,
                start: event.time_us,
                end: song.events[off].time_us,
                track_index: event.track_index,
                original: event.note,
                pitch: transform(event.note, event.time_us),
                timbre: GuitarTimbre::from_gm_program(program),
            })
        })
        .collect()
}

fn assign<'a>(
    notes: &mut [Option<ChordNote>],
    members: impl Iterator<Item = &'a SourceNote>,
    binding: ChordBinding,
    chord_id: usize,
    timbre: Option<GuitarTimbre>,
) {
    for (pos, note) in members.enumerate() {
        notes[note.index] = Some(ChordNote {
            binding,
            chord_id,
            trigger: pos == 0,
            timbre,
            exact_match: false,
        });
        notes[note.off] = Some(ChordNote {
            binding,
            chord_id,
            trigger: false,
            timbre,
            exact_match: false,
        });
    }
}

#[derive(Default)]
struct Beat {
    number: u64,
    attacks: Vec<SourceNote>,
    weight: [u64; 12],
    bass_weight: [u64; 12],
    present: u16,
    bass: u8,
    bass_line: Option<u8>,
    // Multiple resolved strums can share a beat. Their first and last pads
    // constrain the inferred harmony on either side independently.
    written: Option<(usize, usize)>,
}

// A short octave in the bass can mark the whole interval between bass
// attacks. Look ahead at most sixteen beats within this continuous phrase.
// An isolated octave gets four beats, a single held note its own duration.
fn follow_bass(song: &ParsedMidi, beats: &mut [Beat], tolerance_us: u64) {
    let ppqn = u64::from(song.ppqn.max(1));
    let shift = |note: &SourceNote| (note.pitch.unwrap() % 12 + 12 - note.original % 12) % 12;
    let mut active: Option<(SourceNote, u64)> = None;
    for i in 0..beats.len() {
        let (beat, following) = beats[i..].split_first_mut().unwrap();
        if beat.written.is_some() {
            active = None;
            continue;
        }
        let (position, &low) = beat
            .attacks
            .iter()
            .enumerate()
            .min_by_key(|(_, n)| n.original)
            .unwrap();
        active = active.filter(|(prev, until)| {
            beat.number < *until
                && low.original > prev.original.saturating_add(7)
                && shift(&low) == shift(prev)
        });
        let doubled = low.original < 48
            && beat.attacks.iter().any(|n| {
                n.original == low.original + 12 && n.start.abs_diff(low.start) <= tolerance_us
            });
        let release = song.tempo_map.us_to_tick(low.end);
        let held = release >= song.tempo_map.us_to_tick(low.start) + ppqn
            && (low.original < 48
                || beat
                    .attacks
                    .iter()
                    .any(|n| n.original.saturating_sub(low.original) >= 12));
        if doubled || (active.is_none() && held) {
            let mut until = (release + ppqn / 2) / ppqn;
            if doubled {
                let next_bass = following
                    .iter()
                    .take(16)
                    .find(|b| b.attacks.iter().any(|n| n.original <= low.original + 7));
                until = until.max(next_bass.map_or(beat.number + 4, |b| b.number));
            }
            active = Some((low, until));
            // A high pickup can precede the actual change in the same beat.
            // Strum on the bass unless that crowds the next attack.
            let min_gap = (song.tempo_map.tick_to_us((beat.number + 1) * ppqn)
                - song.tempo_map.tick_to_us(beat.number * ppqn))
                / 3;
            if following
                .first()
                .is_none_or(|next| next.attacks[0].start >= low.start + min_gap)
            {
                beat.attacks.swap(0, position);
            }
        }
        beat.bass_line = active.map(|(note, _)| note.pitch.unwrap() % 12);
    }
}

// Sweep releases as well as attacks so a sustained bass influences subsequent
// occupied beats. No empty beat or note-on is manufactured in a long rest.
fn weigh_beats(song: &ParsedMidi, beats: &mut [Beat], source: &[SourceNote]) {
    let mut edges = Vec::with_capacity(source.len() * 2);
    for note in source {
        if let Some(pitch) = note.pitch {
            if note.end > note.start {
                edges.push((note.start, true, note.original, pitch));
                edges.push((note.end, false, note.original, pitch));
            }
        }
    }
    edges.sort_unstable();
    let mut sounding = BTreeMap::<(u8, u8), u64>::new();
    let mut classes = [0u64; 12];
    let mut distinct = 0;
    let mut cursor = 0;
    for beat in beats {
        let ppqn = u64::from(song.ppqn.max(1));
        let from = song.tempo_map.tick_to_us(beat.number * ppqn);
        let until = song.tempo_map.tick_to_us((beat.number + 1) * ppqn);
        let mut at = from;
        loop {
            let next = edges.get(cursor).map_or(until, |edge| edge.0.min(until));
            if next > at {
                // Doubling the melody across octaves or tracks doesn't make it
                // more reliable than the other voices.
                for (weight, voices) in beat.weight.iter_mut().zip(classes) {
                    if voices > 0 {
                        *weight += next - at;
                    }
                }
                // Count a separate lower voice, or a bass line below C3.
                // Use the original register even when the key has shifted.
                if let Some(((_, bass), _)) = sounding
                    .first_key_value()
                    .filter(|((original, _), _)| distinct > 1 || *original < 48)
                {
                    beat.bass_weight[usize::from(bass % 12)] += next - at;
                }
                at = next;
            }
            if next >= until {
                break;
            }
            let (_, on, original, pitch) = edges[cursor];
            let class = &mut classes[usize::from(pitch % 12)];
            if on {
                *sounding.entry((original, pitch)).or_default() += 1;
                if *class == 0 {
                    distinct += 1;
                }
                *class += 1;
            } else {
                let count = sounding
                    .get_mut(&(original, pitch))
                    .expect("paired arrangement release");
                *count -= 1;
                if *count == 0 {
                    sounding.remove(&(original, pitch));
                }
                *class -= 1;
                if *class == 0 {
                    distinct -= 1;
                }
            }
            cursor += 1;
        }
        normalize_beat(beat, (until - from).max(1), &song.events);
    }
}

// A whole beat is worth 100 points at any tempo. Give short but clearly
// articulated notes some weight, once per pitch class.
fn normalize_beat(beat: &mut Beat, duration: u64, events: &[TimedNoteEvent]) {
    let mut accents = [0; 12];
    for note in &beat.attacks {
        let pc = usize::from(note.pitch.unwrap() % 12);
        accents[pc] = accents[pc].max(events[note.index].velocity);
    }
    for (pc, velocity) in accents.into_iter().enumerate() {
        beat.weight[pc] = beat.weight[pc] * 100 / duration + u64::from(velocity).div_ceil(2);
        beat.bass_weight[pc] = beat.bass_weight[pc] * 100 / duration;
    }
    beat.present = pitch_classes((0..12).filter(|&pc| beat.weight[usize::from(pc)] > 0));
    beat.bass = (0..12)
        .filter(|&pc| beat.bass_weight[pc] > 0)
        .max_by_key(|&pc| beat.bass_weight[pc])
        .map(|pc| pc as u8)
        .unwrap_or_else(|| {
            let lowest = beat.attacks.iter().min_by_key(|n| n.original).unwrap();
            lowest.pitch.unwrap() % 12
        });
    // A detached and a legato version of the same tune should imply similar
    // harmony. Keep a lone melody tone below the cost of two pad changes.
    if beat.present.count_ones() == 1 {
        let pc = beat.present.trailing_zeros() as usize;
        beat.weight[pc] = 65 + beat.weight[pc].min(100) / 4;
        if beat.bass_weight[pc] > 0 {
            beat.bass_weight[pc] = beat.weight[pc];
        }
    }
}

fn coverage(weights: &[u64; 12], mask: u16) -> u64 {
    weights
        .iter()
        .enumerate()
        .filter(|(pc, _)| mask & (1 << pc) != 0)
        .map(|(_, weight)| weight)
        .sum()
}

fn root_class(mask: u16) -> Option<u8> {
    (0..12u8).find(|&root| {
        let has = |interval: u8| mask & (1 << ((root + interval) % 12)) != 0;
        has(0) && has(7) && (has(3) || has(4) || mask.count_ones() == 2)
    })
}

// A pad has one fixed voicing, independent of the source note. Put major
// and minor triads in first inversion. Their roots form the top line, with
// B on the G7 pad completing the seven distinct pitches of the default row.
fn pad_top(mask: u16, root: Option<u8>) -> u8 {
    if let Some(root) = root.filter(|_| mask.count_ones() == 3) {
        return root;
    }
    (0..12).rev().find(|pc| mask & (1 << pc) != 0).unwrap_or(11)
}

pub(in crate::player) fn pad_voicing(classes: &[u8]) -> Vec<u8> {
    let mask = pitch_classes(classes.iter().copied());
    let top = pad_top(mask, root_class(mask));
    let mut pitches: Vec<_> = classes
        .iter()
        .map(|&pc| if pc > top { 48 + pc } else { 60 + pc })
        .collect();
    pitches.sort_unstable();
    pitches
}

fn nearest_pad_tone(mask: u16, pitch: u8) -> u8 {
    (pitch.saturating_sub(6)..=pitch.saturating_add(6))
        .filter(|n| mask & (1 << (n % 12)) != 0)
        .min_by_key(|n| n.abs_diff(pitch))
        .unwrap_or(pitch)
}

struct Harmony {
    mask: u16,
    root: Option<u8>,
    required_bass: Option<u8>,
}

impl Harmony {
    fn score(&self, beat: &Beat, phrase_edge: bool, available: u16, roots: u16) -> Option<i64> {
        if self.required_bass.is_some_and(|pc| pc != beat.bass) {
            return None;
        }
        // If every pitch is outside the palette, proximity breaks ties but
        // cannot outweigh the harmony on either side of a chromatic passing note.
        if beat.bass_line.is_none() && beat.present & available == 0 {
            let anchor = beat.attacks[0].pitch.unwrap() % 12;
            let distance = (0..12)
                .filter(|pc| self.mask & (1 << pc) != 0)
                .map(|pc| anchor.abs_diff(pc))
                .map(|d| d.min(12 - d))
                .min()?;
            return Some(-i64::from(distance));
        }
        let tones = coverage(&beat.weight, self.mask);
        let low = coverage(&beat.bass_weight, self.mask);
        let root = self.root.map_or(0, |pc| {
            let pc = usize::from(pc);
            let anchor = phrase_edge && beat.present == 1 << pc;
            beat.weight[pc] / 10 + beat.bass_weight[pc] * 3 / 4 + u64::from(anchor) * 30
        });
        // Reward a complete broken chord enough to follow a one-beat change.
        // Larger pads (e.g. G7 vs G) should earn their extra tones.
        let complete = if self.mask & beat.present == self.mask {
            60
        } else {
            0
        };
        let extra = i64::from(self.mask.count_ones().saturating_sub(3)) * 35;
        let fit = (tones + low / 3 + root) as i64 + complete - extra;
        let Some(bass) = beat.bass_line else {
            return Some(fit);
        };
        // A clear bass root is stronger evidence than two repeating upper
        // notes. When unavailable, prefer pads sharing its third and fifth,
        // or a nearby root that still fits the upper voice.
        let bonus = if roots & (1 << bass) != 0 {
            i64::from(self.root == Some(bass)) * 200
        } else {
            let has = |interval: u8| self.mask & (1 << ((bass + interval) % 12)) != 0;
            let near = self
                .root
                .is_some_and(|pc| matches!(pc.abs_diff(bass), 1 | 11));
            i64::from(near) * 120
                + i64::from(has(0)) * 100
                + i64::from(has(3) || has(4)) * 100
                + i64::from(has(7)) * 100
        };
        Some(fit / 2 + bonus)
    }
}

// Plan a whole run of occupied beats. A brief passing note rarely warrants
// changing pads twice, while a new bass or a full arpeggio can do so easily.
// Keep the ordinary change cost for passing notes, but let a new bass
// start a fresh harmony without having to overcome that penalty.
fn harmonize(beats: &[Beat], palette: &[Harmony]) -> Vec<Option<usize>> {
    let change_cost = |i: usize| match beats.get(i) {
        Some(b) if i > 0 && b.bass_line.is_some() && b.bass_line != beats[i - 1].bass_line => 0,
        _ => 55,
    };
    let available = palette.iter().fold(0, |mask, pad| mask | pad.mask);
    let roots = pitch_classes(palette.iter().filter_map(|pad| pad.root));
    let mut scores = vec![None; palette.len()];
    let mut choices = Vec::with_capacity(beats.len());
    for (i, beat) in beats.iter().enumerate().rev() {
        if let Some((first, last)) = beat.written {
            scores.fill(None);
            scores[first] = Some(0);
            choices.push((Some(last), Vec::new()));
            continue;
        }
        let phrase_edge = i == 0 || i + 1 == beats.len();
        let change = scores
            .iter()
            .flatten()
            .max()
            .map_or(0, |best| best - change_cost(i + 1));
        for (pad, score) in palette.iter().zip(&mut scores) {
            let future = score.unwrap_or(change).max(change);
            *score = pad
                .score(beat, phrase_edge, available, roots)
                .map(|fit| fit + future);
        }
        // Prefer the earlier layout slot on an exact tie. Remember which
        // incoming pads can carry on instead of switching to the best one.
        let best = scores
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(index, score)| score.map(|value| (index, value)))
            .max_by_key(|&(_, value)| value);
        if let Some((index, top)) = best {
            let stay = scores
                .iter()
                .map(|s| s.is_some_and(|v| v >= top - change_cost(i)))
                .collect();
            choices.push((Some(index), stay));
        } else {
            choices.push((None, Vec::new()));
        }
    }

    let mut previous = None;
    choices
        .into_iter()
        .rev()
        .map(|(best, stay)| {
            previous = previous.filter(|&i| stay.get(i) == Some(&true)).or(best);
            previous
        })
        .collect()
}

const QUICK_RUN_US: u64 = 180_000;

// MIDI quarter notes can be unrelated to the player's pulse, especially in
// live recordings. Look for distinct attacks above the same bass. Fast rolls
// and block chords still use the beat's single accompaniment strum.
fn melody_attacks(section: &[(&Beat, Option<usize>)], tolerance_us: u64) -> Option<Vec<LeadStrum>> {
    if section.len() < 2 {
        return None;
    }
    let bass = section[0].0.bass_line?;
    let mut groups = Vec::<LeadStrum>::new();
    for (i, (beat, _)) in section.iter().enumerate() {
        // follow_bass may have moved the bass to the front of the beat.
        let mut attacks = beat.attacks.clone();
        attacks.sort_unstable_by_key(|note| note.index);
        for note in attacks {
            let pitch = note.pitch.unwrap();
            if let Some(group) = groups.last_mut() {
                let gap = note.start - group.notes[0].start;
                if gap <= tolerance_us {
                    group.lead = group.lead.max(pitch);
                    group.notes.push(note);
                    continue;
                }
                if gap < QUICK_RUN_US {
                    return None;
                }
            }
            groups.push(LeadStrum {
                beat: i,
                notes: vec![note],
                lead: pitch,
                bass,
            });
        }
    }
    if groups.len() < 4 {
        return None;
    }
    let pitches = pitch_classes(groups.iter().map(|g| g.lead));
    let single = groups
        .iter()
        .filter(|g| pitch_classes(g.notes.iter().filter_map(|n| n.pitch)).count_ones() == 1)
        .count();
    (single * 3 >= groups.len() && pitches.count_ones() >= 3).then_some(groups)
}

// A separate high voice can have a different rhythm from an alternating
// octave bass. Never replace an explicitly written strum or combine tracks
// that occupy the same register.
fn upper_track(beat: &Beat) -> Option<usize> {
    if beat.written.is_some() {
        return None;
    }
    let low = beat.attacks.iter().min_by_key(|n| n.original)?;
    let high = beat
        .attacks
        .iter()
        .filter(|n| n.track_index != low.track_index)
        .max_by_key(|n| n.original)?;
    beat.attacks
        .iter()
        .filter(|n| n.track_index == high.track_index)
        .all(|n| n.original - low.original >= 12)
        .then_some(high.track_index)
}

// A short upper attack answered by a lone note can be the entire phrase.
// Require a release in the upper voice, even if another tone stays held.
// A rolling chord or a fresh bass attack is not evidence of a reply.
fn has_melodic_reply(beat: &Beat, track: usize, tolerance_us: u64) -> bool {
    let start = beat.attacks[0].start;
    let split = beat
        .attacks
        .partition_point(|n| n.start - start <= tolerance_us);
    let (attack, rest) = beat.attacks.split_at(split);
    let [reply] = rest else { return false };
    reply.track_index == track
        && attack
            .iter()
            .any(|n| n.track_index == track && n.end <= reply.start)
}

struct LeadStrum {
    beat: usize,
    notes: Vec<SourceNote>,
    lead: u8,
    bass: u8,
}

impl LeadStrum {
    fn has_bass_attack(&self) -> bool {
        let low = self.notes.iter().min_by_key(|n| n.original).unwrap();
        low.pitch.unwrap() % 12 == self.bass
            && (low.original < 48 || self.notes.iter().any(|n| n.original - low.original >= 12))
    }
}

// A melody note anywhere inside a chord can be inaudible as a change of
// pitch. Score the movement of the fixed top voice across the whole line.
// The same path selects physical game keys and complete preview chords.
fn match_upper_line(line: &[LeadStrum], palette: &[Harmony], backing: Option<usize>) -> Vec<usize> {
    let candidates: Vec<_> = palette
        .iter()
        .enumerate()
        .filter_map(|(slot, pad)| {
            if pad.required_bass.is_some() {
                return None;
            }
            Some((slot, pad.root?, pad_top(pad.mask, pad.root)))
        })
        .collect();
    if let Some(slot) = backing {
        if !candidates.iter().any(|c| c.0 == slot) {
            return vec![slot; line.len()];
        }
    }
    if line.is_empty() || candidates.is_empty() {
        return Vec::new();
    }

    let gap = |a: u8, b: u8| {
        let d = a.abs_diff(b);
        i64::from(d.min(12 - d))
    };
    // A wide arpeggio can have several different peaks separated by the
    // same low note. Give each pitch a consistent place in the row even
    // when a different bass chord interrupts the pattern. As with steps
    // below, measure the compressed line in half-semitones.
    let low = line.iter().map(|s| s.lead).min().unwrap();
    let high = line.iter().map(|s| s.lead).max().unwrap();
    let span = high - low;
    let floor = (low % 12).min(11u8.saturating_sub(span / 2));
    let mut history = Vec::with_capacity(line.len());
    let mut previous = Vec::<i64>::new();
    let mut last = line[0].lead;
    for strum in line {
        // An arpeggio interleaved with its bass can span several octaves.
        // Pin the bass attacks and fit the intervening leaps into the pad row.
        // A high pickup can precede the bass within the same MIDI beat.
        let anchor = backing.filter(|_| strum.has_bass_attack());
        let step = i32::from(strum.lead) - i32::from(last);
        let wanted = if backing.is_some() { step } else { 2 * step };
        let target = 60 + strum.lead % 12;
        let height = (backing.is_some() && span >= 12).then_some(2 * floor + (strum.lead - low));
        let mut back = Vec::with_capacity(candidates.len());
        let mut current = Vec::with_capacity(candidates.len());
        for &(slot, root, top) in &candidates {
            if anchor.is_some_and(|fixed| fixed != slot) {
                current.push(i64::MAX / 2);
                back.push(0);
                continue;
            }
            let mask = palette[slot].mask;
            let tone = nearest_pad_tone(mask, target);
            let fit = 12 * i64::from(tone.abs_diff(target))
                + 2 * gap(root, strum.bass)
                + 2 * gap(top, strum.lead % 12)
                + height.map_or(0, |h| 6 * i64::from((2 * top).abs_diff(h)))
                + 14 * i64::from(mask.count_ones().saturating_sub(3));
            let (cost, pred) = previous
                .iter()
                .enumerate()
                .map(|(k, &cost)| {
                    let movement = 2 * (i32::from(top) - i32::from(candidates[k].2));
                    // Prefer a smaller step to flattening or reversing the line.
                    let turn = if movement.signum() == wanted.signum() {
                        0
                    } else if wanted == 0 || movement == 0 {
                        48
                    } else {
                        80
                    };
                    (cost + 4 * i64::from(movement.abs_diff(wanted)) + turn, k)
                })
                .min()
                .unwrap_or_default();
            current.push(cost + fit);
            back.push(pred);
        }
        history.push(back);
        previous = current;
        last = strum.lead;
    }
    let mut best = (0..previous.len()).min_by_key(|&i| previous[i]).unwrap();
    let mut slots = vec![0; line.len()];
    for i in (0..line.len()).rev() {
        slots[i] = candidates[best].0;
        best = history[i][best];
    }
    slots
}

fn plan_separate_tracks(
    beats: &mut [Beat],
    pads: &[ChordPad],
    palette: &[Harmony],
    tolerance_us: u64,
    result: &mut [Option<ChordNote>],
    id: &mut usize,
) {
    let mut tracks: Vec<_> = beats.iter().map(upper_track).collect();
    let replies: Vec<_> = beats
        .iter()
        .zip(&tracks)
        .map(|(beat, track)| track.is_some_and(|t| has_melodic_reply(beat, t, tolerance_us)))
        .collect();
    // A bass rest need not interrupt a melody that continues on both sides.
    for i in 1..tracks.len().saturating_sub(1) {
        if let Some(track) = tracks[i - 1] {
            if tracks[i + 1] == Some(track)
                && beats[i].written.is_none()
                && beats[i].attacks.iter().all(|n| n.track_index == track)
            {
                tracks[i] = Some(track);
            }
        }
    }
    // Include a lone pickup or final note on the neighboring beat. Only
    // extend from the original pair so we don't propagate across rests.
    for (i, beat) in beats.iter().enumerate() {
        let [note] = beat.attacks.as_slice() else {
            continue;
        };
        let adjacent_reply = |j: usize| replies[j] && tracks[j] == Some(note.track_index);
        if beat.written.is_none()
            && ((i > 0 && adjacent_reply(i - 1)) || (i + 1 < beats.len() && adjacent_reply(i + 1)))
        {
            tracks[i] = Some(note.track_index);
        }
    }
    let mut start = 0;
    for run in tracks.chunk_by(|a, b| a == b) {
        let answered = &replies[start..start + run.len()];
        let (section, following) = beats[start..].split_at_mut(run.len());
        start += run.len();
        let Some(track) = run[0] else { continue };
        if section.len() == 1 {
            // Leave a longer line over sustained bass intact for melody_attacks.
            let continues = following.first().is_some_and(|beat| {
                beat.written.is_none() && beat.attacks.iter().all(|n| n.track_index == track)
            });
            if !answered[0] || continues {
                continue;
            }
        }
        let mut line = Vec::<LeadStrum>::new();
        let mut bass = section[0].bass;
        for (i, beat) in section.iter().enumerate() {
            if let Some(low) = beat
                .attacks
                .iter()
                .filter(|n| n.track_index != track)
                .min_by_key(|n| n.original)
            {
                bass = low.pitch.unwrap() % 12;
            }
            for &note in beat.attacks.iter().filter(|n| n.track_index == track) {
                let pitch = note.pitch.unwrap();
                if let Some(last) = line.last_mut() {
                    let gap = note.start - last.notes[0].start;
                    let articulated = (answered[i] || answered[last.beat])
                        && last.notes.iter().any(|n| n.end <= note.start);
                    if gap <= tolerance_us || (gap < QUICK_RUN_US && !articulated) {
                        // One pad for a doubled melody or a quick roll.
                        last.lead = last.lead.max(pitch);
                        last.notes.push(note);
                        continue;
                    }
                }
                line.push(LeadStrum {
                    beat: i,
                    notes: vec![note],
                    lead: pitch,
                    bass,
                });
            }
        }
        if line.len() < 2 {
            continue;
        }
        let slots = match_upper_line(&line, palette, None);
        if slots.is_empty() {
            continue;
        }
        for (strum, slot) in line.iter().zip(slots) {
            // The upper voice owns the strum and its release. The bass
            // contributes harmony without tapping between melody notes.
            assign(result, strum.notes.iter(), pads[slot].binding, *id, None);
            section[strum.beat].written.get_or_insert((slot, slot)).1 = slot;
            *id += 1;
        }
        // A roll across a beat boundary can consume every upper note on
        // the following beat. Do not add a second strum for the bass alone.
        for i in 1..section.len() {
            if section[i].written.is_none() {
                section[i].written = section[i - 1].written.map(|(_, slot)| (slot, slot));
            }
        }
    }
}

pub(in crate::player) fn plan_pad_accompaniment(
    song: &ParsedMidi,
    pads: &[ChordPad],
    tolerance_ms: u64,
    enabled: impl Fn(usize, &TimedNoteEvent) -> bool,
    transform: impl Fn(u8, u64) -> Option<u8>,
) -> Vec<Option<ChordNote>> {
    let mut result = detect_chords(
        &song.events,
        pads,
        tolerance_ms,
        |index, event| event.channel != 9 && enabled(index, event),
        &transform,
    );
    if pads.is_empty() {
        return result;
    }
    let source = source_notes(song, &enabled, &transform);
    let mut beats = Vec::<Beat>::new();
    let ppqn = u64::from(song.ppqn.max(1));
    let tolerance_us = tolerance_ms.saturating_mul(1000);
    for note in &source {
        if note.pitch.is_none() || result[note.index].is_some_and(|chord| !chord.trigger) {
            continue;
        }
        let number = song.tempo_map.us_to_tick(note.start) / ppqn;
        // A rolled attack can start just before a beat boundary. Keep its
        // original onset and count it once against the arriving harmony.
        if let Some(beat) = beats
            .last_mut()
            .filter(|b| b.number + 1 == number && note.start - b.attacks[0].start <= tolerance_us)
        {
            let beat_us = song.tempo_map.tick_to_us((number + 1) * ppqn)
                - song.tempo_map.tick_to_us(number * ppqn);
            if note.start - beat.attacks[0].start <= beat_us / 4 {
                beat.number = number;
            }
        }
        if beats.last().is_none_or(|beat| beat.number != number) {
            beats.push(Beat {
                number,
                ..Beat::default()
            });
        }
        let beat = beats.last_mut().unwrap();
        if let Some(exact) = result[note.index] {
            let index = pads
                .iter()
                .position(|p| p.binding == exact.binding)
                .unwrap();
            beat.written.get_or_insert((index, index)).1 = index;
        }
        beat.attacks.push(*note);
    }
    weigh_beats(song, &mut beats, &source);
    let palette: Vec<_> = pads
        .iter()
        .map(|pad| {
            let mask = pitch_classes(pad.pitch_classes.iter().copied());
            Harmony {
                mask,
                root: root_class(mask),
                required_bass: pad.bass_pitch_class,
            }
        })
        .collect();
    let mut id = result
        .iter()
        .flatten()
        .map(|note| note.chord_id + 1)
        .max()
        .unwrap_or(0);
    for phrase in beats.chunk_by_mut(|a, b| a.number + 1 == b.number) {
        plan_separate_tracks(phrase, pads, &palette, tolerance_us, &mut result, &mut id);
        follow_bass(song, phrase, tolerance_us);
        let planned: Vec<_> = phrase.iter().zip(harmonize(phrase, &palette)).collect();
        for section in planned.chunk_by(|(a, x), (b, y)| {
            a.written.is_none() && b.written.is_none() && a.bass_line == b.bass_line && x == y
        }) {
            let (first, Some(index)) = section[0] else {
                continue;
            };
            if first.written.is_some() {
                continue;
            }
            if let Some(groups) = melody_attacks(section, tolerance_us) {
                let slots = match_upper_line(&groups, &palette, Some(index));
                for (group, slot) in groups.iter().zip(slots) {
                    assign(
                        &mut result,
                        group.notes.iter(),
                        pads[slot].binding,
                        id,
                        None,
                    );
                    id += 1;
                }
                continue;
            }
            for (beat, _) in section {
                assign(
                    &mut result,
                    beat.attacks.iter(),
                    pads[index].binding,
                    id,
                    None,
                );
                id += 1;
            }
        }
    }
    result
}

#[derive(Clone, Copy)]
pub(in crate::player) struct GuitarPlanStart {
    pub from_index: usize,
    pub initial_fret_mode: bool,
    pub initial_timbre: GuitarTimbre,
    pub timbre_mode: GuitarTimbreMode,
    pub has_timbre_key: bool,
    pub initial_chord_page: usize,
    pub initial_fret_page: usize,
    pub speed: f64,
    pub hold_ms: u64,
}

pub(in crate::player) struct GuitarPlanResult {
    pub notes: Vec<Option<ChordNote>>,
    pub omitted_melody: usize,
    pub omitted_accompaniment: usize,
}

#[derive(Clone, Copy)]
struct Choice {
    binding: ChordBinding,
    // Exact voiced pitches (or source pitches matched via octave shift), including unisons.
    pitches: u128,
    kept: usize,
    missed_bass: u64,
    octave_shifts: u64,
    mark_miss: u64,
}

struct Onset<'a> {
    at: u64,
    timbre: GuitarTimbre,
    notes: &'a [SourceNote],
    choices: Vec<Choice>,
}

fn note_name_pc(raw: &str) -> Option<(u8, usize)> {
    let bytes = raw.as_bytes();
    let base = match *bytes.first()? {
        b'C' | b'c' => 0i32,
        b'D' | b'd' => 2,
        b'E' | b'e' => 4,
        b'F' | b'f' => 5,
        b'G' | b'g' => 7,
        b'A' | b'a' => 9,
        b'B' | b'b' => 11,
        _ => return None,
    };
    let (acc, used) = match bytes.get(1) {
        Some(b'#') => (1, 2),
        Some(b'b') => (-1, 2),
        _ => (0, 1),
    };
    Some(((base + acc).rem_euclid(12) as u8, used))
}

#[derive(Clone, PartialEq, Eq)]
struct CanonicalChord {
    root_pc: u8,
    quality: String,
    bass_pc: Option<u8>,
}

fn parse_canonical_chord(name: &str, transpose: i32) -> Option<CanonicalChord> {
    let clean = name.trim().replace('♯', "#").replace('♭', "b");
    let (base_part, bass_part) = match clean.split_once('/') {
        Some((l, r)) => (l.trim(), Some(r.trim())),
        None => (clean.as_str(), None),
    };
    let (root_pc, used) = note_name_pc(base_part)?;
    let quality = base_part[used..]
        .trim()
        .to_ascii_lowercase()
        .replace("maj", "M")
        .replace("min", "m");
    let bass_pc = bass_part
        .and_then(note_name_pc)
        .map(|(pc, _)| ((i32::from(pc) + transpose).rem_euclid(12)) as u8);
    Some(CanonicalChord {
        root_pc: ((i32::from(root_pc) + transpose).rem_euclid(12)) as u8,
        quality,
        bass_pc,
    })
}

fn chord_mark_penalty(
    mark_slots: &[usize],
    choice_binding: ChordBinding,
    choice_slot: usize,
) -> u64 {
    if mark_slots.is_empty() {
        return 0;
    }
    match choice_binding {
        ChordBinding::Wheel(_)
        | ChordBinding::WheelUp(_)
        | ChordBinding::Pluck { .. } => {
            if mark_slots.contains(&choice_slot) {
                0
            } else {
                2
            }
        }
        ChordBinding::FretStrum { .. } | ChordBinding::Frets { .. } => 2,
        ChordBinding::Key(_) => 0,
    }
}

fn strum_binding(fret: bool, slot: usize, direction: StrumDirection) -> ChordBinding {
    if fret {
        ChordBinding::FretStrum { slot, direction }
    } else {
        match direction {
            StrumDirection::Down => ChordBinding::Wheel(slot),
            StrumDirection::Up => ChordBinding::WheelUp(slot),
        }
    }
}

fn infer_midi_strum_direction(notes: &[SourceNote]) -> StrumDirection {
    let mut buckets: Vec<(u64, u64, u64)> = Vec::new();
    for note in notes {
        if let Some(last) = buckets.last_mut().filter(|b| b.0 == note.start) {
            last.1 += u64::from(note.original);
            last.2 += 1;
        } else {
            buckets.push((note.start, u64::from(note.original), 1));
        }
    }
    if buckets.len() < 2 {
        return StrumDirection::Down;
    }
    let descending = buckets
        .windows(2)
        .all(|w| w[0].1 * w[1].2 >= w[1].1 * w[0].2);
    let first = buckets[0];
    let last = *buckets.last().unwrap();
    if descending && first.1 * last.2 > last.1 * first.2 {
        StrumDirection::Up
    } else {
        StrumDirection::Down
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OnsetGroup {
    Exact(usize),
    FretStrum(usize),
}

fn detect_fret_strums(
    source: &[SourceNote],
    exact: &[Option<ChordNote>],
    fret_voicings: &[Vec<u8>],
    tolerance_ms: u64,
) -> HashMap<usize, usize> {
    let mut groups = HashMap::new();
    if tolerance_ms == 0 || fret_voicings.is_empty() || source.is_empty() {
        return groups;
    }
    let tolerance_us = tolerance_ms.saturating_mul(1000);
    let mut cursor = 0usize;
    let mut group_id = 0usize;
    while cursor < source.len() {
        if exact[source[cursor].index].is_some() || source[cursor].pitch.is_none() {
            cursor += 1;
            continue;
        }
        let start_us = source[cursor].start;
        let mut end = cursor + 1;
        while end < source.len()
            && source[end].start <= start_us.saturating_add(tolerance_us)
            && exact[source[end].index].is_none()
            && source[end].pitch.is_some()
        {
            end += 1;
        }
        let window = &source[cursor..end];
        if window.len() >= 6 {
            let mut pitches: Vec<u8> = window.iter().filter_map(|n| n.pitch).collect();
            pitches.sort_unstable();
            pitches.dedup();
            if fret_voicings.iter().any(|voicing| *voicing == pitches) {
                for note in window {
                    groups.insert(note.index, group_id);
                }
                group_id += 1;
                cursor = end;
                continue;
            }
        }
        cursor += 1;
    }
    groups
}

fn sweep_choice(
    strings: &[Option<u8>],
    notes: &[SourceNote],
    lead: u8,
    fret: bool,
    slot: usize,
    direction: StrumDirection,
    approximate: bool,
    mark_slots: &[usize],
) -> Option<Choice> {
    let sounding: Vec<u8> = strings.iter().flatten().copied().collect();
    if sounding.is_empty() {
        return None;
    }
    let mut wanted: Vec<u8> = notes.iter().filter_map(|n| n.pitch).collect();
    if wanted.len() < 2 {
        return None;
    }
    wanted.sort_unstable();
    wanted.dedup();
    let mut sounding_sorted = sounding.clone();
    sounding_sorted.sort_unstable();
    sounding_sorted.dedup();

    let exact_match = sounding_sorted == wanted;
    if !exact_match {
        let wanted_min = wanted[0];
        let wanted_max = *wanted.last().unwrap();
        let sounding_min = sounding_sorted[0];
        let sounding_max = *sounding_sorted.last().unwrap();
        let approx_ok = approximate
            && sounding_sorted.contains(&lead)
            && sounding_min == wanted_min
            && sounding_max == wanted_max
            && pitch_classes(sounding_sorted.iter().copied())
                == pitch_classes(wanted.iter().copied());
        if !approx_ok {
            return None;
        }
    }

    let kept_mask = pitch_bits(&sounding_sorted);
    let kept = notes
        .iter()
        .filter(|n| n.pitch.is_some_and(|p| kept_mask & (1u128 << p) != 0))
        .count();
    let wanted_bass = wanted[0];
    let missed_bass = u64::from(notes.len() >= 3 && (kept_mask & (1u128 << wanted_bass)) == 0);
    let binding = strum_binding(fret, slot, direction);
    Some(Choice {
        binding,
        pitches: u128::MAX,
        kept,
        missed_bass,
        octave_shifts: 0,
        mark_miss: chord_mark_penalty(mark_slots, binding, slot),
    })
}

fn pitch_bits(pitches: &[u8]) -> u128 {
    pitches
        .iter()
        .fold(0u128, |mask, &p| mask | (1u128 << p))
}

fn choose_strings(
    strings: &[Option<u8>],
    pitches: &[SourceNote],
    lead: u8,
    slot: usize,
    fret: bool,
    allow_octaves: bool,
    mark_slots: &[usize],
) -> Option<Choice> {
    if !strings.contains(&Some(lead)) {
        return None;
    }
    let bass = pitches.iter().filter_map(|n| n.pitch).min();
    let mut ordered: Vec<&SourceNote> = pitches.iter().collect();
    ordered.sort_by_key(|note| {
        let p = note.pitch.unwrap_or(0);
        (
            std::cmp::Reverse(note.pitch == Some(lead)),
            std::cmp::Reverse(bass.is_some() && note.pitch == bass),
            std::cmp::Reverse(p),
        )
    });

    let mut voiced = 0u128;
    let mut selected = 0u8;
    let mut kept = 0usize;
    let mut octave_shifts = 0u64;

    for note in ordered {
        let Some(pitch) = note.pitch else { continue };
        if voiced & (1u128 << pitch) != 0 {
            kept += 1;
            continue;
        }
        if let Some(string) = strings
            .iter()
            .enumerate()
            .find_map(|(s, &value)| ((selected & (1 << s) == 0) && value == Some(pitch)).then_some(s))
        {
            voiced |= 1u128 << pitch;
            selected |= 1 << string;
            kept += 1;
        } else if allow_octaves {
            if let Some(string) = strings.iter().enumerate().find_map(|(s, &value)| {
                let cand = value?;
                ((selected & (1 << s) == 0) && cand <= lead && cand.abs_diff(pitch) == 12)
                    .then_some(s)
            }) {
                voiced |= 1u128 << pitch;
                selected |= 1 << string;
                kept += 1;
                octave_shifts += 1;
            }
        }
    }

    let missed_bass = u64::from(
        allow_octaves
            && pitches.len() >= 3
            && bass.is_some_and(|b| voiced & (1u128 << b) == 0),
    );
    let binding = if fret {
        ChordBinding::Frets {
            slot,
            strings: selected,
        }
    } else {
        ChordBinding::Pluck {
            slot,
            strings: selected,
        }
    };
    Some(Choice {
        binding,
        pitches: voiced,
        kept,
        missed_bass,
        octave_shifts,
        mark_miss: chord_mark_penalty(mark_slots, binding, slot),
    })
}

fn selector(binding: ChordBinding) -> (bool, usize) {
    match binding {
        ChordBinding::Wheel(slot)
        | ChordBinding::WheelUp(slot)
        | ChordBinding::Pluck { slot, .. } => (false, slot),
        ChordBinding::FretStrum { slot, .. } | ChordBinding::Frets { slot, .. } => (true, slot),
        ChordBinding::Key(_) => unreachable!("guitar wheel action"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Position {
    fret: bool,
    timbre: GuitarTimbre,
    pages: [usize; 2],
    selected: Option<usize>,
    last_at: Option<u64>,
}

// Bounded lookahead keeps long songs linear in length. Each route shares its
// prefix by index; physical state includes the inactive wheel's remembered page.
#[derive(Clone, Copy)]
struct Route {
    position: Position,
    // missed melody, missed backing (bass-weighted for GP), octave shifts, missed written strums, timbre mismatch, physical movement + hint penalty
    loss: [u64; 6],
    parent: usize,
    choice: Option<usize>,
    timbre: Option<GuitarTimbre>,
}

fn moved(
    mapping: &NoteKeyMapping,
    start: GuitarPlanStart,
    at: u64,
    pos: Position,
    binding: ChordBinding,
    target_timbre: GuitarTimbre,
) -> Option<(Position, u64)> {
    let (fret, slot) = selector(binding);
    let wheel = mapping.wheel_for_mode(fret)?;
    let page = slot / wheel.positions.len();
    let old = pos.pages[usize::from(fret)];
    if old >= wheel.page_count || page >= wheel.page_count {
        return None;
    }
    let distance = old.abs_diff(page);
    let moves = distance.min(wheel.page_count - distance) as u64;
    let switch = pos.fret != fret;
    let switch_timbre = start.has_timbre_key && pos.timbre != target_timbre;
    let select = switch || pos.selected != Some(slot);
    let needed_ms = start.hold_ms + wheel_transition_ms(wheel, slot, Some(old), !select, switch, switch_timbre);
    if pos.last_at.is_some_and(|last| {
        ((at.saturating_sub(last) as f64) / start.speed) < (needed_ms * 1000) as f64
    }) {
        return None;
    }
    let mut pages = pos.pages;
    pages[usize::from(fret)] = page;
    Some((
        Position {
            fret,
            timbre: target_timbre,
            selected: Some(slot),
            pages,
            last_at: Some(at),
        },
        8 * u64::from(switch) + 4 * u64::from(switch_timbre) + 2 * moves + u64::from(select),
    ))
}

const LOOKAHEAD: usize = 24;
const BEAM: usize = 24;

fn route_phrase(
    mapping: &NoteKeyMapping,
    start: GuitarPlanStart,
    position: Position,
    phrase: &[Onset<'_>],
    commit: usize,
    is_guitar_pro: bool,
) -> (Position, Vec<(Option<usize>, Option<GuitarTimbre>)>) {
    let mut layers = vec![vec![Route {
        position,
        loss: [0; 6],
        parent: 0,
        choice: None,
        timbre: None,
    }]];
    for onset in phrase {
        let mut best = HashMap::<Position, Route>::new();
        let written_strum = onset
            .choices
            .iter()
            .any(|option| option.binding.is_wheel_strum());
        let desired_timbre = match start.timbre_mode {
            GuitarTimbreMode::Auto => onset.timbre,
            GuitarTimbreMode::Clean => GuitarTimbre::Clean,
            GuitarTimbreMode::Distortion => GuitarTimbre::Distortion,
        };
        let mut insert = |route: Route| {
            let entry = best.entry(route.position).or_insert(route);
            if route.loss < entry.loss {
                *entry = route;
            }
        };
        for (parent, route) in layers.last().unwrap().iter().enumerate() {
            let mut missed = route.loss;
            missed[0] += 1;
            let omitted_backing = (onset.notes.len() - 1) as u64;
            missed[1] += if is_guitar_pro {
                omitted_backing * 10 + 20 * u64::from(onset.notes.len() >= 3)
            } else {
                omitted_backing
            };
            insert(Route {
                position: route.position,
                loss: missed,
                parent,
                choice: None,
                timbre: None,
            });
            let timbre_candidates: [Option<GuitarTimbre>; 2] = if !start.has_timbre_key {
                [Some(route.position.timbre), None]
            } else if start.timbre_mode == GuitarTimbreMode::Auto && route.position.timbre != desired_timbre {
                [Some(desired_timbre), Some(route.position.timbre)]
            } else {
                [Some(desired_timbre), None]
            };
            for (i, option) in onset.choices.iter().enumerate() {
                for target_timbre in timbre_candidates.into_iter().flatten() {
                    let Some((position, cost)) =
                        moved(mapping, start, onset.at, route.position, option.binding, target_timbre)
                    else {
                        continue;
                    };
                    let mut loss = route.loss;
                    let backing_omits = (onset.notes.len().saturating_sub(option.kept)) as u64;
                    loss[1] += if is_guitar_pro {
                        backing_omits * 10 + option.missed_bass * 20
                    } else {
                        backing_omits
                    };
                    loss[2] += option.octave_shifts;
                    loss[3] += u64::from(written_strum && !option.binding.is_wheel_strum());
                    loss[4] += u64::from(start.has_timbre_key && target_timbre != desired_timbre);
                    loss[5] += cost + option.mark_miss;
                    insert(Route {
                        position,
                        loss,
                        parent,
                        choice: Some(i),
                        timbre: start.has_timbre_key.then_some(target_timbre),
                    });
                }
            }
        }
        let mut routes: Vec<_> = best.into_values().collect();
        let rank = |r: &Route| (r.loss, r.parent, r.choice, r.timbre, r.position);
        if routes.len() > BEAM {
            routes.select_nth_unstable_by_key(BEAM, rank);
            routes.truncate(BEAM);
        }
        routes.sort_unstable_by_key(rank);
        layers.push(routes);
    }
    let mut next = 0;
    let mut committed = position;
    let mut selected = Vec::with_capacity(phrase.len());
    for depth in (1..layers.len()).rev() {
        let route = layers[depth][next];
        if depth == commit {
            committed = route.position;
        }
        if depth <= commit {
            selected.push((route.choice, route.timbre));
        }
        next = route.parent;
    }
    selected.reverse();
    (committed, selected)
}

pub(in crate::player) fn plan_guitar(
    song: &ParsedMidi,
    mapping: &NoteKeyMapping,
    start: GuitarPlanStart,
    tolerance_ms: u64,
    enabled: impl Fn(usize, &TimedNoteEvent) -> bool,
    transform: impl Fn(u8, u64) -> Option<u8>,
    key_offset_at: impl Fn(u64) -> i8,
) -> GuitarPlanResult {
    let source = source_notes(song, &enabled, &transform);
    let pads = mapping.chord_pads();
    let exact = detect_chords(
        &song.events,
        pads,
        tolerance_ms,
        |index, event| event.channel != 9 && enabled(index, event),
        &transform,
    );
    let mut positions = Vec::<(bool, usize, Vec<Option<u8>>)>::new();
    let mut fret_voicings = Vec::<Vec<u8>>::new();
    let string_count = mapping
        .frets()
        .map_or(0, |frets| frets.string_strokes.len());
    for pad in pads {
        if let ChordBinding::Wheel(slot) = pad.binding {
            let pitches = mapping
                .string_pitches(slot)
                .iter()
                .take(string_count)
                .copied()
                .collect();
            positions.push((false, slot, pitches));
        }
    }
    if mapping.is_mixed() || pads.is_empty() {
        if let (Some(frets), Some(wheel)) = (mapping.frets(), mapping.wheel_for_mode(true)) {
            let slots = wheel.positions.len();
            for fret in 0..=frets.fret_count {
                let slot = if fret == 0 {
                    usize::from(frets.fret_count).div_ceil(slots) * slots
                } else {
                    usize::from(fret - 1)
                };
                if slot / slots < wheel.page_count {
                    let fret_pitches: Vec<Option<u8>> = frets
                        .tuning
                        .iter()
                        .map(|open| open.checked_add(fret))
                        .collect();
                    if frets.tuning.len() == 6 {
                        let mut sorted: Vec<u8> = fret_pitches.iter().flatten().copied().collect();
                        if sorted.len() == 6 {
                            sorted.sort_unstable();
                            sorted.dedup();
                            if sorted.len() == 6 {
                                fret_voicings.push(sorted);
                            }
                        }
                    }
                    positions.push((true, slot, fret_pitches));
                }
            }
        }
    }
    let fret_groups = detect_fret_strums(&source, &exact, &fret_voicings, tolerance_ms);
    let gp_meta = song.guitar_pro.as_ref();
    let is_guitar_pro = gp_meta.is_some();
    let accessible_pad_chords: Vec<(usize, CanonicalChord)> = pads
        .iter()
        .filter_map(|pad| {
            let ChordBinding::Wheel(slot) = pad.binding else {
                return None;
            };
            let name = mapping.chord_name(slot)?;
            let parsed = parse_canonical_chord(name, 0)?;
            Some((slot, parsed))
        })
        .collect();

    let mut result = GuitarPlanResult {
        notes: vec![None; song.events.len()],
        omitted_melody: 0,
        omitted_accompaniment: 0,
    };
    let mut position = Position {
        fret: start.initial_fret_mode,
        timbre: start.initial_timbre,
        pages: [start.initial_chord_page, start.initial_fret_page],
        selected: None,
        last_at: None,
    };
    let group_of = |note: &SourceNote| {
        exact[note.index]
            .map(|c| OnsetGroup::Exact(c.chord_id))
            .or_else(|| fret_groups.get(&note.index).copied().map(OnsetGroup::FretStrum))
    };
    // Plan past the commit point, so an attack just before a buffer boundary
    // still anticipates the next page, timbre, or mode switch.
    let mut onsets = source
        .chunk_by(|a, b| match (group_of(a), group_of(b)) {
            (Some(a), Some(b)) => a == b,
            (None, None) => a.start == b.start,
            _ => false,
        })
        .skip_while(|notes| notes[0].index < start.from_index)
        .map(|notes| {
            let at = notes[0].start;
            let lead_note = notes.iter().max_by_key(|note| note.original);
            let lead = lead_note.and_then(|note| note.pitch);
            let timbre = lead_note.map_or(notes[0].timbre, |note| note.timbre);

            let gp_brush = gp_meta.and_then(|meta| {
                meta.brushes.iter().find_map(|brush| {
                    (brush.time_us == at
                        && notes.iter().any(|n| n.track_index == brush.track_index))
                    .then_some(brush.direction)
                })
            });

            let mark_slots: Vec<usize> = gp_meta
                .and_then(|meta| {
                    let pos = meta.chord_marks.partition_point(|m| m.time_us <= at);
                    meta.chord_marks[..pos]
                        .iter()
                        .rev()
                        .find(|m| notes.iter().any(|n| n.track_index == m.track_index))
                })
                .and_then(|mark| {
                    let shift = i32::from(key_offset_at(at)) + mark.capo;
                    parse_canonical_chord(&mark.name, shift)
                })
                .map(|target| {
                    accessible_pad_chords
                        .iter()
                        .filter_map(|(slot, cand)| (*cand == target).then_some(*slot))
                        .collect()
                })
                .unwrap_or_default();

            let mut choices = Vec::new();
            let mut seen_strum_slots: Vec<usize> = Vec::new();
            if let Some(chord) = exact[notes[0].index] {
                let (dir, slot) = match chord.binding {
                    ChordBinding::Wheel(slot) => (
                        gp_brush.unwrap_or_else(|| infer_midi_strum_direction(notes)),
                        slot,
                    ),
                    ChordBinding::WheelUp(slot) => (StrumDirection::Up, slot),
                    other => {
                        choices.push(Choice {
                            binding: other,
                            kept: notes.len(),
                            pitches: u128::MAX,
                            missed_bass: 0,
                            octave_shifts: 0,
                            mark_miss: 0,
                        });
                        return Onset {
                            at,
                            timbre,
                            notes,
                            choices,
                        };
                    }
                };
                // Avoid full-strumming chords with unknown/anomalous strings (e.g. NTE Bm string 2)
                // when brushed Guitar Pro voicings can pluck/fret around them cleanly.
                let skip_anomalous_strum = is_guitar_pro
                    && gp_brush.is_some()
                    && mapping.frets().is_some()
                    && mapping.chord_has_unknown_string(slot);
                if !skip_anomalous_strum {
                    let binding = strum_binding(false, slot, dir);
                    seen_strum_slots.push(slot);
                    choices.push(Choice {
                        binding,
                        kept: notes.len(),
                        pitches: u128::MAX,
                        missed_bass: 0,
                        octave_shifts: 0,
                        mark_miss: chord_mark_penalty(&mark_slots, binding, slot),
                    });
                }
            }

            if let (Some(direction), Some(lead_pitch)) = (gp_brush, lead) {
                for (fret, slot, pitches) in &positions {
                    if (!*fret && mapping.chord_has_unknown_string(*slot))
                        || (!*fret && seen_strum_slots.contains(slot))
                    {
                        continue;
                    }
                    if let Some(choice) = sweep_choice(
                        pitches,
                        notes,
                        lead_pitch,
                        *fret,
                        *slot,
                        direction,
                        true,
                        &mark_slots,
                    ) {
                        if !*fret {
                            seen_strum_slots.push(*slot);
                        }
                        choices.push(choice);
                    }
                }
            } else if let Some(lead_pitch) = lead {
                let direction = infer_midi_strum_direction(notes);
                for (fret, slot, pitches) in &positions {
                    if !*fret {
                        continue;
                    }
                    if let Some(choice) = sweep_choice(
                        pitches,
                        notes,
                        lead_pitch,
                        true,
                        *slot,
                        direction,
                        false,
                        &mark_slots,
                    ) {
                        choices.push(choice);
                    }
                }
            }

            // A strum may combine staggered attacks inside the detection tolerance.
            // Plucking that whole set at once would move the later notes off time.
            if choices.is_empty()
                || ((mapping.is_mixed() || gp_brush.is_some() || fret_groups.contains_key(&notes[0].index))
                    && notes.last().unwrap().start == at)
            {
                if let Some(lead) = lead {
                    choices.extend(positions.iter().filter_map(|(fret, slot, pitches)| {
                        choose_strings(
                            pitches,
                            notes,
                            lead,
                            *slot,
                            *fret,
                            is_guitar_pro,
                            &mark_slots,
                        )
                    }));
                }
            }
            Onset { at, timbre, notes, choices }
        });
    let mut phrase = Vec::with_capacity(LOOKAHEAD);
    loop {
        phrase.extend(onsets.by_ref().take(LOOKAHEAD - phrase.len()));
        if phrase.is_empty() {
            break;
        }
        let commit = if phrase.len() < LOOKAHEAD {
            phrase.len()
        } else {
            LOOKAHEAD / 2
        };
        let (last, choices) = route_phrase(
            mapping,
            start,
            position,
            &phrase,
            commit,
            is_guitar_pro,
        );
        position = last;
        for (onset, (choice, chosen_timbre)) in phrase.drain(..commit).zip(choices) {
            if let Some(i) = choice {
                let option = onset.choices[i];
                let members = onset.notes.iter().filter(|n| {
                    option.binding.is_wheel_strum()
                        || n.pitch
                            .is_some_and(|pitch| option.pitches & (1u128 << pitch) != 0)
                });
                assign(
                    &mut result.notes,
                    members,
                    option.binding,
                    onset.notes[0].index,
                    chosen_timbre,
                );
                result.omitted_accompaniment += onset.notes.len().saturating_sub(option.kept);
            } else {
                result.omitted_melody += 1;
                result.omitted_accompaniment += onset.notes.len() - 1;
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InstrumentConfigJson, KeyboardLayout, KeyboardLayoutJson, TempoMap};

    fn song(notes: &[(u64, u64, u8)]) -> ParsedMidi {
        let mut events: Vec<_> = notes
            .iter()
            .flat_map(|&(start, end, note)| {
                [
                    TimedNoteEvent {
                        time_us: start,
                        track_index: 0,
                        channel: 0,
                        note,
                        velocity: 92,
                        is_note_on: true,
                    },
                    TimedNoteEvent {
                        time_us: end,
                        track_index: 0,
                        channel: 0,
                        note,
                        velocity: 0,
                        is_note_on: false,
                    },
                ]
            })
            .collect();
        events.sort();
        ParsedMidi {
            title: "Arrangement".into(),
            duration_us: events.last().unwrap().time_us,
            bpm: 120.0,
            ppqn: 480,
            tracks: vec![],
            events,
            control_events: vec![],
            tempo_map: TempoMap::new(480, &[]),
            key_signatures: vec![],
            guitar_pro: None,
        }
    }

    fn pad_plan(instrument_file: &str, source: &ParsedMidi) -> Vec<(u64, usize)> {
        pad_plan_with_tolerance(instrument_file, source, 30)
    }

    fn pad_plan_with_tolerance(
        instrument_file: &str,
        source: &ParsedMidi,
        tolerance_ms: u64,
    ) -> Vec<(u64, usize)> {
        let instrument: InstrumentConfigJson = serde_json::from_str(instrument_file).unwrap();
        let layout = serde_json::from_str(include_str!(
            "../../../../src-tauri/resources/defaults/KeyboardLayouts/Genshin_QWERTY_Chords.json"
        ))
        .unwrap();
        let mapping = NoteKeyMapping::from_pairs(KeyboardLayout::Diatonic21, &[])
            .with_chord_pads(&instrument, &layout);
        plan_pad_accompaniment(
            source,
            mapping.chord_pads(),
            tolerance_ms,
            |_, _| true,
            |p, _| Some(p),
        )
        .iter()
        .zip(&source.events)
        .filter_map(|(planned, event)| {
            let note = planned.filter(|note| note.trigger)?;
            Some((
                event.time_us,
                mapping
                    .chord_pads()
                    .iter()
                    .position(|pad| pad.binding == note.binding)
                    .unwrap(),
            ))
        })
        .collect()
    }

    const UKULELE: &str = include_str!("../../../../src-tauri/resources/defaults/Games/Genshin Impact/Instruments/Strings/Ukulele.json");
    const EUPHONIA: &str = include_str!("../../../../src-tauri/resources/defaults/Games/Genshin Impact/Instruments/Strings/LingeringEuphonia.json");

    fn quarter_notes(pitches: &[u8], duration: u64) -> ParsedMidi {
        let notes: Vec<_> = pitches
            .iter()
            .enumerate()
            .map(|(i, &pitch)| {
                let at = i as u64 * 500_000;
                (at, at + duration, pitch)
            })
            .collect();
        song(&notes)
    }

    #[test]
    fn broken_chords_across_beats_keep_their_harmony() {
        // One note on each beat, with no simultaneous triad to detect.
        let source = quarter_notes(
            &[
                60, 64, 67, 64, 57, 60, 64, 60, 53, 57, 60, 57, 55, 59, 62, 59,
            ],
            300_000,
        );
        let planned = pad_plan(UKULELE, &source);
        assert_eq!(
            planned.iter().map(|(_, slot)| *slot).collect::<Vec<_>>(),
            [0, 0, 0, 0, 5, 5, 5, 5, 3, 3, 3, 3, 4, 4, 4, 4]
        );
    }

    #[test]
    fn passing_notes_between_written_strums_do_not_change_the_chord() {
        let source = song(&[
            (0, 300_000, 48),
            (0, 300_000, 64),
            (0, 300_000, 67),
            (500_000, 580_000, 74),
            (1_000_000, 1_300_000, 60),
            (1_000_000, 1_300_000, 64),
            (1_000_000, 1_300_000, 67),
        ]);
        assert_eq!(
            pad_plan(UKULELE, &source),
            [(0, 0), (500_000, 0), (1_000_000, 0)]
        );
    }

    #[test]
    fn a_short_pickup_and_downbeat_do_not_double_strum() {
        let source = song(&[
            (490_000, 530_000, 60),
            (500_000, 850_000, 64),
            (620_000, 900_000, 67),
        ]);
        assert_eq!(pad_plan(UKULELE, &source), [(490_000, 0)]);
    }

    #[test]
    fn low_bass_line_keeps_its_root_changes_without_a_melody_track() {
        for duration in [125_000, 400_000] {
            let source = quarter_notes(&[36, 43, 45, 41, 36, 43, 45, 41], duration);
            let planned = pad_plan(UKULELE, &source);
            assert_eq!(
                planned.iter().map(|(_, slot)| *slot).collect::<Vec<_>>(),
                [0, 4, 5, 3, 0, 4, 5, 3]
            );
        }
    }

    #[test]
    fn default_pads_have_distinct_top_notes_and_keep_all_their_chord_tones() {
        let instrument: InstrumentConfigJson = serde_json::from_str(UKULELE).unwrap();
        let voices: Vec<_> = instrument
            .chords
            .iter()
            .map(|pad| pad_voicing(&pad.pitch_classes))
            .collect();
        assert_eq!(
            voices,
            [
                vec![52, 55, 60],
                vec![53, 57, 62],
                vec![55, 59, 64],
                vec![57, 60, 65],
                vec![59, 62, 67],
                vec![60, 64, 69],
                vec![62, 65, 67, 71],
            ]
        );
        for (pad, notes) in instrument.chords.iter().zip(voices) {
            assert_eq!(
                pitch_classes(notes),
                pitch_classes(pad.pitch_classes.iter().copied())
            );
        }
    }

    #[test]
    fn nearest_pad_tone_compares_across_octaves_and_breaks_ties_downward() {
        let em = pitch_classes([4, 7, 11]);
        assert_eq!(nearest_pad_tone(em, 60), 59);
        assert_eq!(nearest_pad_tone(em, 64), 64);
        assert_eq!(nearest_pad_tone(em, 69), 67);
    }

    #[test]
    fn short_piano_phrases_keep_each_lower_reply_even_under_a_held_accent() {
        let mut notes = vec![];
        let mut onsets = vec![];
        for (i, (bass, upper, accent, reply)) in [
            (43, 66, None, 62),
            (43, 64, None, 62),
            (44, 66, None, 62),
            (46, 62, None, 61),
            (43, 66, Some(71), 62),
            (43, 64, Some(69), 62),
        ]
        .into_iter()
        .enumerate()
        {
            let at = i as u64 * 1_500_000;
            notes.extend([
                (at, at + 1_290_000, bass),
                (at, at + 283_000, upper),
                (at + 299_000, at + 1_290_000, reply),
            ]);
            if let Some(pitch) = accent {
                notes.push((at, at + 1_200_000, pitch));
            }
            onsets.extend([at, at + 299_000]);
        }
        let mut source = song(&notes);
        for event in &mut source.events {
            event.track_index = usize::from(event.note < 48);
        }
        let strums = pad_plan_with_tolerance(UKULELE, &source, 100);
        assert_eq!(strums.iter().map(|p| p.0).collect::<Vec<_>>(), onsets);
        let instrument: InstrumentConfigJson = serde_json::from_str(UKULELE).unwrap();
        let tops: Vec<_> = strums
            .iter()
            .map(|&(_, slot)| {
                *pad_voicing(&instrument.chords[slot].pitch_classes)
                    .last()
                    .unwrap()
            })
            .collect();
        assert!(tops.chunks_exact(2).all(|pair| pair[0] > pair[1]));
        assert_eq!(tops[0..2], tops[4..6]);
        assert!(tops[8] > tops[0] && tops[10] > tops[2]);
    }

    #[test]
    fn articulated_pickup_and_final_note_follow_the_run_across_tempo_changes() {
        // A G pickup, F# over bass, a D reply and a final B on the next beat.
        // Only the middle two attacks share a beat. The outer gaps are <180ms.
        for quarter in [447_761, 480_000] {
            let beat = u64::from(quarter);
            let pickup = 500_000 - beat / 3;
            let reply = 500_000 + beat * 2 / 3;
            let tail = 500_000 + beat;
            let mut source = song(&[
                (pickup, 490_000, 50),
                (pickup, 490_000, 67),
                (500_000, tail, 44),
                (500_000, reply - 10_000, 59),
                (500_000, reply - 10_000, 66),
                (reply, tail - 10_000, 62),
                (tail, tail + 700_000, 59),
            ]);
            source.tempo_map = TempoMap::new(480, &[(480, quarter)]);
            for event in &mut source.events {
                event.track_index = usize::from(event.note < 57);
            }
            let strums = pad_plan_with_tolerance(UKULELE, &source, 100);
            assert_eq!(
                strums.iter().map(|p| p.0).collect::<Vec<_>>(),
                [pickup, 500_000, reply, tail]
            );
            // The bundled row is ordered by ascending top voice.
            assert!(strums.windows(2).all(|w| w[0].1 > w[1].1));
        }
    }

    #[test]
    fn a_rolled_or_unreleased_upper_chord_still_uses_one_pad() {
        for (release, next) in [(90_000, 100_000), (400_000, 149_000)] {
            let mut source = song(&[(0, 600_000, 43), (0, release, 66), (next, 450_000, 62)]);
            for event in &mut source.events {
                event.track_index = usize::from(event.note == 43);
            }
            assert_eq!(pad_plan_with_tolerance(UKULELE, &source, 100).len(), 1);
        }
    }

    #[test]
    fn separate_melody_keeps_syncopation_and_steps_over_alternating_octaves() {
        let mut notes = vec![];
        let mut melody = vec![];
        for (bar, (bass, line)) in [
            (30, [70, 70, 70, 71, 66, 70]),
            (25, [68, 68, 68, 70, 61, 68]),
            (27, [66, 66, 66, 66, 61, 68]),
            (23, [66, 66, 66, 65, 66, 68]),
        ]
        .into_iter()
        .enumerate()
        {
            let start = bar as u64 * 2_000_000;
            for i in 0..8 {
                let at = start + i * 250_000;
                notes.push((at, at + 240_000, bass + 12 * (i % 2) as u8));
            }
            for (unit, pitch) in [0, 3, 6, 9, 12, 14].into_iter().zip(line) {
                let at = start + unit * 125_000;
                notes.push((at, at + 230_000, pitch));
                melody.push((at, pitch));
            }
        }
        let mut source = song(&notes);
        for event in &mut source.events {
            event.track_index = usize::from(event.note < 50);
        }
        let instrument: InstrumentConfigJson = serde_json::from_str(UKULELE).unwrap();
        let strums = pad_plan(UKULELE, &source);
        assert_eq!(
            strums.iter().map(|s| s.0).collect::<Vec<_>>(),
            melody.iter().map(|s| s.0).collect::<Vec<_>>()
        );
        let mut previous = None;
        for ((_, slot), (_, pitch)) in strums.iter().zip(melody) {
            let pad = &instrument.chords[*slot];
            let top = *pad_voicing(&pad.pitch_classes).last().unwrap();
            assert!(top.abs_diff(pitch) <= 1);
            if let Some((prev, prev_top)) = previous {
                assert_eq!(pitch.cmp(&prev), top.cmp(&prev_top));
            }
            previous = Some((pitch, top));
        }
    }

    #[test]
    fn upper_line_bridges_a_bass_rest_and_respects_rolls_and_written_strums() {
        let mut source = song(&[
            (0, 420_000, 30),
            (0, 320_000, 82),
            (485_000, 740_000, 71),
            (505_000, 740_000, 83),
            (1_000_000, 1_350_000, 25),
            (1_000_000, 1_320_000, 85),
            (1_500_000, 1_850_000, 48),
            (1_505_000, 1_850_000, 64),
            (1_510_000, 1_850_000, 67),
        ]);
        for event in &mut source.events {
            event.track_index = usize::from(event.note < 50);
        }
        let instrument: InstrumentConfigJson = serde_json::from_str(UKULELE).unwrap();
        let layout = serde_json::from_str(include_str!(
            "../../../../src-tauri/resources/defaults/KeyboardLayouts/Genshin_QWERTY_Chords.json"
        ))
        .unwrap();
        let mapping = NoteKeyMapping::from_pairs(KeyboardLayout::Diatonic21, &[])
            .with_chord_pads(&instrument, &layout);
        let plan = plan_pad_accompaniment(
            &source,
            mapping.chord_pads(),
            30,
            |_, _| true,
            |p, _| Some(p),
        );
        let hits: Vec<_> = plan
            .iter()
            .zip(&source.events)
            .filter_map(|(c, e)| c.filter(|c| c.trigger).map(|c| (e.time_us, c.exact_match)))
            .collect();
        assert_eq!(
            hits,
            [
                (0, false),
                (485_000, false),
                (1_000_000, false),
                (1_500_000, true)
            ]
        );
        assert_eq!(pad_plan(UKULELE, &source).last(), Some(&(1_500_000, 0)));
    }

    #[test]
    fn a_moving_line_above_bass_keeps_its_pulse_across_the_midi_grid() {
        // The recorded subdivision is about 330ms, but MIDI quarters are 500ms.
        let mut notes = vec![(0, 2_500_000, 28), (5_000, 2_500_000, 40)];
        let attacks = [
            0, 350_000, 680_000, 1_015_000, 1_340_000, 1_660_000, 1_990_000, 2_310_000,
        ];
        let line = [52, 59, 56, 64, 59, 52, 69, 59];
        for (at, pitch) in attacks.into_iter().zip(line) {
            notes.push((at, at + 290_000, pitch));
        }
        notes.extend([
            (2_640_000, 3_000_000, 24),
            (2_645_000, 3_000_000, 36),
            (2_646_000, 2_970_000, 52),
        ]);
        let planned = pad_plan(UKULELE, &song(&notes));
        assert_eq!(
            planned.iter().map(|p| p.0).collect::<Vec<_>>(),
            [attacks.as_slice(), &[2_640_000]].concat()
        );
        assert_eq!(planned[0].1, 2); // Em bass
        assert_eq!(planned[8].1, 0); // C bass
        let instrument: InstrumentConfigJson = serde_json::from_str(UKULELE).unwrap();
        let tops: Vec<_> = planned
            .iter()
            .map(|&(_, slot)| {
                *pad_voicing(&instrument.chords[slot].pitch_classes)
                    .last()
                    .unwrap()
            })
            .collect();
        for (source, played) in line.windows(2).zip(tops.windows(2)) {
            assert_eq!(source[1].cmp(&source[0]), played[1].cmp(&played[0]));
        }
        // E4 and the higher A4 both rise from the same short figure.
        // Following just the direction used to play both peaks on Am.
        assert!(tops[6] > tops[3]);
        assert_eq!(tops[1], tops[4]);
        assert_eq!(tops[1], tops[7]);
    }

    #[test]
    fn a_high_pickup_before_the_bass_can_fall_into_the_downbeat() {
        let source = song(&[
            (0, 280_000, 71),
            (315_000, 1_480_000, 28),
            (317_000, 1_480_000, 40),
            (320_000, 610_000, 52),
            (650_000, 930_000, 59),
            (980_000, 1_270_000, 56),
            (1_310_000, 1_580_000, 64),
        ]);
        let strums = pad_plan(UKULELE, &source);
        assert_eq!(strums.len(), 5);
        assert_eq!(strums[1], (315_000, 2)); // Em on the actual octave bass.
        let instrument: InstrumentConfigJson = serde_json::from_str(UKULELE).unwrap();
        let top = |slot: usize| {
            *pad_voicing(&instrument.chords[slot].pitch_classes)
                .last()
                .unwrap()
        };
        assert!(top(strums[0].1) > top(strums[1].1));
    }

    #[test]
    fn changing_octave_bass_guides_a_repeated_upper_arpeggio() {
        for duration in [70_000, 1_950_000] {
            let mut notes = vec![];
            for (bar, bass) in [28, 24, 26, 28].into_iter().enumerate() {
                let start = bar as u64 * 2_000_000;
                notes.push((start, start + duration, bass));
                notes.push((start, start + duration, bass + 12));
                for beat in 0..4 {
                    for (i, pitch) in [64, 68, 71].into_iter().enumerate() {
                        let at = start + beat * 500_000 + i as u64 * 150_000;
                        notes.push((at, at + 120_000, pitch));
                    }
                }
            }
            let slots = |notes: &[_]| {
                pad_plan(UKULELE, &song(notes))
                    .into_iter()
                    .map(|(_, slot)| slot)
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                slots(&notes),
                [2, 2, 2, 2, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2]
            );

            // A manual shift puts Ab and Bb outside the entire palette.
            // They should still suggest different substitutes over C-E-G.
            for (_, _, pitch) in &mut notes {
                *pitch -= 4;
            }
            let shifted = slots(&notes);
            assert_eq!(&shifted[..4], &[0; 4]);
            assert_eq!(&shifted[4..8], &[5; 4]);
            assert!(matches!(shifted[8], 1 | 6));
            assert_eq!(&shifted[8..12], &[shifted[8]; 4]);
            assert_eq!(&shifted[12..], &[0; 4]);
        }
    }

    #[test]
    fn short_bass_octaves_align_strums_and_reset_on_a_rest_or_written_chord() {
        let mut notes = vec![
            (0, 80_000, 28),
            (0, 80_000, 40),
            (5_300_000, 5_370_000, 24),
            (5_300_000, 5_370_000, 36),
            (5_500_000, 5_820_000, 62),
            (5_500_000, 5_820_000, 65),
            (5_500_000, 5_820_000, 69),
            (6_000_000, 6_300_000, 65),
            (7_000_000, 7_050_000, 28),
            (7_000_000, 7_050_000, 40),
            (8_000_000, 8_300_000, 65),
        ];
        for i in 0..=10 {
            let at = i * 500_000;
            notes.push((at, at + 200_000, 71));
            notes.push((at + 100_000, at + 300_000, 74));
        }
        let plan = pad_plan(UKULELE, &song(&notes));
        assert!(plan[..10].iter().all(|&(_, slot)| slot == 2));
        assert_eq!(
            &plan[10..],
            &[
                (5_300_000, 0),
                (5_500_000, 1),
                (6_000_000, 1),
                (7_000_000, 2),
                (8_000_000, 3)
            ]
        );
    }

    #[test]
    fn two_exact_strums_in_one_beat_guide_opposite_sides_of_the_phrase() {
        // G can belong to either C or Em. Follow the nearer written chord.
        let source = song(&[
            (0, 300_000, 67),
            (500_000, 650_000, 60),
            (500_000, 650_000, 64),
            (500_000, 650_000, 67),
            (750_000, 900_000, 64),
            (750_000, 900_000, 67),
            (750_000, 900_000, 71),
            (1_000_000, 1_250_000, 67),
        ]);
        assert_eq!(
            pad_plan(UKULELE, &source),
            [(0, 0), (500_000, 0), (750_000, 2), (1_000_000, 2)]
        );
    }

    #[test]
    fn chromatic_pickups_follow_context_and_rests_reset_it() {
        let source = song(&[
            (0, 300_000, 70),
            (500_000, 800_000, 67),
            (1_000_000, 1_300_000, 71),
            (1_500_000, 1_800_000, 62),
            (3_000_000, 3_300_000, 70),
        ]);
        // Bb leads into G major. After the rest it should prefer a pad a
        // semitone away (Dm, the first such pad).
        assert_eq!(
            pad_plan(UKULELE, &source),
            [
                (0, 4),
                (500_000, 4),
                (1_000_000, 4),
                (1_500_000, 4),
                (3_000_000, 1)
            ]
        );
    }

    #[test]
    fn short_and_held_scale_notes_keep_the_same_harmony_and_pulse() {
        for duration in [50_000, 125_000, 500_000] {
            let source = quarter_notes(&[60, 62, 64, 65, 67, 69, 71, 72], duration);
            let expected: Vec<_> = [0, 0, 0, 3, 4, 4, 4, 0]
                .into_iter()
                .enumerate()
                .map(|(i, slot)| (i as u64 * 500_000, slot))
                .collect();
            for inst in [UKULELE, EUPHONIA] {
                assert_eq!(pad_plan(inst, &source), expected);
            }
        }
    }

    #[test]
    fn pads_follow_one_beat_arpeggios_including_the_dominant_seventh() {
        let arpeggios: &[&[u8]] = &[
            &[60, 64, 67],
            &[57, 60, 64],
            &[53, 57, 60],
            &[55, 59, 62],
            &[60, 64, 67],
            &[55, 59, 62, 65],
        ];
        let mut notes = vec![];
        for (i, pitches) in arpeggios.iter().enumerate() {
            for (j, &pitch) in pitches.iter().enumerate() {
                let at = i as u64 * 500_000 + j as u64 * 125_000;
                notes.push((at, at + 100_000, pitch));
            }
        }
        for inst in [UKULELE, EUPHONIA] {
            assert_eq!(
                pad_plan(inst, &song(&notes)),
                [
                    (0, 0),
                    (500_000, 5),
                    (1_000_000, 3),
                    (1_500_000, 4),
                    (2_000_000, 0),
                    (2_500_000, 6)
                ]
            );
        }
    }

    #[test]
    fn sustained_bass_influences_same_melody_and_rests_do_not_strum() {
        let source = song(&[
            (0, 900_000, 48),
            (500_000, 850_000, 64),
            (1_500_000, 2_400_000, 45),
            (2_000_000, 2_350_000, 64),
        ]);
        for inst in [UKULELE, EUPHONIA] {
            assert_eq!(
                pad_plan(inst, &source),
                [(0, 0), (500_000, 0), (1_500_000, 5), (2_000_000, 5)]
            );
        }
    }

    #[test]
    fn neighboring_beat_resolves_ambiguous_melody_harmony() {
        // B belongs to Em and G. The following E favors Em while D favors G.
        for inst in [UKULELE, EUPHONIA] {
            for (next, expected) in [(64, 2), (62, 4)] {
                let source = song(&[(75_000, 200_000, 71), (600_000, 900_000, next)]);
                assert_eq!(pad_plan(inst, &source)[0], (75_000, expected));
            }
        }
    }

    #[test]
    fn percussion_and_disabled_tracks_cannot_supply_a_pad_attack() {
        let instrument: InstrumentConfigJson = serde_json::from_str(UKULELE).unwrap();
        let layout = serde_json::from_str(include_str!(
            "../../../../src-tauri/resources/defaults/KeyboardLayouts/Genshin_QWERTY_Chords.json"
        ))
        .unwrap();
        let mapping = NoteKeyMapping::from_pairs(KeyboardLayout::Diatonic21, &[])
            .with_chord_pads(&instrument, &layout);
        let mut source = song(&[
            (0, 120_000, 60),
            (500_000, 600_000, 64),
            (1_000_000, 1_100_000, 69),
        ]);
        for event in &mut source.events {
            if event.note == 60 {
                event.channel = 9;
            }
            if event.note == 64 {
                event.track_index = 1;
            }
        }
        let planned = plan_pad_accompaniment(
            &source,
            mapping.chord_pads(),
            30,
            |_, e| e.track_index == 0,
            |p, _| Some(p),
        );
        let attacks: Vec<_> = planned
            .iter()
            .zip(&source.events)
            .filter(|(n, _)| n.is_some_and(|c| c.trigger))
            .map(|(_, e)| e.time_us)
            .collect();
        assert_eq!(attacks, [1_000_000]);
    }

    #[test]
    fn impossible_transition_omits_its_attack_and_keeps_later_actions_on_time() {
        let result = plan(
            &guitar(false, true, true),
            &[
                (0, 10_000, 88),
                (12_000, 80_000, 40),
                (1_000_000, 1_100_000, 40),
            ],
        );
        assert_eq!(
            (result.omitted_melody, result.omitted_accompaniment),
            (1, 0)
        );
        assert_eq!(bindings(&result).len(), 2);
        assert!(result.notes[4].is_some_and(|n| n.trigger));
    }

    #[test]
    fn exact_chords_and_tempo_changes_keep_source_attacks() {
        let mut source = song(&[
            (0, 100_000, 60),
            (5_000, 100_000, 64),
            (10_000, 100_000, 67),
            (250_000, 400_000, 62),
            (250_000, 400_000, 65),
            (250_000, 400_000, 69),
            (550_000, 630_000, 67),
            (830_000, 940_000, 67),
            (1_000_000, 1_100_000, 67),
            (1_500_000, 1_550_000, 67),
        ]);
        source.tempo_map = TempoMap::new(480, &[(480, 1_000_000)]);
        for inst in [UKULELE, EUPHONIA] {
            assert_eq!(
                pad_plan(inst, &source),
                [(0, 0), (250_000, 1), (550_000, 4), (1_500_000, 4)]
            );
        }
    }

    fn guitar(mixed: bool, fret_only: bool, paged: bool) -> NoteKeyMapping {
        let mut instrument: InstrumentConfigJson = serde_json::from_str(include_str!(
            "../../../../src-tauri/resources/defaults/Games/Neverness to Everness/Instruments/Strings/Guitar.json")).unwrap();
        instrument.paged_frets = Some(paged);
        instrument.paged_chords = Some(paged);
        let chord_layout: KeyboardLayoutJson = serde_json::from_str(include_str!(
            "../../../../src-tauri/resources/defaults/KeyboardLayouts/NTE_Chord_Wheel.json"
        ))
        .unwrap();
        let fret_layout = serde_json::from_str(include_str!(
            "../../../../src-tauri/resources/defaults/KeyboardLayouts/NTE_Fret_Wheel.json"
        ))
        .unwrap();
        let base = NoteKeyMapping::from_pairs(KeyboardLayout::Chromatic36, &[]);
        if fret_only {
            base.with_frets(
                &instrument,
                &fret_layout,
                chord_layout.chord_wheel.as_ref().unwrap(),
            )
        } else {
            base.with_guitar_chords(&instrument, &chord_layout, &fret_layout, mixed)
        }
    }

    fn plan(mapping: &NoteKeyMapping, notes: &[(u64, u64, u8)]) -> GuitarPlanResult {
        let start = GuitarPlanStart {
            from_index: 0,
            initial_fret_mode: mapping.chord_pads().is_empty(),
            initial_timbre: GuitarTimbre::Clean,
            timbre_mode: GuitarTimbreMode::Auto,
            has_timbre_key: mapping.timbre_key().is_some(),
            initial_chord_page: 0,
            initial_fret_page: 0,
            speed: 1.0,
            hold_ms: 20,
        };
        plan_guitar(
            &song(notes),
            mapping,
            start,
            30,
            |_, _| true,
            |pitch, _| Some(pitch),
            |_| 0,
        )
    }

    fn bindings(result: &GuitarPlanResult) -> Vec<ChordBinding> {
        result
            .notes
            .iter()
            .flatten()
            .filter(|note| note.trigger)
            .map(|note| note.binding)
            .collect()
    }

    #[test]
    fn upcoming_low_e_guides_earlier_string_selection_and_avoids_page_travel() {
        let mapped = guitar(false, false, true);
        let result = plan(&mapped, &[(0, 40_000, 59), (52_000, 100_000, 40)]);
        assert_eq!(result.omitted_melody, 0);
        assert_eq!(
            bindings(&result),
            [
                ChordBinding::Pluck {
                    slot: 5,
                    strings: 2
                },
                ChordBinding::Pluck {
                    slot: 5,
                    strings: 32
                }
            ]
        );
    }

    #[test]
    fn mixed_strums_plucks_and_returns_to_chord_mode() {
        // Cmaj7 needs chord page 2. The 400 ms return allows a mode switch and
        // selection, but resetting the remembered chord page would miss it.
        let notes = [
            (0, 100_000, 48),
            (0, 100_000, 52),
            (0, 100_000, 55),
            (0, 100_000, 59),
            (1_000_000, 1_100_000, 88),
            (1_400_000, 1_500_000, 48),
            (1_400_000, 1_500_000, 52),
            (1_400_000, 1_500_000, 55),
            (1_400_000, 1_500_000, 59),
        ];
        let result = plan(&guitar(true, false, true), &notes);
        assert_eq!(
            bindings(&result),
            [
                ChordBinding::Wheel(6),
                ChordBinding::Frets {
                    slot: 23,
                    strings: 1
                },
                ChordBinding::Wheel(6)
            ]
        );
        assert_eq!(
            (result.omitted_melody, result.omitted_accompaniment),
            (0, 0)
        );
    }

    #[test]
    fn shared_fret_keeps_melody_and_counts_omitted_backing() {
        let result = plan(
            &guitar(false, true, true),
            &[(0, 100_000, 60), (0, 100_000, 61), (900_000, 1_000_000, 40)],
        );
        assert_eq!(
            (result.omitted_melody, result.omitted_accompaniment),
            (0, 1)
        );
        assert!(matches!(
            bindings(&result)[1],
            ChordBinding::Frets {
                slot: 24,
                strings: 32
            }
        ));
        let single_page = plan(
            &guitar(false, true, false),
            &[(0, 100_000, 40), (500_000, 600_000, 88)],
        );
        assert!(bindings(&single_page).is_empty());
        assert_eq!(single_page.omitted_melody, 2);
    }

    #[test]
    fn fret_mode_strums_six_string_chords_and_infers_midi_roll_direction() {
        let fret_only = guitar(false, true, true);
        // Simultaneous open-string 6-note chord -> FretStrum Down on open slot 24.
        let open_down = plan(
            &fret_only,
            &[
                (0, 100_000, 40),
                (0, 100_000, 45),
                (0, 100_000, 50),
                (0, 100_000, 55),
                (0, 100_000, 59),
                (0, 100_000, 64),
            ],
        );
        assert_eq!(
            bindings(&open_down),
            [ChordBinding::FretStrum {
                slot: 24,
                direction: StrumDirection::Down
            }]
        );

        // Rolled treble-to-bass 6-string chord on Fret 5 (slot 4) within 30ms -> FretStrum Up.
        let fret5_up = plan(
            &fret_only,
            &[
                (0, 100_000, 69),
                (5_000, 100_000, 64),
                (10_000, 100_000, 60),
                (15_000, 100_000, 55),
                (20_000, 100_000, 50),
                (25_000, 100_000, 45),
            ],
        );
        assert_eq!(
            bindings(&fret5_up),
            [ChordBinding::FretStrum {
                slot: 4,
                direction: StrumDirection::Up
            }]
        );

        // Rolled bass-to-treble 6-string chord on Fret 5 -> FretStrum Down.
        let fret5_down = plan(
            &fret_only,
            &[
                (0, 100_000, 45),
                (5_000, 100_000, 50),
                (10_000, 100_000, 55),
                (15_000, 100_000, 60),
                (20_000, 100_000, 64),
                (25_000, 100_000, 69),
            ],
        );
        assert_eq!(
            bindings(&fret5_down),
            [ChordBinding::FretStrum {
                slot: 4,
                direction: StrumDirection::Down
            }]
        );

        // Fewer than 6 staggered notes stay separate individual string plucks (not merged).
        let melody = plan(&fret_only, &[(0, 80_000, 60), (10_000, 90_000, 64)]);
        assert_eq!(melody.omitted_melody, 1); // 10ms < wheel move_delay_ms
        let well_spaced = plan(&fret_only, &[(0, 80_000, 60), (500_000, 580_000, 64)]);
        assert!(matches!(
            bindings(&well_spaced).as_slice(),
            [ChordBinding::Frets { .. }, ChordBinding::Frets { .. }]
        ));
    }

    #[test]
    fn chord_wheel_infers_up_and_down_direction_from_midi_roll() {
        let chords = guitar(false, false, true);
        let rolled_up = plan(
            &chords,
            &[
                (0, 100_000, 62),
                (10_000, 100_000, 59),
                (20_000, 100_000, 55),
            ],
        );
        assert_eq!(bindings(&rolled_up), [ChordBinding::WheelUp(0)]);

        let rolled_down = plan(
            &chords,
            &[
                (0, 100_000, 55),
                (10_000, 100_000, 59),
                (20_000, 100_000, 62),
            ],
        );
        assert_eq!(bindings(&rolled_down), [ChordBinding::Wheel(0)]);
    }

    #[test]
    fn auto_timbre_switches_from_program_changes_and_keeps_fast_overlaps() {
        use crate::midi::TimedControlEvent;
        let fret_only = guitar(false, true, true);
        let mut s = song(&[
            (0, 100_000, 40),
            (600_000, 700_000, 40),
            (640_000, 740_000, 40),
            (680_000, 780_000, 40),
            (1_200_000, 1_300_000, 40),
        ]);
        s.control_events = vec![
            TimedControlEvent {
                time_us: 0,
                channel: 0,
                kind: ControlEventKind::ProgramChange { program: 27 }, // Clean
            },
            TimedControlEvent {
                time_us: 500_000,
                channel: 0,
                kind: ControlEventKind::ProgramChange { program: 30 }, // Distortion
            },
            TimedControlEvent {
                time_us: 670_000,
                channel: 0,
                kind: ControlEventKind::ProgramChange { program: 27 }, // Too fast (40ms gap at 680ms) -> stays Distortion until 1200ms
            },
        ];
        let start = GuitarPlanStart {
            from_index: 0,
            initial_fret_mode: true,
            initial_timbre: GuitarTimbre::Clean,
            timbre_mode: GuitarTimbreMode::Auto,
            has_timbre_key: true,
            initial_chord_page: 0,
            initial_fret_page: 0,
            speed: 1.0,
            hold_ms: 20,
        };
        let planned = plan_guitar(&s, &fret_only, start, 30, |_, _| true, |p, _| Some(p), |_| 0);
        assert_eq!((planned.omitted_melody, planned.omitted_accompaniment), (0, 0));
        let timbres: Vec<_> = planned
            .notes
            .iter()
            .flatten()
            .filter(|n| n.trigger)
            .map(|n| n.timbre)
            .collect();
        assert_eq!(
            timbres,
            [
                Some(GuitarTimbre::Clean),
                Some(GuitarTimbre::Distortion),
                Some(GuitarTimbre::Distortion),
                Some(GuitarTimbre::Distortion),
                Some(GuitarTimbre::Clean),
            ]
        );

        let forced = plan_guitar(
            &s,
            &fret_only,
            GuitarPlanStart {
                timbre_mode: GuitarTimbreMode::Clean,
                ..start
            },
            30,
            |_, _| true,
            |p, _| Some(p),
            |_| 0,
        );
        let forced_timbres: Vec<_> = forced
            .notes
            .iter()
            .flatten()
            .filter(|n| n.trigger)
            .map(|n| n.timbre)
            .collect();
        assert_eq!(forced_timbres, [Some(GuitarTimbre::Clean); 5]);
    }
}
