use super::*;

fn block(normalizer: &mut VolumeNormalizer, level: f32, volume: f32, held: bool) -> Vec<f32> {
    let mut left = [level; 256];
    let mut right = [level * 0.5; 256];
    let mut out = Vec::with_capacity(512);
    normalizer.process(&mut left, &mut right, volume, held, &mut out);
    out
}

#[test]
fn quiet_audio_is_lifted_with_bounded_gain_and_stereo_balance() {
    let mut normalizer = VolumeNormalizer::new(44100, true);
    let mut out = Vec::new();
    for _ in 0..600 {
        out = block(&mut normalizer, 0.02, 1.0, true);
    }
    assert!((rms(&out) - 0.125).abs() < 0.001);
    for frame in out.chunks_exact(2) {
        assert_eq!(frame[0] * 0.5, frame[1]);
    }
    assert!(normalizer.gain <= VolumeNormalizer::MAX_GAIN);
}

fn rms(samples: &[f32]) -> f64 {
    (samples.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
}

#[test]
fn quiet_and_dense_mixes_stay_in_range_and_master_remains_a_multiplier() {
    let mut levels = Vec::new();
    for volume in [0.5, 1.0, 2.0] {
        let mut single = VolumeNormalizer::new(44100, true);
        let mut stacked = VolumeNormalizer::new(44100, true);
        let mut single_out = Vec::new();
        let mut stacked_out = Vec::new();
        for _ in 0..600 {
            single_out = block(&mut single, 0.1, volume, true);
            // Identical voices at the same velocity add coherently.
            stacked_out = block(&mut stacked, 0.1 * 64.0, volume, true);
        }
        let solo = rms(&single_out);
        let dense = rms(&stacked_out);
        assert!(
            (solo / volume as f64 - 0.125).abs() < 0.002,
            "quiet audio should reach the lower comfortable level: {solo}"
        );
        assert!(
            (dense / volume as f64 - 0.20).abs() < 0.002,
            "64 equal-velocity voices should stay at the upper comfortable level: {dense}"
        );
        levels.push((solo, dense));
    }
    for pair in levels.windows(2) {
        assert!((pair[1].0 / pair[0].0 - 2.0).abs() < 0.001);
        assert!((pair[1].1 / pair[0].1 - 2.0).abs() < 0.001);
    }
}

#[test]
fn ordinary_levels_keep_unity_gain_including_at_double_master_volume() {
    for volume in [0.5, 1.0, 2.0] {
        for level in [0.16, 0.20, 0.24] {
            let mut normalizer = VolumeNormalizer::new(44100, true);
            for _ in 0..30 {
                block(&mut normalizer, level, volume, true);
            }
            let output = block(&mut normalizer, level, volume, true);
            assert_eq!(
                normalizer.gain, 1.0,
                "ordinary levels must not be turned down"
            );
            assert_eq!(output, [level * volume, level * 0.5 * volume].repeat(256));
        }
    }
}

#[test]
fn quiet_short_notes_get_lift_before_they_end_without_inflating_their_tails() {
    let mut normalizer = VolumeNormalizer::new(44100, true);
    block(&mut normalizer, 0.01, 1.0, true); // Fill lookahead.
    let mut attack = Vec::new();
    for _ in 0..17 {
        attack.extend(block(&mut normalizer, 0.01, 1.0, true));
    }
    assert!(
        rms(&attack) > 0.02,
        "a quiet 100 ms note needs useful lift during its attack"
    );
    let gain_at_release = normalizer.gain;
    let mut tail = Vec::new();
    for _ in 0..30 {
        tail = block(&mut normalizer, 0.001, 1.0, false);
    }
    assert_eq!(
        normalizer.gain, gain_at_release,
        "released notes must decay instead of getting turned up"
    );
    assert!(rms(&tail) < rms(&attack) * 0.25);
}

#[test]
fn sudden_dense_mix_is_reduced_in_average_level_as_well_as_peak_level() {
    let mut normalizer = VolumeNormalizer::new(44100, true);
    for _ in 0..300 {
        block(&mut normalizer, 0.1, 1.0, true);
    }
    let mut onset = Vec::new();
    for _ in 0..18 {
        onset.extend(block(&mut normalizer, 3.2, 1.0, true));
    }
    assert!(
        rms(&onset) < 0.30,
        "first 100 ms of stacked audio must be leveled, not just peak-limited"
    );
    for _ in 0..100 {
        block(&mut normalizer, 3.2, 1.0, true);
    }
    assert!(rms(&block(&mut normalizer, 3.2, 1.0, true)) < 0.205);
    let reduced_gain = normalizer.gain;
    let sparse = block(&mut normalizer, 0.1, 1.0, true);
    assert!(
        rms(&sparse) < 0.205,
        "removing the stack must not cause an upward surge"
    );
    assert!(
        normalizer.gain < reduced_gain * 1.1,
        "gain must recover gradually"
    );
}

#[test]
fn very_quiet_held_notes_are_lifted_without_lifting_released_tails() {
    let mut held = VolumeNormalizer::new(44100, true);
    let mut released = VolumeNormalizer::new(44100, true);
    for _ in 0..800 {
        block(&mut held, 0.0002, 1.0, true);
        block(&mut released, 0.0002, 1.0, false);
    }
    assert!(
        rms(&block(&mut held, 0.0002, 1.0, true))
            > rms(&block(&mut released, 0.0002, 1.0, false)) * 3.5
    );
    assert_eq!(released.gain, VolumeNormalizer::INITIAL_GAIN);
}

#[test]
fn sudden_stacked_peaks_and_double_volume_stay_below_ceiling() {
    let mut normalizer = VolumeNormalizer::new(44100, true);
    for _ in 0..400 {
        block(&mut normalizer, 0.02, 1.0, true);
    }
    let out = block(&mut normalizer, -3.0, 2.0, true);
    assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 0.950001));
    let out = block(&mut normalizer, -3.0, 2.0, true);
    assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 0.950001));
    assert!(out.iter().any(|v| v.abs() > 0.9));
}

#[test]
fn silence_release_tails_and_mute_do_not_drive_gain_up() {
    let mut normalizer = VolumeNormalizer::new(44100, true);
    for _ in 0..1000 {
        assert!(block(&mut normalizer, 0.0, 1.0, false)
            .iter()
            .all(|v| *v == 0.0));
    }
    assert_eq!(normalizer.gain, VolumeNormalizer::INITIAL_GAIN);
    for _ in 0..200 {
        block(&mut normalizer, 0.01, 1.0, false);
    }
    assert_eq!(normalizer.gain, VolumeNormalizer::INITIAL_GAIN);
    block(&mut normalizer, 0.02, 0.0, true);
    assert!(block(&mut normalizer, 0.02, 0.0, true)
        .iter()
        .all(|v| *v == 0.0));
}

#[test]
fn master_volume_still_scales_output_and_bypass_restores_original_samples() {
    let mut full = VolumeNormalizer::new(44100, true);
    let mut half = VolumeNormalizer::new(44100, true);
    block(&mut full, 0.02, 1.0, true);
    block(&mut half, 0.02, 0.5, true);
    for (a, b) in block(&mut full, 0.02, 1.0, true)
        .iter()
        .zip(block(&mut half, 0.02, 0.5, true))
    {
        assert_eq!(*a * 0.5, b);
    }
    let previous = block(&mut full, 0.02, 1.0, true)[510];
    full.set_enabled(false);
    let first = block(&mut full, 0.02, 1.0, true);
    assert!(
        (first[0] - previous).abs() < 0.001,
        "toggle must ramp, not jump"
    );
    for _ in 0..4 {
        block(&mut full, 0.02, 1.0, true);
    }
    block(&mut full, 0.02, 0.5, true);
    assert_eq!(block(&mut full, 0.02, 0.5, true), [0.01, 0.005].repeat(256));
    block(&mut full, 0.02, 1.0, true);
    full.set_enabled(true);
    assert!(block(&mut full, 0.02, 1.0, true)[0] > 0.02);
}

#[test]
fn disabling_under_peak_reduction_crossfades_the_limiter_too() {
    let mut normalizer = VolumeNormalizer::new(44100, true);
    block(&mut normalizer, 3.0, 1.0, true);
    block(&mut normalizer, 0.2, 1.0, true);
    block(&mut normalizer, 0.2, 1.0, true);
    normalizer.set_enabled(false);
    let mut previous = block(&mut normalizer, 0.2, 1.0, true)[510];
    for _ in 0..8 {
        for frame in block(&mut normalizer, 0.2, 1.0, true).chunks_exact(2) {
            assert!(
                (frame[0] - previous).abs() < 0.01,
                "bypass must not jump out of limiting"
            );
            previous = frame[0];
        }
    }
    assert_eq!(previous, 0.2);
}

#[test]
fn lookahead_limits_irregular_transients_and_smooths_gain_between_blocks() {
    let mut limiter = PeakLimiter::new(1.0 - (-1.0_f32 / 4410.0).exp());
    let mut previous = 0.2;
    for _ in 0..LOOKAHEAD * 2 {
        limiter.process([0.2, 0.1, 0.2, 0.1]);
    }
    // A late-block peak should produce a smooth gain ramp on the preceding bed.
    for i in 0..LOOKAHEAD * 2 {
        let peak = if i == LOOKAHEAD - 1 { 8.0 } else { 0.2 };
        let frame = limiter.process([peak, peak * 0.5, peak, peak * 0.5]);
        assert!(frame[0].abs() <= 0.950001);
        if i < LOOKAHEAD * 2 - 1 {
            assert!(
                (frame[0] - previous).abs() < 0.002,
                "gain must ramp before the peak"
            );
        }
        previous = frame[0];
    }
    limiter.reset();
    let mut seed = 17_u32;
    for _ in 0..44100 * 4 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let sample = (seed as f64 / u32::MAX as f64 * 16.0 - 8.0) as f32;
        let frame = limiter.process([sample, -sample * 0.5, 0.0, 0.0]);
        assert!(frame[0].abs() <= 0.950001 && frame[1].abs() <= 0.950001);
        assert_eq!(frame[0] * -0.5, frame[1]);
    }
    limiter.reset();
    for _ in 0..LOOKAHEAD {
        assert_eq!(limiter.process([0.0; 4]), [0.0; 4]);
    }
}
