use super::*;

#[test]
fn reject_an_untrusted_server_job_id() {
    let job = JobRecord {
        attempt: "a".repeat(32),
        job_id: Some("../other".into()),
        endpoint: "https://demo.test".into(),
        provider: "Test".into(),
        capabilities: Capabilities {
            progressive: true,
            pause: true,
            cancel: true,
            resume: true,
            instrument_targeting: false,
        },
        uploaded: false,
        sequence: 0,
        stop: None,
    };
    assert!(job.path().is_err());
}

use crate::converter::addons::Action as Addon;
use serde_json::{json, Value};
use tauri::async_runtime::block_on;

struct Fixture {
    _temp: tempfile::TempDir,
    c: Converter,
    key: String,
    model: String,
    digest: String,
    url: String,
}

impl Fixture {
    fn new(scenario: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let c = Converter::new(temp.path().into());
        let url = format!(
            "{}/{scenario}",
            std::env::var("AMP_TEST_HOSTED_BASE").unwrap()
        );
        let change = c
            .addon(Addon::Subscribe {
                address: format!("{url}/manifest.json"),
                model: None,
            })
            .unwrap();
        assert!(change.warnings.is_empty(), "{:?}", change.warnings);
        let model = change.selected.unwrap();
        let list = serde_json::to_value(c.snapshot().unwrap()).unwrap();
        let choice = list["models"]["choices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["entry"]["id"] == model)
            .unwrap();
        assert_eq!(choice["published"]["error"], Value::Null, "{choice}");
        let digest = choice["entry"]["sha256"].as_str().unwrap().to_owned();
        let imported = c.import(vec![std::env::var_os("AMP_TEST_HOSTED_AUDIO")
            .unwrap()
            .into()]);
        assert!(imported.errors.is_empty(), "{:?}", imported.errors);
        let key = imported.ids[0].clone();
        Self {
            _temp: temp,
            c,
            key,
            model,
            digest,
            url,
        }
    }

    fn request(&self) -> Request {
        Request {
            action: super::super::Action::Convert,
            model_id: self.model.clone(),
            sha256: self.digest.clone(),
            draft_id: Some(self.key.clone()),
            version_id: None,
            instruments: vec![],
            can_pause: None,
            protect: Default::default(),
            upload: None,
        }
    }

    fn approve(&self) -> Request {
        let mut req = self.request();
        let offer = self.c.upload_offer(&req).unwrap();
        assert_eq!(offer.recording, "private recording.webm");
        assert_eq!(offer.endpoint, self.url);
        assert_eq!(offer.retention.as_deref(), Some("One hour"));
        req.upload = Some(offer.token);
        req
    }

    fn run(&self, req: Request) -> Result<()> {
        block_on(self.c.execute(req, Processing::default()))
    }

    fn version(&self) -> Version {
        let mut draft = self.c.store().unwrap().draft(&self.key).unwrap();
        assert_eq!(draft.versions.len(), 1);
        draft.versions.remove(0)
    }

    fn restart(&mut self) {
        self.c = Converter::new(self._temp.path().into());
    }

    fn sync(&self) {
        self.c.remote_action(Action::Sync).unwrap();
        self.wait(|p| p.is_null());
    }

    fn wait(&self, check: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let p = serde_json::to_value(self.c.progress().unwrap()).unwrap();
            if check(&p) {
                return p;
            }
            assert!(Instant::now() < deadline, "Unexpected progress: {p}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn metrics(&self) -> Value {
        Api::hosted(&self.url).unwrap().query("metrics", 5).unwrap()
    }
}

#[test]
#[ignore = "run node scripts/test-hosted-provider.mjs"]
fn hosted_https_contract() {
    check_model_link();
    check_deferred_upload();
    check_downloads();
    check_source_refresh();
    check_unconfirmed_operations();
    let f = Fixture::new("consent");
    assert!(f.run(f.request()).is_err());
    let mut req = f.approve();
    f.c.remote_action(Action::Revoke {
        token: req.upload.clone().unwrap(),
    })
    .unwrap();
    assert!(f.run(req).is_err());
    req = f.approve();
    req.instruments.push("flute".into());
    assert!(f.run(req).is_err());
    // Even a failed preflight consumes the approval.
    let mut busy = f.approve();
    let lease = busy.upload.clone();
    let (slot, _) = f.c.reserve(&f.request()).unwrap();
    assert!(f.run(busy).is_err());
    drop(slot);
    busy = f.request();
    busy.upload = lease;
    assert!(f.run(busy).is_err());
    let req = f.approve();
    f.c.addon(Addon::RefreshPublished {
        manual: true,
        source: None,
    })
    .unwrap();
    assert!(f.run(req).is_err());
    assert_eq!(f.metrics()["audio"], 0);
    assert_eq!(f.metrics()["creates"], 0);

    // A change to terms on the same host also invalidates the offer.
    let f = Fixture::new("new-terms");
    let req = f.approve();
    f.c.addon(Addon::RefreshPublished {
        manual: true,
        source: None,
    })
    .unwrap();
    assert!(f.run(req).is_err());
    assert_eq!(f.metrics()["audio"], 0);
    assert_eq!(f.metrics()["creates"], 0);

    let f = Fixture::new("redirect");
    assert!(f.run(f.approve()).is_err());
    assert_eq!(f.metrics()["redirected"], 0);
    assert_eq!(f.metrics()["audio"], 0);
    assert_eq!(f.version().status, Status::Unknown);

    let mut f = Fixture::new("lost");
    assert!(f.run(f.approve()).is_err());
    assert_eq!(f.version().status, Status::Unknown);
    assert!(f.version().remote.unwrap().job_id.is_none());
    f.restart();
    f.sync();
    assert_eq!(f.version().status, Status::Expired);
    assert_eq!(
        f.version().remote.unwrap().job_id.as_deref(),
        Some("server-lost")
    );
    assert_eq!(f.metrics()["creates"], 1);
    assert_eq!(f.metrics()["audio"], 0);

    for scenario in ["running", "interrupted", "complete", "offline"] {
        let mut f = Fixture::new(scenario);
        let request = f.approve();
        let token = request.upload.clone();
        assert!(f.run(request).is_err());
        let v = f.version();
        assert_eq!(v.status, Status::Unknown);
        assert_eq!(v.remote.as_ref().unwrap().sequence, 1);
        let metrics = f.metrics();
        assert_eq!(metrics["creates"], 1);
        assert!(metrics["audio"].as_u64().unwrap() > 0);
        let mut reused = f.request();
        reused.upload = token;
        assert!(f.run(reused).is_err());
        f.restart();
        f.sync();
        if scenario == "offline" {
            assert_eq!(f.version().status, Status::Unknown);
            f.sync();
        }
        if scenario == "interrupted" {
            assert_eq!(f.version().status, Status::Interrupted);
            assert_eq!(f.metrics()["continues"], 0);
            let mut req = f.request();
            req.version_id = Some(v.id.clone());
            f.run(req).unwrap();
        }
        let reviewed = f.version();
        assert_eq!(
            reviewed.status,
            Status::Complete,
            "{scenario}: {:?}",
            reviewed.error
        );
        assert_eq!(reviewed.remote.unwrap().sequence, 2);
        let result = f.c.store().unwrap().result(&f.key, &v.id).unwrap();
        assert_eq!(result.tracks[0].notes.len(), 2);
        f.sync();
        assert_eq!(f.metrics()["creates"], 1);
        assert_eq!(f.metrics()["audio"], metrics["audio"]);
    }

    for scenario in [
        "stop",
        "pending",
        "rejected",
        "unsupported",
        "pause",
        "lost-stop",
    ] {
        let mut f = Fixture::new(scenario);
        thread::scope(|scope| {
            let worker = scope.spawn(|| f.run(f.approve()));
            let p = f.wait(|p| p["live"]["notes"] == 1);
            let attempt = p["attempt"].as_str().unwrap();
            let control = |kind| f.c.control(attempt, kind, Processing::default());
            if scenario == "pause" {
                control(Command::Pause).unwrap();
                f.wait(|p| p["stage"] == "paused");
                assert_eq!(f.version().status, Status::Paused);
                control(Command::Continue).unwrap();
                f.wait(|p| p["stage"] == "running");
            }
            let stop = control(Command::Stop);
            if scenario == "unsupported" {
                assert!(stop.is_err());
                assert_eq!(f.metrics()["cancels"], 0);
                let _: Value = Api::hosted(&f.url)
                    .unwrap()
                    .post("end", &json!({}))
                    .unwrap();
                worker.join().unwrap().unwrap();
                assert_eq!(f.version().status, Status::Complete);
            } else {
                assert!(worker.join().unwrap().is_err());
                if matches!(scenario, "pending" | "rejected" | "lost-stop") {
                    assert!(stop.is_err());
                    let v = f.version();
                    assert_eq!(v.status, Status::Unknown);
                    assert_eq!(v.notes, 1);
                    assert!(
                        v.remote.unwrap().stop
                            == Some(if matches!(scenario, "pending" | "lost-stop") {
                                Stop::Pending
                            } else {
                                Stop::Rejected
                            })
                    );
                } else {
                    stop.unwrap();
                    assert_eq!(f.version().status, Status::Stopped);
                }
            }
        });
        if scenario == "lost-stop" {
            f.restart();
            f.sync();
            assert_eq!(f.version().status, Status::Stopped);
            assert_eq!(f.metrics()["cancels"], 1);
        } else if scenario == "pending" {
            f.restart();
            f.sync();
            assert_eq!(f.version().status, Status::Unknown);
            assert!(f.version().remote.unwrap().stop == Some(Stop::Pending));
            assert!(f
                .c
                .remote_action(Action::Stop {
                    draft_id: f.key.clone(),
                    version_id: f.version().id,
                })
                .is_err());
            f.sync();
            assert_eq!(f.version().status, Status::Stopped);
            assert!(f.version().remote.unwrap().stop.is_none());
            assert_eq!(f.metrics()["cancels"], 1);
        } else if scenario == "rejected" {
            let _: Value = Api::hosted(&f.url)
                .unwrap()
                .post("end", &json!({}))
                .unwrap();
            f.restart();
            f.sync();
            assert_eq!(f.version().status, Status::Complete);
            assert_eq!(f.metrics()["cancels"], 1);
        }
    }
}

fn check_model_link() {
    let temp = tempfile::tempdir().unwrap();
    let converter = Converter::new(temp.path().into());
    let base = format!(
        "{}/model-link",
        std::env::var("AMP_TEST_HOSTED_BASE").unwrap()
    );
    let address = format!("{base}/manifest.json");
    let metrics = || -> Value { Api::hosted(&base).unwrap().query("metrics", 5).unwrap() };
    let subscribe = |model: &str| {
        converter.addon(Addon::Subscribe {
            address: address.clone(),
            model: Some(model.into()),
        })
    };
    assert!(subscribe("published:elsewhere:demo").is_err());
    assert_eq!(metrics()["metadata"], 0);
    assert!(subscribe("missing").is_err());
    assert_eq!(metrics()["probes"], 0);
    let snapshot = || serde_json::to_value(converter.snapshot().unwrap()).unwrap();
    assert_eq!(snapshot()["models"]["sources"], json!([]));
    let selected = subscribe("second").unwrap().selected.unwrap();
    let state = snapshot();
    let sources = state["models"]["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["url"], address);
    assert_eq!(sources[0]["defaultModel"], "demo");
    assert_eq!(
        selected,
        format!("{}:second", sources[0]["source"].as_str().unwrap())
    );
    assert_eq!(
        subscribe("second").unwrap().selected.as_deref(),
        Some(selected.as_str())
    );
    assert_eq!(snapshot()["models"]["sources"].as_array().unwrap().len(), 1);
    let result = metrics();
    assert_eq!(result["downloads"], 0);
    assert_eq!(result["creates"], 0);
    assert_eq!(result["audio"], 0);
}

fn check_deferred_upload() {
    use std::fs;
    let f = Fixture::new("changed-recording");
    let path = f._temp.path().join("private recording.webm");
    fs::copy(std::env::var_os("AMP_TEST_HOSTED_AUDIO").unwrap(), &path).unwrap();
    let info = AudioInfo::inspect(&path).unwrap();
    assert!(f
        .c
        .store()
        .unwrap()
        .locate(&f.key, &path, info.clone())
        .unwrap());
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    let mut request = f.approve();
    request.can_pause = Some(true);
    request.protect.song = true;
    f.c.configure(&json!({"midiTranscription":{"resumeDelaySeconds":0}}));
    f.c.observe_song(true);
    thread::scope(|scope| {
        let worker = scope.spawn(|| f.run(request));
        f.wait(|p| p["stage"] == "paused" && p["versionId"].is_null());
        fs::write(&path, bytes).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        f.c.observe_song(false);
        info.validate_link(&path).unwrap();
        assert!(worker
            .join()
            .unwrap()
            .unwrap_err()
            .contains("recording changed"));
    });
    assert_eq!(f.metrics()["creates"], 0);
    assert_eq!(f.metrics()["audio"], 0);
    assert!(f
        .c
        .store()
        .unwrap()
        .draft(&f.key)
        .unwrap()
        .versions
        .is_empty());
}

fn check_source_refresh() {
    let f = Fixture::new("stale");
    let other = format!("{}/peer", std::env::var("AMP_TEST_HOSTED_BASE").unwrap());
    f.c.addon(Addon::Subscribe {
        address: format!("{other}/manifest.json"),
        model: None,
    })
    .unwrap();
    let peer = || -> Value { Api::hosted(&other).unwrap().query("metrics", 5).unwrap() };
    let open = || {
        f.c.addon(Addon::RefreshPublished {
            manual: false,
            source: None,
        })
        .unwrap()
    };

    // Daily reuses both catalogs but still checks that each service is reachable.
    f.c.configure(&json!({"midiTranscription":{"catalogRefreshInterval":"daily"}}));
    assert!(open().warnings.is_empty());
    for metrics in [peer(), f.metrics()] {
        assert_eq!(metrics["metadata"], 1);
        assert_eq!(metrics["probes"], 2);
    }
    let source = crate::converter::published::split(&f.model).unwrap().0;
    for attempt in 1..=2 {
        let change =
            f.c.addon(Addon::RefreshPublished {
                manual: true,
                source: Some(source.into()),
            })
            .unwrap();
        assert_eq!(change.warnings.len(), 1);
        assert!(f.c.store().unwrap().hosted(&f.model, &f.digest).is_ok());
        assert_eq!(f.metrics()["metadata"], 1 + attempt);
        assert_eq!(peer()["metadata"], 1);
        assert_eq!(peer()["probes"], 2);
    }

    // Every open fetches both catalogs, keeping the last working one on failure.
    f.c.configure(&json!({"midiTranscription":{"catalogRefreshInterval":"everyOpen"}}));
    assert_eq!(open().warnings.len(), 1);
    assert_eq!(peer()["metadata"], 2);
    assert_eq!(peer()["probes"], 3);
    assert_eq!(f.metrics()["metadata"], 4);
    assert_eq!(f.metrics()["probes"], 5);
    assert!(f.c.store().unwrap().hosted(&f.model, &f.digest).is_ok());
    assert_eq!(f.metrics()["audio"], 0);
    assert_eq!(peer()["audio"], 0);
}

fn check_downloads() {
    if std::env::var("AMP_TEST_HOSTED_DETTATO").as_deref() == Ok("yes") {
        // No pre-existing weights or engine in this profile. Published
        // add-ons must use the HTTPS path even when local staging is enabled.
        let mut f = Fixture::new("native-package");
        let initial = f.metrics();
        assert_eq!(initial["downloads"], 0);
        assert!(initial["workers"].is_null());
        let mut job = f.request();
        job.action = super::super::Action::DownloadAndConvert;
        f.run(job).unwrap();
        assert_eq!(f.version().status, Status::Complete);
        assert!(f.version().remote.is_none());
        f.restart();
        let hw = f.c.engine_hardware(&f.model, &f.digest).unwrap();
        assert_eq!(hw.instruments.len(), 74);
        let library = f.c.store().unwrap().installations(&f.model).unwrap();
        assert!(hw.worker.unwrap().starts_with(library.root.join("workers")));
        assert!(library.receipts().unwrap()[0].managed);
        let usage = f.metrics();
        assert_eq!(usage["workers"], 1);
        assert_eq!(usage["downloads"], 1);
        assert_eq!(usage["audio"], 0);
        assert_eq!(usage["creates"], 0);
    }
    for name in ["corrupt", "incompatible", "broken-download", "weights"] {
        if name == "weights" && std::env::var("AMP_TEST_HOSTED_WEIGHTS").as_deref() != Ok("yes") {
            continue;
        }
        let f = Fixture::new(name);
        assert_eq!(f.metrics()["downloads"], 0);
        let mut req = f.request();
        req.draft_id = None;
        req.action = super::super::Action::Download;
        let result = f.run(req);
        assert_eq!(f.metrics()["downloads"], 1);
        let library = f.c.store().unwrap().installations(&f.model).unwrap();
        if name == "weights" {
            result.unwrap();
            assert_eq!(library.receipts().unwrap().len(), 1);
            let settings = Processing {
                processing_device: "cpu".into(),
                cpu_threads: NonZeroUsize::new(2),
            };
            block_on(f.c.execute(f.request(), settings)).unwrap();
            let v = f.version();
            assert_eq!(v.status, Status::Complete);
            assert_eq!(v.model.unwrap().model, f.model);
            assert!(v.remote.is_none());
            let mut req = f.request();
            req.draft_id = None;
            req.action = super::super::Action::Delete;
            f.run(req).unwrap();
            assert_eq!(f.version().status, Status::Complete);
        } else {
            assert!(result.is_err());
        }
        assert_eq!(f.metrics()["audio"], 0);
        assert_eq!(f.metrics()["creates"], 0);
        assert!(library.receipts().unwrap().is_empty());
        for path in std::fs::read_dir(library.root).unwrap().flatten() {
            assert!(!matches!(
                path.path().extension().and_then(|s| s.to_str()),
                Some("part" | "gguf")
            ));
        }
    }
}

fn check_unconfirmed_operations() {
    for name in [
        "wrong-attempt",
        "wrong-capabilities",
        "wrong-type",
        "lost-audio",
        "wrong-offset",
        "wrong-job",
    ] {
        let f = Fixture::new(name);
        assert!(f.run(f.approve()).is_err());
        let sent = f.metrics()["audio"].as_u64().unwrap();
        assert_eq!(f.version().status, Status::Unknown);
        match name {
            "lost-audio" => {
                f.sync();
                assert_eq!(f.version().status, Status::Incomplete);
                assert_eq!(sent, 1);
                f.c.remote_action(Action::Stop {
                    draft_id: f.key.clone(),
                    version_id: f.version().id,
                })
                .unwrap();
                assert_eq!(f.version().status, Status::Stopped);
                assert_eq!(f.metrics()["cancels"], 1);
            }
            "wrong-offset" => assert_eq!(sent, 1),
            "wrong-job" => {
                f.sync();
                assert_eq!(f.version().status, Status::Unknown);
                assert_eq!(f.version().remote.unwrap().sequence, 1);
            }
            _ => assert_eq!(sent, 0),
        }
        assert_eq!(f.metrics()["audio"], sent);
        assert_eq!(f.metrics()["creates"], 1);
    }
    let f = Fixture::new("final");
    f.run(f.approve()).unwrap();
    assert_eq!(f.version().status, Status::Complete);
    assert_eq!(f.version().remote.unwrap().sequence, 1);
    for name in ["paused-restart", "pause-refused"] {
        let mut f = Fixture::new(name);
        thread::scope(|scope| {
            let worker = scope.spawn(|| f.run(f.approve()));
            let p = f.wait(|p| p["live"]["notes"] == 1);
            let attempt = p["attempt"].as_str().unwrap();
            f.c.control(attempt, Command::Park, Processing::default())
                .map_or_else(
                    |_| assert_eq!(name, "pause-refused"),
                    |_| assert_eq!(name, "paused-restart"),
                );
            assert_eq!(worker.join().unwrap().is_ok(), name == "paused-restart");
        });
        if name == "pause-refused" {
            assert_eq!(f.version().status, Status::Unknown);
            continue;
        }
        let sent = f.metrics()["audio"].clone();
        {
            let store = f.c.store().unwrap();
            let mut draft = store.draft(&f.key).unwrap();
            draft.path = f._temp.path().join("missing.webm");
            store.save(&draft).unwrap();
        }
        f.restart();
        f.sync();
        assert_eq!(f.version().status, Status::Paused);
        assert_eq!(f.metrics()["continues"], 0);
        let mut req = f.request();
        req.version_id = Some(f.version().id);
        f.run(req).unwrap();
        assert_eq!(f.version().status, Status::Complete);
        assert_eq!(f.metrics()["continues"], 1);
        assert_eq!(f.metrics()["audio"], sent);
        assert_eq!(f.metrics()["creates"], 1);
    }
}
