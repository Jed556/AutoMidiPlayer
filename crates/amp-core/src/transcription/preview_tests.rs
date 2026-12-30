use super::*;
use crate::{
    audio::ReviewScore,
    transcription::{Note, Track, TrackDelta, Transcription},
};
use rustysynth::SoundFont;
use std::{fs, path::PathBuf, sync::LazyLock};

static FONT: LazyLock<Arc<SoundFont>> = LazyLock::new(|| {
    let mut file = fs::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src-tauri/resources/soundfonts/Roland GM.sf2"
    ))
    .unwrap();
    Arc::new(SoundFont::new(&mut file).unwrap())
});

struct Recording(PathBuf, AudioInfo);

impl Recording {
    fn new(rate: u32) -> Self {
        Self::from_samples(rate, |i| if i < rate / 2 { 8192 } else { -8192 })
    }

    fn from_samples(rate: u32, sample: impl Fn(u32) -> i16) -> Self {
        let path = std::env::temp_dir().join(format!("amp-test-{}.wav", uuid::Uuid::new_v4()));
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + rate * 2).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * 2).to_le_bytes());
        b.extend_from_slice(b"\x02\0\x10\0data");
        b.extend_from_slice(&(rate * 2).to_le_bytes());
        for i in 0..rate {
            b.extend_from_slice(&sample(i).to_le_bytes());
        }
        fs::write(&path, b).unwrap();
        let info = AudioInfo::inspect(&path).unwrap();
        Self(path, info)
    }

    fn stream(&self, start_us: u64, midi_only: bool) -> MixStream {
        MixStream::new(
            (!midi_only).then_some((&self.0, &self.1)),
            self.1.duration_us,
            start_us,
            Some(synth(start_us)),
            Arc::new(Mutex::new(None)),
        )
        .unwrap()
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn synth(start_us: u64) -> ReviewSynth {
    let score = Transcription {
        duration_us: 1_000_000,
        tracks: [60, 70]
            .into_iter()
            .map(|pitch| Track {
                name: "Piano".into(),
                program: Some(0),
                notes: vec![Note {
                    pitch,
                    velocity: None,
                    start_us: 100_000,
                    end_us: 800_000,
                }],
            })
            .collect(),
    };
    ReviewSynth::new(
        Arc::new(ReviewScore::new(&score).unwrap()),
        vec![FONT.clone()],
        start_us,
    )
    .unwrap()
}

fn delta(index: usize, pitch: u8, start_us: u64, end_us: u64) -> TrackDelta {
    TrackDelta {
        index,
        track: Track {
            name: "Piano".into(),
            program: Some(0),
            notes: vec![Note {
                start_us,
                end_us,
                pitch,
                velocity: None,
            }],
        },
    }
}

fn partial(score: &Arc<ReviewScore>, start: u64) -> ReviewSynth {
    ReviewSynth::new(score.clone(), vec![FONT.clone()], start).unwrap()
}

#[test]
fn preview_mix_accepts_only_whole_midi_percentages_in_range() {
    fn parse(percent: impl serde::Serialize) -> serde_json::Result<PreviewMix> {
        serde_json::from_value(serde_json::json!({
            "midiPercent": percent, "levels": []
        }))
    }
    for percent in [0, 56, 100] {
        let mix = parse(percent).unwrap();
        assert_eq!(mix.midi_percent, percent);
        mix.validate(None).unwrap();
    }
    assert!(parse(101).unwrap().validate(None).is_err());
    assert!(parse(-1).is_err());
    assert!(parse(55.8).is_err());
}

#[test]
fn preview_speed_preserves_pitch_and_tracks_source_time_at_every_rate() {
    let rate = ReviewSynth::RATE;
    let rec = Recording::from_samples(rate, |i| {
        ((std::f32::consts::TAU * 440. * i as f32 / rate as f32).sin() * 16000.) as i16
    });
    for speed in [0.1, 0.5, 0.75, 1., 1.25, 2., 4.] {
        validate_speed(speed).unwrap();
        let mut stream = MixStream::new(
            Some((&rec.0, &rec.1)),
            1_000_000,
            0,
            None,
            Arc::new(Mutex::new(None)),
        )
        .unwrap();
        let mut tempo = tempo::Tempo::default();
        let mut end = 0;
        let mut left = Vec::new();
        while let Some((block, time)) = tempo
            .next_block(&mut stream, &PreviewMix::default(), speed)
            .unwrap()
        {
            assert!(time > end && time <= 1_000_000);
            end = time;
            for frame in block.chunks_exact(2) {
                assert_eq!(frame[0], frame[1]);
                left.push(frame[0]);
            }
        }
        assert_eq!(end, 1_000_000);
        assert!((left.len() as f32 - rate as f32 / speed).abs() <= 1.);
        let cycles = left
            .windows(2)
            .filter(|pair| pair[0] <= 0. && pair[1] > 0.)
            .count();
        let pitch = cycles as f32 * rate as f32 / left.len() as f32;
        assert!((pitch - 440.).abs() < 6., "{speed}x produced {pitch} Hz");
    }
    for invalid in [f32::NAN, f32::INFINITY, 0., 0.09, 4.01] {
        assert!(validate_speed(invalid).is_err());
    }
}

#[test]
fn a_speed_change_mid_mix_keeps_the_cursor_and_stops_at_the_live_boundary() {
    let rec = Recording::new(48_000);
    let score = Arc::new(ReviewScore::progressive(1_000_000));
    score
        .confirm(385_000, &[delta(0, 67, 100_000, 300_000)])
        .unwrap();
    let mut stream = MixStream::new(
        Some((&rec.0, &rec.1)),
        1_000_000,
        100_000,
        Some(partial(&score, 100_000)),
        Arc::new(Mutex::new(None)),
    )
    .unwrap();
    let mix = PreviewMix {
        midi_percent: 50,
        levels: vec![1.],
        unseen_gain: Some(1.),
    };
    let mut tempo = tempo::Tempo::default();
    let mut end = 100_000;
    for speed in [1., 0.5, 2., 0.25, 1., 1.75] {
        let (block, time) = tempo.next_block(&mut stream, &mix, speed).unwrap().unwrap();
        assert_eq!(block.len(), 2 * ReviewSynth::RATE as usize / 100);
        end += (10_000. * speed) as u64;
        assert!(time.abs_diff(end) < 23);
    }
    while let Some((_, time)) = tempo.next_block(&mut stream, &mix, 2.).unwrap() {
        assert!(time > end && time <= 385_000);
        end = time;
    }
    assert!(end.abs_diff(385_000) < 23);
    assert_eq!(end, stream.position_us());
}

#[test]
fn mixed_preview_stops_at_confirmed_time_but_original_can_cross_it() {
    let rec = Recording::new(48_000);
    let score = Arc::new(ReviewScore::progressive(1_000_000));
    let stream = |start| {
        MixStream::new(
            Some((&rec.0, &rec.1)),
            1_000_000,
            start,
            Some(partial(&score, start)),
            Arc::new(Mutex::new(None)),
        )
        .unwrap()
    };
    let mut mix = PreviewMix {
        midi_percent: 50,
        levels: vec![],
        unseen_gain: Some(1.),
    };
    // Confirmed silence is playable, even before the first instrument arrives.
    score.confirm(125_000, &[]).unwrap();
    let mut mixed = stream(0);
    let mut samples = 0;
    while let Some(chunk) = mixed.next_block(&mix).unwrap() {
        samples += chunk.len();
        assert!(chunk.iter().all(|s| *s == 0.125));
    }
    assert_eq!(samples, 11_024);
    assert!(mixed.position_us().abs_diff(125_000) < 23);
    let mut ahead = stream(300_000);
    assert!(ahead.next_block(&mix).unwrap().is_none());
    mix.midi_percent = 0;
    assert!(ahead
        .next_block(&mix)
        .unwrap()
        .unwrap()
        .iter()
        .all(|s| *s == 0.25));
    mix.midi_percent = 50;
    assert!(ahead.next_block(&mix).unwrap().is_none());
    assert_eq!(ahead.position_us(), 310_000);
    score
        .confirm(500_000, &[delta(0, 67, 130_000, 470_000)])
        .unwrap();
    mix.levels = vec![1.];
    mix.midi_percent = 100;
    let mut resume = stream(310_000);
    assert!(resume
        .next_block(&mix)
        .unwrap()
        .unwrap()
        .iter()
        .any(|s| s.abs() > 0.001));
    assert_eq!(partial(&score, 0).waveform(&[1.]).unwrap().len(), 50);
    assert!(partial(&score, 520_000).waveform(&[1.]).unwrap().is_empty());
    assert!(score.confirm(400_000, &[]).is_err());
    assert!(score
        .confirm(600_000, &[delta(2, 52, 500_000, 600_000)])
        .is_err());
    assert_eq!(score.through_us().unwrap(), 500_000);
}

#[test]
fn appending_during_playback_keeps_sounding_voices_and_never_retriggers_old_notes() {
    let first = delta(0, 57, 0, 820_000);
    let second = delta(0, 66, 400_000, 530_000);
    let third = delta(1, 71, 390_000, 720_000);
    let live = Arc::new(ReviewScore::progressive(1_000_000));
    let reference = Arc::new(ReviewScore::progressive(1_000_000));
    live.confirm(350_000, std::slice::from_ref(&first)).unwrap();
    reference.confirm(1_000_000, &[first]).unwrap();
    reference
        .confirm(1_000_000, &[second.clone(), third.clone()])
        .unwrap();
    let mut expected = partial(&reference, 0);
    let mut dynamic = partial(&live, 0);
    let mut a = [0.; 882];
    let mut b = [0.; 882];
    for i in 0..100 {
        if i == 30 {
            // New notes insert before a pending note-off. A new track can
            // arrive before the next mixer IPC message.
            live.confirm(1_000_000, &[second.clone(), third.clone()])
                .unwrap();
        }
        if i == 75 {
            live.confirm(1_000_000, &[delta(0, 81, 350_000, 360_000)])
                .unwrap();
        }
        expected.render(&[1., 1.], &mut a).unwrap();
        dynamic
            .render(if i < 42 { &[1.] } else { &[1., 1.] }, &mut b)
            .unwrap();
        assert!(
            a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-6),
            "block {i}"
        );
    }
}

#[test]
fn a_solo_keeps_future_instruments_silent_before_the_next_mixer_update() {
    let score = Arc::new(ReviewScore::progressive(1_000_000));
    score
        .confirm(400_000, &[delta(0, 60, 600_000, 700_000)])
        .unwrap();
    let mut listening = partial(&score, 0);
    score
        .confirm(1_000_000, &[delta(1, 75, 0, 400_000)])
        .unwrap();
    let mut block = [0.; 882];
    for _ in 0..5 {
        listening.render_mix(&[1.], Some(0.), &mut block).unwrap();
        assert!(block.iter().all(|s| *s == 0.));
    }
    listening.render_mix(&[1.], Some(1.), &mut block).unwrap();
    assert!(block.iter().any(|s| s.abs() > 0.001));
    // Playback and waveform requests may still carry a partial mixer
    // when the last callback has already become a saved result.
    let peaks = synth(0).waveform_mix(&[0.], Some(0.)).unwrap();
    assert!(peaks.iter().all(|p| *p == [0., 0.]));
    assert!(synth(0).waveform_mix(&[0.], Some(1.5)).is_err());
}

#[test]
fn synchronized_sources_follow_one_clock_across_mix_changes_and_seeks() {
    for rate in [8000, 48000] {
        let rec = Recording::new(rate);
        let mut stream = rec.stream(0, false);
        let mut dry = rec.stream(0, true);
        let mut mix = PreviewMix {
            midi_percent: 0,
            levels: vec![1., 0.],
            unseen_gain: None,
        };
        let mut total = 0;
        let gains = [(0, 0.), (25, 0.25), (100, 1.), (50, 0.5), (56, 0.56)];
        for block in 0..100 {
            let (percent, gain) = gains[block % gains.len()];
            mix.midi_percent = percent;
            let output = stream.next_block(&mix).unwrap().unwrap();
            let midi = dry.next_block(&mix).unwrap().unwrap();
            assert_eq!(output.len(), 882);
            total += output.len();
            let sample = if block < 50 { 0.25 } else { -0.25 };
            for (&actual, &instrument) in output[..840].iter().zip(&midi) {
                assert!(
                    (actual - (instrument * gain + sample * (1. - gain))).abs() < 0.0001,
                    "rate={rate} block={block}"
                );
            }
            if block < 10 {
                assert!(midi.iter().all(|&s| s == 0.));
            }
            if block == 19 {
                assert!(midi.iter().any(|s| s.abs() > 0.001));
            }
        }
        assert_eq!(total, 88200);
        assert!(stream.next_block(&mix).unwrap().is_none());
        let mut seek = rec.stream(620_000, false);
        mix.midi_percent = 100;
        let held = seek.next_block(&mix).unwrap().unwrap();
        assert!(held.iter().any(|s| s.abs() > 0.001));
        mix.midi_percent = 0;
        assert!(seek
            .next_block(&mix)
            .unwrap()
            .unwrap()
            .iter()
            .all(|&s| s == -0.25));
    }
}

#[test]
fn real_synth_waveform_and_per_part_gains_are_independent_even_for_the_same_program() {
    let mut a = synth(0);
    let mut b = synth(0);
    let mut both = synth(0);
    let mut left = vec![0.; 22050];
    let mut right = left.clone();
    let mut sum = left.clone();
    a.render(&[1., 0.], &mut left).unwrap();
    b.render(&[0., 1.], &mut right).unwrap();
    both.render(&[0.25, 0.5], &mut sum).unwrap();
    assert_ne!(left, right);
    for ((&x, &y), &z) in left.iter().zip(&right).zip(&sum) {
        assert!((x * 0.25 + y * 0.5 - z).abs() < 1e-5);
    }
    both.render(&[0., 0.], &mut sum).unwrap();
    assert!(sum.iter().all(|&s| s == 0.));
    both.render(&[0., 1.], &mut sum).unwrap();
    assert!(sum.iter().any(|s| s.abs() > 0.001));
    let peaks = synth(0).waveform(&[1., 0.]).unwrap();
    assert_eq!(peaks.len(), 100);
    for (bin, samples) in left.as_chunks::<882>().0.iter().enumerate() {
        let low = samples.iter().copied().fold(0f32, f32::min);
        let high = samples.iter().copied().fold(0f32, f32::max);
        assert_eq!(peaks[bin], [low, high]);
    }
    assert!(synth(0)
        .waveform(&[0., 0.])
        .unwrap()
        .iter()
        .all(|v| *v == [0., 0.]));
    assert!(synth(0).waveform(&[1.]).is_err());
    assert!(synth(0).waveform(&[f32::NAN, 0.]).is_err());
}
