use super::*;

const LOADED: &str = r#"{"event":"loaded","gpu":false}"#;
const PAUSED: &str = r#"{"event":"paused"}"#;
const NOTE: &str = r#"{"event":"note","program":0,"label":"acoustic_piano","pitch":60,"startUs":500,"endUs":1000}"#;
const CHUNK: &str = r#"{"event":"progress","fraction":0.5,"throughUs":500}"#;
const END: &str = r#"{"event":"progress","fraction":1,"throughUs":1000}"#;
const DONE: &str = r#"{"event":"done","count":1}"#;

#[test]
fn indexed_tracks_keep_duplicate_programs_velocity_and_drum_identity() {
    let lines = [
        LOADED,
        r#"{"event":"progress","fraction":0.4,"throughUs":0,"resumePoint":""}"#,
        r#"{"event":"note","track":0,"program":0,"label":"Left hand","pitch":45,"velocity":1,"startUs":0,"endUs":600}"#,
        r#"{"event":"note","track":1,"program":0,"label":"Right hand","pitch":69,"velocity":127,"startUs":20,"endUs":1010}"#,
        r#"{"event":"note","track":2,"program":128,"label":"Drums","pitch":36,"velocity":80,"startUs":100,"endUs":200}"#,
        r#"{"event":"note","track":0,"program":0,"label":"Left hand","pitch":45,"velocity":30,"startUs":700,"endUs":900}"#,
        END,
        r#"{"event":"done","count":4}"#,
    ];
    let mut batches = vec![];
    let input = lines.join("\n") + "\n";
    let score = read_events(input.as_bytes(), 1_000, None, &mut |p| {
        if let Progress::Chunk {
            resume_point,
            through_us,
            tracks,
            ..
        } = p
        {
            assert!(resume_point.is_empty());
            batches.push((through_us, tracks.len()));
        }
    })
    .unwrap();
    assert_eq!(batches, [(0, 0), (1_000, 3)]);
    let [left, right, drums] = score.tracks.as_slice() else {
        panic!("expected three tracks")
    };
    assert_eq!(left.program, Some(0));
    assert_eq!(left.notes.len(), 2);
    assert_eq!(left.notes[0].velocity, Some(1));
    assert_eq!(left.notes[1].velocity, Some(30));
    assert_eq!(right.name, "Right hand");
    assert_eq!(right.program, left.program);
    assert_eq!(right.notes[0].velocity, Some(127));
    assert_eq!(right.notes[0].end_us, 1_000);
    assert_eq!(drums.program, None);
    assert_eq!(drums.notes[0].pitch, 36);
}

#[test]
fn indexed_workers_must_keep_track_identity_and_midi_velocity_in_range() {
    let first = r#"{"event":"note","track":0,"program":0,"label":"Piano","pitch":69,"velocity":90,"startUs":10,"endUs":90}"#;
    for bad in [
        first.replace("\"track\":0", "\"track\":2"),
        first.replace("\"track\":0", "\"track\":256"),
        first.replace("\"program\":0", "\"program\":1"),
        first.replace("Piano", "Guitar"),
        first.replace("\"velocity\":90", "\"velocity\":0"),
        first.replace("\"velocity\":90", "\"velocity\":128"),
        NOTE.to_string(),
    ] {
        let input = [LOADED, first, &bad, END, r#"{"event":"done","count":2}"#].join("\n") + "\n";
        assert!(
            read_events(input.as_bytes(), 1_000, None, &mut |_| {}).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn only_complete_ordered_worker_results_can_be_exported() {
    let decode = |lines: &[&str]| {
        let text = lines.join("\n") + "\n";
        read_events(text.as_bytes(), 1_000, None, &mut |_| {})
    };
    let ok = decode(&[LOADED, CHUNK, NOTE, END, DONE]).unwrap();
    assert_eq!(ok.tracks[0].name, "Acoustic Piano");
    assert_eq!(ok.tracks[0].notes.len(), 1);
    assert_eq!(ok.tracks[0].notes[0].velocity, None);
    let resumed = decode(&[LOADED, PAUSED, NOTE, CHUNK, PAUSED, PAUSED, END, DONE]).unwrap();
    assert_eq!(resumed, ok);
    for malformed in [
        vec![LOADED, NOTE, PAUSED, END, DONE],
        vec![NOTE, END, DONE],
        vec![LOADED, NOTE, END],
        vec![LOADED, END, DONE],
        vec![LOADED, NOTE, CHUNK, DONE],
        vec![LOADED, NOTE, END, CHUNK, DONE],
        vec![LOADED, NOTE, END, DONE, NOTE],
        vec![LOADED, LOADED, NOTE, END, DONE],
        vec![LOADED, "bad message"],
    ] {
        assert!(matches!(
            decode(&malformed),
            Err(TranscriptionError::Protocol(_))
        ));
    }
    let broken = format!("{LOADED}\n{NOTE}\n{END}\n{DONE}");
    assert!(read_events(broken.as_bytes(), 1000, None, &mut |_| {}).is_err());
}

#[test]
fn callbacks_flush_late_notes_once_and_keep_instruments_in_first_seen_order() {
    let drum = NOTE
        .replace("\"program\":0", "\"program\":128")
        .replace("acoustic_piano", "drums");
    let early = NOTE.replace("\"startUs\":500", "\"startUs\":10");
    let input = [
        LOADED,
        CHUNK,
        &drum,
        END,
        &early,
        NOTE,
        END,
        r#"{"event":"done","count":3}"#,
    ]
    .join("\n")
        + "\n";
    let mut batches = vec![];
    let result = read_events(input.as_bytes(), 1000, None, &mut |p| {
        if let Progress::Chunk {
            tracks,
            through_us,
            fraction,
            ..
        } = p
        {
            batches.push((fraction, through_us, tracks));
        }
    })
    .unwrap();
    assert!(batches[0].2.is_empty());
    assert_eq!(batches[0].1, 500);
    assert_eq!(batches[1].0, 1.);
    assert_eq!(batches[2].0, 1.);
    assert_eq!(batches[1].2[0].track.program, None);
    assert_eq!(batches[2].2[0].index, 1);
    assert_eq!(batches[2].2[0].track.notes[0].start_us, 10);
    let gathered = batches
        .into_iter()
        .flat_map(|(_, _, parts)| parts.into_iter().map(|d| d.track))
        .collect::<Vec<_>>();
    assert_eq!(result.tracks, gathered);
    assert_eq!(result.tracks[1].notes.len(), 2);
    let unflushed = [LOADED, END, NOTE, DONE].join("\n") + "\n";
    assert!(read_events(unflushed.as_bytes(), 1_000, None, &mut |_| {}).is_err());
}

#[test]
fn job_controls_keep_manual_limits_and_reject_invalid_duty() {
    let model = ModelFile::linked(
        "model.gguf".into(),
        "test".into(),
        "test".into(),
        0,
        String::new(),
    );
    let mut job = Job::new(&model, Path::new("audio.wav"));
    let available = thread::available_parallelism()
        .map(NonZeroUsize::get)
        .unwrap_or(1);
    assert_eq!(job.thread_count(), (available / 2).max(1));
    job.threads = NonZeroUsize::new(usize::MAX);
    assert_eq!(job.thread_count(), available);
    job.threads = NonZeroUsize::new(1);
    assert_eq!(job.thread_count(), 1);
    assert_eq!(job.control().0, 100);
    job.set_gpu_duty(25).unwrap();
    assert_eq!(job.control().0, 25);
    job.set_paused(true);
    assert_eq!(job.control().0, 0);
    job.set_gpu_duty(100).unwrap();
    assert_eq!(job.control().0, 0);
    let last = job.control();
    job.set_paused(true);
    assert_eq!(job.control(), last);
    job.set_paused(false);
    job.set_paused(true);
    assert_ne!(job.control(), last);
    assert_eq!(job.control().0, 0);
    assert!(job.set_gpu_duty(0).is_err());
    assert!(job.set_gpu_duty(101).is_err());
    job.set_paused(false);
    assert_eq!(job.control().0, 100);
    let held = LOCAL_WORKER.lock().unwrap();
    let cancel = AtomicBool::new(false);
    assert!(matches!(
        transcribe(&job, &cancel, |_| panic!("a second worker started")),
        Err(TranscriptionError::Busy)
    ));
    drop(held);
    // An invalid input must release the slot as well.
    assert!(matches!(
        transcribe(&job, &cancel, |_| {}),
        Err(TranscriptionError::Io(_))
    ));
    assert!(LOCAL_WORKER.try_lock().is_ok());
}

fn fixture() -> (PathBuf, ModelFile, PathBuf) {
    let path =
        |key: &str| PathBuf::from(std::env::var_os(key).unwrap_or_else(|| panic!("set {key}")));
    let worker =
        path("AMP_TRANSCRIBER_KIT").join(format!("amp-muscriptor{}", std::env::consts::EXE_SUFFIX));
    let model = ModelFile::installed(&path("AMP_TRANSCRIBER_CATALOG"), Some("medium")).unwrap();
    (worker, model, path("AMP_TRANSCRIBER_PROBE"))
}

#[test]
fn invalid_preload_does_not_publish_a_worker_or_cache_a_bad_digest() {
    let file = std::env::temp_dir().join(format!("amp-preload-{}", uuid::Uuid::new_v4()));
    std::fs::write(&file, b"wrong").unwrap();
    let model = ModelFile::linked(file.clone(), "test".into(), "v1".into(), 5, "a".repeat(64));
    let worker = file.with_extension("absent");
    let verifier = std::sync::Arc::<ModelVerifier>::default();
    let mut session =
        WorkerSession::preload(verifier.clone(), &worker, model.clone(), Device::Cpu).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while session.preloading() {
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(5));
    }
    assert!(!session.check_idle());
    assert!(matches!(
        verifier.verify(&model, &AtomicBool::new(false)),
        Err(TranscriptionError::Integrity(_))
    ));
    std::fs::remove_file(file).unwrap();
}

#[test]
#[ignore = "requires a staged worker, installed Medium and generated audio"]
fn preload_hands_off_once_and_rejects_another_device() {
    let (worker, model, audio) = fixture();
    let cancel = AtomicBool::new(false);
    let job = Job::new(&model, &audio);
    let preload = |device| {
        WorkerSession::preload(std::sync::Arc::default(), &worker, model.clone(), device).unwrap()
    };
    let mut immediate = preload(job.device);
    assert!(immediate.matches(&worker, &model, job.device));
    assert!(!immediate.matches(&worker, &model, Device::Cpu));
    let mut other_revision = model.clone();
    other_revision.revision.push_str("-changed");
    assert!(!immediate.matches(&worker, &other_revision, job.device));
    let mut loaded = 0;
    let reference = immediate
        .transcribe(&worker, &job, None, &cancel, |p| {
            if matches!(p, Progress::Loaded { .. }) {
                loaded += 1;
            }
        })
        .unwrap();
    assert_eq!(loaded, 1);
    assert!(immediate.reused());
    drop(immediate);
    let mut ready = preload(job.device);
    let deadline = Instant::now() + Duration::from_secs(45);
    while ready.preloading() {
        assert!(Instant::now() < deadline);
        assert!(ready.check_idle());
        thread::sleep(Duration::from_millis(25));
    }
    assert!(ready.check_idle());
    assert!(ready.matches(&worker, &model, job.device));
    assert_eq!(
        ready
            .transcribe(&worker, &job, None, &cancel, |_| {})
            .unwrap(),
        reference
    );
    assert!(ready.reused());
    drop(ready);
    let mut other = preload(Device::Cpu);
    assert_ne!(job.device, Device::Cpu);
    assert_eq!(
        other
            .transcribe(&worker, &job, None, &cancel, |_| {})
            .unwrap(),
        reference
    );
    assert!(!other.reused());
}

#[test]
#[ignore = "requires a staged GPU worker, installed Medium and generated audio"]
fn session_reuses_model_only_and_recovers_from_idle_exit() {
    let (worker, model, audio) = fixture();
    let (info, prepared) = AudioInfo::inspect_for_conversion(&audio).unwrap();
    let prepared = prepared.as_ref().expect("use a short test clip");
    let mut job = Job::new(&model, &audio);
    job.source = Some(&info);
    let cancel = AtomicBool::new(false);
    let mut session = WorkerSession::new(std::sync::Arc::default());
    let (reference, _) = run(&worker, &job, &cancel, &mut |_| {}).unwrap();
    let mut saved = Resume::default();
    let cold = session
        .transcribe(&worker, &job, Some(prepared), &cancel, |p| {
            if let Progress::Chunk {
                fraction,
                through_us,
                resume_point,
                tracks,
            } = p
            {
                if saved.point.is_empty() && !resume_point.is_empty() {
                    saved = Resume {
                        fraction,
                        through_us,
                        point: resume_point,
                        tracks: tracks.into_iter().map(|delta| delta.track).collect(),
                    };
                }
            }
        })
        .unwrap();
    assert!(!session.reused());
    assert_eq!(reference, cold);
    assert!(!saved.point.is_empty());
    assert!(session.check_idle());
    job.resume = Some(&saved);
    job.threads = NonZeroUsize::new(1);
    let resumed = session
        .transcribe(&worker, &job, None, &cancel, |_| {})
        .unwrap();
    assert!(session.reused());
    assert_eq!(reference, resumed);
    job.resume = None;
    job.threads = None;
    let targets = ["acoustic_piano".to_owned()];
    job.instruments = &targets;
    let restricted = session
        .transcribe(&worker, &job, Some(prepared), &cancel, |_| {})
        .unwrap();
    assert!(session.reused());
    assert!(restricted.tracks.iter().all(|t| t.program == Some(0)));
    job.instruments = &[];
    let full = session
        .transcribe(&worker, &job, Some(prepared), &cancel, |_| {})
        .unwrap();
    assert_eq!(reference, full);
    assert!(session.reused());
    session.simulate_exit();
    let recovered = session
        .transcribe(&worker, &job, Some(prepared), &cancel, |_| {})
        .unwrap();
    assert_eq!(reference, recovered);
    assert!(!session.reused());
    job.set_paused(true);
    let stopped = session.transcribe(&worker, &job, None, &cancel, |p| {
        if matches!(p, Progress::Paused) {
            cancel.store(true, Ordering::Release);
        }
    });
    assert!(matches!(stopped, Err(TranscriptionError::Cancelled)));
    assert!(!session.check_idle());
}

#[test]
#[ignore = "requires a staged worker, Medium and a multi-chunk probe with notes"]
fn pause_interrupts_decode_and_reuses_the_last_complete_update() {
    let (worker, model, audio) = fixture();
    let mut job = Job::new(&model, &audio);
    // Allow time for the control pipe to deliver a pause inside a real chunk.
    job.device = Device::Cpu;
    job.threads = NonZeroUsize::new(4);
    let cancel = AtomicBool::new(false);
    let mut session = WorkerSession::new(std::sync::Arc::default());
    let mut chunks = 0;
    let mut pauses = Vec::new();
    let mut after_notes = None;
    let interrupt = || {
        thread::sleep(Duration::from_millis(80));
        job.set_paused(true);
    };
    let resumed = session
        .transcribe(&worker, &job, None, &cancel, |event| match event {
            Progress::Loaded { .. } => interrupt(),
            Progress::Chunk {
                tracks, fraction, ..
            } => {
                chunks += 1;
                if after_notes.is_none() && fraction < 1. && !tracks.is_empty() {
                    after_notes = Some(chunks);
                    interrupt();
                }
            }
            Progress::Paused => {
                pauses.push(chunks);
                job.set_paused(false);
                if pauses.len() == 2 {
                    // Interrupt the retry before it can replace the checkpoint.
                    interrupt();
                }
            }
            _ => {}
        })
        .unwrap();
    let at = after_notes.expect("use a probe with notes before the last chunk");
    assert_eq!(pauses, [0, at, at]);
    let reference = session
        .transcribe(&worker, &job, None, &cancel, |_| {})
        .unwrap();
    assert!(session.reused());
    assert_eq!(resumed, reference);
}

#[test]
#[ignore = "requires an installed Medium kit and generated WAV probe"]
fn cancel_paused_worker_after_load() {
    let (worker, model, audio) = fixture();
    let job = Job::new(&model, &audio);
    job.set_paused(true);
    let cancel = AtomicBool::new(false);
    let mut at = None;
    let result = run(&worker, &job, &cancel, &mut |progress| {
        if matches!(progress, Progress::Paused) {
            at = Some(Instant::now());
            cancel.store(true, Ordering::Relaxed);
        }
        assert!(!matches!(progress, Progress::Chunk { .. }));
    });
    assert!(
        matches!(result, Err(TranscriptionError::Cancelled)),
        "{result:?}"
    );
    let elapsed = at.unwrap().elapsed();
    println!("Cancelled a paused job in {elapsed:?}");
    assert!(elapsed < Duration::from_secs(4));
}

#[test]
#[ignore = "requires GPU worker, verified Medium and generated WAV probe"]
fn changing_gpu_duty_interrupts_the_wait() {
    let (worker, model, audio) = fixture();
    let job = Job::new(&model, &audio);
    job.set_gpu_duty(1).unwrap();
    let cancel = AtomicBool::new(false);
    let mut gpu = false;
    let mut changed = None;
    let mut acknowledgments = 0;
    let (output, _) = run(&worker, &job, &cancel, &mut |progress| match progress {
        Progress::Loaded { gpu: used } => gpu = used,
        Progress::Chunk { fraction, .. } if fraction < 1. && changed.is_none() => {
            // A 1% target would sleep for 99x the work just measured.
            thread::sleep(Duration::from_millis(150));
            job.set_paused(true);
            changed = Some(Instant::now());
        }
        Progress::Paused => {
            acknowledgments += 1;
            job.set_paused(false);
            if acknowledgments == 1 {
                // Re-pause before the 1% pacing interval has ended.
                job.set_paused(true);
            } else {
                job.set_gpu_duty(100).unwrap();
            }
        }
        _ => {}
    })
    .unwrap();
    assert!(gpu);
    assert_eq!(acknowledgments, 2);
    assert!(!output.tracks.is_empty());
    let elapsed = changed.expect("a multi-chunk probe is required").elapsed();
    println!("Remaining GPU work after policy change: {elapsed:?}");
    assert!(elapsed < Duration::from_secs(30));
}

#[test]
#[ignore = "requires Medium and a generated multi-chunk WAV probe"]
fn resume_with_a_new_worker_reproduces_each_note_once() {
    let (worker, model, audio) = fixture();
    let cancel = AtomicBool::new(false);
    let job = Job::new(&model, &audio);
    let mut seed = Resume::default();
    let mut first = None;
    let (reference, _) = run(&worker, &job, &cancel, &mut |event| {
        if let Progress::Chunk {
            fraction,
            through_us,
            tracks,
            resume_point,
        } = event
        {
            if resume_point.is_empty() {
                return;
            }
            for delta in tracks {
                if delta.index == seed.tracks.len() {
                    seed.tracks.push(delta.track);
                } else {
                    seed.tracks[delta.index].notes.extend(delta.track.notes);
                }
            }
            seed.fraction = fraction;
            seed.through_us = through_us;
            seed.point = resume_point;
            if first.is_none() && fraction < 1. {
                first = Some(seed.clone());
            }
        }
    })
    .unwrap();
    assert!(!reference.tracks.is_empty());
    assert_eq!(seed.fraction, 1.);
    for boundary in [first.expect("at least two batches"), seed] {
        let mut retry = Job::new(&model, &audio);
        retry.resume = Some(&boundary);
        retry.threads = NonZeroUsize::new(1);
        let (recovered, _) = run(&worker, &retry, &cancel, &mut |_| {}).unwrap();
        assert_eq!(recovered, reference);
        println!(
            "Recovered {} tracks from {:.1}%",
            reference.tracks.len(),
            boundary.fraction * 100.
        );
    }
}
