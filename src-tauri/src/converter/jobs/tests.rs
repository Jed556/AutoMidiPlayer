use super::*;
use amp_core::transcription::{Note, Track};

fn start(service: &Converter, progressive: bool) -> Slot {
    let (slot, _) = service
        .reserve(&Request {
            action: Action::Convert,
            protect: Default::default(),
            can_pause: None,
            upload: None,
            model_id: "medium".into(),
            sha256: String::new(),
            draft_id: Some("draft".into()),
            version_id: None,
            instruments: vec![],
        })
        .unwrap();
    lock(&service.0.operation)
        .unwrap()
        .as_mut()
        .unwrap()
        .begin_version("run".into(), 12_000_000, progressive, None);
    slot
}

fn notes(index: usize, start_us: u64) -> TrackDelta {
    TrackDelta {
        index,
        track: Track {
            name: format!("Track {index}"),
            program: Some(40 - index as u8),
            notes: vec![Note {
                start_us,
                end_us: start_us + 450_000,
                pitch: 61,
                velocity: None,
            }],
        },
    }
}

#[test]
fn stage_logs_skip_ticks_and_recognize_warm_and_cold_resumes() {
    let temp = tempfile::tempdir().unwrap();
    let c = Converter::new(temp.path().into());
    let _slot = start(&c, true);
    let mut p = c.progress().unwrap().unwrap();
    for (stage, expected) in [
        ("downloading", Some("Downloading model")),
        ("verifying", None),
        ("loading", None),
        ("running", Some("Transcription started")),
        ("pausing", Some("Pausing transcription")),
        ("paused", Some("Transcription paused")),
        ("running", Some("Transcription resumed")),
    ] {
        assert_eq!(p.stage_message(stage), expected);
        p.set_stage(stage);
        assert_eq!(p.stage_message(stage), None);
    }
    p.set_stage("loading");
    p.elapsed_ms = Some(250);
    assert_eq!(p.stage_message("running"), Some("Transcription resumed"));
    p.elapsed_ms = None;
    p.fraction = 0.25;
    assert_eq!(p.stage_message("running"), Some("Transcription resumed"));
    assert_eq!(
        p.stage_message("cancelling"),
        Some("Stopping transcription")
    );
    p.version_id = None;
    assert_eq!(p.stage_message("cancelling"), None);
}

#[test]
fn manual_pause_interrupts_preparation_but_respects_retention_after_load() {
    use amp_core::transcription::ModelFile;
    use std::time::Duration;

    let temp = tempfile::tempdir().unwrap();
    let c = Converter::new(temp.path().into());
    let _slot = start(&c, true);
    let file = temp.path().join("fixture");
    let model = ModelFile::linked(file.clone(), "medium".into(), "r".into(), 1, "0".repeat(64));
    let job = Job::new(&model, &file);
    let now = Instant::now();
    let should_release = |loaded, acknowledged| {
        {
            let mut slot = lock(&c.0.operation).unwrap();
            let op = slot.as_mut().unwrap();
            op.policy.can_pause = true;
            op.policy.can_resume = true;
            op.policy.manual = true;
            op.policy.acknowledged = acknowledged;
            op.loaded = loaded;
        }
        let shutdown = AtomicBool::new(false);
        let mut next_check = now + Duration::from_secs(30);
        c.observe_worker(&job, &shutdown, &mut next_check).unwrap();
        shutdown.load(Ordering::Acquire)
    };
    let configure = |mode| {
        c.configure(&serde_json::json!({"midiTranscription": {
            "modelRetention": mode, "modelRetentionSeconds": 10
        }}))
    };
    configure("adaptive");
    assert!(should_release(false, None));
    assert!(!should_release(true, None));
    assert!(!should_release(true, Some(now)));
    configure("custom");
    assert!(!should_release(true, Some(now)));
    assert!(should_release(true, Some(now - Duration::from_secs(11))));
    configure("immediate");
    assert!(!should_release(true, None));
    assert!(should_release(true, Some(now)));
}

#[test]
fn elapsed_time_counts_running_intervals_once_and_carries_the_remainder_across_attempts() {
    use std::time::Duration;
    let temp = tempfile::tempdir().unwrap();
    let c = Converter::new(temp.path().into());
    let _slot = start(&c, true);
    let mut slot = lock(&c.0.operation).unwrap();
    let op = slot.as_mut().unwrap();
    let origin = Instant::now();
    let at = |ms| origin + Duration::from_millis(ms);
    assert_eq!(op.elapsed_at(at(900)), Some(0));
    op.time_running(true, at(1_000));
    op.time_running(true, at(1_100));
    assert_eq!(op.elapsed_at(at(1_400)), Some(400));
    op.time_running(false, at(1_750));
    op.time_running(false, at(5_500));
    assert_eq!(op.elapsed_at(at(9_000)), Some(750));
    op.time_running(true, at(10_000));
    op.time_running(false, at(10_499));
    let saved = op.elapsed_at(at(11_000));
    assert_eq!(saved, Some(1_249));
    op.begin_version("run".into(), 12_000_000, true, saved);
    op.chunk(0.6, 7_200_000, vec![]).unwrap();
    assert_eq!(op.elapsed_at(at(50_000)), saved);
    op.time_running(true, at(51_000));
    op.time_running(false, at(51_751));
    op.chunk(1., 12_000_000, vec![]).unwrap();
    op.time_running(true, at(52_000));
    assert_eq!(op.elapsed_at(at(60_000)), Some(2_000));
}

#[test]
fn slow_batches_and_exit_save_the_clock_without_moving_the_note_cursor() {
    use crate::converter::{drafts::Draft, recovery::Checkpoint, tests::version};
    use std::time::Duration;

    let temp = tempfile::tempdir().unwrap();
    let c = Converter::new(temp.path().into());
    let model = c.store().unwrap().catalog().unwrap().models.remove(1);
    let mut v = version(&model);
    let key = drafts::id().unwrap();
    let id = v.id.clone();
    v.checkpoint =
        Some(Checkpoint::new(&key, &v, "source", "engine", &model.capabilities).unwrap());
    c.store()
        .unwrap()
        .save(&Draft {
            id: key.clone(),
            name: "Clock".into(),
            path: temp.path().join("test.wav"),
            created_ms: 0,
            duration_us: 12_000_000,
            rate: 44_100,
            channels: 1,
            versions: vec![v.clone()],
            last_number: 1,
        })
        .unwrap();
    let read = || c.store().unwrap().draft(&key).unwrap().versions.remove(0);
    assert_eq!(read().elapsed_ms, None);
    let _slot = start(&c, false);
    {
        let mut slot = lock(&c.0.operation).unwrap();
        let a = slot.as_mut().unwrap();
        a.progress.draft_id = Some(key.clone());
        a.begin_version(id.clone(), 12_000_000, false, Some(1_200));
    }
    c.report("loading", 0., None);
    assert_eq!(c.progress().unwrap().unwrap().elapsed_ms, Some(1_200));
    c.report("running", 0., None);
    let advance = |ms| {
        let mut slot = lock(&c.0.operation).unwrap();
        let a = slot.as_mut().unwrap();
        a.running_since = Some(a.running_since.unwrap() - Duration::from_millis(ms));
    };
    advance(2_100);
    c.plan(false).unwrap();
    let saved = read();
    assert!(saved.elapsed_ms.unwrap() >= 3_300);
    assert_eq!(saved.checkpoint.unwrap().sequence, 0);
    advance(600);
    c.checkpoint(&key, &id, 0.25, 3_000_000, "01".into(), &[])
        .unwrap();
    let batch = read().elapsed_ms.unwrap();
    assert!(batch >= 3_900);
    advance(350);
    c.save_elapsed_on_exit().unwrap();
    let reopened = Converter::new(temp.path().into());
    let recovered = reopened
        .store()
        .unwrap()
        .draft(&key)
        .unwrap()
        .versions
        .remove(0);
    assert!(recovered.elapsed_ms.unwrap() >= batch + 350);
    assert_eq!(recovered.checkpoint.unwrap().sequence, 1);
    advance(150);
    c.finish_run(&key, v, Err("Lost worker".into()))
        .unwrap_err();
    let interrupted = read();
    assert_eq!(interrupted.status, Status::Interrupted);
    assert_eq!(
        interrupted.elapsed_ms,
        c.progress().unwrap().unwrap().elapsed_ms
    );
    assert!(interrupted.elapsed_ms.unwrap() >= batch + 500);
}

#[test]
fn live_cursors_are_scoped_and_silence_and_the_last_flush_are_distinct() {
    let temp = tempfile::tempdir().unwrap();
    let c = Converter::new(temp.path().into());
    let slot = start(&c, true);
    let read = |after| c.updates("draft".into(), "run".into(), after);
    let score = c.live_score("draft", "run").unwrap().unwrap();
    assert_eq!(score.through_us().unwrap(), 0);
    {
        let mut op = lock(&c.0.operation).unwrap();
        let op = op.as_mut().unwrap();
        op.chunk(0.5, 4_800_000, vec![notes(0, 1_000_000)]).unwrap();
        op.chunk(1., 9_800_000, vec![]).unwrap();
    }
    assert!(c
        .updates("another".into(), "run".into(), 0)
        .unwrap()
        .is_none());
    assert!(c
        .updates("draft".into(), "older".into(), 0)
        .unwrap()
        .is_none());
    assert!(c.live_score("draft", "older").unwrap().is_none());
    let silence = read(1).unwrap().unwrap();
    assert_eq!(silence.summary.revision, 2);
    assert_eq!(silence.summary.notes, 1);
    assert!(silence.tracks.is_empty());
    let summary = serde_json::to_value(c.progress().unwrap()).unwrap();
    assert_eq!(summary["fraction"], 1.);
    assert_eq!(summary["live"]["throughUs"], 9_800_000);
    assert!(summary["live"].get("tracks").is_none());
    assert!(read(3).is_err());
    lock(&c.0.operation)
        .unwrap()
        .as_mut()
        .unwrap()
        .chunk(
            1.,
            12_000_000,
            vec![notes(0, 2_000_000), notes(1, 10_000_000)],
        )
        .unwrap();
    let tail = read(2).unwrap().unwrap();
    assert_eq!(tail.tracks.len(), 2);
    assert_eq!(tail.tracks[0].track.notes.len(), 1);
    assert!(read(3).unwrap().unwrap().tracks.is_empty());
    let snapshot = serde_json::to_value(read(0).unwrap().unwrap()).unwrap();
    assert_eq!(snapshot["notes"], 3);
    assert_eq!(snapshot["tracks"][0]["notes"][1]["startUs"], 2_000_000);
    assert_eq!(snapshot["tracks"][1]["program"], 39);
    assert_eq!(score.through_us().unwrap(), 12_000_000);
    drop(slot);
    assert!(read(0).unwrap().is_none());
    assert!(c.progress().unwrap().is_none());
}

#[test]
fn final_only_providers_and_cancelled_jobs_cannot_publish_live_notes() {
    let temp = tempfile::tempdir().unwrap();
    let c = Converter::new(temp.path().into());
    let send = || {
        lock(&c.0.operation)
            .unwrap()
            .as_mut()
            .unwrap()
            .chunk(1., 12_000_000, vec![notes(0, 0)])
            .unwrap()
    };
    let slot = start(&c, false);
    send();
    let status = c.progress().unwrap().unwrap();
    assert_eq!(status.fraction, 1.);
    assert!(status.live.is_none());
    assert!(c.live_score("draft", "run").unwrap().is_none());
    assert!(c
        .updates("draft".into(), "run".into(), 0)
        .unwrap()
        .is_none());
    drop(slot);
    let _slot = start(&c, true);
    let attempt = c.progress().unwrap().unwrap().attempt;
    assert!(c.cancel(&attempt).is_err());
    lock(&c.0.operation)
        .unwrap()
        .as_mut()
        .unwrap()
        .request_stop();
    send();
    let status = c.progress().unwrap().unwrap();
    assert_eq!(status.stage, "cancelling");
    assert_eq!(status.live.unwrap().revision, 0);
}

#[test]
fn a_late_download_cancel_never_stops_a_retry_or_a_new_download() {
    let temp = tempfile::tempdir().unwrap();
    let c = Converter::new(temp.path().into());
    let request = Request {
        action: Action::DownloadAndConvert,
        model_id: "medium".into(),
        sha256: String::new(),
        draft_id: Some("draft".into()),
        version_id: None,
        can_pause: Some(true),
        upload: None,
        instruments: vec![],
        protect: Default::default(),
    };
    let (first, cancel) = c.reserve(&request).unwrap();
    let previous = c.progress().unwrap().unwrap().attempt;
    c.report("downloading", 0.2, None);
    c.cancel(&previous).unwrap();
    assert!(cancel.load(Ordering::Acquire));
    drop(first);
    let (_second, cancel) = c.reserve(&request).unwrap();
    let next = c.progress().unwrap().unwrap().attempt;
    assert!(c.cancel(&previous).is_err());
    c.report("verifying", 0., None);
    assert!(c.cancel(&next).is_err());
    assert!(!cancel.load(Ordering::Acquire));
}
