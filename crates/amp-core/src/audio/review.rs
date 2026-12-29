//! The Converter owns its synth voices. Only immutable SoundFonts are shared
//! with the song player. Every part has its own gain, including duplicate GM
//! programs and drums from different versions of a recording.
use super::{
    font_stack::FontStack,
    synth::{BLOCK_SIZE, SAMPLE_RATE},
};
use crate::transcription::{Track, TrackDelta, Transcription};
use rustysynth::{SoundFont, SynthesizerSettings};
use std::sync::{Arc, RwLock, RwLockReadGuard};

pub(crate) fn frame(us: u64) -> u64 {
    (us as u128 * u128::from(SAMPLE_RATE) / 1_000_000) as u64
}

#[derive(Clone, Copy)]
struct Event {
    at: u64,
    pitch: u8,
    velocity: u8,
    end: u64,
    // Prefix maximum lets a seek find sustained notes without rescanning
    // all the notes between the start of a long performance and the cursor.
    through: u64,
    batch: usize,
}

struct Line {
    program: Option<u8>,
    events: Vec<Event>,
    batch: usize,
}

impl Line {
    fn extend(&mut self, events: Vec<Event>) {
        self.batch += 1;
        // Offsets can cross a chunk boundary. Only merge the affected suffix,
        // including a late note closed by the assembler's final flush.
        let earliest = events.iter().map(|e| e.at).min().unwrap_or(u64::MAX);
        let first = self.events.partition_point(|m| m.at < earliest);
        self.events.extend(events);
        self.events[first..].sort_by_key(|m| (m.at, m.velocity != 0));
        let mut last = if first == 0 {
            0
        } else {
            self.events[first - 1].through
        };
        for m in &mut self.events[first..] {
            last = last.max(m.end);
            m.through = last;
        }
    }
}

#[derive(Default)]
struct Schedule {
    lines: Vec<Line>,
    through_us: u64,
}

/// Source-timed score shared by playback and visible waveform tiles. Inference
/// publishes whole batches here. The output device only touches the PCM queue.
pub struct ReviewScore {
    schedule: RwLock<Schedule>,
    duration_us: u64,
    progressive: bool,
}

impl ReviewScore {
    pub fn new(result: &Transcription) -> Result<Self, String> {
        let score = Self {
            progressive: false,
            ..Self::progressive(result.duration_us)
        };
        score.append(result.duration_us, result.tracks.iter().enumerate())?;
        Ok(score)
    }

    pub fn progressive(duration_us: u64) -> Self {
        Self {
            schedule: RwLock::default(),
            duration_us,
            progressive: true,
        }
    }

    fn read(&self) -> Result<RwLockReadGuard<'_, Schedule>, String> {
        self.schedule
            .read()
            .map_err(|_| "Preview score unavailable.".into())
    }

    pub fn confirm(&self, through_us: u64, batch: &[TrackDelta]) -> Result<(), String> {
        if !self.progressive {
            return Err("Cannot extend a completed score.".into());
        }
        self.append(
            through_us,
            batch.iter().map(|part| (part.index, &part.track)),
        )
    }

    fn append<'a>(
        &self,
        through_us: u64,
        batch: impl Iterator<Item = (usize, &'a Track)>,
    ) -> Result<(), String> {
        let mut data = self
            .schedule
            .write()
            .map_err(|_| "Preview score unavailable.")?;
        if through_us < data.through_us || through_us > self.duration_us {
            return Err("Invalid confirmed preview time.".into());
        }
        let mut count = data.lines.len();
        let mut updates = vec![];
        for (index, part) in batch {
            if index > count
                || updates.last().is_some_and(|(i, _, _)| *i >= index)
                || data
                    .lines
                    .get(index)
                    .is_some_and(|l| l.program != part.program)
                || part.program.is_some_and(|p| p > 127)
            {
                return Err("Invalid instrument in this result.".into());
            }
            if index == count {
                count += 1;
            }
            let batch = data.lines.get(index).map_or(1, |l| l.batch + 1);
            let mut events = Vec::with_capacity(part.notes.len() * 2);
            for n in &part.notes {
                let velocity = n.velocity.unwrap_or(100);
                if n.pitch > 127 || !(1..=127).contains(&velocity) || n.end_us <= n.start_us {
                    return Err("Invalid note in this result.".into());
                }
                let at = frame(n.start_us);
                let end = frame(n.end_us).max(at + 1);
                let on = Event {
                    at,
                    pitch: n.pitch,
                    velocity,
                    end,
                    through: 0,
                    batch,
                };
                events.push(on);
                events.push(Event {
                    at: end,
                    velocity: 0,
                    ..on
                });
            }
            updates.push((index, part.program, events));
        }
        for (index, program, events) in updates {
            if index == data.lines.len() {
                data.lines.push(Line {
                    program,
                    events: vec![],
                    batch: 0,
                });
            }
            data.lines[index].extend(events);
        }
        data.through_us = through_us;
        Ok(())
    }

    pub fn through_us(&self) -> Result<u64, String> {
        Ok(self.read()?.through_us)
    }

    pub(crate) fn check_levels(
        &self,
        levels: &[f32],
        unseen_gain: Option<f32>,
    ) -> Result<(), String> {
        let count = self.read()?.lines.len();
        // A live request can race the final snapshot, even if the renderer
        // first opens this score after the worker has completed.
        if levels.len() > count
            || (!self.progressive && unseen_gain.is_none() && levels.len() != count)
            || unseen_gain.is_some_and(|gain| !(0. ..=1.).contains(&gain))
            || levels.iter().any(|x| !(0. ..=1.).contains(x))
        {
            return Err("Invalid preview track levels.".into());
        }
        Ok(())
    }
}

#[derive(Default)]
struct Voice {
    batch: usize,
    next: usize,
    stack: Option<FontStack>,
    release: u64,
}

impl Voice {
    fn event(
        &mut self,
        m: &Event,
        program: Option<u8>,
        fonts: &[Arc<SoundFont>],
    ) -> Result<(), String> {
        let ch = if program.is_none() { 9 } else { 0 };
        if m.velocity > 0 && self.stack.is_none() {
            let mut settings = SynthesizerSettings::new(SAMPLE_RATE as i32);
            // Dry stems allow independent faders and sample-accurate muting.
            settings.enable_reverb_and_chorus = false;
            let mut stack = FontStack::new(fonts.to_vec(), &settings)?;
            if let Some(program) = program {
                stack.process_midi_message(ch, 0xc0, program.into(), 0);
            }
            self.stack = Some(stack);
        }
        if let Some(stack) = &mut self.stack {
            if m.velocity == 0 {
                stack.note_off(ch, m.pitch.into());
            } else {
                stack.note_on(ch, m.pitch.into(), m.velocity.into());
                self.release = self.release.max(m.end + u64::from(SAMPLE_RATE));
            }
        }
        Ok(())
    }

    fn sync(&mut self, line: &Line, start: u64, fonts: &[Arc<SoundFont>]) -> Result<(), String> {
        if self.batch == line.batch {
            return Ok(());
        }
        self.next = line.events.partition_point(|m| m.at < start);
        let first = line.events[..self.next].partition_point(|e| e.through <= start);
        for m in &line.events[first..self.next] {
            if m.batch > self.batch && m.velocity > 0 && m.end > start {
                self.event(m, line.program, fonts)?;
            }
        }
        self.batch = line.batch;
        Ok(())
    }

    fn render(
        &mut self,
        line: &Line,
        fonts: &[Arc<SoundFont>],
        start: u64,
        gain: f32,
        out: &mut [f32],
    ) -> Result<(), String> {
        self.sync(line, start, fonts)?;
        let end = start + (out.len() / 2) as u64;
        let mut at = start;
        let mut left = [0.; BLOCK_SIZE];
        let mut right = [0.; BLOCK_SIZE];
        while at < end {
            while let Some(m) = line.events.get(self.next).filter(|m| m.at <= at) {
                self.event(m, line.program, fonts)?;
                self.next += 1;
            }
            if self.release <= at {
                self.stack = None;
            }
            let until = line.events.get(self.next).map_or(end, |m| m.at.min(end));
            if let Some(stack) = &mut self.stack {
                let n = (until - at).min(BLOCK_SIZE as u64) as usize;
                stack.render(&mut left[..n], &mut right[..n]);
                let offset = (at - start) as usize * 2;
                for i in 0..n {
                    out[offset + i * 2] += left[i] * gain;
                    out[offset + i * 2 + 1] += right[i] * gain;
                }
                at += n as u64;
            } else {
                at = until;
            }
        }
        Ok(())
    }
}

pub struct ReviewSynth {
    score: Arc<ReviewScore>,
    fonts: Vec<Arc<SoundFont>>,
    voices: Vec<Voice>,
    position: u64,
}

impl ReviewSynth {
    pub const RATE: u32 = SAMPLE_RATE;
    pub const BIN_US: u64 = 10_000;
    pub const TILE_BINS: usize = 800;

    pub(crate) fn score(&self) -> Arc<ReviewScore> {
        self.score.clone()
    }

    pub(crate) fn available_frames(&self) -> Result<u64, String> {
        Ok(frame(self.score.through_us()?).saturating_sub(self.position))
    }

    pub(crate) fn new(
        score: Arc<ReviewScore>,
        fonts: Vec<Arc<SoundFont>>,
        start_us: u64,
    ) -> Result<Self, String> {
        let start = frame(start_us.min(score.duration_us));
        // Render a short pre-roll for attacks already underway at a seek or
        // tile boundary. No synthesized track recordings are retained.
        let position = start.saturating_sub(u64::from(SAMPLE_RATE / 4));
        let mut voices = Vec::new();
        voices.resize_with(score.read()?.lines.len(), Voice::default);
        let mut synth = Self {
            voices,
            score,
            fonts,
            position,
        };
        let mut discarded = [0.; BLOCK_SIZE * 2];
        let levels = vec![1.; synth.voices.len()];
        while synth.position < start {
            let frames = (start - synth.position).min(BLOCK_SIZE as u64) as usize;
            synth.render(&levels, &mut discarded[..frames * 2])?;
        }
        Ok(synth)
    }

    pub(crate) fn render(&mut self, levels: &[f32], out: &mut [f32]) -> Result<(), String> {
        self.render_mix(levels, None, out)
    }

    pub(crate) fn render_mix(
        &mut self,
        levels: &[f32],
        unseen_gain: Option<f32>,
        out: &mut [f32],
    ) -> Result<(), String> {
        self.score.check_levels(levels, unseen_gain)?;
        out.fill(0.);
        let data = self.score.read()?;
        self.voices.resize_with(data.lines.len(), Voice::default);
        for (i, (line, voice)) in data.lines.iter().zip(&mut self.voices).enumerate() {
            voice.render(
                line,
                &self.fonts,
                self.position,
                levels.get(i).copied().or(unseen_gain).unwrap_or(1.),
                out,
            )?;
        }
        self.position += (out.len() / 2) as u64;
        for sample in out {
            *sample = sample.clamp(-1., 1.);
        }
        Ok(())
    }

    /// A tile uses exactly the same stereo renderer as playback, before
    /// Original/MIDI balance and master volume. Bound the work per request.
    pub fn waveform(&mut self, levels: &[f32]) -> Result<Vec<[f32; 2]>, String> {
        self.waveform_mix(levels, None)
    }

    pub fn waveform_mix(
        &mut self,
        levels: &[f32],
        unseen_gain: Option<f32>,
    ) -> Result<Vec<[f32; 2]>, String> {
        self.score.check_levels(levels, unseen_gain)?;
        let mut peaks = Vec::with_capacity(Self::TILE_BINS);
        let mut samples = [0.; (SAMPLE_RATE / 100) as usize * 2];
        let end = frame(self.score.through_us()?);
        while self.position < end && peaks.len() < Self::TILE_BINS {
            let n = (end - self.position).min((samples.len() / 2) as u64) as usize;
            let signal = &mut samples[..2 * n];
            self.render_mix(levels, unseen_gain, signal)?;
            let mut peak = [0f32; 2];
            for &s in signal.iter() {
                peak[0] = peak[0].min(s);
                peak[1] = peak[1].max(s);
            }
            peaks.push(peak);
        }
        Ok(peaks)
    }
}
