//! Opt-in measurements on a locally generated signal, using the package's
//! worker and a temporary copy of the installed model. No keyboard injection.
use super::*;
use amp_core::{
    audio::MidiPreview,
    transcription::{export_midi, ChannelPolicy},
    KeyboardLayout, NoteKeyMapping, PlaybackEngine, PlayerEvent, SoundFont, SynthMode,
};
use serde_json::{json, Value};
use std::sync::mpsc;

fn record(mut value: Value) {
    value["timestampMs"] = json!(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis());
    eprintln!("AMP_PROBE {value}");
}

fn bank() -> Arc<SoundFont> {
    let folder = std::env::var_os("AMP_PACKAGED_CONVERTER_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.join("resources/soundfonts").is_dir())
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    Arc::new(
        SoundFont::new(
            &mut fs::File::open(folder.join("resources/soundfonts/GeneralUser GS.sf2")).unwrap(),
        )
        .unwrap(),
    )
}

// Dispatch with the real playback clock in Listen Mode. Render a second,
// independent one-block preview buffer. A missed deadline is a simulated
// underrun, never a measurement of a physical speaker or a game's input.
fn playback(label: &str, font: &Arc<SoundFont>) {
    let track = Track {
        name: "Clock".into(),
        program: Some(0),
        notes: (0..20)
            .map(|i| Note {
                pitch: 60,
                start_us: 100_000 + i * 200_000,
                end_us: 200_000 + i * 200_000,
                velocity: Some(85),
            })
            .collect(),
    };
    let bytes = export_midi("Pulse", &[&track], ChannelPolicy::RequireDistinct).unwrap();
    let mut preview = MidiPreview::new(&bytes, vec![font.clone()], false).unwrap();
    let mut song = amp_core::parse_midi_bytes(&bytes).unwrap();
    song.duration_us += 500_000;
    let expected = song
        .events
        .iter()
        .map(|e| (e.is_note_on, Duration::from_micros(e.time_us)))
        .collect::<Vec<_>>();
    let (tx, rx) = mpsc::channel();
    let engine = PlaybackEngine::new(
        Some(song),
        NoteKeyMapping::new(KeyboardLayout::Diatonic21),
        false,
        None,
        move |event| {
            if let PlayerEvent::NoteHit { note: 60, is_on } = event {
                let _ = tx.send((is_on, Instant::now()));
            }
        },
    );
    engine.set_listen_mode(true);
    engine.set_synth_mode(SynthMode::Raw);
    let period = Duration::from_secs_f64(
        MidiPreview::CHUNK_FRAMES as f64 / f64::from(MidiPreview::SAMPLE_RATE),
    );
    let mut blocks = 0;
    let mut underruns = 0;
    let mut ready = Vec::new();
    let start = Instant::now();
    engine.play();
    while start.elapsed() < Duration::from_millis(4250) {
        let at = start + period * blocks;
        thread::sleep(at.saturating_duration_since(Instant::now()));
        let samples = preview.read(1., false);
        assert!(!samples.is_empty() && samples.iter().all(|s| s.is_finite()));
        let latency = at.elapsed();
        ready.push(latency.as_micros());
        underruns += usize::from(latency > period);
        blocks += 1;
    }
    let events = rx.try_iter().collect::<Vec<_>>();
    let mut times = events
        .iter()
        .zip(&expected)
        .map(|(&(on, at), &(want, time))| {
            assert_eq!(on, want);
            at.saturating_duration_since(start + time).as_micros()
        })
        .collect::<Vec<_>>();
    times.sort_unstable();
    let p99 = times.get((times.len() * 99).div_ceil(100).saturating_sub(1));
    record(
        json!({"event":"playback", "label":label, "blocks":blocks, "missedBlocks":underruns,
        "blockUs":period.as_micros(),"maxReadyUs":ready.iter().max(),"expected":expected.len(),
        "received":events.len(), "over10Ms":times.iter().filter(|&&t| t>10_000).count(),"p99LateUs":p99}),
    );
    assert_eq!(events.len(), expected.len());
}

#[test]
#[ignore = "requires a packaged worker, installed Medium and a generated signal"]
fn real_desktop_transcription_logs_follow_model_lifetime() {
    // The logger is process-global. Keep this test's files and settings isolated
    // from both the user's profile and other tests.
    const ROOT: &str = "AMP_TEST_TRANSCRIPTION_LOG_ROOT";
    let Some(root) = std::env::var_os(ROOT) else {
        let root = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--ignored",
                "--nocapture",
                "real_desktop_transcription_logs_follow_model_lifetime",
            ])
            .env(ROOT, root.path());
        #[cfg(windows)]
        child.env("LOCALAPPDATA", root.path());
        #[cfg(target_os = "macos")]
        child.env("HOME", root.path());
        #[cfg(not(any(windows, target_os = "macos")))]
        child.env("XDG_DATA_HOME", root.path());
        assert!(child.status().unwrap().success());
        return;
    };

    assert!(crate::logging::get_appdata_dir().starts_with(root));
    crate::logging::init_logger(crate::logging::ALL_STEPS_VERBOSITY, false).unwrap();
    let (_temp, c, medium, key) = desktop_fixture();
    c.configure(&json!({}));
    c.0.startup.visibility(true);
    block_on(c.prepare(
        Some(
            serde_json::from_value(json!({"modelId": medium.id, "sha256": medium.sha256})).unwrap(),
        ),
        Some(serde_json::from_value(json!({"draftId": key})).unwrap()),
    ))
    .unwrap();
    for _ in 0..2 {
        block_on(c.execute(probe_request(&key, &medium, None), Processing::default())).unwrap();
    }
    c.configure(&json!({"midiTranscription":{"modelRetention":"immediate"}}));
    // Check the physical file in both build profiles. A normal seek has one
    // warning that is intentionally quiet in release builds.
    log::debug!(target: "tao::platform_impl::platform::event_loop::runner", "NewEvents emitted without explicit RedrawEventsCleared");
    log::warn!(target: "symphonia_bundle_mp3::layer3", "mpa: invalid main_data_begin, underflow by 450 bytes");
    log::warn!(target: "symphonia_core::formats::probe", "skipped 32 bytes of junk at 0");
    let log = fs::read_to_string(crate::logging::get_primary_log_path()).unwrap();
    let events: Vec<_> = log
        .lines()
        .filter_map(|line| line.split_once("[transcription] ").map(|(_, event)| event))
        .collect();
    assert_eq!(
        events,
        [
            "Audio loaded (files: 1)",
            "Verifying model",
            "Loading model",
            "Model loaded",
            "Transcription started",
            "Transcription completed",
            "Transcription started",
            "Transcription completed",
            "Model unloaded",
        ]
    );
    assert!(log.contains("skipped 32 bytes of junk at 0"));
    for diagnostic in [
        "NewEvents emitted",
        "invalid main_data_begin",
        "selected format reader",
    ] {
        assert_eq!(log.contains(diagnostic), cfg!(debug_assertions), "{log}");
    }
}

#[test]
#[ignore = "requires a packaged worker, Medium, a generated signal and free memory"]
fn real_desktop_preload_is_optional_and_hands_off_without_transcribing() {
    let (_temp, c, medium, key) = desktop_fixture();
    let hint = |draft: bool| {
        let selected = json!({"modelId": medium.id, "sha256": medium.sha256});
        let open = if draft {
            json!({"draftId": key})
        } else {
            json!({})
        };
        block_on(c.prepare(
            Some(serde_json::from_value(selected).unwrap()),
            Some(serde_json::from_value(open).unwrap()),
        ))
        .unwrap();
    };
    let cache = &c.0.startup;
    c.configure(&json!({"midiTranscription":{"preloadModels":false}}));
    cache.visibility(true);
    hint(false);
    assert!(cache.idle_reused().is_none());
    c.configure(&json!({}));
    cache.visibility(false);
    hint(true);
    assert!(cache.idle_reused().is_none());
    cache.visibility(true);
    c.observe_focus(true, None);
    hint(false);
    assert!(cache.idle_reused().is_none());
    c.observe_focus(false, None);
    hint(false);
    assert_eq!(cache.idle_reused(), Some(false));
    cache.visibility(false);
    assert!(cache.idle_reused().is_none());
    cache.visibility(true);
    let start = Instant::now();
    hint(true);
    while !cache.preload_ready() {
        assert!(start.elapsed() < Duration::from_secs(45) && cache.idle_reused().is_some());
        thread::sleep(Duration::from_millis(10));
    }
    record(json!({"event":"preloadReady", "ms":start.elapsed().as_millis()}));
    assert!(c.progress().unwrap().is_none());
    assert!(c.store().unwrap().draft(&key).unwrap().versions.is_empty());
    let run = || {
        block_on(c.execute(probe_request(&key, &medium, None), Processing::default())).unwrap();
        assert_eq!(cache.idle_reused(), Some(true));
        let store = c.store().unwrap();
        let draft = store.draft(&key).unwrap();
        let v = draft.versions.last().unwrap();
        assert_eq!(v.status, Status::Complete);
        store.result(&key, &v.id).unwrap()
    };
    let reference = run();
    c.configure(&json!({"midiTranscription":{"modelRetention":"immediate"}}));
    assert!(cache.idle_reused().is_none());
    c.configure(&json!({}));
    hint(true);
    assert!(
        cache.idle_reused().is_none(),
        "completed draft was preloaded"
    );
    hint(false);
    assert_eq!(run(), reference);
}

#[test]
#[ignore = "requires a packaged worker, Medium and one minute of idle time"]
fn real_desktop_preload_releases_while_still_on_transcription() {
    let (_temp, c, medium, key) = desktop_fixture();
    c.configure(&json!({}));
    c.0.startup.visibility(true);
    let start = Instant::now();
    block_on(c.prepare(
        Some(
            serde_json::from_value(json!({"modelId": medium.id, "sha256": medium.sha256})).unwrap(),
        ),
        Some(serde_json::from_value(json!({"draftId":key})).unwrap()),
    ))
    .unwrap();
    let mut loaded = false;
    while c.0.startup.idle_reused().is_some() {
        assert!(start.elapsed() < Duration::from_secs(65));
        loaded |= !loaded && c.0.startup.preload_ready();
        thread::sleep(Duration::from_millis(100));
    }
    record(json!({"event":"preloadExpired","ms":start.elapsed().as_millis()}));
    assert!(loaded && start.elapsed() >= Duration::from_secs(60));
    assert!(c.progress().unwrap().is_none());
    assert!(c.store().unwrap().draft(&key).unwrap().versions.is_empty());
}

#[test]
#[ignore = "requires the packaged worker, installed Medium, multi-batch test audio and free memory"]
fn real_desktop_startup_reuses_and_releases_local_model() {
    let (_temp, c, medium, key) = desktop_fixture();
    let mode = |mode: &str| {
        c.configure(&json!({"midiTranscription":{
            "modelRetention": mode, "modelRetentionSeconds": 1
        }}))
    };
    mode("adaptive");
    c.0.startup.visibility(true);
    let medium_selection = || {
        Some(
            serde_json::from_value(json!({
                "modelId": medium.id, "sha256": medium.sha256
            }))
            .unwrap(),
        )
    };
    let info = c.store().unwrap().info(&key).unwrap();
    assert!(c.0.startup.audio(&key, &info).is_some());
    let prep = Instant::now();
    thread::scope(|scope| {
        let hardware = scope.spawn(|| c.0.startup.hardware.detect());
        block_on(c.prepare(medium_selection(), None)).unwrap();
        let hw = hardware.join().unwrap();
        assert!(hw.warning.is_none(), "{:?}", hw.warning);
    });
    record(json!({"event":"prepared","ms":prep.elapsed().as_millis()}));
    assert!(c.progress().unwrap().is_none());
    assert!(c.store().unwrap().draft(&key).unwrap().versions.is_empty());
    let mut reference = None;
    let run = |warm: bool, reference: &mut Option<_>| {
        let request = probe_request(&key, &medium, None);
        let start = Instant::now();
        let (first, elapsed) = thread::scope(|scope| {
            let task = scope.spawn(|| {
                block_on(c.execute(request, Processing::default())).unwrap();
                start.elapsed()
            });
            let mut first = None;
            while !task.is_finished() {
                if c.progress()
                    .unwrap()
                    .and_then(|p| p.live)
                    .is_some_and(|l| l.notes > 0)
                {
                    first = Some(start.elapsed());
                    if !warm {
                        // Browse another choice with this transcription still
                        // running. Its worker belongs to the job until done.
                        block_on(c.prepare(None, None)).unwrap();
                        assert!(c.0.startup.idle_reused().is_none());
                    }
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            let elapsed = task.join().unwrap();
            (
                first.expect("use a multi-batch signal with early notes"),
                elapsed,
            )
        });
        assert_eq!(c.0.startup.idle_reused(), Some(warm));
        let store = c.store().unwrap();
        let draft = store.draft(&key).unwrap();
        let version = draft.versions.iter().max_by_key(|v| v.number).unwrap();
        assert_eq!(version.status, Status::Complete);
        let score = store.result(&key, &version.id).unwrap();
        assert_eq!(reference.get_or_insert_with(|| score.clone()), &score);
        record(
            json!({"event":"startup", "warm":warm, "firstNotesMs": first.as_millis(),
            "ms":elapsed.as_millis(),"notes":version.notes,"device":version.device}),
        );
    };
    let wait_until_unloaded = || {
        let until = Instant::now() + Duration::from_secs(4);
        while c.0.startup.idle_reused().is_some() {
            assert!(Instant::now() < until, "idle model still loaded");
            thread::sleep(Duration::from_millis(25));
        }
    };
    for policy in ["immediate", "custom", "game"] {
        mode("adaptive");
        run(false, &mut reference);
        // Return during the grace period. The next job must use the exact
        // session from the previous job and produce the same score.
        block_on(c.prepare(medium_selection(), None)).unwrap();
        run(true, &mut reference);
        match policy {
            "immediate" => {
                mode("immediate");
                assert!(c.0.startup.idle_reused().is_none());
            }
            "custom" => {
                mode("custom");
                assert!(c.0.startup.idle_reused().is_some());
                wait_until_unloaded();
            }
            _ => {
                c.observe_focus(true, None);
                wait_until_unloaded();
                assert!(c.0.startup.audio(&key, &info).is_none());
            }
        }
    }
}

#[test]
#[ignore = "requires extracted desktop, installed Medium, generated audio and an idle machine"]
fn measure_packaged_converter() {
    let mode = std::env::var("AMP_PROBE_MODE").unwrap_or_else(|_| "normal".into());
    let device = std::env::var("AMP_PROBE_DEVICE").unwrap_or_else(|_| "auto".into());
    record(json!({"event":"begin","pid":std::process::id(),"device":device,"mode":mode}));
    let font = bank();
    if mode == "baseline" {
        playback("alone", &font);
        return;
    }
    assert!(matches!(
        mode.as_str(),
        "normal" | "paced" | "paused" | "stop" | "stress"
    ));
    let (_temp, service, medium, key) = desktop_fixture();
    let hardware = Hardware::detect();
    assert!(hardware.warning.is_none(), "{:?}", hardware.warning);
    let processor = hardware
        .devices
        .iter()
        .find(|d| d.id == device || device == "auto")
        .expect("unknown AMP_PROBE_DEVICE");
    let settings = Processing {
        processing_device: processor.id.clone(),
        cpu_threads: None,
    };
    let request = probe_request(&key, &medium, None);
    let paused = mode == "paused";
    let cycles = if mode == "stress" {
        3
    } else {
        usize::from(paused)
    };
    let duty = if mode == "paced" {
        25
    } else if paused {
        1
    } else {
        100
    };
    service.configure(&json!({"midiTranscription":{"resumeDelaySeconds":0,"gameFocus":"throttle","backgroundSpeed":duty}}));
    service.observe_focus(duty < 100, None);
    let start = Instant::now();
    record(
        json!({"event":"start","device":processor.name,"duty":duty,"threads":hardware.auto_threads}),
    );
    let elapsed = thread::scope(|scope| {
        let task = scope.spawn(|| {
            let result = block_on(service.execute(request, settings.clone()));
            (result, start.elapsed())
        });
        let wait = |check: &dyn Fn(&Value) -> bool| {
            let until = Instant::now() + Duration::from_secs(240);
            while !task.is_finished() {
                let p = serde_json::to_value(service.progress().unwrap()).unwrap();
                if check(&p) {
                    return p;
                }
                if Instant::now() >= until {
                    if let Some(id) = p["attempt"].as_str() {
                        let _ = service.control(id, Command::Stop, settings.clone());
                    }
                    panic!("No matching progress: {p}");
                }
                thread::sleep(Duration::from_millis(10));
            }
            panic!("Worker ended before requested measurement");
        };
        let active = wait(&|p| p["stage"] == "running");
        let attempt = active["attempt"].as_str().unwrap();
        record(
            json!({"event":"loaded","elapsedMs":start.elapsed().as_millis(),"duty":active["duty"]}),
        );
        if mode == "stop" {
            thread::sleep(Duration::from_millis(200));
            let stop = Instant::now();
            service
                .control(attempt, Command::Stop, settings.clone())
                .unwrap();
            let (result, elapsed) = task.join().unwrap();
            assert!(result.unwrap_err().contains("cancelled"));
            record(json!({"event":"stopped","ms":stop.elapsed().as_millis()}));
            return elapsed;
        }
        if mode == "normal" || mode == "paced" {
            playback("concurrent", &font);
        }
        let mut revision = 0;
        for cycle in 0..cycles {
            let ready = wait(&|p| p["live"]["revision"].as_u64().unwrap_or_default() > revision);
            if paused && processor.id != "cpu" {
                assert_eq!(ready["duty"], 1);
                thread::sleep(Duration::from_millis(100));
            }
            let pause = Instant::now();
            service.observe_song(true);
            let parked = wait(&|p| p["reason"] == "playback" && p["unloaded"] == true);
            record(
                json!({"event":"unloaded","cycle":cycle,"ms":pause.elapsed().as_millis(),"live":parked["live"]}),
            );
            service.observe_focus(false, None);
            if paused {
                playback("unloaded", &font);
            } else {
                thread::sleep(Duration::from_secs(1));
            }
            let p = serde_json::to_value(service.progress().unwrap()).unwrap();
            assert_eq!(p["reason"], "playback");
            assert_eq!(p["unloaded"], true);
            assert_eq!(p["live"], parked["live"]);
            revision = p["live"]["revision"].as_u64().unwrap();
            let resume = Instant::now();
            service.observe_song(false);
            wait(&|p| p["stage"] == "running");
            record(json!({"event":"resumed","cycle":cycle,"ms":resume.elapsed().as_millis()}));
        }
        let mut last = 0;
        while !task.is_finished() {
            if let Some(state) = service.progress().unwrap().and_then(|p| p.live) {
                if state.revision >= last + 20 {
                    record(json!({"event":"batch","live":state}));
                    last = state.revision;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        let (result, elapsed) = task.join().unwrap();
        result.unwrap();
        elapsed
    });
    let store = service.store().unwrap();
    let draft = store.draft(&key).unwrap();
    assert_eq!(draft.versions.len(), 1);
    let version = &draft.versions[0];
    if mode == "stop" {
        assert_eq!(version.status, Status::Stopped);
        return;
    }
    assert_eq!(version.status, Status::Complete);
    assert_eq!(version.device, processor.name);
    let ids = version
        .parts
        .iter()
        .map(|p| p.id.clone())
        .collect::<Vec<_>>();
    let midi = store
        .selection(&key, &version.id, &ids)
        .unwrap()
        .encode(false)
        .unwrap()
        .unwrap();
    let parsed = amp_core::parse_midi_bytes(&midi).unwrap();
    let notes = parsed.events.iter().filter(|e| e.is_note_on).count();
    assert_eq!(notes, version.notes);
    assert_eq!(parsed.events.len(), 2 * notes);
    let mut preview = MidiPreview::new(&midi, vec![font], false).unwrap();
    let audible = (0..25).any(|_| preview.read(1., false).iter().any(|v| v.abs() > 1e-6));
    assert!(audible);
    record(
        json!({"event":"complete","notes":notes,"tracks":version.parts.len(),"device":version.device,
        "ms":elapsed.as_millis(),"durationUs":draft.duration_us,"midiSha256":hex(&Sha256::digest(midi))}),
    );
}
