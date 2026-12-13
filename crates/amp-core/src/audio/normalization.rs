use std::collections::VecDeque;

const LOOKAHEAD: usize = 256; // 5.8 ms at the synth's 44.1 kHz sample rate.

/// Bounded automatic gain for the complete SoundFont mix, before user volume.
/// Stereo channels share gain and peak protection so pan positions stay intact.
pub(super) struct VolumeNormalizer {
    pub(super) enabled: bool,
    blend: f32,
    blend_step: f32,
    gain: f32,
    limiter: PeakLimiter,
    gain_attack: f32,
    gain_release: f32,
    level_power: f64,
    level_release: f64,
}

impl VolumeNormalizer {
    const INITIAL_GAIN: f32 = 1.0;

    // Code-only tuning, measured before Master Volume (linear stereo RMS).
    // Raise QUIET_THRESHOLD_RMS for more lift; raise LOUD_THRESHOLD_RMS to
    // preserve louder passages. Levels between the two keep their original gain.
    const QUIET_THRESHOLD_RMS: f32 = 0.125; // About -18 dBFS.
    const LOUD_THRESHOLD_RMS: f32 = 0.20; // About -14 dBFS.
    const MAX_GAIN: f32 = 32.0; // +30 dB; bounds lift of unusually quiet fonts.
    const GAIN_RISE_SECONDS: f32 = 0.25; // Lift short notes without a long fade-in.
    const SILENCE_RMS: f32 = 0.000001; // Ignore numerical noise, not quiet held notes.
    const CEILING: f32 = 0.95;

    pub fn new(sample_rate: u32, enabled: bool) -> Self {
        let coefficient = |seconds: f32| 1.0 - (-1.0 / (seconds * sample_rate as f32)).exp();
        Self {
            enabled,
            blend: if enabled { 1.0 } else { 0.0 },
            blend_step: 1.0 / (0.02 * sample_rate as f32),
            gain: Self::INITIAL_GAIN,
            limiter: PeakLimiter::new(coefficient(0.1)),
            gain_attack: coefficient(0.005),
            gain_release: coefficient(Self::GAIN_RISE_SECONDS),
            level_power: 0.0,
            level_release: (-1.0 / (0.2 * sample_rate as f64)).exp(),
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn reset(&mut self) {
        self.gain = Self::INITIAL_GAIN;
        self.level_power = 0.0;
        self.limiter.reset();
    }

    /// No render-time allocations. Both wet and dry signals share the short
    /// lookahead delay, keeping toggle crossfades aligned and bypass sample-exact.
    pub fn process(
        &mut self,
        left: &[f32],
        right: &[f32],
        master_volume: f32,
        notes_held: bool,
        out: &mut Vec<f32>,
    ) {
        debug_assert_eq!(left.len(), right.len());
        if left.is_empty() {
            return;
        }
        let energy: f64 = left
            .iter()
            .chain(right.iter())
            .map(|v| (*v as f64).powi(2))
            .sum();
        let power = energy / (2 * left.len()) as f64;
        // Catch a dense onset immediately, but hold its measured level briefly
        // so waveform troughs and gaps cannot keep turning the gain back up.
        let decay = self.level_release.powf(left.len() as f64);
        self.level_power = power.max(power + decay * (self.level_power - power));
        let rms = self.level_power.sqrt() as f32;
        let mut target = self.gain;
        if rms >= Self::SILENCE_RMS {
            // Summed voices can need far more than 12 dB of attenuation.
            // Only upward gain is capped; peak protection handles transients.
            target = if rms < Self::QUIET_THRESHOLD_RMS {
                (Self::QUIET_THRESHOLD_RMS / rms).min(Self::MAX_GAIN)
            } else if rms > Self::LOUD_THRESHOLD_RMS {
                Self::LOUD_THRESHOLD_RMS / rms
            } else {
                Self::INITIAL_GAIN
            };
            // Let release envelopes decay naturally instead of turning up their tails.
            if !notes_held {
                target = target.min(self.gain);
            }
        }
        let smoothing = if target < self.gain {
            self.gain_attack
        } else {
            self.gain_release
        };
        for (&l, &r) in left.iter().zip(right.iter()) {
            self.gain += smoothing * (target - self.gain);
            let l = l * master_volume;
            let r = r * master_volume;
            let frame = self.limiter.process([
                l * self.gain,
                r * self.gain,
                l.clamp(-1.0, 1.0),
                r.clamp(-1.0, 1.0),
            ]);
            // Crossfade the complete protected signal, including limiter gain,
            // so bypass cannot jump when the limiter is still recovering.
            self.blend = if self.enabled {
                (self.blend + self.blend_step).min(1.0)
            } else {
                (self.blend - self.blend_step).max(0.0)
            };
            out.push(frame[2] * (1.0 - self.blend) + frame[0] * self.blend);
            out.push(frame[3] * (1.0 - self.blend) + frame[1] * self.blend);
        }
    }
}

/// Sliding peak hold followed by a moving-average gain envelope. Every delayed
/// sample's peak appears in all the windows averaged for its gain, so smoothing
/// cannot let a transient exceed the ceiling. A slow release avoids pumping.
struct PeakLimiter {
    frames: [[f32; 4]; LOOKAHEAD],
    gains: [f32; LOOKAHEAD],
    gain_sum: f64,
    envelope: f32,
    release: f32,
    position: usize,
    index: u64,
    peaks: VecDeque<(u64, f32)>,
}

impl PeakLimiter {
    fn new(release: f32) -> Self {
        Self {
            frames: [[0.0; 4]; LOOKAHEAD],
            gains: [1.0; LOOKAHEAD],
            gain_sum: LOOKAHEAD as f64,
            envelope: 1.0,
            release,
            position: 0,
            index: 0,
            peaks: VecDeque::with_capacity(LOOKAHEAD + 1),
        }
    }

    fn reset(&mut self) {
        self.frames.fill([0.0; 4]);
        self.gains.fill(1.0);
        self.gain_sum = LOOKAHEAD as f64;
        self.envelope = 1.0;
        self.position = 0;
        self.index = 0;
        self.peaks.clear();
    }

    fn process(&mut self, incoming: [f32; 4]) -> [f32; 4] {
        let oldest = self.index.saturating_sub(LOOKAHEAD as u64);
        while self.peaks.front().is_some_and(|&(index, _)| index < oldest) {
            self.peaks.pop_front();
        }
        let peak = incoming[0].abs().max(incoming[1].abs());
        while self.peaks.back().is_some_and(|&(_, value)| value <= peak) {
            self.peaks.pop_back();
        }
        self.peaks.push_back((self.index, peak));
        let peak = self.peaks.front().unwrap().1;
        let required = if peak > VolumeNormalizer::CEILING {
            VolumeNormalizer::CEILING / peak
        } else {
            1.0
        };
        self.envelope = required.min(self.envelope + self.release * (1.0 - self.envelope));
        self.gain_sum += self.envelope as f64 - self.gains[self.position] as f64;
        self.gains[self.position] = self.envelope;
        let gain = (self.gain_sum / LOOKAHEAD as f64).clamp(0.0, 1.0) as f32;
        let mut output = self.frames[self.position];
        self.frames[self.position] = incoming;
        self.position = (self.position + 1) % LOOKAHEAD;
        self.index += 1;
        output[0] *= gain;
        output[1] *= gain;
        output
    }
}

#[cfg(test)]
#[path = "normalization_unit_tests.rs"]
mod tests;
