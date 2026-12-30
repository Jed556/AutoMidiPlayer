use super::*;

#[test]
fn startup_reuse_requires_a_live_bank_at_the_same_path_size_and_time() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/soundfonts/Roland GM.sf2");
    let (font, mut startup) = StartupFont::open(path.clone()).unwrap();
    let (size, time) = startup.stamp.unwrap();
    assert!(Arc::ptr_eq(&startup.reuse(&path).unwrap(), &font));
    assert!(startup.reuse(&path.with_file_name("missing.sf2")).is_none());
    startup.stamp = Some((size + 1, time));
    assert!(startup.reuse(&path).is_none());
    startup.stamp = Some((size, SystemTime::UNIX_EPOCH));
    assert!(startup.reuse(&path).is_none());
    startup.stamp = None;
    assert!(startup.reuse(&path).is_none());
    startup.stamp = Some((size, time));
    drop(font);
    assert!(startup.reuse(&path).is_none());
}
