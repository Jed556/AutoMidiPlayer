use super::*;
use crate::converter::{jobs::Command, protection::Routes, recovery::Checkpoint};
use amp_core::transcription::{Note, Track, TrackDelta};
use std::{
    thread,
    time::{Duration, Instant},
};

fn recording(path: &Path, sample: u8) {
    let mut data = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\x04\0\0\0".to_vec();
    data.extend_from_slice(&[0, 0, sample, 0]);
    fs::write(path, data).unwrap();
}

#[test]
fn moved_original_keeps_identity_and_different_bytes_cannot_replace_it() {
    let (temp, c) = service();
    let first = temp.path().join("first.wav");
    let moved = temp.path().join("moved.wav");
    let changed = temp.path().join("changed.wav");
    recording(&first, 15);
    recording(&changed, 16);
    let mut imported = c.import(vec![first.clone()]);
    let id = imported.ids.remove(0);
    let wave = imported.waveform.unwrap();
    let saved = c.store().unwrap().info(&id).unwrap();
    assert_eq!(wave.peaks, saved.peaks);
    assert_eq!(wave.peak_bin_us, saved.peak_bin_us);
    assert!(wave.link_error.is_none());
    fs::rename(&first, &moved).unwrap();
    let store = c.store().unwrap();
    assert!(store.info(&id).unwrap().verify_source(&first).is_err());
    assert!(!store
        .locate(&id, &changed, AudioInfo::inspect(&changed).unwrap())
        .unwrap());
    assert_eq!(store.draft(&id).unwrap().path, first);
    assert!(store
        .locate(&id, &moved, AudioInfo::inspect(&moved).unwrap())
        .unwrap());
    store.info(&id).unwrap().verify_source(&moved).unwrap();
    assert_eq!(store.draft(&id).unwrap().path, moved);
}

#[test]
fn interrupted_batches_are_atomic_and_reviewable_without_the_worker() {
    let (temp, c) = service();
    let source = temp.path().join("demo.wav");
    recording(&source, 2);
    let key = c.import(vec![source.clone()]).ids.remove(0);
    let store = c.store().unwrap();
    let mut draft = store.draft(&key).unwrap();
    let model = model(&store, "v1", b"demo");
    let mut v = version(&model);
    let id = v.id.clone();
    let identity = |v: &Version, hash: &str, engine: &str| {
        Checkpoint::new(&key, v, hash, engine, &model.capabilities).unwrap()
    };
    let cursor = identity(&v, "audio", "engine");
    v.processing.cpu_threads = std::num::NonZeroUsize::new(1);
    cursor.matches(&identity(&v, "audio", "engine")).unwrap();
    assert!(cursor.matches(&identity(&v, "changed", "engine")).is_err());
    assert!(cursor.matches(&identity(&v, "audio", "updated")).is_err());
    v.instruments.push("piano".into());
    assert!(cursor.matches(&identity(&v, "audio", "engine")).is_err());
    v.instruments.clear();
    let mut changed = v.clone();
    changed.model.as_mut().unwrap().revision = "v2".into();
    assert!(cursor
        .matches(&identity(&changed, "audio", "engine"))
        .is_err());
    let mut changed = v.clone();
    changed.processing.processing_device = "cpu".into();
    assert!(cursor
        .matches(&identity(&changed, "audio", "engine"))
        .is_err());
    v.checkpoint = Some(cursor);
    draft.versions.push(v);
    store.save(&draft).unwrap();
    let delta = |pitch| TrackDelta {
        index: 0,
        track: Track {
            program: Some(0),
            name: "Piano".into(),
            notes: vec![Note {
                pitch,
                velocity: None,
                start_us: 2,
                end_us: 7,
            }],
        },
    };
    drop(store);
    c.checkpoint(&key, &id, 0.25, 25, "fa".into(), &[delta(42)])
        .unwrap();
    let saved = c.store().unwrap().draft(&key).unwrap();
    c.checkpoint(&key, &id, 0.50, 50, "ff".into(), &[delta(53)])
        .unwrap();
    // Simulate power loss after writing the second batch and before advancing the cursor.
    c.store().unwrap().save(&saved).unwrap();
    fs::remove_file(source).unwrap();
    let restarted = Converter::new(temp.path().into());
    let store = restarted.store().unwrap();
    let receipts = store.model_dir().unwrap().join("installed.json");
    fs::write(receipts, b"{").unwrap();
    drop(store);
    let visible = restarted.snapshot().unwrap();
    assert!(visible.warning.is_some());
    assert_eq!(visible.drafts[0].versions[0].status, Status::Interrupted);
    let store = restarted.store().unwrap();
    let original = store.preview_result(&key, &id).unwrap();
    assert_eq!(original.tracks[0].notes.len(), 1);
    assert_eq!(original.duration_us, 25);
    assert!(store.result(&key, &id).is_err());
    drop(store);
    restarted
        .checkpoint(&key, &id, 0.50, 50, "fe".into(), &[delta(54)])
        .unwrap();
    let store = restarted.store().unwrap();
    let resumed = store
        .recover(&store.draft(&key).unwrap().versions[0])
        .unwrap();
    assert_eq!(resumed.point, "fe");
    assert_eq!(
        resumed.tracks[0]
            .notes
            .iter()
            .map(|n| n.pitch)
            .collect::<Vec<_>>(),
        vec![42, 54]
    );
    let batch = temp
        .path()
        .join("converter/checkpoints")
        .join(format!("{id}-1.json"));
    let mut corrupt = read::<serde_json::Value>(&batch).unwrap().unwrap();
    corrupt["point"] = "ab".into();
    write(&batch, &corrupt).unwrap();
    assert!(store.preview_result(&key, &id).is_err());
    let unrelated = batch.with_file_name(format!("{id}-3.json"));
    fs::write(&unrelated, b"unrelated").unwrap();
    store.remove_version(&key, &id).unwrap();
    assert!(!batch.exists());
    assert_eq!(fs::read(unrelated).unwrap(), b"unrelated");
}

#[test]
fn a_damaged_draft_blocks_cleanup_but_not_the_other_drafts() {
    let (temp, c) = service();
    let file = temp.path().join("one.wav");
    recording(&file, 120);
    let key = c.import(vec![file]).ids.remove(0);
    let store = c.store().unwrap();
    let old = model(&store, "v1", b"first");
    let newer = model(&store, "v2", b"next");
    install(&store, &old, b"first").unwrap();
    let path = store
        .installed("medium", None)
        .unwrap()
        .file(&store.model_dir().unwrap())
        .unwrap()
        .path()
        .to_owned();
    install(&store, &newer, b"next").unwrap();
    let bad = temp
        .path()
        .join("converter/drafts")
        .join(format!("{}.json", drafts::id().unwrap()));
    fs::write(&bad, b"{").unwrap();
    store.prune_unused().unwrap();
    assert!(path.is_file());
    assert!(store.used().is_err());
    let (visible, warning) = store.scan_drafts().unwrap();
    assert!(warning.is_some());
    assert_eq!(visible[0].id, key);
    let mut incomplete = store.draft(&key).unwrap();
    incomplete.id = bad.file_stem().unwrap().to_str().unwrap().into();
    let mut missing = version(&old);
    missing.model = None;
    incomplete.versions.push(missing);
    store.save(&incomplete).unwrap();
    store.prune_unused().unwrap();
    assert!(store.used().is_err());
    assert!(path.is_file());
    fs::remove_file(bad).unwrap();
    store.prune_unused().unwrap();
    assert!(!path.exists());
}

fn desktop_fixture() -> (tempfile::TempDir, Converter, Model, String) {
    let (temp, c) = service();
    let source = PathBuf::from(std::env::var_os("AMP_CONVERTER_PROBE").unwrap());
    let catalog = PathBuf::from(std::env::var_os("AMP_TRANSCRIBER_CATALOG").unwrap());
    let medium = Catalog::open(&catalog).unwrap().models.remove(1);
    let root = c.store().unwrap().model_dir().unwrap();
    fs::copy(
        catalog.with_file_name(&medium.file_name),
        root.join(&medium.file_name),
    )
    .unwrap();
    let key = c.import(vec![source]).ids.remove(0);
    assert!(c.verify_local().unwrap());
    (temp, c, medium, key)
}

fn probe_request(key: &str, medium: &Model, version_id: Option<String>) -> Request {
    Request {
        action: Action::Convert,
        model_id: medium.id.clone(),
        sha256: medium.sha256.clone(),
        draft_id: Some(key.into()),
        version_id,
        instruments: vec![],
        protect: Routes {
            song: true,
            live: true,
        },
        can_pause: Some(true),
        upload: None,
    }
}

#[test]
#[ignore = "requires staged worker, Medium and generated WAV"]
fn real_desktop_recovery_through_idle_pause_park_and_restart() {
    let (temp, c, medium, key) = desktop_fixture();
    let request = |id| probe_request(&key, &medium, id);
    let wait = |service: &Converter, check: fn(&serde_json::Value) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            let p = serde_json::to_value(service.progress().unwrap()).unwrap();
            if check(&p) {
                return p;
            }
            assert!(Instant::now() < deadline, "No matching progress, last: {p}");
            thread::sleep(Duration::from_millis(15));
        }
    };
    c.configure(&serde_json::json!({"midiTranscription":{"resumeDelaySeconds":0}}));
    c.observe_song(true);
    let (id, prefix, elapsed) = thread::scope(|scope| {
        let handle = scope.spawn(|| block_on(c.execute(request(None), Processing::default())));
        let initial = wait(&c, |p| p["reason"] == "playback" && p["unloaded"] == true);
        assert_eq!(initial["elapsedMs"], 0);
        let attempt = initial["attempt"].as_str().unwrap();
        let id = initial["versionId"].as_str().unwrap().to_owned();
        assert!(c
            .control("stale", Command::Stop, Processing::default())
            .is_err());
        c.observe_song(false);
        wait(&c, |p| p["live"]["revision"].as_u64().unwrap_or(0) >= 1);
        c.control(attempt, Command::Pause, Processing::default())
            .unwrap();
        let paused = wait(&c, |p| p["stage"] == "paused" && p["reason"] == "manual");
        let elapsed = paused["elapsedMs"].as_u64().unwrap();
        assert!(elapsed > 0);
        assert_eq!(
            c.store().unwrap().draft(&key).unwrap().versions[0].elapsed_ms,
            Some(elapsed)
        );
        c.control(attempt, Command::Park, Processing::default())
            .unwrap();
        handle.join().unwrap().unwrap();
        let old = c.store().unwrap().preview_result(&key, &id).unwrap();
        eprintln!(
            "Paused {} tracks at {} us",
            old.tracks.len(),
            old.duration_us
        );
        (id, old, elapsed)
    });
    let restart = Converter::new(temp.path().into());
    assert_eq!(
        restart.store().unwrap().draft(&key).unwrap().versions[0].elapsed_ms,
        Some(elapsed)
    );
    restart.configure(&serde_json::json!({}));
    restart.0.startup.visibility(true);
    block_on(
        restart.prepare(
            Some(
                serde_json::from_value(serde_json::json!({
                    "modelId":medium.id, "sha256":medium.sha256
                }))
                .unwrap(),
            ),
            Some(
                serde_json::from_value(serde_json::json!({"draftId":key, "versionId":id})).unwrap(),
            ),
        ),
    )
    .unwrap();
    assert_eq!(restart.0.startup.idle_reused(), Some(false));
    assert!(restart.progress().unwrap().is_none());
    let settings = Processing {
        cpu_threads: std::num::NonZeroUsize::new(1),
        ..Default::default()
    };
    block_on(restart.execute(request(Some(id.clone())), settings)).unwrap();
    assert_eq!(restart.0.startup.idle_reused(), Some(true));
    let store = restart.store().unwrap();
    let draft = store.draft(&key).unwrap();
    let result = store.result(&key, &id).unwrap();
    assert_eq!(draft.versions.len(), 1);
    assert_eq!(draft.versions[0].threads, 1);
    assert!(draft.versions[0].elapsed_ms.unwrap() > elapsed);
    for (i, part) in prefix.tracks.iter().enumerate() {
        assert!(result.tracks[i].notes.starts_with(&part.notes));
    }
    assert!(!result.tracks.is_empty());
    assert!(draft.versions[0].checkpoint.is_none());
    eprintln!(
        "Recovered {} notes in {} tracks",
        draft.versions[0].notes,
        result.tracks.len()
    );
}

#[test]
#[ignore = "requires staged Vulkan worker, local Medium and synthetic multi-batch probe"]
fn real_desktop_worker_focus_live_pause_reload_and_confirmed_stop() {
    let (_temp, c, medium, key) = desktop_fixture();
    let mut req = probe_request(&key, &medium, None);
    req.protect.song = false;
    c.configure(&serde_json::json!({"midiTranscription":{"gameFocus":"pauseAndUnload","resumeDelaySeconds":2}}));
    c.observe_focus(true, None);
    thread::scope(|scope| {
        let task = scope.spawn(|| block_on(c.execute(req, Processing::default())));
        let wait = |check: fn(&serde_json::Value) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(120);
            loop {
                let p = serde_json::to_value(c.progress().unwrap()).unwrap();
                if check(&p) {
                    return p;
                }
                assert!(!task.is_finished(), "worker ended early");
                if Instant::now() > deadline {
                    if let Some(id) = p["attempt"].as_str() {
                        let _ = c.control(id, Command::Stop, Processing::default());
                    }
                    panic!("No matching event, last: {p}");
                }
                thread::sleep(Duration::from_millis(10));
            }
        };
        let first = wait(|p| p["reason"] == "focus" && p["unloaded"] == true);
        let attempt = first["attempt"].as_str().unwrap();
        let version = first["versionId"].as_str().unwrap();
        c.configure(&serde_json::json!({"midiTranscription":{"gameFocus":"throttle","backgroundSpeed":25,"resumeDelaySeconds":2}}));
        let active = wait(|p| p["live"]["revision"] == 1 && p["duty"] == 25);
        eprintln!("Throttled progress: {active}");
        c.observe_input(true, 1);
        let paused = wait(|p| p["reason"] == "playback" && p["unloaded"] == true);
        c.observe_focus(false, None);
        assert_eq!(paused["versionId"], version);
        c.observe_input(false, 1);
        wait(|p| p["reason"] == "idle" && p["remainingSeconds"] == 1);
        c.observe_input(false, 2);
        wait(|p| p["reason"] == "idle" && p["remainingSeconds"] == 2);
        c.observe_focus(true, None);
        wait(|p| p["stage"] == "running" && p["duty"] == 25);
        c.control(attempt, Command::Pause, Processing::default())
            .unwrap();
        wait(|p| p["reason"] == "manual" && p["stage"] == "paused" && p["unloaded"] == false);
        c.control(
            attempt,
            Command::Continue,
            Processing {
                cpu_threads: std::num::NonZeroUsize::new(1),
                ..Default::default()
            },
        )
        .unwrap();
        wait(|p| p["stage"] == "loading" || p["stage"] == "verifying");
        let d = c.store().unwrap().draft(&key).unwrap();
        assert_eq!(d.versions[0].id, version);
        assert_eq!(d.versions[0].threads, 1);
        assert_eq!(
            d.versions[0].model.as_ref().unwrap().revision,
            medium.revision
        );
        c.control(attempt, Command::Stop, Processing::default())
            .unwrap();
        assert!(c.progress().unwrap().is_none());
        assert!(task.join().unwrap().unwrap_err().contains("cancelled"));
        c.observe_focus(false, None);
        c.observe_input(false, 4);
        let store = c.store().unwrap();
        let d = store.draft(&key).unwrap();
        assert_eq!(d.versions.len(), 1);
        assert_eq!(d.versions[0].status, Status::Stopped);
        assert!(d.versions[0].checkpoint.is_none());
        assert!(store.used().unwrap().is_empty());
    });
}

#[test]
#[ignore = "requires staged worker, local Medium and generated multi-chunk WAV"]
fn real_desktop_recovery_after_forced_shutdown() {
    // This child runs the actual desktop service in isolation. Killing the
    // test process closes the worker pipe without running AMP's destructors.
    const CHILD: &str = "AMP_TEST_TRANSCRIPTION_CHILD";
    if let Some(root) = std::env::var_os(CHILD) {
        let c = Converter::new(root.into());
        let (key, medium) = {
            let store = c.store().unwrap();
            (
                store.drafts().unwrap().remove(0).id,
                store.installed("medium", None).unwrap().model,
            )
        };
        block_on(c.execute(probe_request(&key, &medium, None), Processing::default())).unwrap();
        return;
    }
    let (temp, c, medium, key) = desktop_fixture();
    let request = |id| probe_request(&key, &medium, id);
    block_on(c.execute(request(None), Processing::default())).unwrap();
    let (previous, reference) = {
        let store = c.store().unwrap();
        let mut draft = store.draft(&key).unwrap();
        let prior = &mut draft.versions[0];
        let id = prior.id.clone();
        prior.parts[0].controls.save = false;
        store.save(&draft).unwrap();
        let reference = store.result(&key, &id).unwrap();
        (id, reference)
    };
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "real_desktop_recovery_after_forced_shutdown",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD, temp.path())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        if let Some(exit) = child.try_wait().unwrap() {
            panic!("Probe ended before the second checkpoint ({exit}). Use a longer recording.");
        }
        let ready = c.store().unwrap().draft(&key).ok().is_some_and(|d| {
            d.versions
                .get(1)
                .and_then(|v| v.checkpoint.as_ref())
                .is_some_and(|p| p.sequence >= 2)
        });
        if ready || Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            assert!(ready, "Timed out waiting for a checkpoint");
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    drop(c);
    let restarted = Converter::new(temp.path().into());
    let (id, prefix, elapsed) = {
        let store = restarted.store().unwrap();
        let draft = store.draft(&key).unwrap();
        let interrupted = &draft.versions[1];
        assert_eq!(interrupted.status, Status::Pending);
        let elapsed = interrupted.elapsed_ms.unwrap();
        assert!(elapsed > 0);
        let preview = store.preview_result(&key, &interrupted.id).unwrap();
        assert!(!preview.tracks.is_empty());
        eprintln!(
            "Forced shutdown recovered {} notes at {} us",
            interrupted.notes, preview.duration_us
        );
        (interrupted.id.clone(), preview, elapsed)
    };
    let mut wrong = request(Some(id.clone()));
    wrong.sha256 = "0".repeat(64);
    assert!(block_on(restarted.execute(wrong, Processing::default())).is_err());
    assert_eq!(
        restarted
            .store()
            .unwrap()
            .preview_result(&key, &id)
            .unwrap(),
        prefix
    );
    block_on(restarted.execute(request(Some(id.clone())), Processing::default())).unwrap();
    let store = restarted.store().unwrap();
    let draft = store.draft(&key).unwrap();
    assert_eq!(draft.versions.len(), 2);
    assert_eq!(draft.versions[0].id, previous);
    assert!(!draft.versions[0].parts[0].controls.save);
    assert_eq!(draft.versions[1].id, id);
    assert!(draft.versions[1].elapsed_ms.unwrap() > elapsed);
    assert_eq!(store.result(&key, &id).unwrap(), reference);
    eprintln!(
        "Recovered all {} notes, identical to uninterrupted run",
        draft.versions[1].notes
    );
}

#[path = "verification_tests.rs"]
mod verification;
