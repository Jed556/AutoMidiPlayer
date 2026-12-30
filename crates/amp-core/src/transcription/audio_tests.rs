use super::*;

#[test]
fn preparation_preserves_channel_order_clipping_and_partial_blocks() {
    for channels in [1, 2, 3, 6] {
        let samples: Vec<f32> = [-0., -0., -1.25, 0.75, 1.5, -0.25, 0.5]
            .into_iter()
            .cycle()
            .take(32_769 * channels)
            .collect();
        let pcm = std::thread::scope(|scope| {
            let mut encoder = PcmEncoder::start(scope, MODEL_RATE, channels).unwrap();
            for packet in samples.chunks(113 * channels) {
                encoder.push(packet).unwrap();
            }
            encoder.finish().unwrap()
        });
        assert_eq!(pcm.len(), 32_769 * 4);
        for (frame, bytes) in samples.chunks_exact(channels).zip(pcm.chunks_exact(4)) {
            let sum = frame.iter().fold(0., |s, v| s + v.clamp(-1., 1.));
            assert_eq!(bytes, (sum / channels as f32).to_le_bytes());
        }
    }
}

#[test]
fn oversized_preparation_keeps_the_complete_waveform_and_no_partial_pcm() {
    let path = std::env::temp_dir().join(format!("amp-audio-{}.wav", uuid::Uuid::new_v4()));
    // Two mono samples at 16 kHz yield exactly eight bytes of float PCM.
    let sample = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\x04\0\0\0\0\x10\0\xf0";
    std::fs::write(&path, sample).unwrap();
    let (mut info, prepared) = AudioInfo::scan(&path, 8).unwrap();
    let (fallback, skipped) = AudioInfo::scan(&path, 7).unwrap();
    std::fs::remove_file(path).unwrap();
    let prepared = prepared.unwrap();
    assert_eq!(prepared.as_bytes().len(), 8);
    assert!(prepared.matches(&info));
    assert!(skipped.is_none());
    assert_eq!(fallback.frames, 2);
    assert_eq!(fallback.peaks, info.peaks);
    info.frames = u64::MAX;
    assert!(!prepared.matches(&info));
}
