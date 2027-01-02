use super::font_stack::FontStack;
use super::normalization::VolumeNormalizer;
use super::synth::{BLOCK_SIZE, SAMPLE_RATE};
use crate::midi::TempoMap;
use midly::{live::LiveEvent, MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};
use rustysynth::{SoundFont, SynthesizerSettings};
use std::sync::Arc;

struct Message {
    frame: u64,
    data: [u8; 3],
}

/// An isolated set of MIDI voices using the library player's banks and stereo mix.
pub struct MidiPreview {
    stack: FontStack,
    normalizer: VolumeNormalizer,
    messages: Vec<Message>,
    track_count: usize,
    next: usize,
    frame: u64,
    end: u64,
}

impl MidiPreview {
    pub const SAMPLE_RATE: u32 = SAMPLE_RATE;
    pub const CHUNK_FRAMES: usize = 32 * BLOCK_SIZE;

    pub fn new(bytes: &[u8], fonts: Vec<Arc<SoundFont>>, normalize: bool) -> Result<Self, String> {
        let smf = Smf::parse(bytes).map_err(|e| e.to_string())?;
        let Timing::Metrical(ppqn) = smf.header.timing else {
            return Err("Unsupported MIDI timing".into());
        };
        if ppqn.as_int() == 0 {
            return Err("Invalid MIDI resolution".into());
        }
        let mut tempos = Vec::new();
        let mut events = Vec::new();
        let mut track_count = 0;
        let mut last_tick = 0;
        for track in smf.tracks {
            let mut tick = 0;
            let mut has_notes = false;
            for event in track {
                tick += u64::from(event.delta.as_int());
                match event.kind {
                    TrackEventKind::Midi { channel, message } => {
                        has_notes |= matches!(message, MidiMessage::NoteOn { vel, .. } if vel.as_int() > 0);
                        let mut data = [0; 3];
                        LiveEvent::Midi { channel, message }
                            .write_std(&mut data[..])
                            .map_err(|e| e.to_string())?;
                        events.push((tick, data));
                    }
                    TrackEventKind::Meta(MetaMessage::Tempo(tempo)) => {
                        tempos.push((tick, tempo.as_int()))
                    }
                    _ => {}
                }
            }
            track_count += usize::from(has_notes);
            last_tick = last_tick.max(tick);
        }
        let tempo_map = TempoMap::new(ppqn.as_int(), &tempos);
        let frame_at = |tick| {
            (u128::from(tempo_map.tick_to_us(tick)) * u128::from(SAMPLE_RATE)).div_ceil(1_000_000)
                as u64
        };
        events.sort_by_key(|&(tick, _)| tick);
        let messages = events
            .into_iter()
            .map(|(tick, data)| Message {
                frame: frame_at(tick),
                data,
            })
            .collect::<Vec<_>>();
        Ok(Self {
            stack: FontStack::new(fonts, &SynthesizerSettings::new(SAMPLE_RATE as i32))?,
            normalizer: VolumeNormalizer::new(SAMPLE_RATE, normalize),
            messages,
            track_count,
            next: 0,
            frame: 0,
            end: frame_at(last_tick) + u64::from(SAMPLE_RATE / 2),
        })
    }

    /// Tracks with at least one note, excluding conductor and controller-only tracks.
    pub fn track_count(&self) -> usize {
        self.track_count
    }

    /// Total rendered length, including the release tail.
    pub fn duration_seconds(&self) -> f64 {
        self.end as f64 / f64::from(SAMPLE_RATE)
    }

    /// Jump to `seconds`, restoring controller and program state but not notes held before it.
    pub fn seek(&mut self, seconds: f64) {
        let target = ((seconds.max(0.0) * f64::from(SAMPLE_RATE)) as u64).min(self.end);
        self.stack.reset();
        self.normalizer.reset();
        self.next = 0;
        while let Some(message) = self.messages.get(self.next) {
            if message.frame >= target {
                break;
            }
            let [status, a, b] = message.data;
            if !matches!(status & 0xf0, 0x80 | 0x90) {
                self.stack.process_midi_message(
                    (status & 15).into(),
                    (status & 0xf0).into(),
                    a.into(),
                    b.into(),
                );
            }
            self.next += 1;
        }
        self.frame = target;
    }

    /// Return interleaved stereo samples, preserving limiter and voice state between reads.
    pub fn read(&mut self, volume: f32, normalize: bool) -> Vec<f32> {
        self.normalizer.set_enabled(normalize);
        let frames = (self.end - self.frame).min(Self::CHUNK_FRAMES as u64) as usize;
        let mut out = Vec::with_capacity(frames * 2);
        let mut left = [0.0; BLOCK_SIZE];
        let mut right = [0.0; BLOCK_SIZE];
        let chunk_end = self.frame + frames as u64;
        while self.frame < chunk_end {
            let block_end = chunk_end.min(self.frame + BLOCK_SIZE as u64);
            let mut offset = 0;
            while self.frame < block_end {
                while self.messages.get(self.next).is_some_and(|m| m.frame <= self.frame) {
                    let [status, a, b] = self.messages[self.next].data;
                    self.next += 1;
                    self.stack.process_midi_message(
                        (status & 15).into(),
                        (status & 0xf0).into(),
                        a.into(),
                        b.into(),
                    );
                }
                let until = self
                    .messages
                    .get(self.next)
                    .map_or(block_end, |m| m.frame.min(block_end));
                let next = offset + (until - self.frame) as usize;
                self.stack
                    .render(&mut left[offset..next], &mut right[offset..next]);
                self.frame = until;
                offset = next;
            }
            self.normalizer.process(
                &left[..offset],
                &right[..offset],
                volume,
                self.stack.has_pending_notes(),
                &mut out,
            );
        }
        out
    }
}
