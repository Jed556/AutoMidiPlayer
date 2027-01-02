use super::*;

fn open_preview(path: &Path, font: &Path) -> MidiPreview {
    let bank = amp_core::SoundFont::new(&mut fs::File::open(font).unwrap()).unwrap();
    MidiPreview::new(
        &fs::read(path).unwrap(),
        vec![std::sync::Arc::new(bank)],
        true,
    )
    .unwrap()
}
fn fixture_source() -> Source {
    serde_json::from_value(json!({
        "id": "fixture", "name": "Fixture MIDI", "protocolVersion": 1,
        "origin": "https://source.example", "mediaOrigins": ["https://media.example"],
        "sharedMidi": true, "endpoints": {"browse": "/browse", "preview": "/preview?id={id}", "download": "/download?id={id}"}
    })).unwrap()
}

#[test]
fn preset_ids_require_an_enabled_installation_and_a_directory_entry() {
    let directory = [fixture_source()];
    assert!(enabled_sources(&directory, &json!({})).is_empty());
    let settings = |enabled| json!({"midiSources":[{"id":"fixture","enabled":enabled},{"id":"unreviewed","enabled":true}]});
    assert!(enabled_sources(&directory, &settings(false)).is_empty());
    assert_eq!(
        enabled_sources(&directory, &settings(true))[0].id,
        "fixture"
    );
    assert!(enabled_sources(&[], &settings(true)).is_empty());
}

#[test]
fn custom_installations_keep_their_identity_and_trust_after_reload() {
    let mut preset = fixture_source();
    preset.verified = true;
    let directory = [preset];
    let snapshot = |url: &str| {
        json!({
            "manifestUrl": url,
            "manifest": { "protocolVersion": 1, "id": "fixture", "name": "Independent catalog",
                "endpoints": { "browse": "/api/browse" }, "verified": true }
        })
    };
    let snapshot_a = snapshot("https://a.example/manifest.json");
    let snapshot_b = snapshot("https://b.example/manifest.json");
    let custom_id = |value: &Value| {
        serde_json::from_value::<CustomSource>(value.clone())
            .unwrap()
            .descriptor()
            .unwrap()
            .id
    };
    let a = custom_id(&snapshot_a);
    let b = custom_id(&snapshot_b);
    assert_ne!(a, b);
    let settings = json!({"midiSources":[
        {"id": a, "enabled":true, "custom": snapshot_a, "verified":true},
        {"id":"fixture", "enabled":true},
        {"id": b, "enabled":false, "custom":snapshot_b},
        {"id":"fixture", "enabled":true, "custom":snapshot_a}
    ]});
    let active = enabled_sources(&directory, &settings);
    assert_eq!(active.len(), 2);
    assert_eq!(active[0].id, a);
    assert!(!active[0].verified);
    assert!(active[1].verified);
    assert_eq!(
        endpoint(&active[0], &active[0].endpoints, "browse", "").unwrap().as_str(),
        "https://a.example/api/browse"
    );
}

#[test]
fn custom_manifest_and_endpoint_validation() {
    assert_eq!(
        custom::manifest_url("https://host.example")
            .unwrap()
            .as_str(),
        "https://host.example/manifest.json"
    );
    for url in [
        "http://host.example",
        "https://user@host.example",
        "https://127.0.0.1/m",
        "https://[::1]/m",
    ] {
        assert!(custom::manifest_url(url).is_err());
    }
    for (version, browse) in [(1, "//other.example/browse"), (1, "")] {
        let custom: CustomSource = serde_json::from_value(json!({"manifestUrl":"https://host.example/addon.json",
            "manifest":{"protocolVersion":version,"id":"source","name":"Source","endpoints":{"browse":browse}}})).unwrap();
        assert!(custom.descriptor().is_err());
    }
}

#[test]
fn reviewed_origins_only() {
    let s = &fixture_source();
    for path in [
        "//other.test/file",
        "http://media.example/file",
        "https://user@media.example/file",
    ] {
        assert!(locked_url(&s.origin, path, &s.media_origins).is_err());
    }
    assert_eq!(
        endpoint(s, &s.endpoints, "preview", "a #1.mid").unwrap().query(),
        Some("id=a%20%231.mid")
    );
}
#[test]
fn official_sources_follow_same_origin_routes_and_ignore_unrelated_additions() {
    let s = &fixture_source();
    let mut manifest = serde_json::to_value(s).unwrap();
    manifest["endpoints"]["health"] = json!("/api/health");
    manifest["endpoints"]["admin"] = json!("/admin");
    manifest["endpoints"]["preview"] = json!("https://source.example:443/v2/play/{id}");
    manifest["endpoints"]["search"] = json!("/new-search");
    manifest["icon"] = json!("/updated-icon.png");
    let paths = published_manifest(s, &manifest).unwrap().paths;
    assert_eq!(
        endpoint(s, &paths, "preview", "Song #4").unwrap().as_str(),
        "https://source.example/v2/play/Song%20%234"
    );
    assert!(paths.contains_key("search"));
    assert_eq!(paths["health"], "/api/health");
    assert!(!paths.contains_key("admin"));

    for invalid in [
        "http://source.example/preview",
        "//elsewhere.example/preview",
        "https://source.example:8443/preview",
        "https://user@source.example/preview",
        "/browse#fragment",
    ] {
        manifest["endpoints"]["preview"] = json!(invalid);
        manifest["endpoints"]["health"] = json!(invalid);
        let paths = published_manifest(s, &manifest).unwrap().paths;
        assert!(!paths.contains_key("health"));
        assert!(endpoint(s, &paths, "preview", "test").is_err());
        assert!(endpoint(s, &paths, "browse", "").is_ok());
    }
    manifest["id"] = json!("different");
    assert!(published_manifest(s, &manifest).is_err());
}

#[test]
fn disconnected_sources_only_expose_public_health_on_their_own_origin() {
    let origin = "https://health.example";
    let mut document = json!({
        "id": "independent", "name": "Independent", "protocolVersion": 1,
        "endpoints": {"browse": "/browse", "health": "/metrics/live?full=1"}
    });
    let install = CustomSource {
        manifest_url: format!("{origin}/addon.json"),
        manifest: custom::Manifest::parse(&document, origin).unwrap(),
    };
    let id = install.descriptor().unwrap().id;
    let settings = json!({"midiSources":[{"id": id, "enabled":false, "custom":install}]});
    assert!(enabled_sources(&[], &settings).is_empty());
    let source = installed_or_directory_source_from(&[], &settings, &id).unwrap();
    let paths = source.known_endpoints();
    assert_eq!(
        endpoint(&source, &paths, "health", "").unwrap().as_str(),
        "https://health.example/metrics/live?full=1"
    );

    // Previously saved custom sources omitted health. Only learn that route on refresh.
    let mut older = source.clone();
    older.endpoints.remove("health");
    document["endpoints"]["browse"] = json!("/new-catalog");
    let refreshed = published_manifest(&older, &document).unwrap();
    assert!(older.connection_check(&refreshed).has_health);
    assert_eq!(refreshed.paths["health"], "/metrics/live?full=1");
    assert_eq!(refreshed.paths["browse"], "/browse");
    document["endpoints"]["health"] = json!("//unapproved.example/health");
    assert!(!published_manifest(&older, &document).unwrap().paths.contains_key("health"));
}

#[test]
fn catalog_and_manifest_failures_are_isolated_and_clear_on_recovery() {
    use reqwest::StatusCode;
    let source = fixture_source();
    let check = || source.connection_check(&source.installed_access()).server_error;
    source.clone().record_status(StatusCode::BAD_GATEWAY, EndpointKind::Api);
    source.record_status(StatusCode::OK, EndpointKind::Manifest);
    assert_eq!(check(), Some(502));
    source.record_status(StatusCode::SERVICE_UNAVAILABLE, EndpointKind::Manifest);
    assert_eq!(check(), Some(503));
    source.record_status(StatusCode::OK, EndpointKind::Api);
    assert_eq!(check(), Some(503));
    source.record_status(StatusCode::OK, EndpointKind::Manifest);
    assert_eq!(check(), None);
    source.record_status(StatusCode::NOT_FOUND, EndpointKind::Api);
    assert_eq!(check(), None);
}

#[test]
fn health_returns_error_bodies_and_bounds_the_response_even_on_failure() {
    let read = |code: u16, body: String| {
        let response = tauri::http::Response::builder().status(code).body(body).unwrap();
        tauri::async_runtime::block_on(health::read_health(response.into(), Instant::now()))
    };
    let error = read(503, r#"{"error":"temporarily unavailable"}"#.into()).unwrap();
    assert_eq!(error.http_status, 503);
    assert_eq!(error.body["error"], "temporarily unavailable");
    assert_eq!(read(502, "Bad gateway".into()).unwrap().body, "Bad gateway");
    let huge = "x".repeat(128 * 1024 + 1);
    assert!(read(200, huge.clone()).is_err());
    assert_eq!(read(500, huge).unwrap().http_status, 500);
}

#[test]
fn compatibility_warnings_keep_public_routes_and_protect_credentials() {
    let mut s = fixture_source();
    s.auth =
        serde_json::from_value(json!({"cookieName":"__Host-app","status":"/account"})).unwrap();
    let mut manifest = json!({
        "id":s.id, "protocolVersion":1, "templateVersion":"0.3.2", "auth":s.auth,
        "endpoints":{"browse":"/v2/browse","preview":"/play/{id}","health":"/api/health"}
    });
    let access = published_manifest(&s, &manifest).unwrap();
    assert_eq!(access.warning, None);
    assert!(access.use_credentials);

    for (template, protocol, min, warning, credentials) in [
        (json!("0.3.99"), 1, Value::Null, None, true),
        (json!("0.4.0"), 1, Value::Null, None, true),
        (
            Value::Null,
            1,
            Value::Null,
            Some(SourceWarning::OutdatedAddon),
            true,
        ),
        (
            json!("0.2.9"),
            1,
            Value::Null,
            Some(SourceWarning::OutdatedAddon),
            true,
        ),
        (
            json!("0.3.2"),
            0,
            Value::Null,
            Some(SourceWarning::OutdatedAddon),
            false,
        ),
        (
            json!("0.3.2"),
            2,
            Value::Null,
            Some(SourceWarning::OutdatedApp),
            false,
        ),
        (
            json!("0.3.2"),
            1,
            json!("invalid"),
            Some(SourceWarning::OutdatedAddon),
            false,
        ),
        (
            Value::Null,
            1,
            json!("999.0.0"),
            Some(SourceWarning::OutdatedApp),
            false,
        ),
    ] {
        manifest["templateVersion"] = template;
        manifest["protocolVersion"] = json!(protocol);
        manifest["minAppVersion"] = min;
        let access = published_manifest(&s, &manifest).unwrap();
        assert_eq!(access.warning, warning);
        assert_eq!(access.use_credentials, credentials);
        assert_eq!(
            endpoint(&s, &access.paths, "preview", "1").unwrap().path(),
            "/play/1"
        );
    }
    manifest["minAppVersion"] = Value::Null;
    manifest["templateVersion"] = json!("0.3.2");
    manifest["auth"]["status"] = json!("/new-account");
    let changed = published_manifest(&s, &manifest).unwrap();
    assert_eq!(changed.warning, Some(SourceWarning::OutdatedApp));
    assert!(!changed.use_credentials);
    assert!(changed.paths.contains_key("browse"));
}

#[test]
fn custom_sources_can_use_public_paths_with_a_future_account_format() {
    let document = json!({
        "id":"addon","name":"Future Catalog","protocolVersion":2,"templateVersion":"0.3.2",
        "endpoints":{"browse":"/browse","preview":"/preview/{id}","newFeature":{"format":2}},
        "auth":{"method":"future"}
    });
    let manifest = custom::Manifest::parse(&document, "https://source.example").unwrap();
    let install = CustomSource {
        manifest_url: "https://source.example/manifest.json".into(),
        manifest,
    };
    let restored: CustomSource =
        serde_json::from_value(serde_json::to_value(install).unwrap()).unwrap();
    let source = restored.descriptor().unwrap();
    let access = source.installed_access();
    assert_eq!(access.warning, Some(SourceWarning::OutdatedApp));
    assert!(!access.use_credentials && source.auth.is_none());
    assert!(endpoint(&source, &access.paths, "preview", "song").is_ok());
}

#[test]
fn installed_custom_accounts_honor_the_latest_version_and_sign_in_contract() {
    let origin = "https://independent.example";
    let mut document = json!({
        "id": "independent", "name": "Independent", "protocolVersion": 1,
        "templateVersion": "0.3.2",
        "auth": {"cookieName": "__Host-app", "status": "/account"},
        "endpoints": {"browse": "/browse", "preview": "/preview/{id}"}
    });
    let install = CustomSource {
        manifest_url: format!("{origin}/catalog/manifest.json"),
        manifest: custom::Manifest::parse(&document, origin).unwrap(),
    };
    let source = install.descriptor().unwrap();
    assert_eq!(
        source.manifest_url().unwrap().as_str(),
        install.manifest_url
    );
    document["auth"]["authorize"] = Value::Null;
    assert!(
        published_manifest(&source, &document)
            .unwrap()
            .use_credentials
    );

    document["minAppVersion"] = json!("999.0.0");
    document["endpoints"]["preview"] = json!("/new/{id}");
    let access = published_manifest(&source, &document).unwrap();
    assert_eq!(access.warning, Some(SourceWarning::OutdatedApp));
    assert!(!access.use_credentials);
    assert_eq!(access.paths["preview"], "/preview/{id}");
    tauri::async_runtime::block_on(async {
        *source.published.lock().await = Some(PublishedManifest {
            access,
            fetched_at: Instant::now(),
        });
        let reopened = install
            .descriptor()
            .unwrap()
            .current_manifest(false)
            .await
            .unwrap();
        assert!(!reopened.use_credentials);
        assert_eq!(reopened.warning, Some(SourceWarning::OutdatedApp));
    });

    document["minAppVersion"] = Value::Null;
    document["auth"]["status"] = json!("/another-account");
    assert!(
        !published_manifest(&source, &document)
            .unwrap()
            .use_credentials
    );
    document["id"] = json!("another-source");
    assert!(published_manifest(&source, &document).is_err());
}

#[test]
fn image_validation_caching_and_source_lookup() {
    assert_eq!(image_extension(b"\x89PNG\r\n\x1a\nxxxx"), Some("png"));
    assert_eq!(image_extension(b"\xff\xd8\xff\xe0"), Some("jpg"));
    assert_eq!(image_extension(b"RIFF\x00\x00\x00\x00WEBP"), Some("webp"));
    assert_eq!(image_extension(b"GIF89a"), Some("gif"));
    assert_eq!(image_extension(b"\x00\x00\x01\x00"), Some("ico"));
    assert_eq!(image_extension(b"<svg></svg>"), None);

    let mut verified = fixture_source();
    verified.verified = true;
    assert_eq!(
        resolve_image_url(&verified, "/icon.webp").unwrap().as_str(),
        "https://source.example/icon.webp"
    );
    assert_eq!(
        resolve_image_url(&verified, "https://media.example/art.png")
            .unwrap()
            .as_str(),
        "https://media.example/art.png"
    );
    assert!(resolve_image_url(&verified, "https://unapproved.example/a.png").is_err());
    assert!(resolve_image_url(&verified, "http://source.example/a.png").is_err());

    let custom: CustomSource = serde_json::from_value(json!({
        "manifestUrl": "https://host.example/manifest.json",
        "manifest": {
            "protocolVersion": 1, "id": "src", "name": "Src", "icon": "/icon.png",
            "endpoints": { "browse": "/api/browse" }
        }
    }))
    .unwrap();
    let custom_src = custom.descriptor().unwrap();
    assert_eq!(custom_src.icon.as_deref(), Some("/icon.png"));

    let bad_icon: CustomSource = serde_json::from_value(json!({
        "manifestUrl": "https://host.example/manifest.json",
        "manifest": {
            "protocolVersion": 1, "id": "src", "name": "Src", "icon": "http://host.example/icon.png",
            "endpoints": { "browse": "/api/browse" }
        }
    }))
    .unwrap();
    assert!(bad_icon.descriptor().is_err());

    let settings = json!({
        "midiSources": [
            { "id": "fixture", "enabled": false },
            { "id": custom_src.id, "enabled": false, "custom": serde_json::to_value(&custom).unwrap() }
        ]
    });
    assert_eq!(
        installed_or_directory_source_from(&[verified.clone()], &settings, "fixture")
            .unwrap()
            .id,
        "fixture"
    );
    assert_eq!(
        installed_or_directory_source_from(&[verified.clone()], &settings, &custom_src.id)
            .unwrap()
            .icon
            .as_deref(),
        Some("/icon.png")
    );

    let temp = tempfile::tempdir().unwrap();
    let target = resolve_image_url(&verified, "/icon.webp").unwrap();
    let cached_path = temp
        .path()
        .join("cache/discover/fixture/images")
        .join(format!("{}.webp", digest(target.as_str())));
    write_atomic(&cached_path, b"RIFF\x00\x00\x00\x00WEBP").unwrap();
    let hit = tauri::async_runtime::block_on(cache_image(temp.path(), &verified, "/icon.webp"))
        .unwrap();
    assert_eq!(hit, cached_path);
}

#[test]
fn matching_uses_priority_per_field_without_confusing_metadata_with_download_origin() {
    use amp_core::library::provenance::Editor;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let db = amp_core::LibraryDatabase::new(Some(root.join("library.db"))).unwrap();
    let midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0c\x00\x90\x3c\x50\x60\x80\x3c\x00\x00\xff\x2f\x00";
    let path = root.join("MIDIs/File - Name.mid");
    write_atomic(&path, midi).unwrap();
    let mut songs = amp_core::import_files(&db, &[path], None).unwrap();
    let mut index = matching::Index::default();
    let high = fixture_source();
    let mut middle = high.clone();
    middle.id = "second".into();
    let mut low = high.clone();
    low.id = "third".into();
    let mut sources = [high, middle, low];
    let dir = root.join("cache/discover");
    write_atomic(&dir.join("fixture/catalog/1"), json!({"items":[
        {"id":"unverified","title":"File","artist":"Wrong","fileHash":"invalid"},
        {"id":"one","title":"First title","artist":" ","artwork":"/first.png"}
    ]}).to_string().as_bytes()).unwrap();
    write_atomic(&dir.join("fixture/midi").join(format!("{}.mid", digest("one"))), midi).unwrap();
    write_atomic(&dir.join("second/catalog/2"), json!({"items":[
        {"id":"two","title":"Second title","sha256":digest(midi).to_uppercase(),"artwork":"/second.png"}
    ]}).to_string().as_bytes()).unwrap();
    write_atomic(&dir.join("second/catalog/details"), json!({
        "id":"two","title":"Second title","details":[{"label":"Artist","value":"Second artist"}]
    }).to_string().as_bytes()).unwrap();
    write_atomic(&dir.join("third/catalog/3"), json!({"items":[
        {"id":"three","fileHash":digest(midi),"title":"Third title","artist":"Third artist","album":"Only album"}
    ]}).to_string().as_bytes()).unwrap();
    let image = |source: &str, name: &str, data: &[u8]| {
        let key = digest(format!("https://source.example/{name}.png"));
        write_atomic(&dir.join(source).join("images").join(format!("{key}.png")), data).unwrap();
    };
    let first_image = include_bytes!("../icons/32x32.png");
    let second_image = include_bytes!("../icons/64x64.png");
    image("second", "second", second_image);
    let off = json!({"fetchSongDetailsFromSources":false});
    index.sync_sources(root, &off, &db, &mut songs, &sources).unwrap();
    assert_eq!(songs[0].title.as_deref(), Some("File"));
    assert_eq!(songs[0].provenance.as_ref().unwrap().last_edited_by, Editor::Auto);
    assert!(songs[0].image_path.is_none());
    let mut page = json!({"items":[{"id":"one"},{"id":"unverified"}]});
    assert!(!index.annotate(&sources[0], &mut page));
    assert_eq!(page["items"][0]["fileHash"], digest(midi));
    assert!(page["items"][1].get("fileHash").is_none());
    index.sync_sources(root, &Value::Null, &db, &mut songs, &sources).unwrap();
    let matched = &songs[0];
    assert_eq!(matched.title.as_deref(), Some("First title"));
    assert_eq!(matched.artist.as_deref(), Some("Second artist"));
    assert_eq!(matched.album.as_deref(), Some("Only album"));
    assert_eq!(fs::read(matched.image_path.as_ref().unwrap()).unwrap(), second_image);
    let origin = matched.provenance.as_ref().unwrap();
    assert_eq!(origin.last_edited_by, Editor::Source);
    assert_eq!(origin.downloaded_from, None);
    assert!(index.art_ready("fixture", "/first.png"));
    image("fixture", "first", first_image);
    index.sync_sources(root, &Value::Null, &db, &mut songs, &sources).unwrap();
    assert_eq!(fs::read(songs[0].image_path.as_ref().unwrap()).unwrap(), first_image);
    sources.reverse();
    index.sync_sources(root, &Value::Null, &db, &mut songs, &sources).unwrap();
    assert_eq!(songs[0].title.as_deref(), Some("Third title"));
    assert_eq!(songs[0].artist.as_deref(), Some("Third artist"));
    let copied = songs[0].image_path.clone().unwrap();
    assert_eq!(fs::read(&copied).unwrap(), second_image);
    fs::remove_file(&copied).unwrap();
    songs = db.get_all_songs().unwrap();
    index.sync_sources(root, &Value::Null, &db, &mut songs, &sources).unwrap();
    assert!(songs[0].image_missing && !Path::new(&copied).exists());
    assert_eq!(songs[0].image_path.as_deref(), Some(copied.as_str()));
    db.publish_discovery_download("File - Name.mid", "fixture", "one", || Ok(())).unwrap();
    index.sync_sources(root, &off, &db, &mut songs, &sources).unwrap();
    let origin = songs[0].provenance.as_ref().unwrap();
    assert_eq!(origin.downloaded_from.as_deref(), Some("fixture"));
    assert_eq!(songs[0].title.as_deref(), Some("Third title"));
}

#[test]
fn discovery_tracks_prefer_registered_files_and_preserve_playable_track_indices() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let db = amp_core::LibraryDatabase::new(Some(root.join("library.db"))).unwrap();
    let mut s = fixture_source();
    s.shared_midi = false;
    s.endpoints.remove("preview");
    let id = "part/1";
    let cache = media_cache_path(root, &s, id).unwrap();
    let preview = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x50\x60\x80\x3c\0\0\xff\x2f\0";
    write_atomic(&cache, preview).unwrap();
    let read = || tauri::async_runtime::block_on(discovery_item_tracks(root, &db, &s, id, false))
        .unwrap().unwrap();
    assert_eq!(read()[0].index, 0);
    assert!(db.discovery_downloads(&root.join("MIDIs")).unwrap().is_empty());

    // A conductor track and two single notes in a user-selected download folder.
    let saved = root.join("music/test.mid");
    let bytes = b"MThd\0\0\0\x06\0\x01\0\x03\0\x60\
        MTrk\0\0\0\x04\0\xff\x2f\0\
        MTrk\0\0\0\x17\0\xff\x03\x04Solo\0\xc1\x28\0\x91\x3c\x50\x60\x81\x3c\0\0\xff\x2f\0\
        MTrk\0\0\0\x0c\0\x99\x24\x50\x60\x89\x24\0\0\xff\x2f\0";
    fs::create_dir(root.join("music")).unwrap();
    db.publish_discovery_download(&saved.to_string_lossy(), &s.id, id, || fs::write(&saved, bytes))
        .unwrap();
    assert_eq!(serde_json::to_value(read()).unwrap(), json!([
        {"index":1, "name":"Solo", "instrumentName":"Violin", "channel":1, "programId":40, "noteCount":1},
        {"index":2, "name":"Track 3", "instrumentName":"Standard Drum Kit", "channel":9, "programId":null, "noteCount":1}
    ]));
    assert!(db.get_all_songs().unwrap().is_empty());
    assert_eq!(fs::read(cache).unwrap(), preview);
}

#[test]
fn discovery_tracks_respect_media_availability_and_account_boundaries() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let db = amp_core::LibraryDatabase::new(Some(root.join("library.db"))).unwrap();
    let mut s = fixture_source();
    // An attempt to fetch this endpoint would fail origin validation before any request.
    s.endpoints.insert("preview".into(), "//other.example".into());
    let read = |s: &Source, id: &str, can_preview| {
        tauri::async_runtime::block_on(discovery_item_tracks(root, &db, s, id, can_preview))
    };
    assert!(read(&s, "", false).is_err());
    assert!(read(&s, &"x".repeat(513), false).is_err());
    assert!(read(&s, "missing", false).unwrap().is_none());
    let cache = media_cache_path(root, &s, "test").unwrap();
    write_atomic(&cache, b"MThd").unwrap();
    assert!(read(&s, "test", false).unwrap().is_none());
    s.endpoints.remove("preview");
    assert!(read(&s, "test", true).unwrap().is_none());
    write_atomic(&cache, b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x04\0\xff\x2f\0").unwrap();
    assert!(read(&s, "test", false).unwrap().unwrap().is_empty());
    s.auth = Some(serde_json::from_value(json!({"cookieName":"__Host-test","status":"/account"})).unwrap());
    assert!(read(&s, "test", false).unwrap().is_none());
    s.auth = None;
    s.unsupported_auth = true;
    s.endpoints.insert("preview".into(), "//other.example".into());
    assert!(read(&s, "test", true).unwrap().is_none());
}

#[test]
fn preview_track_count_matches_playable_discovery_tracks() {
    // Conductor, zero-velocity release, two notes on one track, then percussion.
    let bytes = b"MThd\0\0\0\x06\0\x01\0\x04\0\x60\
        MTrk\0\0\0\x04\0\xff\x2f\0\
        MTrk\0\0\0\x08\0\x90\x3c\0\0\xff\x2f\0\
        MTrk\0\0\0\x14\0\x90\x3c\x50\0\x90\x40\x50\x60\x80\x3c\0\0\x80\x40\0\0\xff\x2f\0\
        MTrk\0\0\0\x0c\0\x99\x24\x50\x60\x89\x24\0\0\xff\x2f\0";
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("tracks.mid");
    fs::write(&path, bytes).unwrap();
    let font = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/soundfonts/GeneralUser GS.sf2");
    let preview = open_preview(&path, &font);
    assert_eq!(preview.track_count(), 2);
    assert_eq!(
        preview.track_count(),
        midi_tracks(bytes).unwrap().iter().filter(|t| t.note_count > 0).count()
    );
}

#[test]
fn cached_midi_supports_offline_preview_and_flat_download() {
    let temp = tempfile::tempdir().unwrap();
    let s = &fixture_source();
    let id = "middle-c";
    let cache = temp
        .path()
        .join("cache/discover/fixture/midi")
        .join(format!("{}.mid", digest(id)));
    let bytes=b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0c\x00\x90\x3c\x50\x60\x80\x3c\x00\x00\xff\x2f\x00";
    write_atomic(&cache, bytes).unwrap();
    let db = amp_core::LibraryDatabase::new(Some(temp.path().join("library.db"))).unwrap();
    let preview =
        tauri::async_runtime::block_on(preview_media(temp.path(), &db, s, id)).unwrap();
    assert_eq!(Path::new(&preview), cache);
    let font =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/soundfonts/GeneralUser GS.sf2");
    let pcm = open_preview(&cache, &font).read(1.0, true);
    assert!(pcm.iter().any(|v| *v != 0.0));
    let DownloadResult::Saved { path, .. } = tauri::async_runtime::block_on(download_media(
        temp.path(),
        &temp.path().join("MIDIs"),
        &db,
        s,
        id,
        "Middle C",
        None,
    ))
    .unwrap() else {
        panic!("unexpected collision")
    };
    fs::remove_file(&cache).unwrap();
    assert_eq!(
        tauri::async_runtime::block_on(preview_media(temp.path(), &db, s, id)).unwrap(),
        path
    );
    assert!(!cache.exists());
    assert_eq!(Path::new(&path), temp.path().join("MIDIs/Middle C.mid"));
    let imported = amp_core::import_files(&db, &[path], None).unwrap();
    assert_eq!(imported[0].title.as_deref(), Some("Middle C"));
}

#[test]
fn flat_download_index_survives_reset_and_handles_collisions() {
    let temp = tempfile::tempdir().unwrap();
    let db_file = temp.path().join("library.db");
    let folder = temp.path().join("MIDIs");
    let db = amp_core::LibraryDatabase::new(Some(db_file.clone())).unwrap();
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("Prelude.mid"), b"existing file").unwrap();
    let target = folder.join("Prelude.mid");
    let save = |source, action| {
        store_download(
            &db,
            &folder,
            &target,
            source,
            "1",
            source.as_bytes(),
            action,
        )
        .unwrap()
    };
    assert!(matches!(save("a", None), DownloadResult::Conflict { .. }));
    assert!(db.discovery_downloads(&folder).unwrap().is_empty());
    assert_eq!(fs::read(&target).unwrap(), b"existing file");
    let DownloadResult::Saved { path: copy, .. } = save("a", Some(&CollisionAction::KeepBoth))
    else {
        panic!()
    };
    assert_eq!(copy, folder.join("Prelude (2).mid"));
    assert!(matches!(
        save("b", Some(&CollisionAction::Overwrite)),
        DownloadResult::Saved { .. }
    ));
    assert!(matches!(
        save("c", Some(&CollisionAction::Overwrite)),
        DownloadResult::Saved { .. }
    ));
    assert!(db.discovery_download(&folder, "b", "1").unwrap().is_none());
    assert_eq!(fs::read(&target).unwrap(), b"c");
    let other = temp.path().join("Selected folder");
    fs::create_dir(&other).unwrap();
    let selected = serde_json::json!({"midiFolder":other});
    assert_eq!(download_folder(temp.path(), &selected), other);
    assert_eq!(
        download_folder(
            temp.path(),
            &serde_json::json!({"midiFolder":other,"downloadToMidiFolder":false})
        ),
        folder
    );
    assert_eq!(download_folder(temp.path(), &Value::Null), folder);
    let external = other.join("Prelude.mid");
    store_download(&db, &folder, &external, "external", "1", b"external", None).unwrap();
    db.clear_data().unwrap();
    drop(db);
    let db = amp_core::LibraryDatabase::new(Some(db_file)).unwrap();
    assert_eq!(
        db.discovery_download(&folder, "external", "1").unwrap(),
        Some(external)
    );
    assert_eq!(db.discovery_downloads(&folder).unwrap().len(), 3);
    fs::remove_file(copy).unwrap();
    assert!(db.discovery_download(&folder, "a", "1").unwrap().is_none());
}

#[test]
fn full_preview_renders_the_note_after_twenty_seconds() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("late-note.mid");
    // 4224 ticks at 96 ticks/beat and 120 BPM: the only note starts at 22 s.
    let bytes=b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0d\xa1\x00\x90\x3c\x50\x60\x80\x3c\x00\x00\xff\x2f\x00";
    fs::write(&path, bytes).unwrap();
    let font =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/soundfonts/GeneralUser GS.sf2");
    let mut preview = open_preview(&path, &font);
    let mut frames = 0;
    let mut late_audio = false;
    loop {
        let chunk = preview.read(1.0, true);
        if chunk.is_empty() {
            break;
        }
        assert!(chunk.len() <= MidiPreview::CHUNK_FRAMES * 2);
        if frames >= 22 * MidiPreview::SAMPLE_RATE as usize {
            late_audio |= chunk.iter().any(|v| *v != 0.0);
        }
        frames += chunk.len() / 2;
    }
    assert!(late_audio);
    assert_eq!(frames, 23 * MidiPreview::SAMPLE_RATE as usize);

    let mut seeked = open_preview(&path, &font);
    assert_eq!(seeked.duration_seconds(), 23.0);
    seeked.seek(21.9);
    let mut remaining = 0;
    let mut audible = false;
    loop {
        let chunk = seeked.read(1.0, true);
        if chunk.is_empty() {
            break;
        }
        audible |= chunk.iter().any(|v| *v != 0.0);
        remaining += chunk.len() / 2;
    }
    assert!(audible);
    assert_eq!(remaining, 23 * MidiPreview::SAMPLE_RATE as usize - (21.9 * MidiPreview::SAMPLE_RATE as f64) as usize);
}

#[test]
fn local_covers_survive_source_changes_and_never_replace_another_image() {
    let temp = tempfile::tempdir().unwrap();
    let selected = temp.path().join("Cover.png");
    let settings = json!({ "midiFolder": temp.path().join("Music") });
    let first = include_bytes!("../icons/32x32.png");
    fs::write(&selected, first).unwrap();
    let saved = save_local_artwork(temp.path(), &settings, &selected).unwrap();
    assert_eq!(saved.parent().unwrap(), temp.path().join("Music/Album Art"));
    assert_eq!(save_local_artwork(temp.path(), &settings, &selected).unwrap(), saved);

    let second = include_bytes!("../icons/64x64.png");
    fs::write(&selected, second).unwrap();
    let replacement = save_local_artwork(temp.path(), &settings, &selected).unwrap();
    assert_ne!(saved, replacement);
    fs::write(&selected, b"not an image").unwrap();
    assert!(save_local_artwork(temp.path(), &settings, &selected).is_err());
    assert_eq!(fs::read(saved).unwrap(), first);
    assert_eq!(fs::read(replacement).unwrap(), second);
}

#[test]
fn album_art_folder_and_song_metadata_persist_cover_art() {
    let temp = tempfile::tempdir().unwrap();
    let default_art = temp.path().join("Album Art");
    let midi_folder = temp.path().join("Selected MIDIs");
    fs::create_dir_all(&midi_folder).unwrap();

    assert_eq!(album_art_folder(temp.path(), &Value::Null), default_art);
    assert_eq!(
        album_art_folder(
            temp.path(),
            &serde_json::json!({"midiFolder": midi_folder})
        ),
        midi_folder.join("Album Art")
    );
    assert_eq!(
        album_art_folder(
            temp.path(),
            &serde_json::json!({"midiFolder": midi_folder, "downloadToMidiFolder": false})
        ),
        default_art
    );

    let mut verified = fixture_source();
    verified.verified = true;
    let art_url = "/cover.png";
    let target = resolve_image_url(&verified, art_url).unwrap();
    let cached_path = temp
        .path()
        .join("cache/discover/fixture/images")
        .join(format!("{}.png", digest(target.as_str())));
    let png_bytes = b"\x89PNG\r\n\x1a\nfake-png-data";
    write_atomic(&cached_path, png_bytes).unwrap();

    let midi_path = midi_folder.join("Middle C (2).mid");
    let saved_art = tauri::async_runtime::block_on(save_download_artwork(
        temp.path(),
        &midi_folder.join("Album Art"),
        &verified,
        &midi_path,
        Some(art_url),
    ))
    .expect("cached artwork should be copied into Album Art folder");
    assert_eq!(
        saved_art,
        midi_folder.join("Album Art").join("Middle C (2).png")
    );
    assert_eq!(fs::read(&saved_art).unwrap(), png_bytes);

    let db = amp_core::LibraryDatabase::new(Some(temp.path().join("library.db"))).unwrap();
    let valid_midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0c\x00\x90\x3c\x50\x60\x80\x3c\x00\x00\xff\x2f\x00";
    fs::write(&midi_path, valid_midi).unwrap();
    let imported = amp_core::import_files(&db, std::slice::from_ref(&midi_path), None).unwrap();
    let song_id = imported[0].id.clone();

    db.update_song_metadata(
        &song_id,
        &amp_core::SongMetadataUpdate {
            title: Some("Middle C".into()),
            artist: Some("Bach".into()),
            album: None,
            album_id: None,
            bpm: None,
            image_path: Some(saved_art.to_string_lossy().into_owned()),
        },
    )
    .unwrap();

    let stored = db.get_song_by_id(&song_id).unwrap().unwrap();
    assert_eq!(stored.title.as_deref(), Some("Middle C"));
    assert_eq!(stored.artist.as_deref(), Some("Bach"));
    assert_eq!(
        stored.image_path.as_deref(),
        Some(saved_art.to_string_lossy().as_ref())
    );

    // Updating without image_path preserves existing cover art.
    db.update_song_metadata(
        &song_id,
        &amp_core::SongMetadataUpdate {
            title: Some("Middle C Edited".into()),
            artist: None,
            album: None,
            album_id: None,
            bpm: None,
            image_path: None,
        },
    )
    .unwrap();
    let after_edit = db.get_song_by_id(&song_id).unwrap().unwrap();
    assert_eq!(after_edit.title.as_deref(), Some("Middle C Edited"));
    assert_eq!(
        after_edit.image_path.as_deref(),
        Some(saved_art.to_string_lossy().as_ref())
    );
}

#[test]
#[ignore = "requires a reviewed test source in AMP_TEST_DISCOVERY_SOURCE and contacts its API"]
fn hosted_source_preview_and_import() {
    let temp = tempfile::tempdir().unwrap();
    let mut preset: Source =
        serde_json::from_str(&std::env::var("AMP_TEST_DISCOVERY_SOURCE").unwrap()).unwrap();
    preset.verified = true;
    let s = &preset;
    let db = amp_core::LibraryDatabase::new(Some(temp.path().join("library.db"))).unwrap();
    tauri::async_runtime::block_on(async {
        let access = s.current_manifest(false).await.unwrap();
        let url = endpoint(s, &access.paths, "browse", "").unwrap();
        let upstream::Route::Hosted(bytes) =
            upstream::route(s, &access, url, 2 * 1024 * 1024).await.unwrap()
        else {
            panic!("The hosted route requires interactive verification");
        };
        let page: Value = serde_json::from_slice(&bytes).unwrap();
        let item = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["canPreview"] == true && v["canDownload"] == true)
            .unwrap();
        let id = item["id"].as_str().unwrap();
        let title = item["title"].as_str().unwrap();
        let preview = preview_media(temp.path(), &db, s, id).await.unwrap();
        let font = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources/soundfonts/GeneralUser GS.sf2");
        let mut renderer = open_preview(&preview, &font);
        // Live songs can begin with silence. Check for audible PCM in the first minute.
        let chunks =
            (MidiPreview::SAMPLE_RATE as usize * 60).div_ceil(MidiPreview::CHUNK_FRAMES);
        let audible = (0..chunks)
            .map(|_| renderer.read(1.0, true))
            .take_while(|pcm| !pcm.is_empty())
            .any(|pcm| {
                assert!(pcm.len() <= MidiPreview::CHUNK_FRAMES * 2);
                pcm.iter().any(|sample| *sample != 0.0)
            });
        assert!(audible, "expected audible preview samples for {title}");
        let DownloadResult::Saved { path: dest, .. } = download_media(
            temp.path(),
            &temp.path().join("MIDIs"),
            &db,
            s,
            id,
            title,
            None,
        )
        .await
        .unwrap() else {
            panic!()
        };
        assert!(Path::new(&dest).parent().unwrap() == temp.path().join("MIDIs"));
        let songs = amp_core::import_files(&db, &[PathBuf::from(&dest)], None).unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].path, dest.to_string_lossy());
    });
}

#[test]
#[cfg(target_os = "windows")]
#[ignore = "Starts a private Windows WebView and contacts BitMidi. Run in its own process."]
fn bitmidi_browser_session() {
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    let (tx, rx) = std::sync::mpsc::channel();
    let app = tauri::Builder::default().any_thread().build(context).unwrap();
    app.run_return(move |handle, event| {
        if !matches!(event, tauri::RunEvent::Ready) { return; }
        let mut source = sources().iter().find(|s| s.id == "bitmidi").unwrap().clone();
        source.browser.app = Some(handle.clone());
        let tx = tx.clone();
        let app = handle.clone();
        tauri::async_runtime::spawn(async move {
            let result = tokio::time::timeout(Duration::from_secs(70), async {
                let access = source.current_manifest(false).await?;
                if upstream::active(&source, &access) != Some(upstream::Provider::BitMidi) {
                    return Err("The deployed manifest does not declare the reviewed origin".to_owned());
                }
                let report = bitmidi::probe(&source, true).await;
                if report["reachable"] != true { return Err(format!("Probe failed: {report}")); }
                let health = health::source_health(&source, false).await?;
                if !health.device.is_some_and(|result| result["reachable"] == true) {
                    return Err("Expected the live device result alongside the add-on report".into());
                }
                for query in ["", "piano"] {
                    let bytes = bitmidi::catalog(&source, query, None, None, None).await?;
                    let page: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    if page["items"].as_array().is_none_or(|items| items.len() != 25) {
                        return Err("Unexpected page".into());
                    }
                }
                let url = bitmidi::media_url(&source, "77261").await?;
                let bytes = cloudflare::get(&source, url, 8 * 1024 * 1024, false).await?.success()?;
                amp_core::parse_midi_bytes(&bytes).map_err(|_| "Invalid MIDI".to_owned())?;
                cloudflare::check_cancellation(&app).await?;
                Ok::<_,String>(())
            }).await;
            let _ = tx.send(result);
            cloudflare::close_sessions(&app);
            app.exit(0);
        });
    });
    rx.recv_timeout(Duration::from_secs(2)).unwrap().unwrap().unwrap();
}

#[test]
fn bitmidi_is_an_official_source_with_separate_media_and_api_origins() {
    let directory = discovery_directory();
    let source = directory.iter().find(|s| s.id == "bitmidi").unwrap();
    assert!(source.verified && source.shared_midi);
    let settings = json!({"midiSources": [{"id": "bitmidi", "enabled": true}]});
    assert_eq!(enabled_sources(directory, &settings)[0].id, "bitmidi");
    assert_eq!(
        endpoint(source, &source.endpoints, "health", "").unwrap().as_str(),
        "https://amp-source-bitmidi.vercel.app/api/health"
    );
    assert_eq!(source.media_origins, ["https://bitmidi.com"]);
    assert!(resolve_image_url(source, source.icon.as_deref().unwrap()).is_ok());
    let mut document = json!({"id":"bitmidi","protocolVersion":1,"endpoints":source.endpoints});
    assert!(upstream::active(source, &published_manifest(source, &document).unwrap()).is_none());
    document["cloudflare"] = json!({"origin":"https://unexpected.example"});
    assert!(!published_manifest(source,&document).unwrap().cloudflare);
    document["cloudflare"] = json!({"origin":"https://bitmidi.com"});
    assert_eq!(
        upstream::active(source, &published_manifest(source, &document).unwrap()),
        Some(upstream::Provider::BitMidi)
    );
    let mut untrusted = source.clone();
    untrusted.verified = false;
    assert!(untrusted.challenge_origin().is_none());
}

#[test]
fn musescore_is_available_on_request_and_keeps_media_on_approved_origins() {
    let directory = discovery_directory();
    let source = directory.iter().find(|s| s.id == "musescore").unwrap();
    assert!(source.verified && source.shared_midi && source.opt_in_only);
    assert!(!preset_ids().contains(&"musescore"));
    let settings = json!({"midiSources": [{"id": "musescore", "enabled": true}]});
    assert_eq!(enabled_sources(directory, &settings)[0].id, "musescore");
    assert_eq!(
        source.manifest_url().unwrap().as_str(),
        "https://amp-source-musescore.vercel.app/manifest.json"
    );
    assert!(resolve_image_url(source, source.icon.as_deref().unwrap()).is_ok());
    for action in ["preview", "download"] {
        let url = endpoint(source, &source.endpoints, action, "123").unwrap();
        assert_eq!(
            url.as_str(),
            format!("{}/api/{action}?id=123", source.origin)
        );
    }
    let resolve = |url: &str| media_url(source, json!({"url": url}).to_string().into_bytes());
    assert!(resolve("/api/midi?id=123").is_err());
    assert!(resolve("https://s3w.musescore.com/musescore.scoredata/g/abc/score.mid?sig=test").is_ok());
    assert!(resolve("https://musescore.com/file.mid").is_err());
    assert!(resolve("https://cdn.ustatik.com/file.mid").is_err());
    assert!(resolve_image_url(source, "https://cdn.ustatik.com/cover.png").is_ok());
    assert!(resolve("https://musescore.com.example/file.mid").is_err());
    assert!(resolve("https://bitmidi.com/uploads/123.mid").is_err());
}

#[test]
fn musescore_device_access_requires_the_reviewed_preset_and_published_origin() {
    let source = sources().iter().find(|s| s.id == "musescore").unwrap();
    let mut document = serde_json::to_value(source).unwrap();
    let access = published_manifest(source, &document).unwrap();
    assert_eq!(
        upstream::active(source, &access),
        Some(upstream::Provider::MuseScore)
    );
    assert_eq!(source.challenge_origin(), Some("https://musescore.com"));

    document["auth"] = json!({"cookieName": "amp", "status": "/status"});
    assert!(upstream::active(source, &published_manifest(source, &document).unwrap()).is_none());
    document["auth"] = Value::Null;
    for declaration in [
        Value::Null,
        json!({"origin": "https://bitmidi.com"}),
        json!({"origin": source.origin}),
    ] {
        document["cloudflare"] = declaration;
        let access = published_manifest(source, &document).unwrap();
        assert!(upstream::active(source, &access).is_none());
    }

    let mut changed = source.clone();
    changed.verified = false;
    assert!(upstream::active(&changed, &access).is_none());
    changed = source.clone();
    changed.origin = "https://another.example".into();
    assert!(upstream::active(&changed, &access).is_none());
    changed = source.clone();
    changed.id = "bitmidi".into();
    assert!(upstream::active(&changed, &access).is_none());
    changed = source.clone();
    changed.media_origins.clear();
    assert!(upstream::active(&changed, &access).is_none());
}

#[test]
fn custom_cloudflare_access_is_bound_to_the_installed_public_origin() {
    let mut document = json!({"id":"bitmidi","name":"Custom","protocolVersion":1,
        "endpoints":{"browse":"/browse"},"cloudflare":{"origin":"https://bitmidi.com"}});
    let install = |doc: &Value| CustomSource {
        manifest_url: "https://example.org/manifest.json".into(),
        manifest: custom::Manifest::parse(doc, "https://example.org").unwrap(),
    }.descriptor().unwrap();
    assert!(install(&document).challenge_origin().is_none());
    document["cloudflare"]["origin"] = json!("https://example.org");
    let s = install(&document);
    assert_eq!(s.challenge_origin(), Some("https://example.org"));
    assert!(s.installed_access().cloudflare);
    assert!(upstream::active(&s, &s.installed_access()).is_none());
    document["auth"] = json!({"cookieName":"amp","status":"/status"});
    assert!(install(&document).challenge_origin().is_none());
}

#[test]
fn bundled_presets_are_enabled_on_fresh_setup_and_after_clearing_data() {
    use amp_core::settings::SettingsStore;

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
    let defaults = json!([
        { "id": "nanomidi", "enabled": true },
        { "id": "bitmidi", "enabled": true }
    ]);
    let launch = SettingsStore::read_for_launch_with_midi_sources(&path, &preset_ids()).unwrap();
    assert_eq!(launch["midiSources"], defaults);

    let db = amp_core::LibraryDatabase::new(Some(temp.path().join("library.db"))).unwrap();
    let store = SettingsStore::open(path, &db, &[], &Default::default()).unwrap();
    seed_default_sources(&store).unwrap();
    assert_eq!(store.get().unwrap()["midiSources"], defaults);

    let mut customized = defaults.clone();
    customized[1]["enabled"] = json!(false);
    store.update(&json!({ "midiSources": customized })).unwrap();
    seed_default_sources(&store).unwrap();
    assert_eq!(store.get().unwrap()["midiSources"], customized);

    store.clear_data().unwrap();
    seed_default_sources(&store).unwrap();
    assert_eq!(store.get().unwrap()["midiSources"], defaults);
}
