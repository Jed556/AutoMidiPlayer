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
    assert!(tops.as_chunks::<2>().0.iter().all(|[first, second]| first > second));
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
