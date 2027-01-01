use super::*;

#[test]
fn session_keys_distinguish_engine_and_input_rate_at_the_same_path() {
    let path = std::env::current_exe().unwrap();
    let model = ModelFile::linked(
        "test.gguf".into(),
        "id".into(),
        "one".into(),
        0,
        String::new(),
    );
    let key = |model: &ModelFile| SessionKey::new(&path, model, Device::Cpu);
    let original = key(&model);
    assert!(original == key(&model));
    let mut changed = model.clone();
    changed.engine = "another-engine".into();
    assert!(original != key(&changed));
    let mut changed = model.clone();
    changed.output_rate = 44_100;
    assert!(original != key(&changed));
}

#[test]
fn alternate_rates_bypass_the_prepared_buffer_and_prefix_original_hz() {
    let path = std::env::temp_dir().join(format!("amp-input-{}.wav", uuid::Uuid::new_v4()));
    // 10 ms at 48 kHz, with 12 kHz energy absent from the prepared 16 kHz audio.
    let mut wav = b"RIFF".to_vec();
    wav.extend(996u32.to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(48_000u32.to_le_bytes());
    wav.extend(96_000u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(960u32.to_le_bytes());
    for sample in [0i16, 20_000, 0, -20_000].into_iter().cycle().take(480) {
        wav.extend(sample.to_le_bytes());
    }
    std::fs::write(&path, wav).unwrap();
    let (info, prepared) = AudioInfo::inspect_for_conversion(&path).unwrap();
    let prepared = prepared.unwrap();
    let model = ModelFile::linked(
        "test.gguf".into(),
        "id".into(),
        "one".into(),
        0,
        String::new(),
    );
    let send = |model: &ModelFile, source: Option<&AudioInfo>| {
        let mut job = Job::new(model, &path);
        job.source = source;
        let input = Input::open(&job, Some(&prepared)).unwrap();
        assert_eq!(input.duration_us(), 10_000);
        input.send(Vec::new(), &AtomicBool::new(false)).unwrap().0
    };
    let legacy = send(&model, Some(&info));
    assert_eq!(&legacy[..8], &160u64.to_le_bytes());
    assert_eq!(&legacy[8..], prepared.as_bytes());
    assert_eq!(legacy, send(&model, None));

    let mut alternate = model.clone();
    alternate.engine = "fixture".into();
    alternate.output_rate = 44_100;
    let stream = send(&alternate, Some(&info));
    assert_eq!(stream, send(&alternate, None));
    std::fs::remove_file(path).unwrap();
    assert_eq!(&stream[..4], &48_000u32.to_le_bytes());
    assert_eq!(&stream[4..12], &441u64.to_le_bytes());
    assert_eq!(stream.len(), 12 + 441 * 4);
    assert!(stream[12..]
        .as_chunks::<4>()
        .0
        .iter()
        .any(|s| f32::from_le_bytes(*s).abs() > 0.4));
}
