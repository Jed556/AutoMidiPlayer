use super::*;

#[test]
fn completed_onboarding_still_allows_explicit_archiving() {
    let root = std::env::temp_dir().join(format!("amp-legacy-{}", uuid::Uuid::new_v4()));
    let old = root.join("old");
    let current = root.join("current");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir_all(&current).unwrap();
    fs::write(
        current.join("settings.json"),
        br#"{"onboardingCompleted":true}"#,
    )
    .unwrap();
    fs::write(old.join("user.config"), b"original").unwrap();
    finish_at(&old, &current, true).unwrap();
    assert!(!old.exists());
    assert_eq!(fs::read(current.join("Legacy/user.config")).unwrap(), b"original");
    assert!(is_complete_at(&current));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn opt_out_leaves_original_and_records_completion() {
    let root = std::env::temp_dir().join(format!("amp-legacy-{}", uuid::Uuid::new_v4()));
    let old = root.join("old");
    let current = root.join("current");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("user.config"), b"original").unwrap();
    finish_at(&old, &current, false).unwrap();
    assert_eq!(fs::read(old.join("user.config")).unwrap(), b"original");
    assert!(!current.join("Legacy").exists());
    assert!(current.join(COMPLETED).is_file());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn repeated_explicit_opt_in_archives_without_overwriting_active_or_archived_data() {
    let root = std::env::temp_dir().join(format!("amp-legacy-{}", uuid::Uuid::new_v4()));
    let old = root.join("old");
    let current = root.join("current");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir_all(&current).unwrap();
    fs::write(old.join("AutoMidiPlayer.db"), b"legacy").unwrap();
    fs::write(current.join("AutoMidiPlayer.db"), b"active").unwrap();
    finish_at(&old, &current, true).unwrap();
    assert!(!old.exists());
    assert_eq!(
        fs::read(current.join("Legacy/AutoMidiPlayer.db")).unwrap(),
        b"legacy"
    );
    assert_eq!(
        fs::read(current.join("AutoMidiPlayer.db")).unwrap(),
        b"active"
    );
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("user.config"), b"another").unwrap();
    // Starting fresh without cleanup still leaves a recreated legacy folder intact.
    finish_at(&old, &current, false).unwrap();
    assert!(old.join("user.config").is_file());
    finish_at(&old, &current, true).unwrap();
    assert!(!old.exists());
    let archive = fs::read_dir(current.join("Legacy")).unwrap()
        .map(|entry| entry.unwrap().path()).find(|path| path.is_dir()).unwrap();
    assert_eq!(fs::read(archive.join("user.config")).unwrap(), b"another");
    assert_eq!(fs::read(current.join("Legacy/AutoMidiPlayer.db")).unwrap(), b"legacy");
    assert_eq!(fs::read(current.join("AutoMidiPlayer.db")).unwrap(), b"active");
    finish_at(&old, &current, true).unwrap();
    assert_eq!(fs::read_dir(current.join("Legacy")).unwrap().count(), 2);
    fs::remove_dir_all(root).unwrap();
}
