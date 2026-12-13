use super::*;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("amp-paths-{}", uuid::Uuid::new_v4())))
    }
    fn old(&self) -> PathBuf {
        self.0.join("AutoMidiPlayer")
    }
    fn new_path(&self) -> PathBuf {
        self.0.join("Jed556/AutoMIDIPlayer")
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn explicit_discovery_finds_legacy_files_after_setup_or_clear_data() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.old()).unwrap();
    fs::create_dir_all(fixture.new_path()).unwrap();
    fs::write(fixture.old().join("user.config"), b"legacy preferences").unwrap();
    fs::write(fixture.old().join("AutoMidiPlayer.db"), b"legacy library").unwrap();
    fs::write(fixture.new_path().join("legacy-migration-completed"), b"complete").unwrap();
    for completed in [true, false] {
        fs::write(
            fixture.new_path().join("settings.json"),
            serde_json::json!({"onboardingCompleted": completed}).to_string(),
        ).unwrap();
        assert_eq!(
            find_legacy_config_path_at(&fixture.old(), &fixture.new_path()),
            Some(fixture.old().join("user.config"))
        );
        assert_eq!(
            find_legacy_db_path_at(&fixture.old(), &fixture.new_path()),
            Some(fixture.old().join("AutoMidiPlayer.db"))
        );
    }
    assert_eq!(fs::read(fixture.old().join("user.config")).unwrap(), b"legacy preferences");
    assert_eq!(fs::read(fixture.old().join("AutoMidiPlayer.db")).unwrap(), b"legacy library");
}

#[test]
fn explicit_discovery_finds_retained_backups_after_a_reset() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.new_path()).unwrap();
    fs::write(fixture.new_path().join("legacy-migration-completed"), b"complete").unwrap();
    let config = fixture.new_path().join("user.config.legacy.bak");
    let db = fixture.new_path().join("AutoMidiPlayer.db.legacy.2.bak");
    fs::write(&config, b"legacy preferences").unwrap();
    fs::write(&db, b"legacy library").unwrap();
    assert_eq!(find_legacy_config_path_at(&fixture.old(), &fixture.new_path()), Some(config));
    assert_eq!(find_legacy_db_path_at(&fixture.old(), &fixture.new_path()), Some(db));
    assert!(!fixture.old().exists());
}

#[test]
fn root_uses_author_and_application_name() {
    assert_eq!(
        app_data_dir(),
        data_base_dir().join("Jed556").join("AutoMIDIPlayer")
    );
}

#[test]
fn moves_entire_legacy_tree_and_can_run_again() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.old().join("Games/custom")).unwrap();
    fs::write(fixture.old().join("Games/custom/config.json"), b"custom").unwrap();
    for file in [
        "AutoMidiPlayer.db",
        "AutoMidiPlayer.db-wal",
        "AutoMidiPlayer.db-shm",
        "settings.json",
    ] {
        fs::write(fixture.old().join(file), file).unwrap();
    }
    migrate_directory(&fixture.old(), &fixture.new_path()).unwrap();
    assert!(!fixture.old().exists());
    assert_eq!(
        fs::read(fixture.new_path().join("Games/custom/config.json")).unwrap(),
        b"custom"
    );
    for file in [
        "AutoMidiPlayer.db",
        "AutoMidiPlayer.db-wal",
        "AutoMidiPlayer.db-shm",
        "settings.json",
    ] {
        assert_eq!(
            fs::read_to_string(fixture.new_path().join(file)).unwrap(),
            file
        );
    }
    migrate_directory(&fixture.old(), &fixture.new_path()).unwrap();
}

#[test]
fn merges_existing_directories_and_removes_only_empty_sources() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.old().join("Games/empty")).unwrap();
    fs::create_dir_all(fixture.new_path().join("Games")).unwrap();
    fs::write(fixture.old().join("Games/old.json"), b"old").unwrap();
    fs::write(fixture.new_path().join("Games/new.json"), b"new").unwrap();
    migrate_directory(&fixture.old(), &fixture.new_path()).unwrap();
    assert!(!fixture.old().exists());
    assert_eq!(
        fs::read(fixture.new_path().join("Games/old.json")).unwrap(),
        b"old"
    );
    assert_eq!(
        fs::read(fixture.new_path().join("Games/new.json")).unwrap(),
        b"new"
    );
}

#[test]
fn conflicts_preserve_both_files_and_can_be_retried() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.old()).unwrap();
    fs::create_dir_all(fixture.new_path()).unwrap();
    fs::write(fixture.old().join("AutoMidiPlayer.db"), b"old").unwrap();
    fs::write(fixture.old().join("AutoMidiPlayer.db-shm"), b"sidecar").unwrap();
    fs::write(fixture.new_path().join("AutoMidiPlayer.db"), b"new").unwrap();
    migrate_directory(&fixture.old(), &fixture.new_path()).unwrap();
    assert!(!fixture.old().exists());
    assert_eq!(
        fs::read(fixture.new_path().join("AutoMidiPlayer.db")).unwrap(),
        b"new"
    );
    assert_eq!(
        fs::read(fixture.new_path().join("AutoMidiPlayer.db.legacy.bak")).unwrap(),
        b"old"
    );
    assert_eq!(
        fs::read(fixture.new_path().join("AutoMidiPlayer.db-shm")).unwrap(),
        b"sidecar"
    );
    // Subsequent migration runs safely without errors
    migrate_directory(&fixture.old(), &fixture.new_path()).unwrap();
}

#[test]
fn fresh_install_does_not_create_legacy_or_destination_directories() {
    let fixture = Fixture::new();
    migrate_directory(&fixture.old(), &fixture.new_path()).unwrap();
    assert!(!fixture.0.exists());
}
