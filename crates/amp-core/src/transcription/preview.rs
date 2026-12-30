//! One producer decodes and synthesizes on a single frame clock. The audio
//! thread consumes a short queue of already mixed stereo blocks.
use super::audio::{AudioInfo, AudioReader};
use crate::audio::{ReviewScore, ReviewSynth};
use crossbeam_channel::{bounded, Receiver, TryRecvError};
use rodio::{source::UniformSourceIterator, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::{
    num::{NonZeroU16, NonZeroU32},
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

#[path = "preview_tempo.rs"]
mod tempo;

struct Controls {
    mix: PreviewMix,
    speed: f32,
}

fn validate_speed(speed: f32) -> Result<(), String> {
    if !(0.1..=4.).contains(&speed) {
        return Err("Preview speed must be between 0.1 and 4.".into());
    }
    Ok(())
}

pub struct AudioPreview {
    player: Player,
    _output: MixerDeviceSink,
    position: Arc<AtomicU64>,
    error: Arc<Mutex<Option<String>>>,
    controls: Arc<Mutex<Controls>>,
    score: Option<Arc<ReviewScore>>,
    has_original: bool,
    stopped_at: Arc<AtomicU64>,
}

#[derive(Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewMix {
    pub midi_percent: u8,
    pub levels: Vec<f32>,
    // Until the next mixer update, instruments discovered during a solo
    // stay silent, including when the Converter page is in the background.
    pub unseen_gain: Option<f32>,
}

impl PreviewMix {
    fn includes_midi(&self, has_original: bool) -> bool {
        (!has_original || self.midi_percent > 0)
            && (self.levels.iter().any(|&gain| gain > 0.)
                || self.levels.is_empty() && self.unseen_gain.unwrap_or(1.) > 0.)
    }

    fn validate(&self, score: Option<&ReviewScore>) -> Result<(), String> {
        if self.midi_percent > 100 || (score.is_none() && !self.levels.is_empty()) {
            return Err("Invalid preview mix.".into());
        }
        if let Some(score) = score {
            score.check_levels(&self.levels, self.unseen_gain)?;
        }
        Ok(())
    }
}

struct Decoded {
    reader: AudioReader,
    rate: NonZeroU32,
    channels: NonZeroU16,
    error: Arc<Mutex<Option<String>>>,
}

impl Iterator for Decoded {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        match self.reader.next_sample() {
            Ok(sample) => sample,
            Err(e) => {
                if let Ok(mut error) = self.error.lock() {
                    *error = Some(e.to_string());
                }
                None
            }
        }
    }
}

impl Source for Decoded {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> NonZeroU16 {
        self.channels
    }
    fn sample_rate(&self) -> NonZeroU32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

struct MixStream {
    audio: Option<std::iter::Fuse<UniformSourceIterator<Decoded>>>,
    synth: Option<ReviewSynth>,
    remaining: u64,
    cursor_us: u64,
    frames: u64,
}

impl MixStream {
    fn new(
        original: Option<(&Path, &AudioInfo)>,
        duration_us: u64,
        start_us: u64,
        synth: Option<ReviewSynth>,
        error: Arc<Mutex<Option<String>>>,
    ) -> Result<Self, String> {
        let audio = if let Some((path, info)) = original {
            let decoded = Decoded {
                reader: info.preview(path, start_us).map_err(|e| e.to_string())?,
                rate: NonZeroU32::new(info.rate).ok_or("Missing sample rate")?,
                channels: NonZeroU16::new(info.channels as u16).ok_or("Missing channels")?,
                error,
            };
            Some(
                UniformSourceIterator::new(
                    decoded,
                    NonZeroU16::new(2).unwrap(),
                    NonZeroU32::new(ReviewSynth::RATE).unwrap(),
                )
                .fuse(),
            )
        } else {
            if synth.is_none() {
                return Err("No preview source is available.".into());
            }
            None
        };
        let remaining =
            duration_us.saturating_sub(start_us) * u64::from(ReviewSynth::RATE) / 1_000_000;
        Ok(Self {
            audio,
            synth,
            remaining,
            cursor_us: start_us,
            frames: 0,
        })
    }

    fn next_block(&mut self, mix: &PreviewMix) -> Result<Option<Vec<f32>>, String> {
        if self.remaining == 0 {
            return Ok(None);
        }
        let mut frames = self.remaining.min(u64::from(ReviewSynth::RATE / 100));
        if let Some(synth) = &self.synth {
            if mix.midi_percent > 0 || self.audio.is_none() {
                // Neither source may advance into unconfirmed audio. Closing
                // this queue leaves resuming to an explicit Play request.
                frames = frames.min(synth.available_frames()?);
                if frames == 0 {
                    return Ok(None);
                }
            }
        }
        let mut out = vec![0f32; frames as usize * 2];
        if let Some(synth) = self.synth.as_mut() {
            synth.render_mix(&mix.levels, mix.unseen_gain, &mut out)?;
        }
        if let Some(audio) = self.audio.as_mut() {
            let midi_gain = if self.synth.is_some() {
                f32::from(mix.midi_percent) / 100.
            } else {
                0.
            };
            for sample in &mut out {
                let source = audio.next().unwrap_or(0.);
                *sample = source * (1. - midi_gain) + *sample * midi_gain;
            }
        }
        self.remaining -= frames;
        self.frames += frames;
        Ok(Some(out))
    }

    fn position_us(&self) -> u64 {
        self.cursor_us + self.frames * 1_000_000 / u64::from(ReviewSynth::RATE)
    }
}

impl AudioPreview {
    pub fn start(
        path: &Path,
        info: &AudioInfo,
        start_us: u64,
        volume: f32,
    ) -> Result<Self, String> {
        Self::start_mixed(
            Some((path, info)),
            info.duration_us,
            start_us,
            volume,
            None,
            PreviewMix::default(),
            1.,
        )
    }

    pub fn start_mixed(
        original: Option<(&Path, &AudioInfo)>,
        duration_us: u64,
        start_us: u64,
        volume: f32,
        synth: Option<ReviewSynth>,
        mix: PreviewMix,
        speed: f32,
    ) -> Result<Self, String> {
        let score = synth.as_ref().map(ReviewSynth::score);
        mix.validate(score.as_deref())?;
        validate_speed(speed)?;
        let controls = Arc::new(Mutex::new(Controls { mix, speed }));
        let producer = controls.clone();
        let rate = NonZeroU32::new(ReviewSynth::RATE).unwrap();
        let channels = NonZeroU16::new(2).unwrap();
        let (tx, rx) = bounded(3);
        let error = Arc::new(Mutex::new(None));
        let failure = error.clone();
        let mut stream = MixStream::new(original, duration_us, start_us, synth, error.clone())?;
        let mut tempo = tempo::Tempo::default();
        let position = Arc::new(AtomicU64::new(start_us));
        let stopped_at = Arc::new(AtomicU64::new(start_us));
        let finish = stopped_at.clone();
        let mut output = DeviceSinkBuilder::open_default_sink()
            .map_err(|e| format!("Could not open audio output. {e}"))?;
        output.log_on_drop(false);
        let player = Player::connect_new(output.mixer());
        player.set_volume(volume.clamp(0., 2.));
        std::thread::Builder::new()
            .name("amp-converter-preview".into())
            .spawn(move || loop {
                let Ok((mix, speed)) = producer
                    .lock()
                    .map(|value| (value.mix.clone(), value.speed))
                else {
                    break;
                };
                match tempo.next_block(&mut stream, &mix, speed) {
                    Ok(Some(chunk)) => {
                        if failure.lock().is_ok_and(|m| m.is_some()) || tx.send(chunk).is_err() {
                            break;
                        }
                    }
                    Ok(None) => {
                        finish.store(stream.position_us(), Ordering::Release);
                        break;
                    }
                    Err(e) => {
                        if let Ok(mut message) = failure.lock() {
                            *message = Some(e);
                        }
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        player.append(Output {
            block_end_us: start_us,
            position: position.clone(),
            rate,
            channels,
            rx,
            block: Vec::new().into_iter(),
            silence: 0,
        });
        Ok(Self {
            player,
            _output: output,
            position,
            error,
            controls,
            score,
            has_original: original.is_some(),
            stopped_at,
        })
    }
    pub fn set_mix(&self, next: PreviewMix) -> Result<(), String> {
        let mut current = self.controls.lock().map_err(|e| e.to_string())?;
        next.validate(self.score.as_deref())?;
        current.mix = next;
        Ok(())
    }
    pub fn set_speed(&self, speed: f32) -> Result<(), String> {
        validate_speed(speed)?;
        self.controls.lock().map_err(|e| e.to_string())?.speed = speed;
        Ok(())
    }
    pub fn set_volume(&self, volume: f32) {
        self.player.set_volume(volume.clamp(0., 2.));
    }
    pub fn position_us(&self) -> u64 {
        if self.finished() {
            self.stopped_at.load(Ordering::Acquire)
        } else {
            self.position.load(Ordering::Relaxed)
        }
    }
    pub fn finished(&self) -> bool {
        self.player.empty()
    }
    /// A source-only audition or a muted preview does not keep weights in
    /// memory. Rests within a playing score still count as listening.
    pub fn playing_midi(&self) -> bool {
        self.score.is_some()
            && !self.finished()
            && self.player.volume() > 0.
            && self
                .controls
                .lock()
                .is_ok_and(|controls| controls.mix.includes_midi(self.has_original))
    }
    pub fn error(&self) -> Option<String> {
        self.error.lock().ok()?.clone()
    }
}

struct Output {
    block_end_us: u64,
    position: Arc<AtomicU64>,
    rate: NonZeroU32,
    channels: NonZeroU16,
    rx: Receiver<(Vec<f32>, u64)>,
    block: std::vec::IntoIter<f32>,
    silence: u16,
}

impl Iterator for Output {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.silence > 0 {
            self.silence -= 1;
            return Some(0.);
        }
        if self.block.len() == 0 {
            // Report consumed source time, never the producer's lookahead.
            self.position.store(self.block_end_us, Ordering::Relaxed);
            match self.rx.try_recv() {
                Ok((block, end_us)) => {
                    self.block = block.into_iter();
                    self.block_end_us = end_us;
                }
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => {
                    // Underflow must never advance source time or split a frame.
                    self.silence = self.channels.get() - 1;
                    return Some(0.);
                }
            }
        }
        self.block.next()
    }
}

impl Source for Output {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> NonZeroU16 {
        self.channels
    }
    fn sample_rate(&self) -> NonZeroU32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod mix_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_listening_excludes_original_only_and_muted_tracks() {
        let mut mix = PreviewMix {
            midi_percent: 0,
            levels: vec![1., 0.],
            unseen_gain: None,
        };
        assert!(!mix.includes_midi(true));
        assert!(mix.includes_midi(false));
        mix.midi_percent = 30;
        assert!(mix.includes_midi(true));
        mix.midi_percent = 100;
        assert!(mix.includes_midi(true));
        mix.levels[0] = 0.;
        assert!(!mix.includes_midi(true));
    }

    #[test]
    fn starvation_preserves_frame_alignment_and_source_time() {
        let (tx, rx) = bounded(1);
        let mut input = Output {
            block_end_us: 500_000,
            position: Arc::new(AtomicU64::default()),
            rate: NonZeroU32::new(48_000).unwrap(),
            channels: NonZeroU16::new(2).unwrap(),
            rx,
            block: Vec::new().into_iter(),
            silence: 0,
        };
        assert_eq!(input.next(), Some(0.));
        tx.send((vec![0.2; 96], 501_000)).unwrap();
        drop(tx);
        assert_eq!(input.next(), Some(0.));
        assert_eq!(input.position.load(Ordering::Relaxed), 500_000);
        assert_eq!(input.by_ref().collect::<Vec<_>>(), vec![0.2; 96]);
        assert_eq!(input.position.load(Ordering::Relaxed), 501_000);
    }
}
