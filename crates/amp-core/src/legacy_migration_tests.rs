use super::*;

fn finish_at(old: &Path, current: &Path, remove: bool) -> Result<(), String> {
    run_step_at(old, current, remove, || Ok(()))
}

fn result(root: &Path) -> serde_json::Value {
    let value: serde_json::Value = serde_json::from_slice(&fs::read(root.join(RESULT)).unwrap()).unwrap();
    assert_eq!(value.as_object().unwrap().len(), 2);
    let timestamp = value["finishedAt"].as_str().unwrap();
    assert!(timestamp.ends_with('Z'));
    assert!(DateTime::parse_from_rfc3339(timestamp).is_ok());
    value
}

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
    assert_eq!(result(&current)["state"], "complete");
    assert!(!current.join(OLD_MARKER).exists());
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

#[test]
fn complete_also_covers_no_legacy_data_without_claiming_setup_is_finished() {
    let root = std::env::temp_dir().join(format!("amp-legacy-{}", uuid::Uuid::new_v4()));
    let current = root.join("current");
    finish_at(&root.join("missing"), &current, false).unwrap();
    assert_eq!(result(&current)["state"], "complete");
    assert!(is_complete_at(&current));
    assert!(!current.join("state.json").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_step_retains_originals_and_explicit_retry_replaces_the_result() {
    let root = std::env::temp_dir().join(format!("amp-legacy-{}", uuid::Uuid::new_v4()));
    let old = root.join("old");
    let current = root.join("current");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("user.config"), b"original").unwrap();
    let attempt = run_step_at::<()>(&old, &current, true, || Err("import failed".into()));
    assert_eq!(attempt.unwrap_err(), "import failed");
    assert_eq!(fs::read(old.join("user.config")).unwrap(), b"original");
    let failed = result(&current);
    assert_eq!(failed["state"], "failed");
    assert!(!is_complete_at(&current));

    // Clear Data has a separate import guard, never a synthetic successful attempt.
    fs::write(current.join("state.json"), br#"{"_migrations":{"userConfig":true}}"#).unwrap();
    assert!(is_complete_at(&current));
    assert_eq!(result(&current), failed);
    finish_at(&old, &current, true).unwrap();
    assert_eq!(result(&current)["state"], "complete");
    assert_eq!(fs::read(current.join("Legacy/user.config")).unwrap(), b"original");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn marker_uses_the_old_timestamp_and_waits_for_profile_verification() {
    let root = std::env::temp_dir().join(format!("amp-legacy-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let marker = root.join(OLD_MARKER);
    fs::write(&marker, b"complete").unwrap();
    let time = fs::metadata(&marker).unwrap().modified().unwrap();
    assert!(retire_marker(&root).is_err());
    migrate_marker(&root).unwrap();
    assert!(marker.exists());
    let saved = result(&root);
    assert_eq!(saved["state"], "complete");
    assert_eq!(saved["finishedAt"], DateTime::<Utc>::from(time).to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true));
    migrate_marker(&root).unwrap();
    assert_eq!(result(&root), saved);
    retire_marker(&root).unwrap();
    retire_marker(&root).unwrap();
    assert!(!marker.exists());
    assert!(is_complete_at(&root));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_newer_failure_takes_precedence_over_an_old_completion_marker() {
    let root = std::env::temp_dir().join(format!("amp-legacy-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let saved = br#"{"state":"failed","finishedAt":"2026-12-19T15:04:00Z"}"#;
    fs::write(root.join(OLD_MARKER), b"complete").unwrap();
    fs::write(root.join(RESULT), saved).unwrap();
    migrate_marker(&root).unwrap();
    assert!(!is_complete_at(&root));
    retire_marker(&root).unwrap();
    assert_eq!(fs::read(root.join(RESULT)).unwrap(), saved);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn corrupt_history_cannot_prove_completion_or_authorize_cleanup() {
    let root = std::env::temp_dir().join(format!("amp-legacy-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join(OLD_MARKER), b"incomplete").unwrap();
    assert!(migrate_marker(&root).is_err());
    assert!(!is_complete_at(&root));
    assert!(!root.join(RESULT).exists());
    fs::write(root.join(OLD_MARKER), b"complete").unwrap();
    for invalid in ["{", r#"{"state":"complete"}"#, r#"{"state":"complete","finishedAt":"bad"}"#] {
        fs::write(root.join(RESULT), invalid).unwrap();
        assert!(migrate_marker(&root).is_err());
        assert!(retire_marker(&root).is_err());
        assert!(!is_complete_at(&root));
        assert_eq!(fs::read_to_string(root.join(RESULT)).unwrap(), invalid);
        assert!(root.join(OLD_MARKER).exists());
    }
    fs::remove_dir_all(root).unwrap();
}
