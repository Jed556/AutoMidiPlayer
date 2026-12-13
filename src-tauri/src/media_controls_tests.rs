use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "amp-media-controls-{label}-{}-{nanos}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(*byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

#[test]
fn passive_media_status_retains_initialization_failure() {
    assert_eq!(status().state, ServiceState::NotChecked);
    assert!(!INITIALIZED.with(|value| *value.borrow()));
    assert!(SESSION.with(|value| value.borrow().is_none()));
    record_status(ServiceStatus::with_detail(ServiceState::Unavailable, "Media service unavailable"));
    shutdown();
    assert_eq!(status().state, ServiceState::Unavailable);
    assert_eq!(status().detail.as_deref(), Some("Media service unavailable"));
    assert!(!INITIALIZED.with(|value| *value.borrow()));
    record_status(ServiceStatus::default());
}

#[test]
fn ensure_fallback_icon_materializes_refreshes_and_rejects_directories() {
    let temp = TempDir::new("icon");
    let icon_path = ensure_fallback_icon_at(temp.path()).unwrap();
    assert_eq!(icon_path, temp.path().join("cache").join(FALLBACK_ICON_FILE_NAME));
    let bytes = fs::read(&icon_path).unwrap();
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(bytes, APP_ICON_PNG);

    // Idempotent when contents already match.
    assert_eq!(ensure_fallback_icon_at(temp.path()).unwrap(), icon_path);

    // Refreshes both mismatched-length and same-length corrupted files.
    fs::write(&icon_path, b"stale").unwrap();
    assert_eq!(ensure_fallback_icon_at(temp.path()).unwrap(), icon_path);
    assert_eq!(fs::read(&icon_path).unwrap(), APP_ICON_PNG);

    let mut same_len_corrupt = APP_ICON_PNG.to_vec();
    same_len_corrupt[0] ^= 0xFF;
    fs::write(&icon_path, &same_len_corrupt).unwrap();
    assert_eq!(ensure_fallback_icon_at(temp.path()).unwrap(), icon_path);
    assert_eq!(fs::read(&icon_path).unwrap(), APP_ICON_PNG);

    // Rejects a directory colliding with the target icon path.
    fs::remove_file(&icon_path).unwrap();
    fs::create_dir(&icon_path).unwrap();
    assert!(ensure_fallback_icon_at(temp.path()).is_err());
}

#[test]
fn normalize_windows_path_handles_slashes_unc_and_spaces() {
    assert_eq!(
        normalize_windows_path("C:/Users/Jane Smith/cache/media-controls-icon.png"),
        r"C:\Users\Jane Smith\cache\media-controls-icon.png"
    );
    assert_eq!(
        normalize_windows_path(r"\\?\C:\Users\Jane Smith\icon.png"),
        r"C:\Users\Jane Smith\icon.png"
    );
    assert_eq!(
        normalize_windows_path(r"\\?\UNC\server\share\icon.png"),
        r"\\server\share\icon.png"
    );
    #[cfg(windows)]
    assert_eq!(
        file_cover_url(Path::new(r"C:\Users\Jane Smith\my icon.png")).as_deref(),
        Some(r"file://C:\Users\Jane Smith\my icon.png")
    );
}

#[test]
fn resolve_custom_cover_url_handles_missing_remote_and_local_sources() {
    let temp = TempDir::new("cover");
    let missing = temp.path().join("missing cover.png");
    let missing_str = missing.to_str().unwrap();

    for rejected in [
        None,
        Some(""),
        Some("   "),
        Some("data:image/png;base64,AAAA"),
        Some("blob:https://example.test/123"),
        Some("relative/cover.png"),
        Some("http://asset.localhost/nonexistent/cover.png"),
        Some("asset://localhost/nonexistent/cover.png"),
        Some(missing_str),
    ] {
        assert_eq!(resolve_custom_cover_url(rejected), None, "{rejected:?}");
    }

    assert_eq!(
        resolve_custom_cover_url(Some(" https://example.com/album/cover.png ")).as_deref(),
        Some("https://example.com/album/cover.png")
    );

    let local_cover = temp.path().join("cover art.png");
    fs::write(&local_cover, APP_ICON_PNG).unwrap();
    let expected = file_cover_url(&local_cover).unwrap();
    let local_path_str = local_cover.to_str().unwrap();
    let encoded_path = encode_uri_component(local_path_str);
    let file_uri = Url::from_file_path(&local_cover).unwrap().to_string();

    assert_eq!(resolve_custom_cover_url(Some(local_path_str)).as_deref(), Some(expected.as_str()));
    assert_eq!(resolve_custom_cover_url(Some(&file_uri)).as_deref(), Some(expected.as_str()));
    assert_eq!(
        resolve_custom_cover_url(Some(&format!("http://asset.localhost/{encoded_path}"))).as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(
        resolve_custom_cover_url(Some(&format!("asset://localhost/{encoded_path}"))).as_deref(),
        Some(expected.as_str())
    );
}

#[test]
fn publish_cover_with_fallback_orders_custom_icon_fallback_and_none() {
    let mut attempts = Vec::new();
    publish_cover_with_fallback(
        None,
        || Some("file://app-icon.png".into()),
        |cover| {
            attempts.push(cover.map(str::to_string));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(attempts, vec![Some("file://app-icon.png".into())]);

    let mut attempts = Vec::new();
    publish_cover_with_fallback(
        Some("https://example.test/cover.png"),
        || panic!("fallback should not be materialized when custom cover succeeds"),
        |cover| {
            attempts.push(cover.map(str::to_string));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(attempts, vec![Some("https://example.test/cover.png".into())]);

    let mut attempts = Vec::new();
    publish_cover_with_fallback(
        Some("https://example.test/broken.png"),
        || Some("file://app-icon.png".into()),
        |cover| {
            attempts.push(cover.map(str::to_string));
            if cover == Some("https://example.test/broken.png") {
                Err("custom failed".into())
            } else {
                Ok(())
            }
        },
    )
    .unwrap();
    assert_eq!(
        attempts,
        vec![
            Some("https://example.test/broken.png".into()),
            Some("file://app-icon.png".into()),
        ]
    );

    let mut attempts = Vec::new();
    publish_cover_with_fallback(
        Some("https://example.test/broken.png"),
        || Some("file://app-icon.png".into()),
        |cover| {
            attempts.push(cover.map(str::to_string));
            if cover.is_some() {
                Err("thumbnail failed".into())
            } else {
                Ok(())
            }
        },
    )
    .unwrap();
    assert_eq!(
        attempts,
        vec![
            Some("https://example.test/broken.png".into()),
            Some("file://app-icon.png".into()),
            None,
        ]
    );

    let err = publish_cover_with_fallback(None, || None, |_| Err("metadata failed".into()))
        .unwrap_err();
    assert_eq!(err, "metadata failed");
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "requires an interactive Windows desktop with SMTC available"]
fn windows_native_session_smoke() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow};
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let title: Vec<u16> = "AMP media controls test\0".encode_utf16().collect();
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!hwnd.is_null(), "Could not create an invisible test window");
    struct WindowGuard(windows_sys::Win32::Foundation::HWND);
    impl Drop for WindowGuard {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    let window = WindowGuard(hwnd);
    let temp = TempDir::new("smtc-smoke");
    let icon_path = ensure_fallback_icon_at(temp.path()).expect("Materialize fallback icon");
    let cover_url = file_cover_url(&icon_path).expect("Format fallback icon URL");
    let mut controls = MediaControls::new(PlatformConfig {
        dbus_name: "AutoMidiPlayerTest",
        display_name: "AMP media controls test",
        hwnd: Some(window.0),
    })
    .expect("Create Windows SMTC session");
    controls
        .attach(|_| {})
        .expect("Attach native media buttons");
    controls
        .set_metadata(MediaMetadata {
            title: Some("Native media controls smoke test"),
            duration: Some(Duration::from_secs(60)),
            cover_url: Some(&cover_url),
            ..MediaMetadata::default()
        })
        .expect("Publish native metadata with app icon");
    controls
        .set_playback(MediaPlayback::Paused {
            progress: Some(MediaPosition(Duration::from_secs(10))),
        })
        .expect("Publish native playback state");
    controls.detach().expect("Detach native media buttons");
}

#[test]
fn native_commands_preserve_explicit_play_and_pause() {
    for (event, action) in [
        (MediaControlEvent::Play, Action::Play),
        (MediaControlEvent::Pause, Action::Pause),
        (MediaControlEvent::Toggle, Action::Toggle),
        (MediaControlEvent::Stop, Action::Stop),
        (MediaControlEvent::Next, Action::Next),
        (MediaControlEvent::Previous, Action::Previous),
    ] {
        assert_eq!(action_for(event), Some(action));
    }
}

#[test]
fn native_seek_units_and_payload_match_the_renderer() {
    let action = action_for(MediaControlEvent::SeekBy(
        SeekDirection::Backward,
        Duration::from_millis(1250),
    ))
    .unwrap();
    assert_eq!(
        serde_json::to_value(action).unwrap(),
        serde_json::json!({ "action": "seekBy", "seconds": -1.25 })
    );
    assert_eq!(
        action_for(MediaControlEvent::SetPosition(MediaPosition(
            Duration::from_secs(42)
        ))),
        Some(Action::Seek { seconds: 42.0 })
    );
    assert_eq!(action_for(MediaControlEvent::SetVolume(f64::NAN)), None);
    assert_eq!(
        action_for(MediaControlEvent::OpenUri("file:///untrusted.mid".into())),
        None
    );
}
