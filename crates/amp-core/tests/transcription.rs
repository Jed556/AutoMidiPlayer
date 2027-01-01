use amp_core::{
    parse_midi_bytes,
    transcription::{
        export_midi, wav::Wav, ChannelPolicy, ExportError, ModelFile, Note, Track, TICK_US,
    },
    ControlEventKind,
};
use std::{collections::HashSet, io::Cursor, sync::atomic::AtomicBool};

fn note(start_us: u64, end_us: u64, pitch: u8, velocity: Option<u8>) -> Note {
    Note {
        start_us,
        end_us,
        pitch,
        velocity,
    }
}

fn part(index: u8) -> Track {
    Track {
        name: format!("Part {index}"),
        program: Some(index),
        notes: vec![note(0, 100_000, 50 + index, Some(92))],
    }
}

fn drums() -> Track {
    Track {
        name: "Drums".into(),
        program: None,
        notes: vec![note(16_999, 26_999, 38, None)],
    }
}

#[test]
fn type_one_round_trip_preserves_source_timing_programs_and_repeated_attacks() {
    let piano = Track {
        name: "Piano – test".to_owned(),
        program: Some(0),
        notes: vec![
            note(12_365, 257_892, 63, None),
            note(257_892, 450_152, 63, Some(61)),
            note(344_002, 466_001, 69, Some(127)),
        ],
    };
    let selected = [&piano, &part(41), &drums()];
    let bytes = export_midi("Round trip", &selected, ChannelPolicy::RequireDistinct).unwrap();
    let smf = midly::Smf::parse(&bytes).unwrap();
    assert_eq!(smf.header.format, midly::Format::Parallel);
    let parsed = parse_midi_bytes(&bytes).unwrap();
    assert_eq!(parsed.title, "Round trip");
    assert_eq!(parsed.tracks.len(), selected.len() + 1);
    assert_eq!(parsed.tracks[0].note_count, 0);
    assert_eq!(parsed.bpm, 120.0);
    assert_eq!(parsed.tracks[3].channel, 9);
    assert_eq!(parsed.tracks[3].instrument_name, "Standard Drum Kit");
    for (i, part) in selected.iter().enumerate() {
        let actual = &parsed.tracks[i + 1];
        assert_eq!(part.name, actual.name);
        assert_eq!(part.program, actual.program_id);
        assert_eq!(part.notes.len(), actual.note_count);
        let events = parsed
            .events
            .iter()
            .filter(|e| e.track_index == i + 1)
            .collect::<Vec<_>>();
        assert_eq!(events.len(), part.notes.len() * 2);
        for n in &part.notes {
            for (on, us) in [(true, n.start_us), (false, n.end_us)] {
                assert!(events.iter().any(|e| e.is_note_on == on
                    && e.note == n.pitch
                    && e.time_us.abs_diff(us) <= TICK_US
                    && (!on || e.velocity == n.velocity.unwrap_or(100))));
            }
        }
    }
    assert!(parsed
        .control_events
        .iter()
        .any(|e| e.kind == ControlEventKind::ProgramChange { program: 41 }));
    let repeated = parsed
        .events
        .iter()
        .filter(|e| e.note == 63)
        .collect::<Vec<_>>();
    assert_eq!(repeated[1].time_us, repeated[2].time_us);
    assert!(!repeated[1].is_note_on && repeated[2].is_note_on);
}

#[test]
fn channel_pressure_depends_on_selected_simultaneous_sounds() {
    let mut parts = (0..16).map(part).collect::<Vec<_>>();
    parts.push(drums());
    let mut selected = parts.iter().collect::<Vec<_>>();
    assert!(matches!(
        export_midi("16", &selected, ChannelPolicy::RequireDistinct),
        Err(ExportError::ChannelSharingRequired)
    ));
    let all =
        parse_midi_bytes(&export_midi("Shared", &selected, ChannelPolicy::AllowSharing).unwrap())
            .unwrap();
    assert_eq!(all.tracks.len(), 18);
    assert_eq!(all.events.iter().filter(|e| e.is_note_on).count(), 17);
    assert_eq!(all.tracks[17].channel, 9);
    assert!(all.tracks[1..17].iter().all(|t| t.channel != 9));
    selected.remove(2);
    let filtered =
        parse_midi_bytes(&export_midi("15", &selected, ChannelPolicy::RequireDistinct).unwrap())
            .unwrap();
    assert_eq!(filtered.tracks.len(), 17);
    assert_eq!(
        filtered.tracks[1..]
            .iter()
            .map(|t| t.channel)
            .collect::<HashSet<_>>()
            .len(),
        16
    );
    assert!(!filtered.tracks.iter().any(|t| t.name == "Part 2"));
    assert_eq!(filtered.tracks[16].channel, 9);

    // Sixteen programs can take turns. A channel may be reused after release.
    parts[15].notes[0] = note(100_000, 200_000, 65, None);
    let selected = parts.iter().collect::<Vec<_>>();
    let parsed = parse_midi_bytes(
        &export_midi("Different times", &selected, ChannelPolicy::RequireDistinct).unwrap(),
    )
    .unwrap();
    assert_eq!(parsed.tracks[16].program_id, Some(15));
    assert!(
        parsed
            .control_events
            .iter()
            .any(|e| e.time_us == 100_000
                && e.kind == ControlEventKind::ProgramChange { program: 15 })
    );
}

#[test]
fn invalid_notes_and_empty_selections_do_not_create_midi() {
    assert!(matches!(
        export_midi("", &[], ChannelPolicy::RequireDistinct),
        Err(ExportError::Empty)
    ));
    for invalid in [
        note(5, 5, 20, None),
        note(6, 2, 20, None),
        note(0, 1, 128, None),
        note(0, 1, 20, Some(0)),
        note(0, 1, 20, Some(128)),
    ] {
        let mut t = part(1);
        t.notes = vec![invalid];
        assert!(matches!(
            export_midi("", &[&t], ChannelPolicy::RequireDistinct),
            Err(ExportError::InvalidTrack(0))
        ));
    }
}

fn wave(rate: u32, channels: u16, bits: u16, kind: u16, samples: &[u8]) -> Vec<u8> {
    let mut data = b"RIFF".to_vec();
    data.extend((46 + samples.len() as u32).to_le_bytes());
    data.extend(b"WAVEJUNK");
    data.extend(1u32.to_le_bytes());
    data.extend([1, 0]);
    data.extend(b"fmt ");
    data.extend(16u32.to_le_bytes());
    data.extend(kind.to_le_bytes());
    data.extend(channels.to_le_bytes());
    data.extend(rate.to_le_bytes());
    let stride = channels * bits / 8;
    data.extend((rate * u32::from(stride)).to_le_bytes());
    data.extend(stride.to_le_bytes());
    data.extend(bits.to_le_bytes());
    data.extend(b"data");
    data.extend((samples.len() as u32).to_le_bytes());
    data.extend(samples);
    data
}

fn convert(data: Vec<u8>) -> Vec<f32> {
    let wav = Wav::open(Cursor::new(data)).unwrap();
    let expected = wav.sample_count();
    let mut out = Vec::new();
    let peaks = wav.stream(&mut out, &AtomicBool::new(false)).unwrap();
    assert!(!peaks.peaks.is_empty());
    assert_eq!(out.len() as u64, expected * 4);
    out.as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect()
}

#[test]
fn input_decoding_handles_pcm_widths_float_and_stereo() {
    assert_eq!(convert(wave(16_000, 1, 8, 1, &[64, 192])), [-0.5, 0.5]);
    assert_eq!(
        convert(wave(16_000, 2, 16, 1, &[0, 64, 0, 192, 0, 64, 0, 0])),
        [0., 0.25]
    );
    assert_eq!(
        convert(wave(16_000, 1, 24, 1, &[0, 0, 192, 0, 0, 64])),
        [-0.5, 0.5]
    );
    assert_eq!(
        convert(wave(16_000, 1, 32, 1, &[0, 0, 0, 192, 0, 0, 0, 64])),
        [-0.5, 0.5]
    );
    assert_eq!(
        convert(wave(16_000, 1, 32, 3, &0.75f32.to_le_bytes())),
        [0.75]
    );
}

#[test]
fn source_preview_preserves_stereo_rate_and_seeks_in_original_frames() {
    let frames: Vec<u8> = (0..4_410i16)
        .flat_map(|n| [n, -n])
        .flat_map(i16::to_le_bytes)
        .collect();
    let source = wave(44_100, 2, 16, 1, &frames);
    let preview = Wav::open(Cursor::new(source.clone()))
        .unwrap()
        .preview(10_000)
        .unwrap();
    assert_eq!((preview.sample_rate, preview.channels), (44_100, 2));
    let mut count = 0;
    for chunk in preview.blocks {
        let samples = chunk.unwrap();
        assert!(samples.len() <= 882 * 2);
        for pair in samples.as_chunks::<2>().0 {
            let v = (441 + count) as f32 / 32768.;
            assert_eq!(*pair, [v, -v]);
            count += 1;
        }
    }
    assert_eq!(count, 3969);
    // Opposite channels cancel only on the independent mono inference path.
    let waveform = Wav::open(Cursor::new(&source))
        .unwrap()
        .stream(std::io::sink(), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(waveform.peaks.len(), 10);
    assert_eq!(waveform.peaks[9], [-4409. / 32768., 4409. / 32768.]);
    assert!(convert(source).iter().all(|v| *v == 0.));
}

#[test]
fn resampling_preserves_timestamps_through_block_boundaries_and_silence() {
    for rate in [8000u32, 16_000, 22_050, 44_100, 48_000, 96_000, 192_000] {
        let mut samples = vec![0; rate as usize * 2];
        samples[rate as usize + 1] = 64;
        let input = wave(rate, 1, 16, 1, &samples);
        let wav = Wav::open(Cursor::new(&input)).unwrap();
        assert_eq!(wav.duration_us(), 1_000_000);
        let output = convert(input);
        assert_eq!(output.len(), 16_000);
        let peak = output
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        assert_eq!(peak, 8_000, "{rate} Hz");
        assert!(output[..7900].iter().all(|&v| v == 0.0));
    }
}

#[test]
fn provider_rate_resamples_from_source_and_preserves_high_frequencies() {
    // 12 kHz lies above the built-in model's Nyquist frequency. A second
    // conversion of the prepared 16 kHz buffer would have lost this signal.
    let samples = (0..48_001)
        .flat_map(|i| [0i16, 20000, 0, -20000][i % 4].to_le_bytes())
        .collect::<Vec<_>>();
    let input = wave(48_000, 1, 16, 1, &samples);
    let wav = Wav::open(Cursor::new(&input)).unwrap();
    assert_eq!(wav.sample_count(), 16_001);
    let duration = wav.duration_us();
    let wav = wav.with_output_rate(44_100).unwrap();
    assert_eq!(wav.duration_us(), duration);
    assert_eq!(wav.sample_count(), 44_101);
    let mut out = vec![];
    wav.stream(&mut out, &AtomicBool::new(false)).unwrap();
    assert_eq!(out.len(), 44_101 * 4);
    let samples = out
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes);
    assert!(samples.filter(|s| s.abs() > 0.4).count() > 20_000);
}

#[test]
fn high_ratio_provider_upsampling_bounds_each_write() {
    #[derive(Default)]
    struct Sink(usize);
    impl std::io::Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            assert!(bytes.len() <= 256 * 1024 && bytes.len().is_multiple_of(4));
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let input = wave(4_000, 1, 16, 1, &[0; 2_000]);
    let mut out = Sink::default();
    Wav::open(Cursor::new(input))
        .unwrap()
        .with_output_rate(384_000)
        .unwrap()
        .stream(&mut out, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(out.0, 96_000 * 4);
}

#[test]
fn anti_alias_filter_and_invalid_source_handling() {
    let samples = (0..48_000)
        .flat_map(|i| [0i16, 20000, 0, -20000][i % 4].to_le_bytes())
        .collect::<Vec<_>>();
    let input = wave(48_000, 1, 16, 1, &samples);
    let out = convert(input.clone());
    assert!(out[100..15900].iter().all(|v| v.abs() < 0.001));
    for invalid in [&input[..8], &input[..input.len() - 1], b"not a WAV file"] {
        assert!(Wav::open(Cursor::new(invalid)).is_err());
    }
    let nan = wave(16_000, 1, 32, 3, &f32::NAN.to_le_bytes());
    assert!(Wav::open(Cursor::new(nan))
        .unwrap()
        .stream(Vec::new(), &AtomicBool::new(false))
        .is_err());
    assert!(Wav::open(Cursor::new(input))
        .unwrap()
        .stream(Vec::new(), &AtomicBool::new(true))
        .is_err());
}

#[test]
fn catalog_resolves_default_and_rejects_corrupt_or_escaping_weights() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&root).unwrap();
    let path = root.join("manifest.json");
    let file = root.join("test.gguf");
    let write = |name: &str| {
        let mut doc: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/transcription.json")).unwrap();
        doc["models"][0]["fileName"] = name.into();
        std::fs::write(&path, doc.to_string()).unwrap()
    };
    for bad in [
        "../a.gguf",
        "..\\a.gguf",
        "/a.gguf",
        "demo.exe",
        "C:foo.gguf",
    ] {
        write(bad);
        assert!(ModelFile::installed(&path, None).is_err());
    }
    write("test.gguf");
    assert!(ModelFile::installed(&path, Some("unknown")).is_err());
    let model = ModelFile::installed(&path, None).unwrap();
    assert_eq!(model.id, "medium");
    std::fs::write(&file, "abc").unwrap();
    model.verify(&AtomicBool::new(false)).unwrap();
    assert!(model.verify(&AtomicBool::new(true)).is_err());
    std::fs::write(&file, "bad").unwrap();
    assert!(model.verify(&AtomicBool::new(false)).is_err());
    std::fs::write(&file, "short").unwrap();
    assert!(model.verify(&AtomicBool::new(false)).is_err());
    std::fs::remove_dir_all(&root).unwrap();
}
