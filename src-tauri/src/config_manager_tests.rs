use super::*;

impl ConfigManager {
    fn resolve_default_config_updates(&self, choices: &[DefaultConfigChoice], duplicates: &[DefaultConfigChoice]) -> Result<DefaultConfigUpdates, String> {
        let _guard = DEFAULT_SYNC_LOCK.lock().map_err(|e| e.to_string())?;
        defaults_sync::resolve_default_updates(&self.base_dir, &bundled_default_files(&DEFAULTS_DIR), choices, duplicates)
    }
}

#[test]
fn explicit_pedal_edits_do_not_request_another_default_review() {
    let mut manager = pedal_test_manager();
    manager.save_layout_pedals("QWERTY_61Keys", serde_json::json!({ "sustainKey": "Shift" }).as_object()).unwrap();
    assert!(manager.default_config_updates().unwrap().conflicts.is_empty());
    let path = manager.layouts_dir.join("QWERTY_61Keys.json");
    let mut external: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    external["custom"] = serde_json::json!(true);
    fs::write(&path, serde_json::to_vec(&external).unwrap()).unwrap();
    manager.save_layout_pedals("QWERTY_61Keys", serde_json::json!({ "sustainKey": "Enter" }).as_object()).unwrap();
    assert_eq!(manager.default_config_updates().unwrap().conflicts.len(), 1);
    fs::remove_dir_all(manager.base_dir).unwrap();
}

#[test]
fn embedded_default_updates_add_missing_files_and_review_existing_json() {
    let mut manager = pedal_test_manager();
    let layout_path = manager.layouts_dir.join("QWERTY_61Keys.json");
    let mut local: serde_json::Value = serde_json::from_slice(&fs::read(&layout_path).unwrap()).unwrap();
    local["customMetadata"] = serde_json::json!({ "keep": true });
    let original = serde_json::to_vec_pretty(&local).unwrap();
    fs::write(&layout_path, &original).unwrap();
    fs::remove_file(manager.base_dir.join("configuration.json")).unwrap();
    fs::remove_file(manager.layouts_dir.join("Genshin_QWERTY_Chords.json")).unwrap();
    let report = manager.default_config_updates().unwrap();
    assert_eq!(report.added_files, ["KeyboardLayouts/Genshin_QWERTY_Chords.json"]);
    assert_eq!(report.conflicts.len(), 1);
    assert_eq!(fs::read(&layout_path).unwrap(), original);
    let conflict = &report.conflicts[0];
    let result = manager.resolve_default_config_updates(&[DefaultConfigChoice {
        id: conflict.id.clone(), token: conflict.token.clone(),
        action: defaults_sync::DefaultConfigAction::Keep,
    }], &[]).unwrap();
    assert!(result.conflicts.is_empty());
    manager.reload();
    assert!(manager.issues.is_empty(), "{:?}", manager.issues);
    let genshin = manager.games.iter().find(|game| game.config.id == "Genshin Impact").unwrap();
    for id in ["ukulele", "lingering-euphonia"] {
        let instrument = genshin.instruments.iter().find(|instrument| instrument.id == id).unwrap();
        assert!(instrument.supports_keyboard_layout("Genshin_QWERTY_Melody"));
        assert!(instrument.supports_chord_layout("Genshin_QWERTY_Chords"));
        assert!(!instrument.chords.is_empty());
    }
    assert!(!genshin.instruments.iter().any(|instrument| instrument.id == "ukulele-chords" || instrument.id == "lingering-euphonia-chords"));
    assert_eq!(fs::read(&layout_path).unwrap(), original);
    let duplicate_path = manager.layouts_dir.join("newer-layout.json");
    fs::write(&duplicate_path, &original).unwrap();
    fs::File::options().write(true).open(&layout_path).unwrap().set_times(fs::FileTimes::new()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000))).unwrap();
    let review = manager.default_config_updates().unwrap();
    assert_eq!(review.duplicates.len(), 1);
    let duplicate = &review.duplicates[0];
    let updated = manager.resolve_default_config_updates(&[], &[DefaultConfigChoice {
        id: duplicate.id.clone(), token: duplicate.token.clone(), action: defaults_sync::DefaultConfigAction::Replace,
    }]).unwrap();
    assert!(updated.duplicates.is_empty());
    manager.reload();
    assert!(manager.issues.is_empty(), "{:?}", manager.issues);
    assert!(!layout_path.exists());
    assert_eq!(fs::read(duplicate_path).unwrap(), original);
    fs::remove_dir_all(manager.base_dir).unwrap();
}

fn unique_temp_dir(prefix: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "{prefix}_{}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        TEMP_SEQ.fetch_add(1, Ordering::Relaxed),
    ))
}

fn pedal_test_manager() -> ConfigManager {
    let mut manager = ConfigManager::prepare_for_startup(unique_temp_dir("amp_pedal_edit"), true);
    manager.reload();
    manager
}

#[test]
fn startup_reads_current_layouts_and_only_reinstalls_defaults_after_a_wait() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let layouts = root.join("KeyboardLayouts");
    fs::create_dir(&layouts).unwrap();
    let layout = layouts.join("QWERTY_61Keys.json");
    let source = DEFAULTS_DIR.get_file("KeyboardLayouts/QWERTY_61Keys.json").unwrap();
    let mut local: serde_json::Value = serde_json::from_slice(source.contents()).unwrap();
    local["sustainKey"] = serde_json::json!("Enter");
    let edited = serde_json::to_vec(&local).unwrap();
    fs::write(&layout, &edited).unwrap();

    let mut immediate = ConfigManager::prepare_for_startup(root.to_owned(), false);
    immediate.reload();
    assert_eq!(immediate.layouts["qwerty_61keys"].sustain_key.as_deref(), Some("Enter"));
    assert!(!root.join("configuration.json").exists());
    assert!(!layouts.join("QWERTY_88Keys.json").exists());

    let mut deferred = ConfigManager::prepare_for_startup(root.to_owned(), true);
    deferred.reload();
    assert!(deferred.layouts.contains_key("qwerty_88keys"));
    assert!(root.join("configuration.json").is_file());
    assert_eq!(fs::read(layout).unwrap(), edited);
}

#[test]
fn pedal_edits_and_reset_update_only_appdata_layout_fields() {
    let mut manager = pedal_test_manager();
    let id = "QWERTY_61Keys";
    let path = manager.layouts_dir.join(format!("{id}.json"));
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("resources/defaults/KeyboardLayouts/{id}.json"));
    let source_bytes = fs::read(&source).unwrap();
    let other = manager.layouts_dir.join("QWERTY_88Keys.json");
    let other_bytes = fs::read(&other).unwrap();
    fs::write(manager.base_dir.join("settings.json"), "{\"keep\":true}").unwrap();
    // An edit made on disk after scanning must survive saving a pedal.
    let mut document: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    document["customMetadata"] = serde_json::json!({ "keep": [1, 2, 3] });
    document["keys"][0][0] = serde_json::json!("a");
    fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    manager.save_layout_pedals(id, serde_json::json!({ "sostenutoKey": "Shift" }).as_object()).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    document["sostenutoKey"] = serde_json::json!("Shift");
    assert_eq!(saved, document);
    assert_eq!(manager.layouts[&id.to_lowercase()].sostenuto_key.as_deref(), Some("Shift"));
    manager.save_layout_pedals(id, serde_json::json!({ "sustainKey": null }).as_object()).unwrap();
    manager.reload();
    assert_eq!(manager.layouts[&id.to_lowercase()].sustain_key, None);
    manager.save_layout_pedals(id, None).unwrap();
    manager.reload();
    assert_eq!(manager.layouts[&id.to_lowercase()].sustain_key.as_deref(), Some("space"));
    assert_eq!(manager.layouts[&id.to_lowercase()].sostenuto_key, None);
    let reset: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(reset["keys"], document["keys"]);
    assert_eq!(reset["customMetadata"], document["customMetadata"]);
    assert_eq!(fs::read(source).unwrap(), source_bytes);
    assert_eq!(fs::read(other).unwrap(), other_bytes);
    assert_eq!(fs::read_to_string(manager.base_dir.join("settings.json")).unwrap(), "{\"keep\":true}");
    assert_eq!(manager.base_dir.parent(), Some(std::env::temp_dir().as_path()));
    fs::remove_dir_all(manager.base_dir).unwrap();
}

#[test]
fn pedal_edits_reject_invalid_keys_missing_files_and_paths_outside_appdata() {
    let mut manager = pedal_test_manager();
    let id = "QWERTY_61Keys";
    let path = manager.layout_path(id).unwrap();
    let original = fs::read(&path).unwrap();
    for patch in [serde_json::json!({ "keys": [] }), serde_json::json!({ "sustainKey": "not-a-key" }),
        serde_json::json!({ "sustainKey": false })] {
        assert!(manager.save_layout_pedals(id, patch.as_object()).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    assert!(manager.save_layout_pedals("../anything", None).is_err());
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("resources/defaults/KeyboardLayouts/{id}.json"));
    manager.layouts.get_mut(&id.to_lowercase()).unwrap().file_path = Some(source.to_string_lossy().into_owned());
    assert!(manager.save_layout_pedals(id, None).unwrap_err().contains("app data"));
    manager.layouts.get_mut(&id.to_lowercase()).unwrap().file_path = Some(path.to_string_lossy().into_owned());
    fs::write(&path, "{").unwrap();
    assert!(manager.save_layout_pedals(id, None).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "{");
    fs::remove_file(&path).unwrap();
    assert!(manager.save_layout_pedals(id, None).is_err());
    assert!(!path.exists());
    assert_eq!(manager.base_dir.parent(), Some(std::env::temp_dir().as_path()));
    fs::remove_dir_all(manager.base_dir).unwrap();
}

#[test]
fn custom_layout_reset_clears_pedals_and_preserves_matrix_and_aliases() {
    let mut manager = pedal_test_manager();
    let path = manager.layouts_dir.join("custom-file.json");
    let document = serde_json::json!({ "id": "CustomPiano", "name": "Custom", "keys": [["q", null, "Q"]],
        "sustainKey": "Tab", "custom": true });
    fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    manager.reload();
    manager.save_layout_pedals("custom-file", serde_json::json!({ "sostenutoKey": "Control" }).as_object()).unwrap();
    assert_eq!(manager.layouts["custompiano"].sostenuto_key.as_deref(), Some("Control"));
    assert_eq!(manager.layouts["custom-file"].sostenuto_key.as_deref(), Some("Control"));
    manager.save_layout_pedals("CustomPiano", None).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["keys"], document["keys"]);
    assert_eq!(saved["custom"], true);
    assert!(saved["sustainKey"].is_null());
    assert!(saved["sostenutoKey"].is_null());
    assert_eq!(manager.base_dir.parent(), Some(std::env::temp_dir().as_path()));
    fs::remove_dir_all(manager.base_dir).unwrap();
}

#[test]
fn reset_restores_defaults_removes_custom_entries_and_preserves_other_data() {
    let root = unique_temp_dir("amp_config_reset");
    let mut manager = ConfigManager { base_dir: root.clone(), games_dir: root.join("Games"),
        layouts_dir: root.join("KeyboardLayouts"), games: Vec::new(), layouts: HashMap::new(),
        issues: Vec::new(), loaded: false };
    manager.extract_defaults_if_missing();
    let layout = manager.layouts_dir.join("custom.json");
    fs::write(&layout, "custom").unwrap();
    let custom_instrument = manager.games_dir.join("Custom/Instruments/custom.json");
    fs::create_dir_all(custom_instrument.parent().unwrap()).unwrap();
    fs::write(&custom_instrument, "custom").unwrap();
    fs::write(root.join("settings.db"), "keep").unwrap();
    // A failed recycle must leave the original configuration files intact.
    assert!(manager.reset_with(|_| Err("recycle failed".into())).is_err());
    assert!(custom_instrument.is_file());
    let recovery = root.join("recovery");
    fs::write(root.join("configuration-state.json"), b"{}").unwrap();
    fs::write(root.join(".bundled-defaults.json"), b"{}").unwrap();
    fs::create_dir_all(&recovery).unwrap();
    manager.reset_with(|paths| {
        for path in paths {
            fs::rename(path, recovery.join(path.file_name().unwrap())).unwrap();
        }
        Ok(())
    }).unwrap();
    assert!(!layout.exists());
    assert!(!custom_instrument.exists());
    assert!(root.join("configuration.json").is_file());
    assert!(!root.join("configuration-state.json").exists());
    assert!(!root.join(".bundled-defaults.json").exists());
    assert!(recovery.join("Games/Custom/Instruments/custom.json").is_file());
    assert_eq!(fs::read_to_string(root.join("settings.db")).unwrap(), "keep");
    assert!(manager.issues.is_empty(), "{:?}", manager.issues);
    assert!(!manager.games.is_empty());
    assert!(!manager.layouts.is_empty());
    fn assert_defaults(dir: &Dir, root: &Path) {
        for file in dir.files() {
            assert_eq!(fs::read(root.join(file.path())).unwrap(), file.contents());
        }
        for child in dir.dirs() { assert_defaults(child, root); }
    }
    assert_defaults(&DEFAULTS_DIR, &root);
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn deletions_are_applied_even_when_an_unrelated_edit_is_malformed() {
    let root = unique_temp_dir("amp_config_deletion");
    let games_dir = root.join("Games");
    let layouts_dir = root.join("KeyboardLayouts");
    let instruments = games_dir.join("NTE/Instruments");
    fs::create_dir_all(&instruments).unwrap();
    fs::create_dir_all(&layouts_dir).unwrap();
    let game = games_dir.join("NTE/game.json");
    let guitar = instruments.join("Guitar.json");
    let piano = instruments.join("Piano.json");
    let layout = layouts_dir.join("QWERTY.json");
    fs::write(&game, r#"{"id":"NTE","displayName":"NTE"}"#).unwrap();
    fs::write(&guitar, r#"{"id":"guitar","name":"Guitar","notes":[60]}"#).unwrap();
    fs::write(&piano, r#"{"id":"piano","name":"Piano","notes":[60]}"#).unwrap();
    fs::write(&layout, r#"{"id":"qwerty","name":"QWERTY","keys":["a"]}"#).unwrap();
    let mut manager = ConfigManager { base_dir: root.clone(), games_dir, layouts_dir,
        games: Vec::new(), layouts: HashMap::new(), issues: Vec::new(), loaded: false };
    manager.reload();
    assert!(manager.issues.is_empty());
    fs::write(piano, "{").unwrap();
    fs::remove_file(guitar).unwrap();
    manager.reload();
    assert!(!manager.issues.is_empty());
    assert_eq!(manager.games[0].instruments.len(), 1);
    assert_eq!(manager.games[0].instruments[0].id, "piano");
    fs::remove_file(layout).unwrap();
    manager.reload();
    assert!(manager.layouts.is_empty());
    fs::remove_file(game).unwrap();
    manager.reload();
    assert!(manager.games.is_empty());
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn reload_rejects_invalid_edits_and_recovers_after_fixes_or_removals() {
    let root = unique_temp_dir("amp_config_manager");
    let games_dir = root.join("Games");
    let layouts_dir = root.join("KeyboardLayouts");
    let instruments = games_dir.join("NTE/Instruments");
    fs::create_dir_all(&instruments).unwrap();
    fs::create_dir_all(&layouts_dir).unwrap();
    let game = games_dir.join("NTE/game.json");
    let guitar = instruments.join("Guitar.json");
    fs::write(&game, r#"{"id":"NTE","displayName":"NTE"}"#).unwrap();
    let valid = r#"{"id":"guitar","name":"Guitar","notes":[60]}"#;
    fs::write(&guitar, valid).unwrap();
    let mut manager = ConfigManager { base_dir: root.clone(), games_dir, layouts_dir,
        games: Vec::new(), layouts: HashMap::new(), issues: Vec::new(), loaded: false };
    manager.reload();
    assert!(manager.issues.is_empty());
    assert_eq!(manager.games[0].instruments[0].notes, [60]);
    fs::write(&guitar, "{").unwrap();
    manager.reload();
    assert!(manager.issues[0].message.contains("Malformed JSON"));
    assert_eq!(manager.games[0].instruments[0].notes, [60]);
    fs::write(&guitar, valid.replace("60", "72")).unwrap();
    let duplicate = instruments.join("Copy.json");
    fs::write(&duplicate, valid).unwrap();
    manager.reload();
    assert!(manager.issues.iter().any(|i| i.message.contains("Duplicate instrument ID")));
    assert_eq!(manager.games[0].instruments[0].notes, [60]);
    fs::remove_file(duplicate).unwrap();
    manager.reload();
    assert!(manager.issues.is_empty());
    assert_eq!(manager.games[0].instruments[0].notes, [72]);
    fs::remove_file(guitar).unwrap();
    manager.reload();
    assert!(manager.games[0].instruments.is_empty());
    fs::remove_file(game).unwrap();
    manager.reload();
    assert!(manager.games.is_empty());
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn sanitize_telemetry_target_canonicalizes_bundled_and_buckets_custom() {
    assert_eq!(
        sanitize_telemetry_target("genshin impact", Some("WINDSONG-LYRE")),
        ("Genshin Impact".to_string(), "windsong-lyre".to_string())
    );
    assert_eq!(
        sanitize_telemetry_target("BPSR", Some("My Custom Piano")),
        ("BPSR".to_string(), "custom".to_string())
    );
    assert_eq!(
        sanitize_telemetry_target("Genshin Impact", None),
        ("Genshin Impact".to_string(), "unknown".to_string())
    );
    assert_eq!(
        sanitize_telemetry_target("My Custom Game", Some("windsong-lyre")),
        ("custom".to_string(), "custom".to_string())
    );
}
