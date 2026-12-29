use super::*;
use std::{fs::File, time::Instant};

fn font(name: &str) -> Arc<SoundFont> {
    Arc::new(
        SoundFont::new(
            &mut File::open(format!(
                "{}/../../src-tauri/resources/soundfonts/{name}",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap(),
        )
        .unwrap(),
    )
}
fn stack(sf: Arc<SoundFont>) -> Box<FontStack> {
    Box::new(FontStack::new(vec![sf], &SynthesizerSettings::new(SAMPLE_RATE as i32)).unwrap())
}
fn engine(sf: Arc<SoundFont>) -> (SynthEngine, Sender<AudioCommand>) {
    let (tx, rx) = unbounded();
    (SynthEngine::new(Some(sf), rx), tx)
}
fn render(engine: &mut SynthEngine) -> Vec<f32> {
    let mut out = Vec::with_capacity(BLOCK_SIZE * 2);
    engine.render_block(&mut out);
    out
}

#[test]
fn chord_preview_matches_steel_string_guitar_and_leaves_the_midi_voice_intact() {
    let gm = font("GeneralUser GS.sf2");
    let (mut actual, tx) = engine(gm.clone());
    let (mut reference, expected) = engine(gm);
    let set_preset = |sender: &Sender<AudioCommand>, bank, program| {
        sender
            .send(AudioCommand::ControlChange {
                channel: 5,
                controller: 0,
                value: bank,
            })
            .unwrap();
        sender
            .send(AudioCommand::ProgramChange {
                channel: 5,
                program,
            })
            .unwrap();
    };
    // The source can change banks and instruments during the song. Compare
    // with the GM steel-string preset, then a normal note on that channel.
    for (bank, program) in [(8, 0), (0, 40)] {
        set_preset(&tx, bank, program);
        set_preset(&expected, 0, 25);
        tx.send(AudioCommand::GmNoteOn {
            channel: 5,
            note: 60,
            velocity: 88,
            program: 25,
        })
        .unwrap();
        expected
            .send(AudioCommand::NoteOn {
                channel: 5,
                note: 60,
                velocity: 88,
            })
            .unwrap();
        // The mixer's lookahead delays the audio by one block.
        let mut audible = false;
        for _ in 0..8 {
            let samples = render(&mut actual);
            audible |= samples.iter().any(|s| s.abs() > 0.0001);
            assert_eq!(samples, render(&mut reference));
        }
        assert!(audible);
        assert_eq!(actual.channel_programs[5], program);
        assert_eq!(actual.channel_controllers[5].get(&0), Some(&bank));
        set_preset(&expected, bank, program);
        for sender in [&tx, &expected] {
            sender
                .send(AudioCommand::NoteOn {
                    channel: 5,
                    note: 67,
                    velocity: 92,
                })
                .unwrap();
        }
        for _ in 0..8 {
            assert_eq!(render(&mut actual), render(&mut reference));
        }
        for sender in [&tx, &expected] {
            sender.send(AudioCommand::AllNotesOff).unwrap();
        }
    }
}

fn capture_preview() -> (AudioSynth, Receiver<AudioCommand>) {
    let (cmd_tx, cmd_rx) = unbounded();
    let synth = AudioSynth {
        loader: Arc::new(FontLoader::new(cmd_tx.clone(), SAMPLE_RATE, None)),
        cmd_tx,
        source: 0,
        ownership: Arc::default(),
        output_status: Arc::default(),
        preview_engine: Default::default(),
    };
    (synth, cmd_rx)
}

#[test]
fn inferred_pad_preview_plays_the_entire_chord_without_a_lead_accent() {
    use crate::input::mapping::{ChordBinding, ChordPad};
    use crate::{parse_key_stroke, KeyboardLayout, NoteKeyMapping, PlaybackEngine};

    // Two single notes in different octaves (G2, B5) resolve to the same G7 pad.
    let song = crate::midi::parse_midi_bytes(
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x14\
          \0\x95\x2b\x60\x50\x85\x2b\0\x10\x95\x53\x50\x50\x85\x53\0\0\xff\x2f\0",
    )
    .unwrap();
    let mapping =
        NoteKeyMapping::from_pairs(KeyboardLayout::Diatonic21, &[]).with_chord_bindings(vec![
            ChordPad {
                slot: 6,
                pitch_classes: vec![2, 5, 7, 11],
                binding: ChordBinding::Key(parse_key_stroke("u").unwrap()),
                bass_pitch_class: None,
            },
        ]);
    let (synth, commands) = capture_preview();
    let player = PlaybackEngine::new(Some(song), mapping, false, Some(synth), |_| {});
    player.set_listen_mode(true);
    player.set_synth_mode(SynthMode::Adapted);
    player.set_track_volume(0, 0.5);
    player.set_speed(4.0);
    player.play();
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut attacks = Vec::new();
    while attacks.len() < 8 {
        match commands
            .recv_deadline(deadline)
            .expect("two full G7 strums")
        {
            AudioCommand::GmNoteOn {
                channel: 5,
                note,
                velocity,
                program: 25,
            } => {
                attacks.push((note, velocity));
            }
            AudioCommand::NoteOn { .. } | AudioCommand::GmNoteOn { .. } => {
                panic!("unexpected voice")
            }
            _ => {}
        }
    }
    for (strum, level) in attacks.as_chunks::<4>().0.iter().zip([48, 40]) {
        assert_eq!(*strum, [62, 65, 67, 71].map(|note| (note, level)));
    }
}

#[test]
fn steel_string_preview_is_scoped_to_adapted_chords_for_playback_and_manual_taps() {
    use crate::{KeyboardLayout, KeyboardLayoutJson, NoteKeyMapping, PlaybackEngine};
    // A C major chord on channel 5 with a violin program change.
    let song = crate::midi::parse_midi_bytes(
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x1f\0\xc5\x28\
          \0\x95\x3c\x60\0\x95\x40\x60\0\x95\x43\x60\
          \x60\x85\x3c\0\0\x85\x40\0\0\x85\x43\0\0\xff\x2f\0",
    )
    .unwrap();
    let base = NoteKeyMapping::from_pairs(KeyboardLayout::Chromatic36, &[]);
    let pads = base.clone().with_chord_pads(
        &serde_json::from_str(include_str!("../../../../src-tauri/resources/defaults/Games/Genshin Impact/Instruments/Strings/Ukulele.json")).unwrap(),
        &serde_json::from_str(include_str!("../../../../src-tauri/resources/defaults/KeyboardLayouts/Genshin_QWERTY_Chords.json")).unwrap(),
    );
    let mini_guitar = base.clone().with_chord_pads(
        &serde_json::from_str(include_str!("../../../../src-tauri/resources/defaults/Games/Petit Planet/Instruments/Strings/Guitar.json")).unwrap(),
        &serde_json::from_str(include_str!("../../../../src-tauri/resources/defaults/KeyboardLayouts/PetitPlanet_QWERTY_Chords.json")).unwrap(),
    );
    let guitar = serde_json::from_str(include_str!("../../../../src-tauri/resources/defaults/Games/Neverness to Everness/Instruments/Strings/Guitar.json")).unwrap();
    let wheel: KeyboardLayoutJson = serde_json::from_str(include_str!(
        "../../../../src-tauri/resources/defaults/KeyboardLayouts/NTE_Chord_Wheel.json"
    ))
    .unwrap();
    let fretboard = serde_json::from_str(include_str!(
        "../../../../src-tauri/resources/defaults/KeyboardLayouts/NTE_Fret_Wheel.json"
    ))
    .unwrap();
    let chords = base
        .clone()
        .with_guitar_chords(&guitar, &wheel, &fretboard, false);
    let mixed = base
        .clone()
        .with_guitar_chords(&guitar, &wheel, &fretboard, true);
    let frets = base.with_frets(&guitar, &fretboard, wheel.chord_wheel.as_ref().unwrap());
    let keyboard = NoteKeyMapping::new(KeyboardLayout::Chromatic36);
    for (mapping, mode, program) in [
        (pads.clone(), SynthMode::Adapted, Some(25)),
        (mini_guitar, SynthMode::Adapted, Some(25)),
        (chords.clone(), SynthMode::Adapted, Some(25)),
        (pads, SynthMode::Raw, None),
        (chords, SynthMode::Raw, None),
        (mixed, SynthMode::Adapted, None),
        (frets, SynthMode::Adapted, None),
        (keyboard, SynthMode::Adapted, None),
    ] {
        let (synth, cmd_rx) = capture_preview();
        let player = PlaybackEngine::new(Some(song.clone()), mapping, false, Some(synth), |_| {});
        player.set_listen_mode(true);
        player.set_synth_mode(mode);
        player.tap_note(71, true);
        player.play();
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut attacks = Vec::new();
        while attacks.len() < 4 {
            match cmd_rx
                .recv_deadline(deadline)
                .expect("manual and song preview")
            {
                AudioCommand::NoteOn { channel, .. } => attacks.push((channel, None)),
                AudioCommand::GmNoteOn {
                    channel, program, ..
                } => attacks.push((channel, Some(program))),
                _ => {}
            }
        }
        assert_eq!(
            attacks,
            [(0, program), (5, program), (5, program), (5, program)]
        );
    }
}

#[test]
fn discovery_preview_matches_library_stereo_levels_across_chunks() {
    // A quiet middle C held for one second (covers four preview chunks).
    let midi = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0d\0\x90\x3c\x28\x81\x40\x80\x3c\0\0\xff\x2f\0";
    let (library, tx) = engine(font("GeneralUser GS.sf2"));
    let library = Arc::new(Mutex::new(library));
    let synth = AudioSynth {
        loader: Arc::new(FontLoader::new(tx.clone(), SAMPLE_RATE, None)),
        cmd_tx: tx.clone(), source: 0, ownership: Arc::default(), output_status: Arc::default(),
        preview_engine: Arc::downgrade(&library),
    };
    let mut preview = synth.open_midi_preview(midi).unwrap();
    tx.send(AudioCommand::NoteOn { channel: 0, note: 60, velocity: 40 }).unwrap();
    for (volume, normalize) in [(1.0, true), (0.4, false), (1.5, true), (0.0, true)] {
        synth.set_master_volume(volume);
        synth.set_volume_normalization(normalize);
        let mut expected = Vec::new();
        for _ in 0..crate::audio::MidiPreview::CHUNK_FRAMES / BLOCK_SIZE {
            expected.extend(render(&mut lock_engine(&library)));
        }
        let levels = synth.preview_levels().unwrap();
        assert_eq!(levels, (volume, normalize));
        let actual = preview.read(levels.0, levels.1);
        if volume > 0.0 {
            assert!(actual.iter().any(|v| v.abs() > 0.001));
        }
        assert_eq!(actual, expected);
    }
}

#[test]
fn song_resets_and_preview_expiration_preserve_physical_midi_voices() {
    let (tx, rx) = unbounded();
    let song = AudioSynth { loader: Arc::new(FontLoader::new(tx.clone(), SAMPLE_RATE, None)),
        cmd_tx: tx, source: 0, ownership: Arc::default(), preview_engine: Default::default(), output_status: Arc::default() };
    let live = song.for_source(1);
    let preview = song.for_source(2);
    song.note_on(0, 60, 90);
    live.note_on(0, 60, 100);
    preview.note_on(0, 60, 100);
    rx.try_iter().for_each(drop);
    song.reset(); preview.note_off(0, 60);
    let commands: Vec<_> = rx.try_iter().collect();
    assert!(!commands.iter().any(|c| matches!(c, AudioCommand::AllNotesOff | AudioCommand::Reset | AudioCommand::NoteOff { channel: 0, note: 60 })));
    live.note_off(0, 60);
    assert!(matches!(rx.recv().unwrap(), AudioCommand::NoteOff { channel: 0, note: 60 }));
}

#[test]
fn channel_resets_preserve_another_sources_notes_and_pedals() {
    let (tx, rx) = unbounded();
    let song = AudioSynth { loader: Arc::new(FontLoader::new(tx.clone(), SAMPLE_RATE, None)),
        cmd_tx: tx, source: 0, ownership: Arc::default(), preview_engine: Default::default(), output_status: Arc::default() };
    let live = song.for_source(1);
    live.note_on(0, 60, 100);
    live.control_change(0, 64, 127);
    song.note_on(0, 60, 100);
    rx.try_iter().for_each(drop);
    song.control_change(0, 121, 0);
    song.control_change(0, 120, 0);
    let commands: Vec<_> = rx.try_iter().collect();
    assert!(!commands.iter().any(|c| matches!(c, AudioCommand::NoteOff { channel: 0, note: 60 } | AudioCommand::AllNotesOff)));
    assert!(commands.iter().any(|c| matches!(c, AudioCommand::ControlChange { channel: 0, controller: 64, value: 127 })));
    live.note_off(0, 60);
    assert!(matches!(rx.recv().unwrap(), AudioCommand::NoteOff { channel: 0, note: 60 }));
}

#[test]
fn clearing_deleted_soundfonts_silences_active_and_retiring_stacks_and_allows_recovery() {
    let sf = font("Roland GM.sf2");
    let (mut audio, tx) = engine(sf.clone());
    tx.send(AudioCommand::NoteOn { channel: 0, note: 60, velocity: 100 }).unwrap();
    render(&mut audio);
    audio.replace_fonts(stack(sf.clone()));
    assert!(!audio.retiring.is_empty());
    let loader = Arc::new(FontLoader::new(tx.clone(), SAMPLE_RATE, None));
    let synth = AudioSynth { loader, cmd_tx: tx, source: 0, ownership: Arc::default(), preview_engine: Default::default(), output_status: Arc::default() };
    let pending = synth.loader.submit(FontInput::Fonts(vec![sf.clone()])).unwrap();
    synth.clear_soundfonts();
    assert!(await_handoff(&mut audio, &pending).is_err(), "a pending load must not restore deleted fonts");
    assert!(render(&mut audio).iter().all(|sample| *sample == 0.0));
    assert!(audio.synth.is_none());
    assert!(audio.retiring.is_empty());
    audio.replace_fonts(stack(sf));
    synth.note_on(0, 60, 100);
    let mut audible = false;
    for _ in 0..10 { audible |= render(&mut audio).iter().any(|sample| sample.abs() > 0.0001); }
    assert!(audible);
}

#[test]
fn preview_taps_stay_short_when_midi_sustain_arrives_after_playback_starts() {
    use crate::{KeyboardLayout, NoteKeyMapping, ParsedMidi, PlaybackEngine, PlayerEvent, TempoMap, TimedNoteEvent};
    use crate::midi::{ControlEventKind, TimedControlEvent};
    use std::sync::mpsc;

    let sf = font("Roland GM.sf2");
    for (mode, follow_timing) in [(SynthMode::Adapted, true), (SynthMode::Adapted, false), (SynthMode::Raw, true)] {
        let (mut audio, cmd_tx) = engine(sf.clone());
        let synth = AudioSynth { loader: Arc::new(FontLoader::new(cmd_tx.clone(), SAMPLE_RATE, None)), cmd_tx, source: 0, ownership: Arc::default(), preview_engine: Default::default(), output_status: Arc::default() };
        let event = |time_us, note, is_note_on| TimedNoteEvent {
            time_us, note, is_note_on, channel: 0, track_index: 0,
            velocity: if is_note_on { 90 } else { 0 },
        };
        let song = ParsedMidi {
            title: "Sustain after preview taps".into(), duration_us: 2_000_000,
            bpm: 120.0, ppqn: 480, tracks: vec![],
            events: vec![event(0, 60, true), event(100_000, 60, false),
                event(200_000, 64, true), event(600_000, 64, false)],
            control_events: vec![
                TimedControlEvent { time_us: 150_000, channel: 0,
                    kind: ControlEventKind::ControlChange { controller: 64, value: 127 } },
                TimedControlEvent { time_us: 2_000_000, channel: 0,
                    kind: ControlEventKind::ControlChange { controller: 64, value: 0 } },
            ],
            tempo_map: TempoMap::new(480, &[]), key_signatures: vec![],
            guitar_pro: None,
        };
        let (tx, rx) = mpsc::channel();
        let player = PlaybackEngine::new(Some(song), NoteKeyMapping::new(KeyboardLayout::Diatonic21),
            false, Some(synth), move |event| {
                if matches!(event, PlayerEvent::NoteHit { note: 64, is_on: false }) { let _ = tx.send(()); }
            });
        player.set_listen_mode(true);
        player.set_synth_mode(mode);
        player.set_game_preview_follow_note_timing(follow_timing);
        player.set_note_timing(false, 0);
        player.set_hold_delay_ms(50);
        player.play();
        rx.recv_timeout(Duration::from_secs(2)).expect("second note release");
        render(&mut audio);
        assert_eq!(audio.synth.as_ref().unwrap().has_pending_notes(),
            mode == SynthMode::Raw || !follow_timing,
            "MIDI sustain must not extend game-preview taps, but must still work for MIDI timing");
    }
}

#[test]
fn game_durations_clear_sustain_and_preserve_midi_pedals_across_font_changes() {
    let sf = font("Roland GM.sf2");
    let (mut audio, tx) = engine(sf.clone());
    tx.send(AudioCommand::ControlChange { channel: 0, controller: 64, value: 127 }).unwrap();
    tx.send(AudioCommand::ControlChange { channel: 0, controller: 66, value: 127 }).unwrap();
    tx.send(AudioCommand::NoteOn { channel: 0, note: 60, velocity: 90 }).unwrap();
    tx.send(AudioCommand::NoteOff { channel: 0, note: 60 }).unwrap();
    render(&mut audio);
    assert!(audio.synth.as_ref().unwrap().has_pending_notes());

    tx.send(AudioCommand::SetEnforceNoteDurations(true)).unwrap();
    render(&mut audio);
    assert!(!audio.synth.as_ref().unwrap().has_pending_notes(), "enabling must clear an already latched pedal");
    assert_eq!(audio.channel_controllers[0].get(&64), Some(&127));
    assert_eq!(audio.effective_controller_value(66, 127), 0);
    assert_eq!(audio.effective_controller_value(7, 80), 80, "volume and other controllers remain intact");

    audio.replace_fonts(stack(sf));
    tx.send(AudioCommand::NoteOn { channel: 0, note: 64, velocity: 90 }).unwrap();
    tx.send(AudioCommand::NoteOff { channel: 0, note: 64 }).unwrap();
    render(&mut audio);
    assert!(!audio.synth.as_ref().unwrap().has_pending_notes(), "font replacement must retain duration enforcement");
    assert!(audio.retiring.iter().all(|tail| !tail.stack.has_pending_notes()));

    tx.send(AudioCommand::SetEnforceNoteDurations(false)).unwrap();
    tx.send(AudioCommand::NoteOn { channel: 0, note: 67, velocity: 90 }).unwrap();
    tx.send(AudioCommand::NoteOff { channel: 0, note: 67 }).unwrap();
    render(&mut audio);
    assert!(audio.synth.as_ref().unwrap().has_pending_notes(), "disabling must restore cached MIDI sustain");
    assert_eq!(audio.effective_controller_value(66, 127), 127);

    tx.send(AudioCommand::ControlChange { channel: 0, controller: 64, value: 0 }).unwrap();
    render(&mut audio);
    assert!(!audio.synth.as_ref().unwrap().has_pending_notes());
}

#[test]
fn rapid_track_muting_sends_note_off_only_after_the_last_shared_synth_owner() {
    use crate::{KeyboardLayout, NoteKeyMapping, ParsedMidi, PlaybackEngine, PlayerEvent, TempoMap, TimedNoteEvent};
    use std::sync::mpsc;

    for mode in [SynthMode::Adapted, SynthMode::Raw] {
        // Capture synth commands without opening an audio device or sending keys.
        let (cmd_tx, cmd_rx) = unbounded();
        let synth = AudioSynth { loader: Arc::new(FontLoader::new(cmd_tx.clone(), SAMPLE_RATE, None)), cmd_tx, source: 0, ownership: Arc::default(), preview_engine: Default::default(), output_status: Arc::default() };
        let event = |time_us, track_index, is_note_on| TimedNoteEvent {
            time_us, track_index, channel: 0, note: 60, velocity: if is_note_on { 90 } else { 0 }, is_note_on,
        };
        let song = ParsedMidi {
            title: "Muted synth owners".into(), duration_us: 5_000_000, bpm: 120.0, ppqn: 480, tracks: vec![],
            events: vec![event(0, 0, true), event(0, 1, true), event(5_000_000, 0, false), event(5_000_000, 1, false)],
            control_events: vec![], tempo_map: TempoMap::new(480, &[]), key_signatures: vec![],
            guitar_pro: None,
        };
        let (tx, rx) = mpsc::channel();
        let player = PlaybackEngine::new(Some(song), NoteKeyMapping::new(KeyboardLayout::Diatonic21),
            false, Some(synth), move |event| { let _ = tx.send(event); });
        player.set_listen_mode(true);
        player.set_synth_mode(mode);
        player.set_note_timing(true, 0);
        let wait_for_tracks = |count| {
            let deadline = Instant::now() + Duration::from_secs(1);
            loop {
                let event = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("track notes");
                if matches!(event, PlayerEvent::ActiveTrackNotes(notes) if notes.len() == count) { break; }
            }
        };
        player.play();
        wait_for_tracks(2);
        assert_eq!(cmd_rx.try_iter().filter(|cmd| matches!(cmd, AudioCommand::NoteOn { channel: 0, note: 60, .. })).count(), 2);
        for _ in 0..20 {
            player.set_track_muted(0, true);
            player.set_track_muted(0, false);
        }
        wait_for_tracks(1);
        assert!(!cmd_rx.try_iter().any(|cmd| matches!(cmd, AudioCommand::NoteOff { .. })),
            "muting one track must preserve another track's shared channel and pitch");
        player.set_track_muted(1, true);
        wait_for_tracks(0);
        assert_eq!(cmd_rx.try_iter().filter(|cmd| matches!(cmd, AudioCommand::NoteOff { channel: 0, note: 60 })).count(), 1);
    }
}

#[test]
fn reused_output_buffer_contains_only_the_current_audio_block() {
    let (_tx, rx) = unbounded();
    let mut engine = SynthEngine::new(None, rx);
    let mut output = vec![0.75; BLOCK_SIZE * 2];
    for _ in 0..64 {
        engine.render_block(&mut output);
        assert_eq!(
            output.len(),
            BLOCK_SIZE * 2,
            "old samples must be replaced, not appended"
        );
        assert!(output.iter().all(|sample| *sample == 0.0));
    }
}

#[test]
fn streaming_source_never_replays_old_audio_across_switch_stop_and_restart() {
    let limited = crate::audio::test_support::limited_test_font();
    let gm = font("GeneralUser GS.sf2");
    let (stream_engine, tx) = engine(limited.clone());
    let shared = Arc::new(Mutex::new(stream_engine));
    let mut source = SynthSource::new(shared.clone());
    let (mut reference, ref_tx) = engine(limited);
    for block in 0..48 {
        if block == 8 {
            lock_engine(&shared).replace_fonts(stack(gm.clone()));
            reference.replace_fonts(stack(gm.clone()));
        }
        for sender in [&tx, &ref_tx] {
            match block {
                0 | 24 => {
                    send(
                        sender,
                        AudioCommand::ProgramChange {
                            channel: 0,
                            program: 78,
                        },
                    );
                    send(
                        sender,
                        AudioCommand::NoteOn {
                            channel: 0,
                            note: 72,
                            velocity: 90,
                        },
                    );
                }
                12 => send(
                    sender,
                    AudioCommand::NoteOff {
                        channel: 0,
                        note: 72,
                    },
                ),
                16 => send(sender, AudioCommand::AllNotesOff),
                32 => send(sender, AudioCommand::Reset),
                _ => {}
            }
        }
        let expected = render(&mut reference);
        let actual: Vec<_> = source.by_ref().take(BLOCK_SIZE * 2).collect();
        assert_eq!(
            source.block_buffer.len(),
            BLOCK_SIZE * 2,
            "streaming buffer grew at block {block}"
        );
        assert!(
            actual == expected,
            "stream replayed stale or duplicated samples at block {block}"
        );
        if (16..24).contains(&block) || block >= 32 {
            assert!(
                actual.iter().all(|sample| *sample == 0.0),
                "stop/reset left stale audio at block {block}"
            );
        }
    }
}

fn send(tx: &Sender<AudioCommand>, cmd: AudioCommand) {
    tx.send(cmd).unwrap();
}

#[test]
fn sounding_note_is_sample_identical_across_handoff_and_new_notes_use_new_font() {
    let limited = crate::audio::test_support::limited_test_font();
    let gm = font("GeneralUser GS.sf2");
    let (mut switched, tx) = engine(limited.clone());
    let (mut reference, ref_tx) = engine(limited);
    // Compare the linear font mix; normalization intentionally depends on mix level.
    switched.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);
    reference.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);
    for sender in [&tx, &ref_tx] {
        send(
            sender,
            AudioCommand::ProgramChange {
                channel: 0,
                program: 78,
            },
        );
        send(
            sender,
            AudioCommand::ControlChange {
                channel: 0,
                controller: 64,
                value: 127,
            },
        );
        send(
            sender,
            AudioCommand::NoteOn {
                channel: 0,
                note: 72,
                velocity: 90,
            },
        );
    }
    for _ in 0..8 {
        assert_eq!(render(&mut switched), render(&mut reference));
    }
    switched.replace_fonts(stack(gm.clone()));
    assert_eq!(switched.retiring.len(), 1);
    for _ in 0..8 {
        assert_eq!(render(&mut switched), render(&mut reference));
    }
    for sender in [&tx, &ref_tx] {
        send(
            sender,
            AudioCommand::NoteOff {
                channel: 0,
                note: 72,
            },
        );
    }
    for _ in 0..8 {
        assert_eq!(render(&mut switched), render(&mut reference));
    }
    assert!(
        switched.retiring[0].stack.has_pending_notes(),
        "sustain keeps retiring notes alive"
    );
    // A new whistle note in the limited fixture's gap must go only to the new SoundFont.
    send(
        &tx,
        AudioCommand::NoteOn {
            channel: 0,
            note: 88,
            velocity: 100,
        },
    );
    let (mut new_reference, new_tx) = engine(gm);
    new_reference.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);
    send(
        &new_tx,
        AudioCommand::ProgramChange {
            channel: 0,
            program: 78,
        },
    );
    send(
        &new_tx,
        AudioCommand::ControlChange {
            channel: 0,
            controller: 64,
            value: 127,
        },
    );
    send(
        &new_tx,
        AudioCommand::NoteOn {
            channel: 0,
            note: 88,
            velocity: 100,
        },
    );
    for _ in 0..8 {
        let old = render(&mut reference);
        let new = render(&mut new_reference);
        let mixed = render(&mut switched);
        for ((a, b), actual) in old.into_iter().zip(new).zip(mixed) {
            assert!((actual - (a + b).clamp(-1.0, 1.0)).abs() < 0.000001);
        }
    }
    send(
        &tx,
        AudioCommand::NoteOff {
            channel: 0,
            note: 88,
        },
    );
    send(
        &tx,
        AudioCommand::ControlChange {
            channel: 0,
            controller: 64,
            value: 0,
        },
    );
    // Release and effect tails are allowed to finish, not cut at the switch.
    for _ in 0..10000 {
        render(&mut switched);
        if switched.retiring.is_empty() {
            break;
        }
    }
    assert!(switched.retiring.is_empty());
}

#[test]
fn held_silent_notes_are_not_reclaimed_and_panic_and_reset_silence_every_stack() {
    let sf = font("Roland GM.sf2");
    let (mut engine, tx) = engine(sf.clone());
    send(
        &tx,
        AudioCommand::ControlChange {
            channel: 0,
            controller: 7,
            value: 0,
        },
    );
    send(
        &tx,
        AudioCommand::ProgramChange {
            channel: 0,
            program: 78,
        },
    );
    send(
        &tx,
        AudioCommand::NoteOn {
            channel: 0,
            note: 72,
            velocity: 100,
        },
    );
    render(&mut engine);
    engine.replace_fonts(stack(sf.clone()));
    for _ in 0..100 {
        render(&mut engine);
    }
    assert_eq!(engine.retiring.len(), 1);
    send(&tx, AudioCommand::AllNotesOff);
    assert!(render(&mut engine).iter().all(|v| *v == 0.0));
    assert!(engine.retiring.is_empty());
    assert_eq!(engine.channel_programs[0], 78);
    // Panic preserves channel programs/volume for playback that follows.
    send(
        &tx,
        AudioCommand::ControlChange {
            channel: 0,
            controller: 7,
            value: 100,
        },
    );
    send(
        &tx,
        AudioCommand::NoteOn {
            channel: 0,
            note: 72,
            velocity: 100,
        },
    );
    render(&mut engine); // Fill the short peak-protection lookahead after panic.
    assert!(render(&mut engine).iter().any(|v| v.abs() > 0.00001));
    engine.replace_fonts(stack(sf));
    send(&tx, AudioCommand::Reset);
    assert!(render(&mut engine).iter().all(|v| *v == 0.0));
    assert!(engine.retiring.is_empty());
    assert_eq!(engine.channel_programs, [0; 16]);
}

fn await_handoff(
    engine: &mut SynthEngine,
    rx: &Receiver<Result<(), String>>,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        render(engine);
        if let Ok(result) = rx.try_recv() {
            return result;
        }
        assert!(Instant::now() < deadline, "loader must acknowledge handoff");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn initial_bank_is_reused_in_saved_order_only_for_the_first_restore() {
    let banks = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/soundfonts");
    let default = banks.join("GeneralUser GS.sf2");
    let (font, startup) = StartupFont::open(default.clone()).unwrap();
    let (mut engine, tx) = engine(font.clone());
    let loader = FontLoader::new(tx, SAMPLE_RATE, Some(startup));

    let restore = loader
        .submit(FontInput::Paths(vec![banks.join("Roland GM.sf2"), default.clone()]))
        .unwrap();
    await_handoff(&mut engine, &restore).unwrap();
    let stack = &engine.synth.as_ref().unwrap().fonts;
    assert_eq!(stack.len(), 2);
    assert!(!Arc::ptr_eq(&stack[0], &font));
    assert!(Arc::ptr_eq(&stack[1], &font));

    let reload = loader.submit(FontInput::Paths(vec![default])).unwrap();
    await_handoff(&mut engine, &reload).unwrap();
    assert!(!Arc::ptr_eq(&engine.synth.as_ref().unwrap().fonts[0], &font));
}

#[test]
fn cancelled_restore_does_not_reuse_the_initial_bank() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/soundfonts/Roland GM.sf2");
    let (font, startup) = StartupFont::open(path.clone()).unwrap();
    let (mut engine, tx) = engine(font.clone());
    let loader = FontLoader::new(tx, SAMPLE_RATE, Some(startup));
    loader.cancel_pending();
    let reload = loader.submit(FontInput::Paths(vec![path])).unwrap();
    await_handoff(&mut engine, &reload).unwrap();
    assert!(!Arc::ptr_eq(&engine.synth.as_ref().unwrap().fonts[0], &font));
}

#[test]
fn preparation_is_background_acknowledged_latest_wins_and_failure_keeps_playback() {
    let sf = font("Roland GM.sf2");
    let (mut engine, tx) = engine(sf.clone());
    let loader = FontLoader::new(tx.clone(), SAMPLE_RATE, None);
    send(
        &tx,
        AudioCommand::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        },
    );
    render(&mut engine);
    let failed = loader
        .submit(FontInput::Paths(vec![std::path::PathBuf::from(
            "does-not-exist.sf2",
        )]))
        .unwrap();
    assert!(await_handoff(&mut engine, &failed).is_err());
    assert!(engine.retiring.is_empty());
    assert!(render(&mut engine).iter().any(|v| v.abs() > 0.00001));
    let mut pending = Vec::new();
    for _ in 0..8 {
        pending.push(loader.submit(FontInput::Fonts(vec![sf.clone()])).unwrap());
    }
    // Preparation alone cannot replace a live synth before the audio block.
    std::thread::sleep(Duration::from_millis(50));
    assert!(pending.last().unwrap().try_recv().is_err());
    await_handoff(&mut engine, pending.last().unwrap()).unwrap();
    for old in &pending[..pending.len() - 1] {
        assert!(old.recv_timeout(Duration::from_secs(1)).unwrap().is_err());
    }
    assert_eq!(
        engine.retiring.len(),
        1,
        "superseded stacks never become active"
    );
}

#[test]
fn handoff_restores_latest_controllers_and_applies_master_volume_to_both_stacks() {
    let sf = font("Roland GM.sf2");
    let (mut switched, tx) = engine(sf.clone());
    let (mut reference, ref_tx) = engine(sf.clone());
    switched.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);
    reference.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);
    for sender in [&tx, &ref_tx] {
        send(
            sender,
            AudioCommand::ProgramChange {
                channel: 0,
                program: 78,
            },
        );
        send(
            sender,
            AudioCommand::NoteOn {
                channel: 0,
                note: 72,
                velocity: 100,
            },
        );
    }
    render(&mut switched);
    render(&mut reference);
    // Pretend preparation took time: use the state at handoff, not at request time.
    let prepared = stack(sf);
    for sender in [&tx, &ref_tx] {
        for (controller, value) in [(7, 70), (10, 20), (11, 85)] {
            send(
                sender,
                AudioCommand::ControlChange {
                    channel: 0,
                    controller,
                    value,
                },
            );
        }
    }
    switched.process_pending_commands();
    reference.process_pending_commands();
    switched.replace_fonts(prepared);
    let actual = render(&mut switched);
    let expected = render(&mut reference);
    assert_eq!(actual, expected, "controllers reach retiring voices");
    switched.master_volume = 0.25;
    // Let the delayed output adopt the new volume before comparing the mix.
    render(&mut switched);
    render(&mut reference);
    let mut fresh = stack(font("Roland GM.sf2"));
    reference.restore_channels(&mut fresh);
    switched.synth.as_mut().unwrap().note_on(0, 74, 90);
    fresh.note_on(0, 74, 90);
    let mut l = vec![0.0; BLOCK_SIZE];
    let mut r = l.clone();
    let mut fresh_output = Vec::with_capacity(BLOCK_SIZE * 2);
    let mut fresh_normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);
    let default_volume = reference.master_volume;
    for _ in 0..4 {
        let old = render(&mut reference);
        fresh.render(&mut l, &mut r);
        fresh_output.clear();
        fresh_normalizer.process(&l, &r, 1.0, true, &mut fresh_output);
        let mixed = render(&mut switched);
        for (j, &new) in fresh_output.iter().enumerate() {
            assert!(
                (mixed[j] - ((old[j] / default_volume + new) * 0.25).clamp(-1.0, 1.0)).abs()
                    < 0.000001
            );
        }
    }
}

#[test]
fn output_supervisor_reports_outage_recovery_and_shutdown_without_a_device() {
    let status = Arc::new(Mutex::new(ServiceStatus::new(ServiceState::Ready)));
    let worker_status = status.clone();
    let (control, receiver) = unbounded();
    let (opened, attempts) = unbounded();
    let (results, next_result) = unbounded();
    let (recovered, recovery) = unbounded();
    let worker = std::thread::spawn(move || supervise_output(Some(()), receiver, worker_status,
        || { opened.send(()).unwrap(); next_result.recv().unwrap() },
        |_| false, |is_recovery| { if is_recovery { recovered.send(()).unwrap(); } }, Duration::ZERO));
    let assert_state = |expected| {
        let deadline = Instant::now() + Duration::from_secs(2);
        while status.lock().unwrap().state != expected {
            assert!(Instant::now() < deadline, "status did not become {expected:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    control.send(OutputControl::Rebuild).unwrap();
    attempts.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_state(ServiceState::Reconnecting);
    results.send(Err(AudioError::StreamInit("device unplugged".into()))).unwrap();
    assert_state(ServiceState::Unavailable);
    assert!(status.lock().unwrap().detail.as_deref().unwrap().contains("device unplugged"));
    control.send(OutputControl::Rebuild).unwrap();
    attempts.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_state(ServiceState::Reconnecting);
    results.send(Ok(())).unwrap();
    recovery.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_state(ServiceState::Ready);
    assert!(status.lock().unwrap().detail.is_none());
    control.send(OutputControl::Shutdown).unwrap();
    worker.join().unwrap();
    assert_state(ServiceState::Inactive);
}

#[test]
#[cfg(not(windows))]
fn output_supervisor_recovers_from_missing_startup_device_before_playing_queued_notes() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let status = Arc::new(Mutex::new(ServiceStatus::with_detail(
        ServiceState::Unavailable, "No output device at startup")));
    let worker_status = status.clone();
    let (control, receiver) = unbounded();
    let (maintenance, observations) = unbounded();
    let (opened, attempts) = unbounded();
    let cleared = Arc::new(AtomicBool::new(false));
    let cleared_before_open = cleared.clone();
    let worker = std::thread::spawn(move || supervise_output(None::<()>, receiver, worker_status,
        || {
            assert!(cleared_before_open.load(Ordering::Acquire),
                "stale notes must be cleared before a new sink starts its callback");
            opened.send(()).unwrap();
            Ok(())
        },
        |_| false,
        |recovering| {
            if recovering { cleared.store(true, Ordering::Release); }
            maintenance.send(recovering).unwrap();
        }, Duration::ZERO));

    assert!(!observations.recv_timeout(Duration::from_secs(2)).unwrap(),
        "synth commands must be processed even without an output");
    control.send(OutputControl::Rebuild).unwrap();
    assert!(observations.recv_timeout(Duration::from_secs(2)).unwrap());
    attempts.recv_timeout(Duration::from_secs(2)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while status.lock().unwrap().state != ServiceState::Ready {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(status.lock().unwrap().detail.is_none());
    control.send(OutputControl::Shutdown).unwrap();
    worker.join().unwrap();
    assert_eq!(status.lock().unwrap().state, ServiceState::Inactive);
}

#[test]
#[cfg(not(windows))]
fn output_recovery_includes_linux_server_and_backend_failures_but_preserves_live_routes() {
    use cpal::ErrorKind;
    for kind in [ErrorKind::DeviceNotAvailable, ErrorKind::StreamInvalidated,
        ErrorKind::HostUnavailable, ErrorKind::DeviceBusy,
        ErrorKind::ResourceExhausted, ErrorKind::BackendError] {
        assert!(stream_error_requires_rebuild(kind), "must reopen after {kind}");
    }
    for kind in [ErrorKind::Xrun, ErrorKind::DeviceChanged, ErrorKind::RealtimeDenied] {
        assert!(!stream_error_requires_rebuild(kind), "stream is still running after {kind}");
    }
}

#[test]
#[cfg(windows)]
fn windows_output_keeps_the_existing_device_invalidation_recovery_policy() {
    use cpal::ErrorKind;
    for kind in [ErrorKind::DeviceNotAvailable, ErrorKind::StreamInvalidated] {
        assert!(stream_error_requires_rebuild(kind));
    }
    for kind in [ErrorKind::HostUnavailable, ErrorKind::DeviceBusy,
        ErrorKind::ResourceExhausted, ErrorKind::BackendError,
        ErrorKind::Xrun, ErrorKind::DeviceChanged, ErrorKind::RealtimeDenied] {
        assert!(!stream_error_requires_rebuild(kind));
    }
}

#[test]
fn restore_channels_preserves_rpn_tuning_and_ignores_nrpn_data_entry() {
    let sf = font("Roland GM.sf2");
    let (mut actual, tx) = engine(sf.clone());
    let (mut clean_ref, _) = engine(sf.clone());
    actual.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);
    clean_ref.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);

    // Set RPN 2 (Coarse Tune = 0) and RPN 1 (Fine Tune = 0), then send an NRPN
    // Data Entry (CC 6 = 76) that would shift pitch by +12 semitones if replayed
    // in arbitrary HashMap order after RPN 2.
    for (controller, value) in [
        (101, 0), (100, 2), (6, 64),
        (101, 0), (100, 1), (6, 64), (38, 0),
        (99, 1), (98, 32), (6, 76),
    ] {
        tx.send(AudioCommand::ControlChange { channel: 0, controller, value }).unwrap();
    }
    tx.send(AudioCommand::AllNotesOff).unwrap();
    actual.process_pending_commands();
    actual.replace_fonts(stack(sf.clone()));
    actual.clear_retiring();

    tx.send(AudioCommand::NoteOn { channel: 0, note: 60, velocity: 100 }).unwrap();
    actual.process_pending_commands();
    clean_ref.synth.as_mut().unwrap().note_on(0, 60, 100);
    for _ in 0..4 {
        assert_eq!(render(&mut actual), render(&mut clean_ref));
    }

    // Also verify an explicit RPN 2 coarse tune (+5 semitones) followed by RPN Null
    // and a stray CC 6 = 50 is preserved accurately across silence_all() and replace_fonts().
    let (mut tuned, tuned_tx) = engine(sf.clone());
    let (mut expected_tuned, expected_tx) = engine(sf.clone());
    tuned.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);
    expected_tuned.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);
    for (controller, value) in [
        (101, 0), (100, 2), (6, 69),
        (101, 127), (100, 127), (6, 50),
    ] {
        tuned_tx.send(AudioCommand::ControlChange { channel: 0, controller, value }).unwrap();
        expected_tx.send(AudioCommand::ControlChange { channel: 0, controller, value }).unwrap();
    }
    tuned_tx.send(AudioCommand::AllNotesOff).unwrap();
    tuned.process_pending_commands();
    tuned.replace_fonts(stack(sf));
    tuned.clear_retiring();

    tuned_tx.send(AudioCommand::NoteOn { channel: 0, note: 60, velocity: 100 }).unwrap();
    expected_tx.send(AudioCommand::NoteOn { channel: 0, note: 60, velocity: 100 }).unwrap();
    tuned.process_pending_commands();
    expected_tuned.process_pending_commands();
    for _ in 0..4 {
        assert_eq!(render(&mut tuned), render(&mut expected_tuned));
    }
}

#[test]
fn song_reset_with_active_live_voice_resets_channel_tuning_and_program_without_cutting_live_note() {
    let sf = font("Roland GM.sf2");
    let (mut audio, tx) = engine(sf.clone());
    let (mut clean_ref, _) = engine(sf);
    audio.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);
    clean_ref.normalizer = VolumeNormalizer::new(SAMPLE_RATE, false);

    let ownership = Arc::new(Mutex::new(AudioOwnership::default()));
    let song = AudioSynth {
        loader: Arc::new(FontLoader::new(tx.clone(), SAMPLE_RATE, None)),
        cmd_tx: tx,
        source: 0,
        ownership,
        preview_engine: Default::default(), output_status: Arc::default(),
    };
    let live = song.for_source(1);

    // Song sets non-default RPN coarse/fine tune and program on channel 0.
    song.program_change(0, 78);
    for (controller, value) in [(101, 0), (100, 2), (6, 71), (101, 0), (100, 1), (6, 80), (38, 0)] {
        song.control_change(0, controller, value);
    }
    // Live input holds a note on channel 1.
    live.note_on(1, 67, 100);
    audio.process_pending_commands();
    render(&mut audio);

    // Resetting the song source while live input is active must reset channel 0's
    // tuning/program via ResetChannelState without cutting the live note on channel 1.
    song.reset();
    audio.process_pending_commands();
    let after_reset = render(&mut audio);
    assert!(after_reset.iter().any(|v| v.abs() > 0.0001), "live note on channel 1 must remain audible");

    // Release the live note and wait for its release tail to decay, then check channel 0.
    live.note_off(1, 67);
    audio.process_pending_commands();
    for _ in 0..500 {
        let block = render(&mut audio);
        if block.iter().all(|v| v.abs() < 1e-6) {
            break;
        }
    }
    assert!(render(&mut audio).iter().all(|v| v.abs() < 1e-6));

    song.note_on(0, 60, 100);
    audio.process_pending_commands();
    clean_ref.synth.as_mut().unwrap().note_on(0, 60, 100);
    for _ in 0..4 {
        assert_eq!(render(&mut audio), render(&mut clean_ref));
    }
}
