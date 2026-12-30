use super::*;
use std::time::Duration;

#[test]
fn clear_data_recycles_the_whole_app_cache_and_leaves_the_live_webview_to_the_browser() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let kept = [
        "MIDIs/song.mid", "MIDIs/second.mid", "Models/Default/model.gguf", "Album Art/cover.jpg",
        "SoundFonts/custom.sf2", "EBWebView/Default/Preferences", "logs/app.log", "Legacy/old.db",
        "AutoMidiPlayer.db", "settings.json", "telemetry.json", "legacy-migration.json",
    ];
    let cleared = [
        "cache/discover/preview.mid", "cache/.discover-last-clean", "cache/media-controls-icon.png",
        "cache/update/installer.exe", "cache/other/nested.bin", "configuration.json",
        "configuration-state.json", ".bundled-defaults.json", "ConfigBackups/review/KeyboardLayouts/old.json",
    ];
    for path in kept.into_iter().chain(cleared) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, b"kept").unwrap();
    }
    clear_data_files_with(root, |paths| {
        assert_eq!(paths, [root.join("cache"),
            root.join("configuration.json"), root.join("configuration-state.json"), root.join(".bundled-defaults.json"), root.join("ConfigBackups")]);
        for path in paths {
            if path.is_dir() { fs::remove_dir_all(path).unwrap(); }
            else { fs::remove_file(path).unwrap(); }
        }
        Ok(())
    }).unwrap();
    assert!(!root.join("cache").exists());
    for path in cleared {
        assert!(!root.join(path).exists(), "{path}");
    }
    for path in kept {
        assert_eq!(fs::read(root.join(path)).unwrap(), b"kept");
    }
    clear_data_files_with(root, |_| panic!("nothing to recycle a second time")).unwrap();
}

#[test]
fn clear_data_reports_cache_failures_and_refuses_a_file_in_place_of_the_cache_directory() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let cache = root.join("cache");
    fs::create_dir(&cache).unwrap();
    assert_eq!(clear_data_files_with(root, |_| Err("cache locked".into())).unwrap_err(), "cache locked");
    fs::remove_dir(&cache).unwrap();
    fs::write(&cache, b"unrelated").unwrap();
    assert!(clear_data_files_with(root, |_| panic!("invalid cache was recycled")).is_err());
    assert_eq!(fs::read(cache).unwrap(), b"unrelated");
}

#[test]
fn categories_are_disjoint_and_missing_root_is_empty() {
    let root = std::env::temp_dir().join(format!(
        "amp-storage-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    assert_eq!(measure(&root).unwrap().total_bytes, 0);
    fs::create_dir_all(root.join("MIDIs")).unwrap();
    fs::create_dir_all(root.join("cache/discover/MidiShow")).unwrap();
    fs::create_dir_all(root.join("Models/Default")).unwrap();
    fs::write(root.join("Models/Default/manifest.json"), [0; 13]).unwrap();
    fs::write(root.join("Models/custom.gguf"), [0; 21]).unwrap();
    fs::create_dir_all(root.join("cache/update")).unwrap();
    fs::create_dir_all(root.join("EBWebView/Default/Cache")).unwrap();
    fs::write(root.join("AutoMidiPlayer.db"), [0; 11]).unwrap();
    fs::write(root.join("MIDIs/saved.mid"), [0; 23]).unwrap();
    fs::write(root.join("cache/discover/MidiShow/preview.mid"), [0; 37]).unwrap();
    fs::write(root.join("cache/update/installer.exe"), [0; 5]).unwrap();
    fs::write(root.join("EBWebView/Default/Cache/data"), [0; 42]).unwrap();
    fs::write(root.join("EBWebView/Default/Preferences"), [0; 3]).unwrap();
    let usage = measure(&root).unwrap();
    assert_eq!(
        (
            usage.app_data_bytes,
            usage.web_view_cache_bytes,
            usage.online_midi_bytes,
            usage.discover_cache_bytes,
            usage.models_bytes,
            usage.total_bytes
        ),
        (19, 42, 23, 37, 34, 155)
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn removes_legacy_ebwebview_backups() {
    let root = std::env::temp_dir().join(format!(
        "amp-legacy-ebwebview-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(root.join("EBWebView.legacy.bak")).unwrap();
    fs::create_dir_all(root.join("EBWebView.legacy.1.bak")).unwrap();
    fs::create_dir_all(root.join("EBWebView")).unwrap();
    fs::write(root.join("EBWebView.legacy.bak/file"), [0; 10]).unwrap();
    delete_legacy_ebwebview_backups(&root);
    assert!(!root.join("EBWebView.legacy.bak").exists());
    assert!(!root.join("EBWebView.legacy.1.bak").exists());
    assert!(root.join("EBWebView").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn limit_evicts_oldest_first_and_never_disables_size_limit() {
    let make_files = || {
        vec![
            StoredFile {
                path: "new".into(),
                bytes: 40,
                accessed: UNIX_EPOCH + Duration::from_secs(2),
            },
            StoredFile {
                path: "old".into(),
                bytes: 30,
                accessed: UNIX_EPOCH,
            },
        ]
    };
    assert_eq!(
        cleanup_candidates(make_files(), false, 50),
        vec![PathBuf::from("old")]
    );
    assert!(cleanup_candidates(make_files(), false, 70).is_empty());
    assert!(cleanup_candidates(make_files(), false, 0).is_empty());
    assert_eq!(cleanup_candidates(make_files(), true, 0).len(), 2);
}
#[test]
fn cleanup_policy_preserves_saved_files_and_only_advances_marker_on_success() {
    let root = std::env::temp_dir().join(format!(
        "amp-clean-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(root.join("cache/discover/MidiShow")).unwrap();
    fs::create_dir_all(root.join("Models/Default")).unwrap();
    fs::write(root.join("Models/Default/manifest.json"), [0; 13]).unwrap();
    fs::write(root.join("Models/custom.gguf"), [0; 21]).unwrap();
    fs::create_dir_all(root.join("cache/update")).unwrap();
    fs::create_dir_all(root.join("MIDIs")).unwrap();
    let cached = root.join("cache/discover/MidiShow/preview.mid");
    let marker = root.join("cache/.discover-last-clean");
    fs::write(&cached, [0; 37]).unwrap();
    fs::write(root.join("AutoMidiPlayer.db"), [0; 11]).unwrap();
    fs::write(root.join("MIDIs/saved.mid"), [0; 23]).unwrap();
    fs::write(root.join("cache/update/installer.exe"), [0; 5]).unwrap();
    let settings = serde_json::json!({ "cacheAutoClean": "daily", "cacheMaxSizeMb": 500 });
    clean_with(&root, &settings, false, |_| {
        panic!("First run starts the interval")
    })
    .unwrap();
    fs::write(&marker, "0").unwrap();
    let never = serde_json::json!({ "cacheAutoClean": "never", "cacheMaxSizeMb": 500 });
    clean_with(&root, &never, false, |_| {
        panic!("Never must disable scheduled cleanup")
    })
    .unwrap();
    assert!(clean_with(&root, &settings, false, |_| Err("Locked cache".into())).is_err());
    assert_eq!(fs::read_to_string(&marker).unwrap(), "0");
    let removed = clean_with(&root, &settings, false, |paths| {
        assert_eq!(paths, std::slice::from_ref(&cached));
        for path in paths {
            fs::remove_file(path).unwrap();
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(removed, 37);
    assert!(!cached.exists());
    assert_eq!(measure(&root).unwrap().online_midi_bytes, 23);
    assert_eq!(measure(&root).unwrap().models_bytes, 34);
    assert!(root.join("AutoMidiPlayer.db").exists());
    assert!(root.join("cache/update/installer.exe").exists());
    assert_ne!(fs::read_to_string(marker).unwrap(), "0");
    fs::remove_dir_all(root).unwrap();
}
