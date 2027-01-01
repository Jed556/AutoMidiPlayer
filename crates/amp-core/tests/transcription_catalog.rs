use amp_core::transcription::catalog::{Catalog, DEFAULT_CATALOG_URL};
use serde_json::{json, Value};
use std::time::Duration;

fn example() -> Value {
    serde_json::from_str(include_str!("fixtures/transcription.json")).unwrap()
}

#[test]
fn validate_the_whole_catalog_before_selecting_a_model() {
    let read = |v: &Value| Catalog::parse(&serde_json::to_vec(v).unwrap());
    let base = example();
    assert!(read(&base).is_ok());
    assert_eq!(read(&base).unwrap().models[0].sample_rate(), Some(16_000));
    for patch in [
        json!({"input":"pcm-f32le-44100-mono"}),
        json!({"input":"pcm-f32le-3999-mono","engine":"another-engine"}),
        json!({"packages":{"../worker":{}}}),
        json!({"fileName":"AUX.gguf"}),
        json!({"fileName":"../other.gguf"}),
        json!({"downloadUrl":"http://example.org/weights"}),
        json!({"downloadUrl":"https://user:password@example.org/file"}),
        json!({"license":null}),
        json!({"capabilities":{}}),
        json!({"bytes":0}),
        json!({"sha256":"x".repeat(64)}),
        json!({"command":"run"}),
        json!({"revision":" "}),
        json!({"engine":" "}),
    ] {
        let mut invalid = base.clone();
        invalid["models"][0]
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(read(&invalid).is_err(), "{patch}");
    }
    for version in ["1.2.3-beta", "1.2", "1.02.0", "v1.0.0"] {
        let mut invalid = base.clone();
        invalid["version"] = version.into();
        assert!(read(&invalid).is_err());
    }
    let mut duplicate = base.clone();
    duplicate["models"]
        .as_array_mut()
        .unwrap()
        .push(base["models"][0].clone());
    duplicate["models"][1]["id"] = "other".into();
    duplicate["models"][1]["fileName"] = "TEST.gguf".into();
    assert!(read(&duplicate).is_err());
    assert!(Catalog::parse(&vec![b' '; 1024 * 1024 + 1]).is_err());
}

#[test]
fn native_targeting_preserves_runtime_lists_and_rejects_invalid_subsets() {
    use amp_core::transcription::catalog::local::Manifest;
    let validate = |doc: &Value, valid: bool| {
        let data = serde_json::to_vec(doc).unwrap();
        let catalog = Catalog::parse(&data);
        assert_eq!(catalog.is_ok(), valid);
        assert_eq!(Manifest::parse(&data).is_ok(), valid);
        if let Ok(catalog) = catalog {
            let roundtrip = serde_json::to_value(catalog).unwrap();
            assert_eq!(
                roundtrip["models"][0].get("instruments"),
                doc["models"][0].get("instruments")
            );
        }
    };
    let mut doc = example();
    validate(&doc, true);
    let targets: Vec<_> = (0..256)
        .map(|i| {
            format!(
                "piano_{}{}",
                (b'a' + (i / 26) as u8) as char,
                (b'a' + (i % 26) as u8) as char
            )
        })
        .collect();
    for good in [
        json!("all"),
        json!(["grand_piano", "drums"]),
        json!(&targets[..74]),
        json!(&targets[..255]),
    ] {
        doc["models"][0]["instruments"] = good;
        validate(&doc, true);
        doc["models"][0]["capabilities"]["instrumentTargeting"] = json!(false);
        validate(&doc, false);
        doc["models"][0]["capabilities"]["instrumentTargeting"] = json!(true);
    }
    for bad in [
        json!("custom"),
        json!([]),
        json!(["piano", "piano"]),
        json!(["Piano"]),
        json!(["a".repeat(65)]),
        json!(targets),
    ] {
        doc["models"][0]["instruments"] = bad;
        validate(&doc, false);
    }
}

#[test]
fn stable_metadata_refresh_checks_each_visit_and_manual_request_without_weights() {
    // Simulate GitHub's latest stable asset. Drafts and prereleases are never
    // returned by that route. A normal startup uses the cached catalog first.
    let original = example();
    let mut updated = original.clone();
    updated["version"] = "0.1.1".into();
    updated["models"][0]["name"] = "New display name".into();
    let mut calls = Vec::new();
    let mut read = |age, manual, draft: bool, prerelease: bool| {
        Catalog::check_default(age, manual, |url| {
            calls.push(url.to_owned());
            let visible = if draft || prerelease {
                &original
            } else {
                &updated
            };
            Ok(serde_json::to_vec(visible).unwrap())
        })
        .unwrap()
    };
    let fresh = Some(Duration::ZERO);
    let due = Some(Duration::from_secs(86_400));
    let first = read(None, false, true, false).unwrap();
    assert_eq!(first.version, "0.1.0");
    assert_eq!(
        read(due, false, false, true).unwrap().version,
        first.version
    );
    for new in [
        read(fresh, false, false, false),
        read(due, false, false, false),
        read(fresh, true, false, false),
    ] {
        let catalog = new.unwrap();
        assert_eq!(catalog.version, "0.1.1");
        assert_ne!(catalog.models[0].name, first.models[0].name);
        assert!(catalog.models[0].same_weights(&first.models[0]));
        let mut changed = catalog.models[0].clone();
        changed.revision = "two".into();
        assert!(!changed.same_weights(&first.models[0]));
    }
    assert_eq!(calls, vec![DEFAULT_CATALOG_URL; 5]);
    assert!(Catalog::check_default(None, false, |_| Ok(b"{".to_vec())).is_err());
    assert!(Catalog::check_default(None, true, |_| Err(std::io::Error::other("offline"))).is_err());
    assert_eq!(first.version, "0.1.0");
}

#[test]
fn local_manifests_keep_release_downloads_files_and_provider_locations_distinct() {
    use amp_core::transcription::catalog::local::{Manifest, PCM};
    let parse = |v: &Value| Manifest::parse(&serde_json::to_vec(v).unwrap());
    let release = example();
    assert!(parse(&release).is_ok());
    let mut local = release.clone();
    let file = local["models"][0].as_object_mut().unwrap();
    file.remove("downloadUrl");
    file.remove("fileName");
    file.insert("localPath".into(), json!("custom.gguf"));
    assert!(parse(&local).is_ok());
    // Adding local support must never weaken the release downloader.
    assert!(Catalog::parse(&serde_json::to_vec(&local).unwrap()).is_err());
    for bad in [
        "C:/elsewhere.gguf",
        "../file.gguf",
        "nested/model.gguf",
        "CON.gguf",
        "bad.txt",
        ".gguf",
        "file:stream.gguf",
        "file\\sub.gguf",
    ] {
        let mut wrong = local.clone();
        wrong["models"][0]["localPath"] = json!(bad);
        assert!(parse(&wrong).is_err(), "{bad}");
    }

    let mut service = local.clone();
    let m = service["models"][0].as_object_mut().unwrap();
    for key in ["bytes", "sha256", "localPath"] {
        m.remove(key);
    }
    m.insert("engine".into(), json!("external-engine"));
    m.insert("endpoint".into(), json!("http://127.0.0.1:8765"));
    m.insert("input".into(), json!(PCM));
    m.insert("instruments".into(), json!(["piano"]));
    assert!(parse(&service).is_ok());
    assert!(Catalog::parse(&serde_json::to_vec(&service).unwrap()).is_err());
    for rate in [4_000, 16_000, 22_050, 44_100, 48_000, 384_000] {
        let mut requested = service.clone();
        requested["models"][0]["input"] = json!(format!("pcm-f32le-{rate}-mono"));
        assert_eq!(
            parse(&requested).unwrap().models[0].sample_rate(),
            Some(rate)
        );
    }
    for patch in [
        json!({"input":"paths"}),
        json!({"input":"pcm-f32le-3999-mono"}),
        json!({"input":"pcm-f32le-384001-mono"}),
        json!({"input":"pcm-f32le-044100-mono"}),
        json!({"input":"pcm-f32le-+44100-mono"}),
        json!({"input":"pcm-f32le-44100-stereo"}),
        json!({"instruments":"all"}),
        json!({"instruments":["flute","flute"]}),
        json!({"localPath":"weights.gguf"}),
        json!({"fileName":"weights.gguf"}),
        json!({"bytes":1}),
        json!({"executable":"worker.exe"}),
        json!({"license":{}}),
    ] {
        let mut bad = service.clone();
        bad["models"][0]
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(parse(&bad).is_err(), "{patch}");
    }
    service["protocolVersion"] = json!(2);
    assert!(parse(&service).is_err());
}

#[test]
fn local_reader_accepts_the_same_official_catalog_and_does_not_grant_official_status() {
    use amp_core::transcription::catalog::local::Manifest;
    use amp_core::transcription::ModelFile;
    for (bytes, default, count) in [
        (
            &include_bytes!("../../../src-tauri/src/converter/models/muscriptor-manifest.json")[..],
            "medium",
            3,
        ),
        (
            &include_bytes!("../../../src-tauri/src/converter/models/dettato-manifest.json")[..],
            "dettato",
            1,
        ),
    ] {
        let local = Manifest::parse(bytes).unwrap();
        let official = Catalog::parse(bytes).unwrap();
        assert_eq!(local.default_model, official.default_model);
        assert_eq!(official.default_model, default);
        assert_eq!(local.models.len(), count);
        assert_eq!(official.models.len(), count);
        for (left, right) in local.models.iter().zip(official.models.iter()) {
            assert_eq!(left.id, right.id);
            assert_eq!(left.sha256.as_ref(), Some(&right.sha256));
            assert_eq!(left.capabilities, right.capabilities);
            assert_eq!(left.input, right.input);
            assert_eq!(left.packages, right.packages);
            assert_eq!(left.instruments, right.instruments);
            assert!(right.instruments.is_all());
            assert!(right.capabilities.instrument_targeting);
            let file = ModelFile::at_path(right, right.file_name.clone().into()).unwrap();
            assert_eq!(file.engine(), right.engine);
            match right.id.as_str() {
                "small" | "medium" | "large" => {
                    assert_eq!(file.engine(), "muscriptor.cpp");
                    assert_eq!(file.output_rate(), 16_000);
                }
                "dettato" => {
                    assert_eq!(file.engine(), "dettato.cpp");
                    assert_eq!(file.output_rate(), 44_100);
                    assert!(right.capabilities.cancel);
                    assert!(!right.capabilities.progressive && !right.capabilities.resume);
                    assert!(!right.capabilities.pause);
                }
                other => panic!("unexpected Default model {other}"),
            }
        }
    }
}

#[test]
fn standalone_cli_cannot_send_another_engine_to_muscriptor() {
    use amp_core::transcription::ModelFile;
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/src/converter/models/muscriptor-manifest.json");
    assert_eq!(ModelFile::installed(&manifest, None).unwrap().id, "medium");
    let err = ModelFile::installed(
        &manifest.with_file_name("dettato-manifest.json"),
        Some("dettato"),
    )
    .unwrap_err();
    assert!(err.to_string().contains("dettato.cpp"));
}
