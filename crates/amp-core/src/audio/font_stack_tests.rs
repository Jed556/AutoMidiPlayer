use super::*;
use crate::audio::test_support::limited_test_font;
use std::fs::File;

fn font(name: &str) -> Arc<SoundFont> {
    let path = format!(
        "{}/../../src-tauri/resources/soundfonts/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    Arc::new(SoundFont::new(&mut File::open(path).unwrap()).unwrap())
}

#[test]
fn every_bank_uses_unity_gain_before_and_after_reset() {
    let mut stack = FontStack::new(
        vec![font("Roland GM.sf2"), font("GeneralUser GS.sf2")],
        &SynthesizerSettings::new(44100),
    ).unwrap();
    assert!(stack.synths.iter().all(|s| s.get_master_volume() == 1.0));
    stack.note_on(0, 60, 100);
    stack.render(&mut [0.0; 256], &mut [0.0; 256]);
    stack.reset();
    assert!(stack.synths.iter().all(|s| s.get_master_volume() == 1.0));
}

#[test]
fn primary_and_fallback_audio_match_a_direct_unity_gain_synth() {
    let gm = font("GeneralUser GS.sf2");
    let limited = limited_test_font();
    let settings = SynthesizerSettings::new(44100);
    for fonts in [vec![gm.clone()], vec![limited, gm.clone()]] {
        let mut stack = FontStack::new(fonts, &settings).unwrap();
        let mut reference = Synthesizer::new(&gm, &settings).unwrap();
        reference.set_master_volume(1.0);
        let mut left = [0.0; 2048];
        let mut right = [0.0; 2048];
        let mut expected_left = left;
        let mut expected_right = right;
        for _ in 0..2 {
            for (command, a, b) in [(0xC0, 78, 0), (0xB0, 7, 80),
                (0xB0, 10, 20), (0xB0, 64, 127), (0x90, 88, 100)] {
                stack.process_midi_message(5, command, a, b);
                reference.process_midi_message(5, command, a, b);
            }
            stack.render(&mut left, &mut right);
            reference.render(&mut expected_left, &mut expected_right);
            assert!(left.iter().chain(&right).any(|v| v.abs() > 0.0001));
            assert_eq!(left, expected_left);
            assert_eq!(right, expected_right);
            stack.note_off(5, 88);
            reference.note_off(5, 88);
            stack.process_midi_message(5, 0xB0, 64, 0);
            reference.process_midi_message(5, 0xB0, 64, 0);
            stack.render(&mut left, &mut right);
            reference.render(&mut expected_left, &mut expected_right);
            assert_eq!(left, expected_left);
            assert_eq!(right, expected_right);
            stack.reset();
            reference.reset();
        }
    }
}

#[test]
fn whistle_gap_uses_generaluser_and_renders_audio() {
    let mut stack = FontStack::new(
        vec![
            limited_test_font(),
            font("GeneralUser GS.sf2"),
            font("Roland GM.sf2"),
        ],
        &SynthesizerSettings::new(44100),
    )
    .unwrap();
    stack.process_midi_message(5, 0xC0, 78, 0);
    for key in 84..=93 {
        assert_eq!(stack.source(5, key, 100), Some(1));
    }
    assert_eq!(stack.source(5, 72, 100), Some(0));
    assert_eq!(stack.source(0, 60, 100), Some(0));
    stack.note_on(5, 88, 100);
    let mut l = vec![0.0; 4096];
    let mut r = l.clone();
    stack.render(&mut l, &mut r);
    assert!(l.iter().chain(&r).any(|v| v.abs() > 0.0001));
    stack.note_off(5, 88);
    stack.reset();
    assert_eq!(stack.programs[5], 0);
    assert_eq!(stack.banks[9], 128);
}

#[test]
fn order_and_disabled_gap_filling() {
    let limited = limited_test_font();
    let gm = font("Roland GM.sf2");
    let mut stack = FontStack::new(
        vec![gm.clone(), limited.clone()],
        &SynthesizerSettings::new(44100),
    )
    .unwrap();
    stack.process_midi_message(0, 0xC0, 78, 0);
    assert_eq!(stack.source(0, 88, 100), Some(0));
    let mut single = FontStack::new(vec![limited], &SynthesizerSettings::new(44100)).unwrap();
    single.process_midi_message(0, 0xC0, 78, 0);
    single.note_on(0, 88, 100);
    let mut l = vec![0.0; 1024];
    let mut r = l.clone();
    single.render(&mut l, &mut r);
    assert!(l.iter().chain(&r).all(|v| *v == 0.0));
}

#[test]
fn bank_drum_and_velocity_coverage() {
    let limited = limited_test_font();
    assert!(FontStack::covers(&limited, 0, 0, 60, 100));
    assert!(!FontStack::covers(&limited, 0, 78, 88, 100));
    assert!(!FontStack::covers(&limited, 0, 0, 60, 128));
    assert!(FontStack::covers(&limited, 128, 0, 38, 100));
    let mut stack = FontStack::new(
        vec![limited, font("Roland GM.sf2")],
        &SynthesizerSettings::new(44100),
    )
    .unwrap();
    stack.process_midi_message(0, 0xB0, 0, 127);
    assert_eq!(stack.source(0, 60, 100), Some(0));
    assert_eq!(stack.source(9, 38, 100), Some(0));
    stack.note_on(-1, 60, 100); // malformed channels must not panic
}

#[test]
fn fallback_is_not_doubled_and_receives_controllers_and_releases() {
    let limited = limited_test_font();
    let gm = font("GeneralUser GS.sf2");
    let settings = SynthesizerSettings::new(44100);
    let mut stack = FontStack::new(vec![limited, gm.clone()], &settings).unwrap();
    let mut reference = FontStack::new(vec![gm], &settings).unwrap();
    for synth in [&mut stack, &mut reference] {
        synth.process_midi_message(5, 0xC0, 78, 0);
        synth.process_midi_message(5, 0xB0, 7, 80);
        synth.process_midi_message(5, 0xB0, 10, 20);
        synth.process_midi_message(5, 0xB0, 64, 127);
        synth.note_on(5, 88, 100);
    }
    let mut l = vec![0.0; 2048];
    let mut r = l.clone();
    let mut expected_l = l.clone();
    let mut expected_r = r.clone();
    stack.render(&mut l, &mut r);
    reference.render(&mut expected_l, &mut expected_r);
    assert_eq!(l, expected_l);
    assert_eq!(r, expected_r);
    for synth in [&mut stack, &mut reference] {
        synth.note_off(5, 88);
        synth.process_midi_message(5, 0xB0, 64, 0);
    }
    stack.render(&mut l, &mut r);
    reference.render(&mut expected_l, &mut expected_r);
    assert_eq!(l, expected_l);
    assert_eq!(r, expected_r);
}
