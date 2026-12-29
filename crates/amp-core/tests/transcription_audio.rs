use amp_core::transcription::audio::AudioInfo;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("amp-audio-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn wav(&self) -> PathBuf {
        self.stereo(44_100, 5 * 44_100)
    }
    fn stereo(&self, rate: u32, frames: u32) -> PathBuf {
        // Stereo test signal whose frequency changes with position, so an
        // inaccurate seek cannot pass by matching a repeating waveform.
        let path = self.0.join("input.WAV");
        let bytes = frames * 4;
        let mut data = Vec::new();
        data.extend(b"RIFF");
        data.extend((bytes + 36).to_le_bytes());
        data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        data.extend(rate.to_le_bytes());
        data.extend((rate * 4).to_le_bytes());
        data.extend(b"\x04\0\x10\0data");
        data.extend(bytes.to_le_bytes());
        for i in 0..frames {
            let t = i as f64 / rate as f64;
            let n = (12000. * (std::f64::consts::TAU * t * (202. + t * 115.)).sin()) as i16;
            data.extend(n.to_le_bytes());
            data.extend((n / 2).to_le_bytes());
        }
        fs::write(&path, data).unwrap();
        path
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn check_audio(path: &Path) {
    let info = AudioInfo::inspect(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    eprintln!(
        "{}: {} us, {} Hz",
        path.display(),
        info.duration_us,
        info.rate
    );
    assert_eq!(info.channels, 2);
    // A final codec frame of padding is valid, especially for raw ADTS.
    assert!(info.duration_us.abs_diff(5_000_000) < 55_000);
    assert!(info.peaks.len() <= 8192 && info.peaks[100][1] > 0.25);
    let mut all = info.preview(path, 0).unwrap();
    let mut samples = Vec::new();
    while let Some(block) = all.next_block(1024).unwrap() {
        samples.extend_from_slice(block);
    }
    assert_eq!(samples.len(), info.frames as usize * 2);
    for us in [127_000, 3_465_200, 2_753_340, 4_900_000] {
        let mut partial = info.preview(path, us).unwrap();
        let mut part = Vec::new();
        while part.len() < 4096 {
            part.extend_from_slice(partial.next_block(1024).unwrap().unwrap());
        }
        let start = 2 * (us * info.rate as u64 / 1_000_000) as usize;
        let error = part
            .iter()
            .zip(&samples[start..])
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>()
            / part.len() as f32;
        assert!(error < 0.015, "seek at {us} misaligned by {error}");
    }
    let input = info.inference_input(path).unwrap();
    let n = input.sample_count();
    let mut pcm = Vec::new();
    input.stream(&mut pcm, &AtomicBool::new(false)).unwrap();
    assert_eq!(pcm.len() as u64, n * 4);
    let (scanned, prepared) = AudioInfo::inspect_for_conversion(path).unwrap();
    let prepared = prepared.unwrap();
    assert_eq!(scanned.peaks, info.peaks);
    assert!(prepared.matches(&info));
    assert_eq!(prepared.as_bytes().len(), pcm.len());
    assert!(
        prepared.as_bytes() == pcm,
        "import changed inference samples"
    );
    let mut wrong = info.clone();
    wrong.source_hash.clear();
    assert!(!prepared.matches(&wrong));
    assert!(pcm
        .as_chunks::<4>()
        .0
        .iter()
        .any(|v| f32::from_le_bytes(*v) > 0.2));
}

#[test]
fn fractional_peak_bins_match_streaming_across_packet_splits_and_compaction() {
    let dir = Fixture::new();
    // 110.25 frames per initial bin. Pass 8192 bins and leave a partial tail.
    let path = dir.stereo(11_025, 87 * 11_025 + 1);
    let (info, prepared) = AudioInfo::inspect_for_conversion(&path).unwrap();
    let mut pcm = Vec::new();
    let original = info
        .inference_input(&path)
        .unwrap()
        .stream(&mut pcm, &AtomicBool::new(false))
        .unwrap();
    let expected: Vec<_> = original
        .peaks
        .chunks(2)
        .map(|pair| {
            let [a, b] = pair[0];
            let [c, d] = *pair.last().unwrap();
            [a.min(c), b.max(d)]
        })
        .collect();
    assert_eq!(info.peak_bin_us, 20_000);
    assert_eq!(info.peaks, expected);
    assert!(prepared.unwrap().as_bytes() == pcm);
}

#[test]
fn original_and_inference_use_one_clock_and_detect_replaced_sources() {
    let dir = Fixture::new();
    let path = dir.wav();
    check_audio(&path);
    let info = AudioInfo::inspect(&path).unwrap();
    fs::write(&path, b"corrupt").unwrap();
    assert!(info.preview(&path, 0).is_err());
    assert!(info.inference_input(&path).is_err());
    assert!(AudioInfo::inspect(&path).is_err());
    fs::remove_file(&path).unwrap();
    assert!(info.validate_link(&path).is_err());
}

#[test]
#[ignore = "requires ffmpeg with Opus, Vorbis and VP9 encoders"]
fn verify_audio_formats_and_video_first_seeking() {
    let dir = Fixture::new();
    let src = dir.wav();
    for (name, codec) in [
        ("signal.mp3", "libmp3lame"),
        ("signal.aiff", "pcm_s16be"),
        ("signal.aif", "pcm_s24be"),
        ("signal.flac", "flac"),
        ("signal.ogg", "libvorbis"),
        ("signal.aac", "aac"),
        ("signal.m4a", "aac"),
        ("lossless.m4a", "alac"),
        ("signal.opus", "libopus"),
        ("opus.ogg", "libopus"),
        ("vorbis.webm", "libvorbis"),
        ("video-first.webm", "libopus"),
        ("no-audio.webm", ""),
    ] {
        let path = dir.0.join(name);
        let mut encoder = Command::new("ffmpeg");
        encoder.args(["-loglevel", "error", "-nostdin"]);
        let video = matches!(name, "video-first.webm" | "no-audio.webm");
        if video {
            encoder.args(["-f", "lavfi", "-i", "color=black:s=24x24:r=5:d=5"]);
        }
        if !codec.is_empty() {
            encoder.arg("-i").arg(&src);
        }
        if video {
            encoder.args(["-map", "0:v", "-c:v", "libvpx-vp9"]);
        }
        if !codec.is_empty() {
            encoder.args(["-map", if video { "1:a" } else { "0:a" }, "-c:a", codec]);
        }
        assert!(encoder.arg(&path).status().unwrap().success());
        if codec.is_empty() {
            assert!(AudioInfo::inspect(&path)
                .unwrap_err()
                .to_string()
                .contains("audio track"));
        } else {
            check_audio(&path)
        }
    }
}
