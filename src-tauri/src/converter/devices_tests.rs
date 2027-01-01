use super::*;

#[test]
fn only_successful_current_probes_are_shared() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("worker");
    std::fs::write(&path, b"first").unwrap();
    let cache = Cache::default();
    let detect = |lines: &str| cache.probe(path.clone(), 8, |_| Ok(lines.to_string()));
    let reply = "muscriptor/test/amp-2\nacoustic_piano drums \n0  CPU  CPU\n";
    assert!(detect("bad reply").is_err());
    let hw = detect(reply).unwrap();
    assert_eq!(hw.engine, "muscriptor/test/amp-2");
    assert_eq!(hw.instruments, ["acoustic_piano", "drums"]);
    assert!(detect("invalid").is_ok());
    std::fs::write(&path, b"different").unwrap();
    assert!(detect("invalid").is_err());
    detect(reply).unwrap();
    cache.0.lock().unwrap().as_mut().unwrap().when -= DEVICE_TTL;
    assert!(detect("invalid").is_err());
    detect(reply).unwrap();
    cache.clear();
    assert!(detect("invalid").is_err());
}

#[test]
fn worker_names_are_scoped_to_the_selected_model() {
    let mut hardware = Hardware::from_output("", "piano\nflute\ndrums", 4);
    hardware.engine = "dettato/test/amp-2".into();
    let names = |engine, targeting, names: &[String]| {
        hardware
            .clone()
            .for_model(engine, targeting, names)
            .map(|hw| hw.instruments)
    };
    assert_eq!(
        names("dettato.cpp", true, &[]).unwrap(),
        ["piano", "flute", "drums"]
    );
    assert_eq!(
        names("dettato.cpp", true, &["drums".into()]).unwrap(),
        ["drums"]
    );
    assert!(names("dettato.cpp", true, &["banjo".into()]).is_err());
    assert!(names("dettato.cpp", false, &[]).unwrap().is_empty());
    assert!(names("muscriptor.cpp", true, &[]).is_err());
}
