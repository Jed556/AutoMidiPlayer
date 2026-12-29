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
        .begin_version("run".into(), 12_000_000, progressive);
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
