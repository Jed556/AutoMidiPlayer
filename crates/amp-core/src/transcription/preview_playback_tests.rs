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
