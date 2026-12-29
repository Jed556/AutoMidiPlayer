use super::*;
use crate::KeyboardLayout;
fn settings(mapping: &NoteKeyMapping, hold: bool) -> LiveSettings<'_> {
    LiveSettings {
        mapping,
        listen: false,
        synth_mode: SynthMode::Adapted,
        hold,
        tap_ms: 50,
        preview_timing: false,
        overlap: OverlapBehavior::Retrigger,
        pedals_enabled: true,
    }
}
#[test]
fn parser_filters_messages_and_normalizes_zero_velocity() {
    assert_eq!(
        MidiMessage::parse(&[0x91, 60, 0]),
        Some(MidiMessage::Off {
            channel: 1,
            pitch: 60
        })
    );
    for bytes in [
        &[0xf8][..],
        &[0x90, 255, 1],
        &[0xb0, 7, 100],
        &[0x90, 60],
        &[0xe0, 0, 64],
    ] {
        assert_eq!(MidiMessage::parse(bytes), None);
    }
}
#[test]
fn holds_taps_stale_connections_and_focus_loss() {
    let mapping = NoteKeyMapping::new(KeyboardLayout::Diatonic21);
    let mut sim = KeySimulator::new();
    struct Sink;
    impl crate::input::simulator::KeyboardOutput for Sink {
        fn key(&mut self, _: Key, _: bool) -> Result<(), String> {
            Ok(())
        }
    }
    sim.set_output(Some(Box::new(Sink)));
    let mut input = LiveInput::default();
    input.start(1, &mut sim, &None);
    input.gate(true, &mut sim, &None);
    let now = Instant::now();
    let on = MidiMessage::On {
        channel: 0,
        pitch: 60,
        velocity: 100,
    };
    input.message(0, on, now, &settings(&mapping, true), &mut sim, &None);
    assert!(input.snapshot.pitches.is_empty());
    assert_eq!(input.snapshot.mapped_presses, 0);
    input.message(1, on, now, &settings(&mapping, false), &mut sim, &None);
    assert!(input.snapshot.mapped_held);
    assert_eq!(input.snapshot.mapped_presses, 1);
    input.message(
        1,
        MidiMessage::Off {
            channel: 0,
            pitch: 60,
        },
        now,
        &settings(&mapping, false),
        &mut sim,
        &None,
    );
    assert_eq!(input.snapshot.pitches, [60]);
    input.tick(now + Duration::from_millis(51), &mut sim, &None, 20, None);
    assert!(input.snapshot.pitches.is_empty());
    assert!(!input.snapshot.mapped_held);
    assert_eq!(input.snapshot.mapped_presses, 1);
    input.message(1, on, now, &settings(&mapping, true), &mut sim, &None);
    input.tick(now + Duration::from_secs(10), &mut sim, &None, 20, None);
    assert_eq!(input.snapshot.pitches, [60]);
    assert!(input.snapshot.mapped_held);
    input.gate(false, &mut sim, &None);
    assert!(!input.snapshot.mapped_held);
    let presses = input.snapshot.mapped_presses;
    input.message(1, on, now, &settings(&mapping, true), &mut sim, &None);
    input.gate(true, &mut sim, &None);
    assert_eq!(input.snapshot.mapped_presses, presses);
    assert!(!input.snapshot.mapped_held);
    assert!(input.snapshot.pitches.is_empty());
    assert!(input.snapshot.active);
}

#[test]
fn exact_mapping_repeated_notes_channel_panic_and_disconnect() {
    let mapping = NoteKeyMapping::new(KeyboardLayout::Diatonic21);
    let mut sim = KeySimulator::new();
    let mut input = LiveInput::default();
    let mut settings = settings(&mapping, true);
    settings.listen = true; // silent test backend; no OS input
    let now = Instant::now();
    input.start(7, &mut sim, &None);
    let on = |channel, pitch| MidiMessage::On {
        channel,
        pitch,
        velocity: 100,
    };
    input.message(7, on(0, 61), now, &settings, &mut sim, &None);
    assert!(
        input.snapshot.pitches.is_empty(),
        "no smart snapping for physical input"
    );
    for ch in [0, 0, 1] {
        input.message(7, on(ch, 60), now, &settings, &mut sim, &None);
    }
    assert_eq!(input.snapshot.mapped_presses, 0);
    assert!(!input.snapshot.mapped_held);
    input.message(
        7,
        MidiMessage::Off {
            channel: 0,
            pitch: 60,
        },
        now,
        &settings,
        &mut sim,
        &None,
    );
    assert_eq!(input.notes.len(), 2);
    input.message(
        7,
        MidiMessage::Control {
            channel: 0,
            controller: 123,
            value: 0,
        },
        now,
        &settings,
        &mut sim,
        &None,
    );
    assert_eq!(
        input.notes.len(),
        1,
        "channel panic leaves other channels intact"
    );
    input.stop(&mut sim, &None);
    assert!(input.snapshot.pitches.is_empty());
    assert!(!input.snapshot.active);
    input.start(8, &mut sim, &None);
    input.message(7, on(1, 60), now, &settings, &mut sim, &None);
    assert!(
        input.snapshot.pitches.is_empty(),
        "old connection cannot reassert notes"
    );
    settings.synth_mode = SynthMode::Raw;
    input.message(8, on(0, 61), now, &settings, &mut sim, &None);
    assert_eq!(
        input.snapshot.pitches,
        [61],
        "raw Listen Mode stays chromatic"
    );
}

#[test]
fn blocked_live_output_clears_held_preview_and_cannot_reopen_on_focus() {
    let mapping = NoteKeyMapping::new(KeyboardLayout::Diatonic21);
    let mut sim = KeySimulator::new();
    let mut input = LiveInput::default();
    let mut config = settings(&mapping, true);
    config.listen = true;
    let now = Instant::now();
    let note = MidiMessage::On {
        channel: 0,
        pitch: 60,
        velocity: 100,
    };
    input.start(1, &mut sim, &None);
    input.message(1, note, now, &config, &mut sim, &None);
    assert_eq!(input.snapshot.pitches, [60]);
    input.block(true, &mut sim, &None);
    assert!(input.snapshot.pitches.is_empty());
    input.gate(true, &mut sim, &None);
    assert!(!input.snapshot.game_allowed);
    input.message(1, note, now, &config, &mut sim, &None);
    assert!(input.snapshot.pitches.is_empty());
    config.listen = false;
    input.message(1, note, now, &config, &mut sim, &None);
    input.block(false, &mut sim, &None);
    input.gate(true, &mut sim, &None);
    assert!(input.snapshot.game_allowed);
    assert!(input.snapshot.pitches.is_empty());
    assert_eq!(input.snapshot.mapped_presses, 0);
    assert!(!input.snapshot.mapped_held);
}
