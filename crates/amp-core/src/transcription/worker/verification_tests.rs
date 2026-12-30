use super::*;

#[test]
fn same_length_rewrite_replacement_and_catalog_changes_invalidate_verification() {
    let path = std::env::temp_dir().join(format!("amp-model-{}", uuid::Uuid::new_v4()));
    std::fs::write(&path, b"right").unwrap();
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    let model = ModelFile::linked(
        path.clone(),
        "id".into(),
        "rev".into(),
        5,
        Sha256::digest(b"right")
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect(),
    );
    let cache = ModelVerifier::default();
    let cancel = AtomicBool::new(false);
    cache.verify(&model, &cancel).unwrap();
    assert!(cache.0.lock().unwrap().is_some());
    cache.verify(&model, &cancel).unwrap();
    let mut wrong = model.clone();
    wrong.sha256 = "0".repeat(64);
    assert!(matches!(
        cache.verify(&wrong, &cancel),
        Err(TranscriptionError::Integrity(_))
    ));
    cache.verify(&model, &cancel).unwrap();
    for replace in [false, true] {
        thread::sleep(Duration::from_millis(20));
        if replace {
            std::fs::remove_file(&path).unwrap();
        }
        std::fs::write(&path, b"wrong").unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        assert!(matches!(
            cache.verify(&model, &cancel),
            Err(TranscriptionError::Integrity(_))
        ));
        std::fs::write(&path, b"right").unwrap();
        cache.verify(&model, &cancel).unwrap();
    }
    assert!(matches!(
        cache.verify(&model, &AtomicBool::new(true)),
        Err(TranscriptionError::Cancelled)
    ));
    std::fs::remove_file(path).unwrap();
    assert!(matches!(
        cache.verify(&model, &cancel),
        Err(TranscriptionError::MissingWeights(_))
    ));
}
