use super::*;
use crate::input::parse_key_stroke;

fn event(time_us: u64, note: u8, velocity: u8, is_note_on: bool, track_index: usize, channel: u8) -> TimedNoteEvent {
    TimedNoteEvent { time_us, note, velocity, is_note_on, channel, track_index }
}

fn note(events: &mut Vec<TimedNoteEvent>, start: u64, end: u64, pitch: u8, velocity: u8, track: usize, channel: u8) {
    events.push(event(start, pitch, velocity, true, track, channel));
    events.push(event(end, pitch, 0, false, track, channel));
}

fn sorted(mut events: Vec<TimedNoteEvent>) -> Vec<TimedNoteEvent> { events.sort(); events }

fn pad(pitches: &[u8]) -> ChordPad {
    ChordPad { slot: 0, pitch_classes: pitches.to_vec(), binding: ChordBinding::Key(parse_key_stroke("q").unwrap()), bass_pitch_class: None }
}

#[test]
fn merge_joins_overlap_and_tolerance_boundary_and_averages_attacks() {
    let mut events = Vec::new();
    note(&mut events, 0, 100_000, 60, 60, 0, 0);
    note(&mut events, 80_000, 120_000, 60, 90, 0, 0);
    note(&mut events, 145_000, 180_000, 60, 120, 0, 0);
    let events = sorted(events);
    assert_eq!(merge_notes(&events, 25), vec![event(0, 60, 90, true, 0, 0), event(180_000, 60, 0, false, 0, 0)]);
    assert_eq!(events.len(), 6, "Preparation must not mutate the source");
}

#[test]
fn merge_leaves_notes_beyond_tolerance_and_other_tracks_channels_pitches_alone() {
    let mut events = Vec::new();
    note(&mut events, 0, 100_000, 60, 100, 0, 0);
    note(&mut events, 125_001, 180_000, 60, 100, 0, 0);
    note(&mut events, 100_000, 130_000, 60, 100, 1, 0);
    note(&mut events, 100_000, 130_000, 60, 100, 0, 1);
    note(&mut events, 100_000, 130_000, 61, 100, 0, 0);
    let events = sorted(events);
    assert_eq!(merge_notes(&events, 25), events);
}

#[test]
fn merge_zero_tolerance_joins_touching_notes_but_preserves_positive_gaps() {
    let mut events = Vec::new();
    note(&mut events, 0, 10, 60, 100, 0, 0);
    note(&mut events, 10, 20, 60, 100, 0, 0);
    note(&mut events, 21, 30, 60, 100, 0, 0);
    assert_eq!(merge_notes(&sorted(events), 0), vec![
        event(0, 60, 100, true, 0, 0), event(20, 60, 0, false, 0, 0),
        event(21, 60, 100, true, 0, 0), event(30, 60, 0, false, 0, 0),
    ]);
}

#[test]
fn merge_pairs_same_pitch_fifo_and_retains_zero_velocity_releases_and_orphans() {
    let events = vec![
        event(0, 60, 80, true, 0, 0), event(10, 60, 120, true, 0, 0),
        event(20, 60, 0, true, 0, 0), event(30, 60, 0, true, 0, 0),
        event(40, 60, 0, false, 0, 0), event(50, 61, 90, true, 0, 0),
    ];
    assert_eq!(partners(&events), vec![Some(2), Some(3), Some(0), Some(1), None, None]);
    assert_eq!(merge_notes(&events, 0), vec![
        event(0, 60, 100, true, 0, 0), event(30, 60, 0, true, 0, 0),
        event(40, 60, 0, false, 0, 0), event(50, 61, 90, true, 0, 0),
    ]);
}

fn chord_events() -> Vec<TimedNoteEvent> {
    let mut events = Vec::new();
    note(&mut events, 10_000, 200_000, 60, 100, 0, 0);
    note(&mut events, 20_000, 210_000, 64, 100, 1, 1);
    note(&mut events, 40_000, 220_000, 67, 100, 2, 2);
    sorted(events)
}

#[test]
fn chords_span_tracks_channels_and_include_exact_tolerance_boundary() {
    let events = chord_events();
    let plan = detect_chords(&events, &[pad(&[0, 4, 7])], 30, |_, _| true, |pitch, _| Some(pitch));
    assert!(plan.iter().all(Option::is_some));
    assert_eq!(plan.iter().flatten().filter(|note| note.trigger).count(), 1);
    assert!(plan[0].unwrap().trigger);
    assert!(plan.iter().flatten().all(|note| note.chord_id == 0));
    assert!(detect_chords(&events, &[pad(&[0, 4, 7])], 29, |_, _| true, |pitch, _| Some(pitch))
        .iter().all(Option::is_none));
}

#[test]
fn chord_sets_are_exact_and_do_not_turn_two_note_harmony_into_pads() {
    let mut events = chord_events();
    note(&mut events, 25_000, 200_000, 69, 100, 3, 0);
    let events = sorted(events);
    let plan = detect_chords(&events, &[pad(&[0, 4, 7])], 30, |_, _| true, |pitch, _| Some(pitch));
    assert!(plan.iter().all(Option::is_none), "An added pitch class must prevent a triad pad match");
    let plan = detect_chords(&events, &[pad(&[0, 4, 7])], 30,
        |_, event| event.track_index != 2 && event.track_index != 3, |pitch, _| Some(pitch));
    assert!(plan.iter().all(Option::is_none));
}

#[test]
fn chord_matching_filters_muted_tracks_before_grouping() {
    let mut events = chord_events();
    note(&mut events, 0, 200_000, 69, 100, 3, 0);
    let events = sorted(events);
    let plan = detect_chords(&events, &[pad(&[0, 4, 7])], 30,
        |_, event| event.track_index != 3, |pitch, _| Some(pitch));
    for (index, event) in events.iter().enumerate() {
        assert_eq!(plan[index].is_some(), event.track_index != 3);
    }
}

#[test]
fn chord_transform_uses_group_start_for_offsets_and_key_markers() {
    let events = chord_events();
    // A marker between chord members must not split the chord's interpretation.
    let plan = detect_chords(&events, &[pad(&[2, 6, 9])], 30, |_, _| true,
        |pitch, time| Some(pitch + if time < 30_000 { 2 } else { 5 }));
    assert!(plan.iter().all(Option::is_some));
    let plan = detect_chords(&events, &[pad(&[2, 6, 9])], 30, |_, _| true,
        |pitch, _| (pitch != 64).then_some(pitch + 2));
    assert!(plan.iter().all(Option::is_none), "An unplayable constituent must not create an incomplete chord");
}

#[test]
fn doubled_octaves_share_one_chord_and_separate_groups_trigger_independently() {
    let mut events = chord_events();
    note(&mut events, 15_000, 200_000, 72, 100, 0, 0);
    note(&mut events, 500_000, 600_000, 60, 100, 0, 0);
    note(&mut events, 500_000, 600_000, 64, 100, 0, 0);
    note(&mut events, 500_000, 600_000, 67, 100, 0, 0);
    let events = sorted(events);
    let plan = detect_chords(&events, &[pad(&[0, 4, 7])], 30, |_, _| true, |pitch, _| Some(pitch));
    assert!(plan.iter().all(Option::is_some));
    assert_eq!(plan.iter().flatten().filter(|note| note.trigger).map(|note| note.chord_id).collect::<Vec<_>>(), vec![0, 1]);
}

#[test]
fn absent_pads_disabled_tracks_and_unpaired_notes_leave_no_replacements() {
    let events = chord_events();
    assert!(detect_chords(&events, &[], 30, |_, _| true, |pitch, _| Some(pitch)).iter().all(Option::is_none));
    assert!(detect_chords(&events, &[pad(&[0, 4, 7])], 30, |_, _| false, |pitch, _| Some(pitch))
        .iter().all(Option::is_none));
    let incomplete = &events[..3];
    assert!(detect_chords(incomplete, &[pad(&[0, 4, 7])], 30, |_, _| true, |pitch, _| Some(pitch))
        .iter().all(Option::is_none));
}
