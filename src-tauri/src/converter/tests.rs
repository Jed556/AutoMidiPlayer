use super::*;
use amp_core::transcription::{
    catalog::{Catalog, Model, DAY},
    Device,
};
use devices::{Hardware, Processing};
use drafts::{Draft, Status, Version};
use jobs::{Action, Request};
use models::{Official, Revision};
use network::Download;
use sha2::{Digest, Sha256};
use std::sync::atomic::AtomicUsize;
use tauri::async_runtime::block_on;

fn service() -> (tempfile::TempDir, Converter) {
    let temp = tempfile::tempdir().unwrap();
    let c = Converter::new(temp.path().to_owned());
    (temp, c)
}

async fn manifest(source: Official) -> Result<Vec<u8>> {
    Ok(source.seed().to_vec())
}

fn model(store: &Store, rev: &str, bytes: &[u8]) -> Model {
    let mut entry = store.catalog().unwrap().models.remove(1);
    entry.revision = rev.into();
    entry.bytes = bytes.len() as u64;
    entry.sha256 = hex(&Sha256::digest(bytes));
    entry
}

fn install(store: &Store, model: &Model, data: &[u8]) -> Result<()> {
    let mut download = Download::new(&store.model_dir()?, model.clone())?;
    for chunk in data.chunks(3) {
        download.push(chunk)?;
    }
    store.install(download.finish()?)
}

fn snapshot(store: &Store) -> serde_json::Value {
    serde_json::to_value(store.models(&store.used().unwrap()).unwrap()).unwrap()
}

#[test]
fn concurrent_first_open_creates_model_and_draft_folders_once() {
    // Converter starts local discovery and draft restoration concurrently.
    // Both can discover the same missing parent before either has created it.
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        let mut tasks = Vec::new();
        for _ in 0..8 {
            tasks.push(scope.spawn(|| {
                let mut errors = Vec::new();
                for n in 0..24 {
                    let profile = root.join(n.to_string());
                    start.wait();
                    for parts in [["converter", "drafts"], ["Models", "Default"]] {
                        if let Err(e) = dir(&profile, &parts) {
                            errors.push(e);
                        }
                    }
                }
                errors
            }));
        }
        for task in tasks {
            let errors = task.join().unwrap();
            assert!(errors.is_empty(), "first open failed: {:?}", errors.first());
        }
    });
    fs::write(root.join("blocked"), b"keep").unwrap();
    assert!(dir(root, &["blocked", "drafts"]).is_err());
    assert_eq!(fs::read(root.join("blocked")).unwrap(), b"keep");
}

fn use_daily_catalog_checks(c: &Converter) {
    c.configure(&serde_json::json!({"midiTranscription":{"catalogRefreshInterval":"daily"}}));
}

#[test]
fn catalog_checks_every_visit_by_default_and_respects_daily_across_restarts() {
    let (temp, c) = service();
    let calls = AtomicUsize::new(0);
    let get = |source| {
        calls.fetch_add(1, Ordering::Relaxed);
        manifest(source)
    };
    let time = 1000;
    assert_eq!(snapshot(&c.store().unwrap())["defaultModel"], "dettato");
    assert!(block_on(c.refresh(time, false, get)).unwrap());
    c.configure(&serde_json::json!({"midiTranscription":{}}));
    assert!(block_on(c.refresh(time, false, get)).unwrap());
    use_daily_catalog_checks(&c);
    assert!(!block_on(c.refresh(time, false, get)).unwrap());
    let reopened = Converter::new(temp.path().into());
    use_daily_catalog_checks(&reopened);
    assert!(!block_on(reopened.refresh(time + DAY.as_secs() - 1, false, get)).unwrap());
    assert!(block_on(reopened.refresh(time + DAY.as_secs(), false, get)).unwrap());
    assert!(block_on(reopened.refresh(time + DAY.as_secs() + 1, true, get)).unwrap());
    assert_eq!(calls.load(Ordering::Relaxed), 8);
    let root = temp.path().join("Models/MuScriptor");
    assert!(root.join("manifest.json").is_file());
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    assert!(reopened.progress().unwrap().is_none());
}

#[test]
fn simultaneous_refresh_and_interrupted_checks_keep_the_last_catalog() {
    let (temp, c) = service();
    use_daily_catalog_checks(&c);
    let root = c.store().unwrap().model_dir().unwrap();
    let original = Official::MuScriptor.catalog(&c.store().unwrap()).unwrap();
    let mut next = original.clone();
    next.version = "0.1.3".into();
    block_on(c.refresh(200, true, |source| {
        let c = &c;
        let next = &next;
        async move {
            assert!(
                !c.refresh(200, true, |_| async { panic!("duplicate request") })
                    .await?
            );
            if source == Official::Dettato {
                return manifest(source).await;
            }
            serde_json::to_vec(next).map_err(|e| e.to_string())
        }
    }))
    .unwrap();
    let good = serde_json::to_vec(&next).unwrap();
    let cached = fs::read(root.join("manifest.json")).unwrap();
    let mut incompatible = next.clone();
    incompatible.protocol_version = 2;
    let mut wrong = next.clone();
    wrong.id = "other".into();
    for attempt in [
        Err("offline".into()),
        Ok(vec![1, 2]),
        Ok(serde_json::to_vec(&incompatible).unwrap()),
        Ok(serde_json::to_vec(&wrong).unwrap()),
        Ok(Official::MuScriptor.seed().to_vec()),
    ] {
        assert!(block_on(c.refresh(300, true, |_| async { attempt.clone() })).is_err());
        assert_eq!(fs::read(root.join("manifest.json")).unwrap(), cached);
    }
    // The latest failed attempt must override the earlier successful check.
    assert!(
        block_on(c.refresh(301, false, |source| std::future::ready(Ok(
            if source == Official::MuScriptor {
                good.clone()
            } else {
                source.seed().to_vec()
            }
        ))))
        .unwrap()
    );
    assert!(Official::MuScriptor
        .begin_check(&c.store().unwrap(), 600, true)
        .unwrap());
    let restarted = Converter::new(temp.path().into());
    use_daily_catalog_checks(&restarted);
    assert_eq!(
        Official::MuScriptor
            .catalog(&restarted.store().unwrap())
            .unwrap()
            .version,
        "0.1.3"
    );
    assert!(block_on(restarted.refresh(601, false, |source| {
        assert_eq!(source, Official::MuScriptor);
        std::future::ready(Ok(good.clone()))
    }))
    .unwrap());
    assert!(!block_on(restarted.refresh(602, false, |_| async { panic!("duplicate") })).unwrap());
}

#[test]
fn failed_catalog_check_retries_on_reopen_then_caches_the_success() {
    let (temp, c) = service();
    use_daily_catalog_checks(&c);
    assert!(block_on(c.refresh(100, false, |_| async { Err("offline".into()) })).is_err());
    assert_eq!(
        snapshot(&c.store().unwrap())["choices"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let reopened = Converter::new(temp.path().into());
    use_daily_catalog_checks(&reopened);
    assert!(block_on(reopened.refresh(110, false, manifest)).unwrap());
    let check = &snapshot(&reopened.store().unwrap())["check"];
    assert_eq!(check["lastAttempt"], 110);
    assert_eq!(check["lastSuccess"], 110);
    assert!(check["error"].is_null());
    assert!(!block_on(reopened.refresh(111, false, |_| async { panic!("duplicate") })).unwrap());
}

#[test]
fn catalog_interval_changes_apply_to_the_last_success_and_keep_manual_refresh_available() {
    let (_temp, c) = service();
    let set = |value| {
        c.configure(&serde_json::json!({"midiTranscription":{"catalogRefreshInterval":value}}));
    };
    let get = manifest;
    let skip = |_| async { panic!("unexpected request") };
    set("manual");
    assert!(!block_on(c.refresh(100, false, skip)).unwrap());
    assert!(block_on(c.refresh(100, true, get)).unwrap());
    set("weekly");
    assert!(!block_on(c.refresh(3700, false, skip)).unwrap());
    set("hourly");
    assert!(block_on(c.refresh(3700, false, get)).unwrap());
    assert!(!block_on(c.refresh(3701, false, skip)).unwrap());
    set("everyOpen");
    assert!(block_on(c.refresh(3701, false, get)).unwrap());
    // A forced request can fail in the same second as a successful check.
    set("manual");
    assert!(block_on(c.refresh(3701, true, |_| async { Err("offline".into()) })).is_err());
    assert!(!block_on(c.refresh(3702, false, skip)).unwrap());
    set("daily");
    assert!(block_on(c.refresh(3702, false, get)).unwrap());
    assert!(
        block_on(c.refresh(1, false, get)).unwrap(),
        "clock went backwards"
    );
}

#[test]
fn separate_release_and_weight_redirect_rules() {
    for url in [Official::MuScriptor.url(), Official::Dettato.url(),
        "https://release-assets.githubusercontent.com/github-production-release-asset/1?token=fixture"] {
        assert!(network::allowed(url,true));
        assert!(network::allowed(url,false));
    }
    for url in [
        "https://huggingface.co/author/model/resolve/rev/weights.gguf",
        "https://cas-bridge.xethub.hf.co/xet-bridge-us/fixture?Expires=1",
        "https://cdn-lfs.huggingface.co/x",
    ] {
        assert!(network::allowed(url, false));
        assert!(!network::allowed(url, true));
    }
    for url in [
        "http://github.com/asset",
        "https://github.com.attacker.invalid/asset",
        "https://evil-hf.co/x",
        "https://user:pass@github.com/x",
        "https://127.0.0.1/x",
        "https://huggingface.co:8080/x",
        "file:///models/x",
    ] {
        assert!(!network::allowed(url, true) && !network::allowed(url, false));
    }
}

#[test]
fn interrupt_or_corrupt_a_download_then_install_and_delete_only_medium() {
    let (_temp, c) = service();
    let store = c.store().unwrap();
    let root = store.model_dir().unwrap();
    let medium = model(&store, "v1", b"weights");
    {
        let mut pending = Download::new(&root, medium.clone()).unwrap();
        pending.push(b"wei").unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
    }
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    for invalid in [b"short".as_slice(), b"invalid", b"excessive"] {
        assert!(install(&store, &medium, invalid).is_err());
        assert!(store.installed("medium", None).is_err());
    }
    install(&store, &medium, b"weights").unwrap();
    let choices = snapshot(&store);
    assert!(choices["choices"][0]["installed"].is_null());
    assert!(choices["choices"][1]["installed"]["managed"]
        .as_bool()
        .unwrap());
    assert!(choices["choices"][2]["installed"].is_null());
    let path = store
        .installed("medium", None)
        .unwrap()
        .file(&root)
        .unwrap()
        .path()
        .to_owned();
    assert!(store
        .delete(
            "medium",
            &medium.sha256,
            &HashSet::from([Revision::of(&medium)])
        )
        .is_err());
    assert_eq!(fs::read(&path).unwrap(), b"weights");
    store
        .delete("medium", &medium.sha256, &HashSet::new())
        .unwrap();
    assert!(!path.exists());
    assert_eq!(snapshot(&store)["choices"].as_array().unwrap().len(), 4);
    assert!(root.join("manifest.json").is_file());
}

#[test]
fn a_replaced_or_user_managed_file_is_never_deleted() {
    let (_temp, c) = service();
    let store = c.store().unwrap();
    let root = store.model_dir().unwrap();
    let medium = model(&store, "v1", b"manual");
    let mut catalog = Official::MuScriptor.catalog(&store).unwrap();
    catalog.models[1] = medium.clone();
    write(&root.join("manifest.json"), &catalog).unwrap();
    let local = root.join(&medium.file_name);
    fs::write(&local, b"broken").unwrap();
    let choice = &snapshot(&store)["choices"][1];
    assert_eq!(choice["localCandidate"], true);
    assert!(choice["installed"].is_null());
    drop(store);
    assert!(!c.verify_local().unwrap());
    fs::write(&local, b"manual").unwrap();
    assert!(snapshot(&c.store().unwrap())["choices"][1]["installed"].is_null());
    assert!(c.verify_local().unwrap());
    assert!(!c.verify_local().unwrap());
    let store = c.store().unwrap();
    assert_eq!(snapshot(&store)["choices"][1]["localCandidate"], false);
    assert_eq!(
        snapshot(&store)["choices"][1]["installed"]["managed"],
        false
    );
    assert!(store
        .delete("medium", &medium.sha256, &HashSet::new())
        .is_err());
    let new = model(&store, "v2", b"second");
    install(&store, &new, b"second").unwrap();
    let path = store
        .installed("medium", None)
        .unwrap()
        .file(&root)
        .unwrap()
        .path()
        .to_owned();
    fs::write(&path, b"myfile").unwrap();
    assert!(store
        .delete("medium", &new.sha256, &HashSet::new())
        .is_err());
    store.prune(&HashSet::new()).unwrap();
    assert_eq!(fs::read(path).unwrap(), b"myfile");
    assert_eq!(fs::read(local).unwrap(), b"manual");
}
pub(super) fn version(model: &Model) -> Version {
    Version {
        id: drafts::id().unwrap(),
        model: Some(Revision::of(model)),
        number: 1,
        custom_name: None,
        parts: vec![],
        name: model.name.clone(),
        instruments: vec![],
        processing: Processing::default(),
        device: "CPU".into(),
        threads: 1,
        status: Status::Pending,
        elapsed_ms: None,
        checkpoint: None,
        remote: None,
        error: None,
        notes: 0,
        tracks: 0,
    }
}

#[test]
fn exact_revisions_are_pinned_across_drafts_and_survive_failed_updates() {
    let (temp, c) = service();
    let store = c.store().unwrap();
    let root = store.model_dir().unwrap();
    let first = model(&store, "v1", b"first");
    let next = model(&store, "v2", b"second");
    install(&store, &first, b"first").unwrap();
    let original = store
        .installed("medium", None)
        .unwrap()
        .file(&root)
        .unwrap()
        .path()
        .to_owned();
    let mut keys = vec![];
    for _ in 0..2 {
        let key = drafts::id().unwrap();
        store
            .save(&Draft {
                id: key.clone(),
                name: "test".into(),
                path: "missing.wav".into(),
                created_ms: 0,
                duration_us: 1,
                rate: 16000,
                channels: 1,
                versions: vec![version(&first)],
                last_number: 1,
            })
            .unwrap();
        keys.push(key);
    }
    let mut updated = Official::MuScriptor.catalog(&store).unwrap();
    updated.models[1] = next.clone();
    updated.version = "0.2.0".into();
    Official::MuScriptor
        .finish_check(&store, Ok(serde_json::to_vec(&updated).unwrap()))
        .unwrap();
    let choice = &snapshot(&store)["choices"][1];
    assert_eq!(choice["update"], true);
    assert_eq!(choice["inUse"], true);
    assert!(store.advertised("medium", &first.sha256).is_err());
    assert!(install(&store, &next, b"broken").is_err());
    assert!(store
        .installed("medium", None)
        .unwrap()
        .model
        .same_weights(&first));
    install(&store, &next, b"second").unwrap();
    drop(store);
    let restarted = Converter::new(temp.path().into());
    let store = restarted.store().unwrap();
    assert!(store
        .installed("medium", None)
        .unwrap()
        .model
        .same_weights(&next));
    let mut wrong = Revision::of(&first);
    wrong.source = "elsewhere".into();
    assert!(store.installed("medium", Some(&wrong)).is_err());
    store.discard(&keys[0]).unwrap();
    store.prune(&store.used().unwrap()).unwrap();
    assert!(store
        .installed("medium", Some(&Revision::of(&first)))
        .is_ok());
    assert!(original.is_file());
    store.discard(&keys[1]).unwrap();
    store.prune(&store.used().unwrap()).unwrap();
    assert!(!original.exists());
    assert!(store
        .installed("medium", None)
        .unwrap()
        .model
        .same_weights(&next));
}

#[test]
fn automatic_and_manual_processing_respect_platform_and_available_threads() {
    let hw = Hardware::from_output(
        "0  Vulkan  GPU A\n1  Metal  GPU B\n2  CPU  CPU",
        "violin\nvoice",
        12,
    );
    let (auto, _, threads) = hw.resolve(&Processing::default());
    assert_eq!(threads, 6);
    assert_eq!(
        matches!(auto, Device::Cpu),
        cfg!(all(target_os = "macos", target_arch = "x86_64"))
    );
    let prefs = Processing::from_settings(
        &serde_json::json!({"midiTranscription":{"cpuThreads":84,"processingDevice":"missing"}}),
    );
    let (fallback, _, threads) = hw.resolve(&prefs);
    assert!(matches!(fallback, Device::Cpu));
    assert_eq!(threads, 12);
    let cpu = Hardware::from_output("0  CPU  CPU", "", 1);
    assert_eq!(cpu.resolve(&Processing::default()).2, 1);
    assert!(matches!(cpu.resolve(&Processing::default()).0, Device::Cpu));
}

#[test]
fn import_is_local_manual_and_independent_of_invalid_siblings() {
    let (temp, c) = service();
    let src = temp.path().join("source.wav");
    let mut data = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\x04\0\0\0".to_vec();
    data.extend_from_slice(&[0, 0, 12, 0]);
    fs::write(&src, &data).unwrap();
    let second = temp.path().join("second.wav");
    fs::copy(&src, &second).unwrap();
    let output = c.import(vec![
        src.clone(),
        temp.path().join("invalid.webm"),
        src.clone(),
        second.clone(),
    ]);
    assert_eq!(output.ids.len(), 2, "{:?}", output.errors);
    assert_eq!(output.errors.len(), 1);
    assert!(output.waveform.is_none());
    assert!(c.progress().unwrap().is_none());
    assert!(!temp.path().join("Models").exists());
    let reopened = c.import(vec![src.clone()]);
    assert_eq!(reopened.ids, vec![output.ids[0].clone()]);
    assert!(reopened.waveform.is_none());
    let store = c.store().unwrap();
    assert_eq!(store.drafts().unwrap().len(), 2);
    assert!(store.draft("../../danger").is_err());
    for key in &output.ids {
        let draft = store.draft(key).unwrap();
        assert!(draft.versions.is_empty());
        assert!(!store.info(key).unwrap().peaks.is_empty());
        store.discard(key).unwrap();
    }
    assert_eq!(fs::read(src).unwrap(), data);
    assert_eq!(fs::read(second).unwrap(), data);
}

#[test]
#[ignore = "contacts the public default host and cancels after the first model chunk"]
fn live_model_redirect_and_cancellation_leave_no_partial_install() {
    let (_temp, c) = service();
    let store = c.store().unwrap();
    let root = store.model_dir().unwrap();
    let small = store.catalog().unwrap().models.remove(0);
    let stop = AtomicBool::new(false);
    let result = block_on(network::download(&root, small, &stop, |fraction| {
        assert!(fraction > 0.0);
        stop.store(true, Ordering::Relaxed);
    }));
    assert!(
        matches!(&result, Err(message) if message == "Download cancelled."),
        "Unexpected download result: {:?}",
        result.err()
    );
    assert!(stop.load(Ordering::Relaxed));
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_linked_root_cannot_be_used_to_write_models() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    fs::create_dir(&real).unwrap();
    let linked = temp.path().join("linked");
    std::os::unix::fs::symlink(&real, &linked).unwrap();
    let c = Converter::new(linked);
    assert!(c.store().unwrap().catalog().is_err());
    assert_eq!(fs::read_dir(real).unwrap().count(), 0);
}

#[test]
#[ignore = "uses a local Medium installation, staged worker and original test recording"]
fn real_desktop_conversion_uses_only_the_linked_file_and_saved_model() {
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
    let out = c.import(vec![source.clone()]);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let key = out.ids[0].clone();
    assert!(c.verify_local().unwrap());
    assert_eq!(
        snapshot(&c.store().unwrap())["choices"][1]["installed"]["managed"],
        false
    );
    for target in ["cpu", "auto"] {
        let request = Request {
            action: Action::Convert,
            protect: Default::default(),
            can_pause: None,
            upload: None,
            model_id: "medium".into(),
            sha256: medium.sha256.clone(),
            draft_id: Some(key.clone()),
            version_id: None,
            instruments: vec![],
        };
        let settings = Processing {
            processing_device: target.into(),
            cpu_threads: None,
        };
        // Poll just like the renderer. The final callback can race Slot::drop,
        // so compare every observed prefix and also retain a live score handle.
        let mut live = None;
        let mut received = Vec::new();
        std::thread::scope(|scope| {
            let handle = scope.spawn(|| block_on(c.execute(request, settings)));
            let mut revision = 0;
            let mut through = 0;
            while !handle.is_finished() {
                std::thread::sleep(std::time::Duration::from_millis(15));
                let Some(progress) = c.progress().unwrap() else {
                    continue;
                };
                let Some(id) = progress.version_id else {
                    continue;
                };
                if live.is_none() {
                    live = c.live_score(&key, &id).unwrap();
                }
                let Some(summary) = progress.live else {
                    continue;
                };
                if summary.revision <= revision {
                    continue;
                }
                let Some(update) = c.updates(key.clone(), id, revision).unwrap() else {
                    continue;
                };
                assert_eq!(update.after, revision);
                assert!(update.summary.through_us >= through);
                revision = update.summary.revision;
                through = update.summary.through_us;
                eprintln!(
                    "batch {revision}: {} notes through {through} us",
                    update.summary.notes
                );
                received.push(update);
            }
            handle.join().unwrap().unwrap();
        });
        let store = c.store().unwrap();
        let draft = store.draft(&key).unwrap();
        let latest = draft.versions.last().unwrap();
        let result = store.result(&key, &latest.id).unwrap();
        eprintln!(
            "{}: {} tracks, {} notes",
            latest.device, latest.tracks, latest.notes
        );
        assert!(latest.notes > 0);
        assert_eq!(live.unwrap().through_us().unwrap(), draft.duration_us);
        assert!(!received.is_empty());
        let mut counts = vec![0; result.tracks.len()];
        for update in received {
            assert_eq!(update.version_id, latest.id);
            for part in update.tracks {
                let full = &result.tracks[part.index];
                let cursor = &mut counts[part.index];
                let end = *cursor + part.track.notes.len();
                assert_eq!(part.track.program, full.program);
                assert_eq!(part.track.notes, full.notes[*cursor..end]);
                *cursor = end;
            }
            assert_eq!(counts.iter().sum::<usize>(), update.summary.notes);
        }
        assert_eq!(result.duration_us, draft.duration_us);
        assert_eq!(latest.status, Status::Complete);
    }
    let combined = {
        let store = c.store().unwrap();
        let d = store.draft(&key).unwrap();
        assert_eq!(d.versions.len(), 2);
        let chosen = [
            d.versions[0].parts[0].id.clone(),
            d.versions[1].parts.last().unwrap().id.clone(),
        ];
        let id = store.combine(&key, &chosen).unwrap();
        store.remove_version(&key, &d.versions[0].id).unwrap();
        id
    };
    // Review must work from saved events alone. Remove only this fixture's
    // private model copy, then repeatedly switch between the two survivors.
    fs::remove_file(root.join(&medium.file_name)).unwrap();
    let reopened = Converter::new(temp.path().into());
    {
        let store = reopened.store().unwrap();
        let draft = store.draft(&key).unwrap();
        let mut previous = std::sync::Weak::<amp_core::audio::ReviewScore>::new();
        for version in draft.versions.iter().cycle().take(100) {
            let source = ReviewSource {
                draft_id: key.clone(),
                versions: vec![version.id.clone()],
            };
            let score = reopened.score(&store, &source).unwrap();
            assert!(
                previous.upgrade().is_none(),
                "previous preview was retained"
            );
            assert_eq!(score.through_us().unwrap(), draft.duration_us);
            previous = Arc::downgrade(&score);
        }
        reopened.clear_review(&key, None).unwrap();
        assert!(previous.upgrade().is_none());
    }
    let store = reopened.store().unwrap();
    let d = store.draft(&key).unwrap();
    let v = d.versions.last().unwrap();
    assert_eq!(v.number, 3);
    assert_eq!(v.parts.len(), 2);
    assert!(v.model.is_none());
    let ids = v.parts.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    let midi = store
        .selection(&key, &combined, &ids)
        .unwrap()
        .encode(false)
        .unwrap()
        .unwrap();
    let parsed = amp_core::parse_midi_bytes(&midi).unwrap();
    assert_eq!(
        parsed.events.iter().filter(|e| e.is_note_on).count(),
        v.notes
    );
    eprintln!(
        "Reopened combined V3: {} tracks, {} notes, {} MIDI bytes",
        v.parts.len(),
        v.notes,
        midi.len()
    );
    assert!(source.is_file());
}

#[path = "recovery_tests.rs"]
mod recovery_tests;

#[test]
fn existing_default_files_move_together_and_instrument_lists_stay_in_the_worker() {
    let (profile, c) = service();
    let old = dir(profile.path(), &["Models", "Default"]).unwrap();
    fs::write(old.join("keep.txt"), b"mine").unwrap();
    let store = c.store().unwrap();
    let models = store.catalog().unwrap();
    let root = store.model_dir().unwrap();
    assert_eq!(root, profile.path().join("Models/MuScriptor"));
    assert_eq!(fs::read(root.join("keep.txt")).unwrap(), b"mine");
    assert!(!old.exists());
    let other = store.installations("dettato").unwrap().root;
    assert_eq!(
        Catalog::open(&root.join("manifest.json"))
            .unwrap()
            .models
            .len(),
        3
    );
    assert_eq!(
        Catalog::open(&other.join("manifest.json"))
            .unwrap()
            .models
            .len(),
        1
    );
    assert!(models.models.iter().all(|m| m.instruments.is_all()));
    assert_eq!(models.models[3].sample_rate(), Some(44100));
    assert_eq!(models.models[0].sample_rate(), Some(16000));
    assert_eq!(
        models
            .models
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        [
            "MuScriptor Small",
            "MuScriptor Medium",
            "MuScriptor Large",
            "dettato"
        ]
    );
}

#[test]
fn picker_keeps_each_addons_icon_and_default_independent_of_installations() {
    let (_temp, c) = service();
    let store = c.store().unwrap();
    let list = snapshot(&store);
    let mu = Official::MuScriptor;
    let de = Official::Dettato;
    assert_eq!(list["defaultModel"], "dettato");
    assert_eq!(list["icons"].as_object().unwrap().len(), 2);
    assert_ne!(list["icons"][mu.url()], list["icons"][de.url()]);
    for choice in list["choices"].as_array().unwrap() {
        let source = choice["official"]["url"].as_str().unwrap();
        assert!(list["icons"][source]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
        assert!(choice["installed"].is_null());
        assert!(choice["entry"].get("icon").is_none());
    }
    let mut old = mu.catalog(&store).unwrap();
    assert_eq!(old.default_model, "medium");
    old.icon = None;
    let path = store.model_dir().unwrap().join("manifest.json");
    write(&path, &old).unwrap();
    // Older cached releases keep their installed version and receive the bundled artwork.
    assert_eq!(snapshot(&store)["icons"], list["icons"]);
    assert_eq!(Catalog::open(&path).unwrap().icon, None);
    old.icon = Some(list["icons"][de.url()].as_str().unwrap().to_owned());
    write(&path, &old).unwrap();
    let changed = snapshot(&store);
    assert_eq!(changed["icons"][mu.url()], list["icons"][de.url()]);
    assert_eq!(changed["choices"], list["choices"]);
}

#[test]
fn default_repositories_update_independently_and_never_replace_each_other() {
    let (_temp, c) = service();
    use_daily_catalog_checks(&c);
    let mut de = Catalog::parse(Official::Dettato.seed()).unwrap();
    de.version = "1.2.0".into();
    let update = |source| {
        std::future::ready(match source {
            Official::MuScriptor => Err("offline".into()),
            Official::Dettato => Ok(serde_json::to_vec(&de).unwrap()),
        })
    };
    assert!(block_on(c.refresh(100, false, update)).is_err());
    let list = snapshot(&c.store().unwrap());
    let models = list["choices"].as_array().unwrap();
    for choice in &models[..3] {
        assert_eq!(choice["official"]["url"], Official::MuScriptor.url());
        assert_eq!(choice["official"]["error"], "offline");
    }
    assert_eq!(models[3]["official"]["url"], Official::Dettato.url());
    assert!(models[3]["official"]["error"].is_null());
    assert_eq!(
        Official::Dettato
            .catalog(&c.store().unwrap())
            .unwrap()
            .version,
        "1.2.0"
    );
    assert!(block_on(c.refresh(101, false, |source| {
        assert_eq!(source, Official::MuScriptor);
        manifest(source)
    }))
    .unwrap());
    assert!(snapshot(&c.store().unwrap())["check"]["error"].is_null());
    assert!(block_on(c.refresh(102, true, |_| manifest(Official::MuScriptor))).is_err());
    let store = c.store().unwrap();
    assert_eq!(Official::Dettato.catalog(&store).unwrap().version, "1.2.0");
    assert_eq!(store.catalog().unwrap().models[3].id, "dettato");
}

#[cfg(debug_assertions)]
#[test]
fn staging_one_addon_preserves_its_release_cache_and_refreshes_the_other() {
    let (profile, c) = service();
    let source = Official::Dettato;
    let mut staged = Catalog::parse(source.seed()).unwrap();
    staged.version = "5.2.1".into();
    fs::write(
        profile.path().join("dettato.json"),
        serde_json::to_vec(&staged).unwrap(),
    )
    .unwrap();
    c.store().unwrap().local_catalogs = Some(profile.path().to_owned());
    assert!(block_on(c.refresh(123, true, |remote| {
        assert_eq!(remote, Official::MuScriptor);
        manifest(remote)
    }))
    .unwrap());
    let mut store = c.store().unwrap();
    assert_eq!(source.catalog(&store).unwrap().version, staged.version);
    let root = store.installations("dettato").unwrap().root;
    assert!(root.join("manifest.json").is_file());
    assert!(!root.join("last-check.json").exists());
    store.local_catalogs = None;
    assert_eq!(
        source.catalog(&store).unwrap().version,
        Catalog::parse(source.seed()).unwrap().version
    );
}
