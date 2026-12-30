//! Pitch-preserving waveform similarity overlap-add on the already mixed
//! stereo stream. Only the producer does this work. Both sources advance on
//! one fractional frame clock, independent of the chosen overlap position.
use super::{MixStream, PreviewMix, ReviewSynth};

const HOP: usize = ReviewSynth::RATE as usize / 100;
const SEARCH: usize = HOP;

#[derive(Default)]
pub(super) struct Tempo {
    // Absolute source frames since the last seek.
    cursor: f64,
    base: usize,
    input: Vec<f32>,
    tail: Vec<f32>,
}

impl Tempo {
    pub(super) fn next_block(
        &mut self,
        stream: &mut MixStream,
        mix: &PreviewMix,
        speed: f32,
    ) -> Result<Option<(Vec<f32>, u64)>, String> {
        // Keep normal playback sample-exact, with no analysis or extra buffering.
        if speed == 1. && self.cursor == stream.frames as f64 {
            let block = stream.next_block(mix)?;
            self.cursor = stream.frames as f64;
            self.base = stream.frames as usize;
            self.input.clear();
            self.tail.clear();
            return Ok(block.map(|samples| (samples, stream.position_us())));
        }

        let step = f64::from(speed);
        let start = self.cursor.floor() as usize;
        let keep = start.saturating_sub(SEARCH).max(self.base);
        self.input.drain(..2 * (keep - self.base));
        self.base = keep;
        let lookahead = (2 * HOP + SEARCH).max((HOP as f64 * step).ceil() as usize + 1);
        while (stream.frames as usize) < start + lookahead {
            let Some(block) = stream.next_block(mix)? else {
                break;
            };
            self.input.extend(block);
        }
        let available = stream.frames as f64 - self.cursor;
        if available <= 0. {
            return Ok(None);
        }
        let count = (available / step).round().clamp(1., HOP as f64) as usize;
        let target = start - self.base;
        let samples = self.grain(target, count, speed);
        self.cursor = if available <= (count as f64 + 0.5) * step {
            stream.frames as f64
        } else {
            self.cursor + count as f64 * step
        };
        let end_us =
            stream.cursor_us + self.cursor as u64 * 1_000_000 / u64::from(ReviewSynth::RATE);
        Ok(Some((samples, end_us)))
    }

    fn grain(&mut self, target: usize, count: usize, speed: f32) -> Vec<f32> {
        let frames = self.input.len() / 2;
        let limit = frames.saturating_sub(2 * HOP);
        let pos = if speed == 1. {
            target.min(frames.saturating_sub(count))
        } else if self.tail.is_empty() || limit == 0 {
            target.min(limit)
        } else {
            let first = target.saturating_sub(SEARCH).min(limit);
            let last = (target + SEARCH).min(limit);
            self.best_overlap(first, last, target.clamp(first, last))
        };
        let window = &self.input[2 * pos..];
        let mut samples = window[..(2 * count).min(window.len())].to_vec();
        samples.resize(2 * count, 0.);
        let overlap = samples.len().min(self.tail.len()) / 2;
        for frame in 0..overlap {
            let weight = (frame + 1) as f32 / overlap as f32;
            for channel in 0..2 {
                let i = 2 * frame + channel;
                samples[i] = self.tail[i] * (1. - weight) + samples[i] * weight;
            }
        }
        self.tail.clear();
        if speed != 1. && window.len() > 2 * count {
            self.tail
                .extend_from_slice(&window[2 * count..window.len().min(4 * HOP)]);
        }
        samples
    }

    // Compare both channels at the same offset. Coarse search followed by
    // sample-accurate refinement keeps the per-block work bounded.
    fn best_overlap(&self, first: usize, last: usize, target: usize) -> usize {
        let score = |pos: usize| {
            let mut dot = 0.;
            let mut energy = 1e-9;
            for i in (0..self.tail.len()).step_by(8) {
                let j = pos * 2 + i;
                let (l, r) = (self.input[j], self.input[j + 1]);
                dot += l * self.tail[i] + r * self.tail[i + 1];
                energy += l * l + r * r;
            }
            dot / energy.sqrt()
        };
        let mut best = target;
        let mut similarity = score(target);
        for pos in (first..=last).step_by(4) {
            let value = score(pos);
            if value > similarity {
                best = pos;
                similarity = value;
            }
        }
        for pos in best.saturating_sub(3).max(first)..=(best + 3).min(last) {
            let value = score(pos);
            if value > similarity {
                best = pos;
                similarity = value;
            }
        }
        best
    }
}
