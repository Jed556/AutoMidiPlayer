use super::*;

#[test]
fn repository_and_manifest_addresses_do_not_grant_local_access() {
    let asset = "https://github.com/artist/amp-model/releases/latest/download/manifest.json";
    for raw in [
        "https://github.com/artist/amp-model",
        "https://github.com/artist/amp-model.git/",
        asset,
    ] {
        assert_eq!(urls::manifest(raw).unwrap(), asset);
    }
    assert_eq!(
        urls::manifest("https://audio.example").unwrap(),
        "https://audio.example/manifest.json"
    );
    assert_eq!(
        urls::manifest("https://audio.example/v1/custom.json").unwrap(),
        "https://audio.example/v1/custom.json"
    );
    for bad in [
        "https://127.0.0.1/a",
        "http://audio.example/manifest.json",
        "https://user:password@audio.example",
        "https://audio.example/#none",
        "https://[::1]:3000",
        "https://localhost",
        "https://0x7f000001",
        "https://example.org/a/../api?token=foo",
        "file:///c:/path",
    ] {
        assert!(urls::manifest(bad).is_err(), "{bad}");
        assert!(urls::endpoint(bad).is_err(), "{bad}");
    }
}

fn document() -> Vec<u8> {
    let mut combined: serde_json::Value =
        serde_json::from_slice(crate::converter::models::Official::MuScriptor.seed()).unwrap();
    let other: serde_json::Value =
        serde_json::from_slice(crate::converter::models::Official::Dettato.seed()).unwrap();
    combined["models"]
        .as_array_mut()
        .unwrap()
        .push(other["models"][0].clone());
    serde_json::to_vec(&combined).unwrap()
}

#[test]
fn published_refresh_is_daily_per_source_and_preserves_last_working_catalog() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let c = Converter::new(root.into());
    for (i, host) in ["one.example", "two.example"].into_iter().enumerate() {
        let url = format!("https://{host}/manifest.json");
        let source = key(&url);
        let mut record = Record {
            url: url.clone(),
            check: Check::default(),
            document: None,
            hosted: BTreeMap::new(),
        };
        let initial = 3000 + i as u64 * 100;
        record.check(initial, RefreshInterval::Daily, |addr| {
            assert_eq!(addr, url);
            Ok(document())
        });
        write(&record_path(root, &source).unwrap(), &record).unwrap();
        let mut reopened = Record::read(root, &source).unwrap();
        reopened.check(initial + 86_399, RefreshInterval::Daily, |_| {
            panic!("unexpected catalog request")
        });
        assert_eq!(reopened.check.last_attempt, Some(initial));
        reopened.check(initial + 86_400, RefreshInterval::Daily, |_| {
            Err("HTTP 404".into())
        });
        assert_eq!(reopened.check.last_attempt, Some(initial + 86_400));
        assert_eq!(reopened.check.last_success, Some(initial));
        assert_eq!(reopened.check.error.as_deref(), Some("HTTP 404"));
        let good = reopened.document.clone();
        for bad in [
            b"{".to_vec(),
            vec![0; 1_048_577],
            String::from_utf8(document())
                .unwrap()
                .replace("https://huggingface.co", "http://bad.example")
                .into_bytes(),
        ] {
            assert!(reopened.check(initial + 86_401, RefreshInterval::Daily, |_| Ok(bad)));
            assert!(reopened.check.error.is_some());
            assert_eq!(reopened.document, good);
        }
        // A same-second retry still has to persist the recovered document.
        assert!(reopened.check(initial + 86_401, RefreshInterval::Daily, |_| Ok(document())));
        assert!(reopened.check.error.is_none());
        assert!(
            !reopened.check(initial + 86_402, RefreshInterval::Daily, |_| panic!(
                "duplicate"
            ))
        );
        write(&record_path(root, &source).unwrap(), &reopened).unwrap();
    }
    let before = serde_json::to_value(c.snapshot().unwrap()).unwrap();
    let choices = before["models"]["choices"].as_array().unwrap();
    assert_eq!(choices.len(), 12);
    let icons = before["models"]["icons"].as_object().unwrap();
    assert_eq!(icons.len(), 4);
    for item in &choices[4..] {
        let source = item["published"]["source"].as_str().unwrap();
        assert_eq!(
            icons[source],
            icons[crate::converter::models::Official::MuScriptor.url()]
        );
        assert!(item["entry"].get("icon").is_none());
    }
    assert_ne!(choices[1]["entry"]["id"], choices[5]["entry"]["id"]);
    assert_ne!(choices[5]["entry"]["id"], choices[9]["entry"]["id"]);
    assert_eq!(choices[5]["entry"]["sha256"], choices[9]["entry"]["sha256"]);
    write(
        &record_path(root, &key("https://one.example/manifest.json")).unwrap(),
        &true,
    )
    .unwrap();
    let after = serde_json::to_value(c.snapshot().unwrap()).unwrap();
    assert_eq!(after["models"]["choices"].as_array().unwrap().len(), 8);
    assert_eq!(after["models"]["sources"].as_array().unwrap().len(), 2);
}

#[test]
fn separate_receipts_protect_installed_and_in_use_revisions_from_other_sources() {
    let temp = tempfile::tempdir().unwrap();
    let c = Converter::new(temp.path().into());
    let store = c.store().unwrap();
    let first = format!("{}:medium", key("https://one.example/manifest.json"));
    let second = format!("{}:medium", key("https://two.example/manifest.json"));
    let a = store.installations(&first).unwrap();
    let b = store.installations(&second).unwrap();
    let mut medium = store.catalog().unwrap().models.remove(1);
    let install = |lib: &crate::converter::models::Installations,
                   m: &mut amp_core::transcription::catalog::Model,
                   bytes: &[u8]| {
        m.bytes = bytes.len() as u64;
        m.sha256 = hex(&Sha256::digest(bytes));
        let mut transfer = network::Download::new(&lib.root, m.clone()).unwrap();
        transfer.push(bytes).unwrap();
        lib.install(transfer.finish().unwrap()).unwrap();
    };
    install(&a, &mut medium, b"first");
    install(&b, &mut medium, b"first");
    let original = a.revision(&medium);
    let held = HashSet::from([original.clone()]);
    assert_ne!(a.root, b.root);
    assert!(store.installed("medium", None).is_err());
    assert!(store.delete(&first, &medium.sha256, &held).is_err());
    store.delete(&second, &medium.sha256, &held).unwrap();
    assert!(store.installed(&first, Some(&original)).is_ok());
    medium.revision = "next".into();
    install(&a, &mut medium, b"second");
    assert_eq!(a.receipts().unwrap().len(), 2);
    assert!(store.installed(&first, Some(&original)).is_ok());
    assert_eq!(
        store.installed(&first, None).unwrap().model.sha256,
        medium.sha256
    );
}

#[test]
fn mixed_catalog_validates_every_field_before_using_any_entry() {
    use serde_json::{json, Value};
    let mut doc: Value = serde_json::from_slice(&document()).unwrap();
    let mut hosted = doc["models"][0].clone();
    let fields = hosted.as_object_mut().unwrap();
    for name in ["fileName", "downloadUrl", "bytes", "sha256"] {
        fields.remove(name);
    }
    hosted["id"] = json!("online");
    hosted["engine"] = json!("any-engine");
    hosted["endpoint"] = json!("https://studio.example/engine");
    hosted["input"] = json!("pcm-f32le-16000-mono");
    hosted["instruments"] = json!(["flute"]);
    hosted["retention"] = json!("One hour");
    doc["models"].as_array_mut().unwrap().push(hosted);
    let parse = |value: &Value| Catalog::parse(&serde_json::to_vec(value).unwrap());
    assert_eq!(parse(&doc).unwrap().entries.len(), 5);
    let mut record = Record {
        url: "https://catalog.example/manifest.json".into(),
        check: Check::default(),
        document: None,
        hosted: BTreeMap::new(),
    };
    record.check(0, RefreshInterval::EveryOpen, |_| {
        Ok(serde_json::to_vec(&doc).unwrap())
    });
    record.check(1, RefreshInterval::EveryOpen, |_| Ok(document()));
    let mut switched: Value = serde_json::from_slice(&document()).unwrap();
    switched["models"][0]["id"] = json!("online");
    record.check(2, RefreshInterval::EveryOpen, |_| {
        Ok(serde_json::to_vec(&switched).unwrap())
    });
    assert!(record
        .check
        .error
        .as_deref()
        .unwrap()
        .contains("execution location"));
    assert_eq!(record.check.last_success, Some(1));
    for patch in [
        json!({"endpoint":"http://127.0.0.1:8765"}),
        json!({"input":"pcm-f32le-44100-mono"}),
        json!({"endpoint":"https://192.168.1.1/" }),
        json!({"endpoint":"https://other.example/api?token=private"}),
        json!({"endpoint":"https://try.example/../other"}),
        json!({"retention":" "}),
        json!({"privacy":"bad\ntext"}),
        json!({"command":"bad"}),
        json!({"fileName":"other.gguf"}),
        json!({"capabilities":{}}),
    ] {
        let mut bad = doc.clone();
        bad["models"][4]
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(parse(&bad).is_err(), "{patch}");
    }
}
