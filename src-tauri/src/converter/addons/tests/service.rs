//! A loopback fixture exercises the real HTTP client and draft store without
//! external packages, an installed worker, network access or model weights.
use super::*;
use std::{
    io::{BufRead, BufReader},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

struct Server {
    endpoint: String,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Server {
    fn new(mut handler: impl FnMut(&str, &str, &[u8]) -> Value + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let base = endpoint.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let closed = stop.clone();
        let handle = thread::spawn(move || {
            while !closed.load(Ordering::Acquire) {
                let Ok((mut client, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(3));
                    continue;
                };
                client.set_nonblocking(false).unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut buf = BufReader::new(&client);
                let mut line = String::new();
                buf.read_line(&mut line).unwrap();
                let mut length = 0usize;
                for header in buf.by_ref().lines() {
                    let header = header.unwrap();
                    if header.is_empty() {
                        break;
                    }
                    if let Some((key, value)) = header.split_once(':') {
                        if key.eq_ignore_ascii_case("content-length") {
                            length = value.trim().parse().unwrap();
                        }
                    }
                }
                assert!(length <= 256 * 1024);
                let mut bytes = vec![0; length];
                buf.read_exact(&mut bytes).unwrap();
                let route = line.trim().strip_suffix(" HTTP/1.1").unwrap();
                let response = handler(&base, route, &bytes).to_string();
                write!(client, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{response}", response.len()).unwrap();
            }
        });
        Self {
            stop,
            endpoint,
            handle: Some(handle),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.handle.take().unwrap().join().unwrap();
    }
}

#[test]
fn manifest_services_need_approval_and_new_addresses_lose_it() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let observed = requests.clone();
    let server = Server::new(move |host, route, body| {
        assert_eq!(route, "GET /manifest.json");
        assert!(body.is_empty());
        observed.lock().unwrap().push(route.to_string());
        example(host)
    });
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let path = other.path().join("manifest.json");
    write(&path, &example(&server.endpoint)).unwrap();
    let c = Converter::new(dir.path().into());
    c.addon(Action::Add { path: path.clone() }).unwrap();
    c.addon(Action::Scan).unwrap();
    assert!(requests.lock().unwrap().is_empty());
    let source = choices(&c)[0]["local"]["source"]
        .as_str()
        .unwrap()
        .to_owned();
    c.addon(Action::Approve {
        source: source.clone(),
        endpoint: server.endpoint.clone(),
    })
    .unwrap();
    assert_eq!(choices(&c)[0]["local"]["available"], true);
    assert_eq!(requests.lock().unwrap().len(), 1);
    let reopened = Converter::new(dir.path().into());
    assert_eq!(choices(&reopened)[0]["local"]["available"], false);
    reopened.addon(Action::Scan).unwrap();
    assert_eq!(choices(&reopened)[0]["local"]["available"], true);
    assert_eq!(requests.lock().unwrap().len(), 2);
    drop(server);
    reopened.addon(Action::Scan).unwrap();
    let offline = choices(&reopened);
    assert_eq!(offline[0]["local"]["available"], false);
    assert!(offline[0]["local"]["error"]
        .as_str()
        .unwrap()
        .contains("provider"));
    let replacement = Server::new(|_, _, _| panic!("contacted an unapproved address"));
    write(&path, &example(&replacement.endpoint)).unwrap();
    reopened.addon(Action::Scan).unwrap();
    assert_eq!(choices(&reopened)[0]["local"]["requiresApproval"], true);
    reopened.addon(Action::Remove { source }).unwrap();
    assert!(path.is_file());
}

#[test]
fn provider_rate_is_bound_to_the_selected_revision_before_upload() {
    let mut first = true;
    let server = Server::new(move |host, route, _| {
        assert_eq!(route, "GET /manifest.json");
        let mut doc = example(host);
        if !first {
            doc["models"][0]["input"] = json!("pcm-f32le-44100-mono");
        }
        first = false;
        doc
    });
    let dir = tempfile::tempdir().unwrap();
    let c = Converter::new(dir.path().into());
    let key = recording(&c, dir.path());
    c.addon(Action::Connect {
        address: server.endpoint.clone(),
    })
    .unwrap();
    let list = choices(&c);
    let req = request(&key, &list[0]["entry"], None);
    let result = block_on(c.execute(req, Processing::default()));
    assert!(result.unwrap_err().contains("provider changed"));
}

#[test]
fn local_provider_receives_requested_rate_and_original_rate() {
    let mut attempt = String::new();
    let mut received = 0;
    let server = Server::new(move |host, route, bytes| {
        let mut doc = example(host);
        doc["models"][0]["input"] = json!("pcm-f32le-44100-mono");
        if route == "GET /manifest.json" {
            return doc;
        }
        if route == "POST /jobs" {
            let job: Value = serde_json::from_slice(bytes).unwrap();
            assert_eq!(job["input"], "pcm-f32le-44100-mono");
            assert_eq!(job["sourceSampleRate"], 16000);
            assert_eq!(job["sampleCount"], 441000);
            assert_eq!(job["durationUs"], 10000000);
            attempt = job["attempt"].as_str().unwrap().to_string();
            return json!({"attempt":attempt, "state":"ready","capabilities":doc["models"][0]["capabilities"]});
        }
        if route == format!("PUT /jobs/{attempt}/audio?offset={received}") {
            assert_eq!(bytes.len() % 4, 0);
            received += bytes.len() / 4;
            return json!({"attempt":attempt, "state":"accepted", "receivedFrames":received});
        }
        if route == format!("POST /jobs/{attempt}/start") {
            assert_eq!(received, 441000);
            return json!({"attempt":attempt, "state":"running"});
        }
        assert_eq!(route, format!("GET /jobs/{attempt}/events?after=0"));
        json!({"attempt":attempt,"kind":"complete","sequence":1,"fraction":1,"throughUs":10000000,
               "tracks":[{"index":0,"name":"Piano","program":0,"notes":[{"startUs":0,"endUs":900000,"pitch":69}]}]})
    });
    let dir = tempfile::tempdir().unwrap();
    let c = Converter::new(dir.path().into());
    let key = recording(&c, dir.path());
    c.addon(Action::Connect {
        address: server.endpoint.clone(),
    })
    .unwrap();
    let list = choices(&c);
    let req = request(&key, &list[0]["entry"], None);
    block_on(c.execute(req, Processing::default())).unwrap();
}

#[test]
fn a_changed_handshake_sends_no_audio_or_paths() {
    let server = Server::new(|host, route, bytes| {
        let doc = example(host);
        if route == "GET /manifest.json" {
            return doc;
        }
        assert_eq!(route, "POST /jobs");
        let job: Value = serde_json::from_slice(bytes).unwrap();
        assert!(!job.to_string().contains("private"));
        assert_eq!(job["sampleCount"], 160000);
        assert_eq!(job["input"], "pcm-f32le-16000-mono");
        assert_eq!(job.as_object().unwrap().len(), 10);
        let mut caps = doc["models"][0]["capabilities"].clone();
        caps["cancel"] = json!(true);
        json!({"attempt":job["attempt"], "state":"ready", "capabilities":caps})
    });
    let dir = tempfile::tempdir().unwrap();
    let c = Converter::new(dir.path().into());
    let key = recording(&c, dir.path());
    c.addon(Action::Connect {
        address: server.endpoint.clone(),
    })
    .unwrap();
    let list = choices(&c);
    let result = block_on(c.execute(
        request(&key, &list[0]["entry"], None),
        Processing::default(),
    ));
    assert!(result.unwrap_err().contains("No audio was sent"));
    assert_eq!(
        c.store().unwrap().draft(&key).unwrap().versions[0].status,
        Status::Failed
    );
}

fn live_server(
    can_cancel: bool,
    after_batch: impl Fn(&str, &str) -> Value + Send + 'static,
) -> Server {
    let mut attempt = String::new();
    let mut received = 0;
    Server::new(move |host, route, bytes| {
        let mut doc = example(host);
        doc["models"][0]["capabilities"]["cancel"] = json!(can_cancel);
        if route == "GET /manifest.json" {
            return doc;
        }
        if route == "POST /jobs" {
            let job: Value = serde_json::from_slice(bytes).unwrap();
            attempt = job["attempt"].as_str().unwrap().to_string();
            return json!({"attempt":attempt, "state":"ready","capabilities":doc["models"][0]["capabilities"]});
        }
        if route == format!("PUT /jobs/{attempt}/audio?offset={received}") {
            received += bytes.len() / 4;
            return json!({"attempt":attempt, "state":"accepted", "receivedFrames":received});
        }
        if route == format!("POST /jobs/{attempt}/start") {
            assert_eq!(received, 160000);
            return json!({"attempt":attempt, "state":"running"});
        }
        if route == format!("GET /jobs/{attempt}/events?after=0") {
            return json!({"attempt":attempt,"kind":"batch","sequence":1,"fraction":0.1,"throughUs":1000000,
                "tracks":[{"index":0,"name":"Piano","program":0,"notes":[{"startUs":0,"endUs":900000,"pitch":69}]}]});
        }
        after_batch(&attempt, route)
    })
}

#[test]
fn confirmed_notes_survive_a_live_only_provider_failure() {
    let server = live_server(false, |attempt, route| {
        assert_eq!(route, format!("GET /jobs/{attempt}/events?after=1"));
        json!({"attempt":attempt,"kind":"error","message":"Fixture disconnected"})
    });
    let dir = tempfile::tempdir().unwrap();
    let c = Converter::new(dir.path().into());
    let key = recording(&c, dir.path());
    c.addon(Action::Connect {
        address: server.endpoint.clone(),
    })
    .unwrap();
    let list = choices(&c);
    let req = request(&key, &list[0]["entry"], None);
    let result = block_on(c.execute(req, Processing::default()));
    assert!(result.unwrap_err().contains("Fixture disconnected"));
    drop(server);
    let next = Converter::new(dir.path().into());
    let store = next.store().unwrap();
    let version = store.draft(&key).unwrap().versions.remove(0);
    assert_eq!(version.status, Status::Failed);
    assert!(!version.checkpoint.unwrap().can_resume);
    let result = store.preview_result(&key, &version.id).unwrap();
    assert_eq!(result.duration_us, 1_000_000);
    assert_eq!(result.tracks[0].notes[0].pitch, 69);
    assert!(store.result(&key, &version.id).is_err());
}

#[test]
fn a_refused_stop_does_not_confirm_game_playback_or_discard_the_preview() {
    let server = live_server(true, |attempt, route| {
        if route == format!("GET /jobs/{attempt}/events?after=1") {
            return json!({"attempt":attempt,"kind":"pending"});
        }
        assert_eq!(route, format!("POST /jobs/{attempt}/cancel"));
        json!({"attempt":attempt,"state":"refused"})
    });
    let dir = tempfile::tempdir().unwrap();
    let c = Converter::new(dir.path().into());
    let key = recording(&c, dir.path());
    c.addon(Action::Connect {
        address: server.endpoint.clone(),
    })
    .unwrap();
    let list = choices(&c);
    let req = request(&key, &list[0]["entry"], None);
    thread::scope(|scope| {
        let task = scope.spawn(|| block_on(c.execute(req, Processing::default())));
        let status = wait(&c, |p| p["live"]["notes"] == 1);
        let attempt = status["attempt"].as_str().unwrap();
        let stop = c.control(attempt, Command::Stop, Processing::default());
        assert!(stop.unwrap_err().contains("did not confirm stopping"));
        assert!(task
            .join()
            .unwrap()
            .unwrap_err()
            .contains("cancelled state"));
    });
    let store = c.store().unwrap();
    let version = store.draft(&key).unwrap().versions.remove(0);
    assert_eq!(version.status, Status::Failed);
    assert_eq!(
        store.preview_result(&key, &version.id).unwrap().tracks[0]
            .notes
            .len(),
        1
    );
}
