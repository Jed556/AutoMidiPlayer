mod service;
use super::*;
use crate::converter::{
    devices::Processing,
    drafts::Status,
    jobs::{self, Command},
};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};
use tauri::async_runtime::block_on;

fn example(base: &str) -> Value {
    json!({
        "id":"default","name":"Default","version":"1.0.0","templateVersion":"0.1.0",
        "schemaVersion":1,"protocolVersion":1,"defaultModel":"medium",
        "models":[{"id":"medium","name":"Medium","engine":"local","revision":"one",
            "input":"pcm-f32le-16000-mono","endpoint":base,
            "capabilities":{"progressive":true,"instrumentTargeting":false,"pause":true,"cancel":false,"resume":false},
            "license":{"id":"example","attribution":"fixture","url":"https://example.com/","noticeUrl":"https://example.com/notice"}}]
    })
}

fn choices(c: &Converter) -> Vec<Value> {
    serde_json::to_value(c.snapshot().unwrap().models).unwrap()["choices"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn scan_never_probes_unapproved_manifests_or_deletes_linked_files() {
    let dir = tempfile::tempdir().unwrap();
    let c = Converter::new(dir.path().into());
    let folder = dir.path().join("Models").join("Example");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("manifest.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let original = example(&endpoint);
    write(&file, &original).unwrap();
    c.addon(Action::Scan).unwrap();
    let items = choices(&c);
    assert_eq!(items.len(), 4);
    let custom = &items[3];
    let key = custom["entry"]["id"].as_str().unwrap();
    assert!(key.starts_with("local:") && key.ends_with(":default:medium"));
    assert_eq!(custom["local"]["requiresApproval"], true);
    assert_eq!(custom["local"]["available"], false);
    let source = custom["local"]["source"].as_str().unwrap().to_string();
    assert!(c
        .addon(Action::Approve {
            source: source.clone(),
            endpoint: "http://127.0.0.1:1234".into()
        })
        .is_err());
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    c.addon(Action::Remove { source }).unwrap();
    let next = Converter::new(dir.path().into());
    next.addon(Action::Scan).unwrap();
    assert_eq!(choices(&next).len(), 3);
    assert_eq!(read::<Value>(&file).unwrap().unwrap(), original);
    for path in [folder, file] {
        assert_eq!(
            next.addon(Action::Add { path })
                .unwrap()
                .selected
                .as_deref(),
            Some(key)
        );
        assert_eq!(choices(&next).len(), 4);
    }
}

#[test]
fn an_unavailable_file_stays_unavailable_before_the_first_scan_on_restart() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("manifest.json");
    let mut doc = example("http://127.0.0.1:8765");
    let mut missing = doc["models"][0].clone();
    let file = missing.as_object_mut().unwrap();
    file.remove("endpoint");
    file.remove("input");
    file.insert("id".into(), json!("missing"));
    file.insert("engine".into(), json!("muscriptor.cpp"));
    file.insert("localPath".into(), json!("missing.gguf"));
    file.insert("bytes".into(), json!(20));
    file.insert("sha256".into(), json!("0".repeat(64)));
    doc["models"].as_array_mut().unwrap().push(missing);
    write(&path, &doc).unwrap();
    let c = Converter::new(root.path().into());
    c.addon(Action::Add { path }).unwrap();
    let before = choices(&c);
    assert_eq!(before[4]["local"]["available"], false);
    assert!(before[4]["local"]["error"]
        .as_str()
        .unwrap()
        .contains("missing"));
    drop(c);
    let reopened = Converter::new(root.path().into());
    assert_eq!(choices(&reopened)[4]["local"], before[4]["local"]);
}

#[test]
fn reject_remote_endpoints_commands_directory_escape_and_invalid_models() {
    for bad in [
        "https://example.com",
        "http://192.168.1.1:80",
        "http://127.0.0.1:0",
        "localhost:70000",
        "localhost:+80",
        "localhost:000008",
        "http://127.0.0.1:8888@evil.org",
        "127.0.0.1:1/../admin",
        "http://localhost:42/%2e",
        "http://localhost:5/?api-key=a",
        "file:///tmp/a",
        "http://local.example:8080",
        "http://127.0.0.1:88/#fragment",
        "[::ffff:192.0.2.1]:8080",
    ] {
        assert!(http::address(bad).is_err(), "{bad}");
    }
    assert_eq!(
        http::address("http://localhost:8000/v1/manifest.json").unwrap(),
        "http://127.0.0.1:8000/v1"
    );
    assert_eq!(http::address("[::1]:8080").unwrap(), "http://[::1]:8080");
    let dir = tempfile::tempdir().unwrap();
    let c = Converter::new(dir.path().into());
    let file = dir.path().join("unsafe.json");
    let doc = example("http://127.0.0.1:5000");
    for (field, value) in [
        ("endpoint", json!("http://example.com:80")),
        ("command", json!("run me")),
        ("localPath", json!("../model.gguf")),
        ("input", json!("path")),
        ("license", json!(null)),
    ] {
        let mut bad = doc.clone();
        bad["models"][0][field] = value;
        write(&file, &bad).unwrap();
        assert!(c.addon(Action::Add { path: file.clone() }).is_err());
    }
    let wrong = dir.path().join("unrelated.gguf");
    fs::write(&wrong, [0; 128]).unwrap();
    let message = c.addon(Action::Add { path: wrong }).err().unwrap();
    assert!(message.contains("MuScriptor") && message.contains("local API"));
    assert_eq!(choices(&c).len(), 3);
}

#[test]
fn no_redirects_when_adding_services() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let destination = target.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 2048];
        let count = stream.read(&mut buf).unwrap();
        assert!(std::str::from_utf8(&buf[..count])
            .unwrap()
            .starts_with("GET /manifest.json "));
        write!(stream, "HTTP/1.1 302 Found\r\nLocation: http://{destination}/manifest.json\r\nContent-Length: 0\r\n\r\n").unwrap();
    });
    assert!(http::Api::new(&endpoint).unwrap().manifest().is_err());
    server.join().unwrap();
    target.set_nonblocking(true).unwrap();
    assert_eq!(
        target.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

fn recording(c: &Converter, dir: &Path) -> String {
    // One isolated A4 test signal, no music or external files.
    let path = dir.join("private source name.wav");
    let length = 16000u32 * 10 * 2;
    let mut wav = b"RIFF".to_vec();
    wav.extend((length + 36).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(16000u32.to_le_bytes());
    wav.extend(32000u32.to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend(length.to_le_bytes());
    for i in 0..length / 2 {
        let wave = (i as f64 * 440. * std::f64::consts::TAU / 16000.).sin();
        wav.extend(((wave * 8000.) as i16).to_le_bytes());
    }
    fs::write(&path, wav).unwrap();
    c.import(vec![path]).ids.remove(0)
}

fn request(key: &str, entry: &Value, version_id: Option<String>) -> jobs::Request {
    jobs::Request {
        action: jobs::Action::Convert,
        draft_id: Some(key.to_string()),
        version_id,
        model_id: entry["id"].as_str().unwrap().into(),
        sha256: entry["sha256"].as_str().unwrap().into(),
        instruments: vec![],
        protect: Default::default(),
        can_pause: entry["capabilities"]["pause"].as_bool(),
        upload: None,
    }
}

fn wait(c: &Converter, check: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let p = serde_json::to_value(c.progress().unwrap()).unwrap();
        if check(&p) {
            return p;
        }
        assert!(Instant::now() < deadline, "progress timed out: {p}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "run the local amp-model-template example and supply AMP_PROVIDER_DEMO"]
fn local_api_examples_share_review_pause_restart_and_cancel() {
    let temp = tempfile::tempdir().unwrap();
    let c = Converter::new(temp.path().into());
    let key = recording(&c, temp.path());
    let address = std::env::var("AMP_PROVIDER_DEMO").unwrap();
    c.addon(Action::Connect { address }).unwrap();
    let list = choices(&c);
    let progressive = &list[3]["entry"];
    let final_only = &list[4]["entry"];
    assert_eq!(list[3]["local"]["available"], true);
    let id = thread::scope(|scope| {
        let task = scope
            .spawn(|| block_on(c.execute(request(&key, progressive, None), Processing::default())));
        let status = wait(&c, |p| p["live"]["notes"].as_u64().unwrap_or(0) > 0);
        let attempt = status["attempt"].as_str().unwrap();
        let id = status["versionId"].as_str().unwrap().to_owned();
        assert!(c.updates(key.clone(), id.clone(), 0).unwrap().is_some());
        c.control(attempt, Command::Pause, Processing::default())
            .unwrap();
        let paused = wait(&c, |p| p["stage"] == "paused");
        // Opt into a real wait longer than the demo's five-minute expiry.
        // A paused provider should survive an idle countdown or a long game.
        if std::env::var_os("AMP_PROVIDER_LONG_PAUSE").is_some() {
            thread::sleep(Duration::from_secs(325));
            let after = serde_json::to_value(c.progress().unwrap()).unwrap();
            assert_eq!(after["stage"], "paused");
            assert_eq!(after["live"]["revision"], paused["live"]["revision"]);
        }
        c.control(attempt, Command::Continue, Processing::default())
            .unwrap();
        wait(&c, |p| p["stage"] == "running");
        c.control(attempt, Command::Park, Processing::default())
            .unwrap();
        task.join().unwrap().unwrap();
        id
    });
    assert!(!c
        .store()
        .unwrap()
        .preview_result(&key, &id)
        .unwrap()
        .tracks
        .is_empty());
    let c = Converter::new(temp.path().into());
    assert_eq!(choices(&c)[3]["local"]["available"], false);
    c.addon(Action::Scan).unwrap();
    assert!(c.progress().unwrap().is_none());
    assert_eq!(
        c.store().unwrap().draft(&key).unwrap().versions[0].status,
        Status::Paused
    );
    block_on(c.execute(
        request(&key, progressive, Some(id.clone())),
        Processing::default(),
    ))
    .unwrap();
    block_on(c.execute(request(&key, final_only, None), Processing::default())).unwrap();
    {
        let store = c.store().unwrap();
        let draft = store.draft(&key).unwrap();
        assert_eq!(draft.versions.len(), 2);
        assert!(draft
            .versions
            .iter()
            .all(|v| v.status == Status::Complete && v.parts.len() == 1));
        let score = store.result(&key, &id).unwrap();
        assert_eq!(score, store.result(&key, &draft.versions[1].id).unwrap());
        assert_eq!(score.tracks[0].notes.len(), 10);
        assert!(score.tracks[0].notes.iter().all(|n| n.pitch == 69));
    }
    thread::scope(|scope| {
        let task = scope
            .spawn(|| block_on(c.execute(request(&key, progressive, None), Processing::default())));
        let status = wait(&c, |p| p["live"]["notes"].as_u64().unwrap_or(0) > 0);
        c.control(
            status["attempt"].as_str().unwrap(),
            Command::Stop,
            Processing::default(),
        )
        .unwrap();
        assert!(task.join().unwrap().is_err());
    });
    assert_eq!(
        c.store().unwrap().draft(&key).unwrap().versions[2].status,
        Status::Stopped
    );
}

#[test]
#[ignore = "requires the installed Medium model and staged worker"]
fn local_medium_links_and_converts_without_copying_weights() {
    let dir = tempfile::tempdir().unwrap();
    let c = Converter::new(dir.path().into());
    let catalog = PathBuf::from(std::env::var_os("AMP_TRANSCRIBER_CATALOG").unwrap());
    let medium = catalog.with_file_name("muscriptor-medium-f16.gguf");
    let key = recording(&c, dir.path());
    c.addon(Action::Add {
        path: medium.clone(),
    })
    .unwrap();
    let list = choices(&c);
    assert_eq!(list[3]["local"]["available"], true);
    assert_eq!(list[3]["entry"]["sha256"], list[1]["entry"]["sha256"]);
    block_on(c.execute(
        request(&key, &list[3]["entry"], None),
        Processing::default(),
    ))
    .unwrap();
    assert_eq!(
        c.store().unwrap().draft(&key).unwrap().versions[0].status,
        Status::Complete
    );
    c.addon(Action::Remove {
        source: list[3]["local"]["source"].as_str().unwrap().into(),
    })
    .unwrap();
    assert!(medium.is_file());
    c.addon(Action::Add { path: catalog }).unwrap();
    let list = choices(&c);
    assert_eq!(list[4]["local"]["available"], true);
    assert_eq!(list[4]["entry"]["sha256"], list[1]["entry"]["sha256"]);
    assert_ne!(list[4]["entry"]["id"], list[1]["entry"]["id"]);
}
