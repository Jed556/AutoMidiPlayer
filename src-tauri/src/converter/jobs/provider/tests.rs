use super::*;
use amp_core::transcription::Resume;
use serde_json::Value;

fn feed() -> Feed {
    Feed {
        after: 0,
        state: Resume::default(),
        duration: 2_000_000,
        count: 0,
    }
}

fn caps() -> Capabilities {
    Capabilities {
        progressive: true,
        resume: true,
        pause: true,
        cancel: false,
        instrument_targeting: false,
    }
}

fn update() -> Value {
    json!({"kind":"batch","attempt":"first","sequence":1,"fraction":0.5,
        "throughUs":1_000_000,"resumePoint":"opaque",
        "tracks":[{"index":0,"name":"Piano","program":0,
            "notes":[{"pitch":69,"velocity":85,"startUs":100,"endUs":500_000}]}]})
}

fn accept(f: &mut Feed, value: Value, caps: &Capabilities) -> Result<Step> {
    let event = serde_json::from_value(value).map_err(|e| e.to_string())?;
    f.accept(event, "first", caps)
}

#[test]
fn ignore_stale_or_duplicate_updates_and_reject_gaps_and_changed_tracks() {
    let mut f = feed();
    let mut stale = update();
    stale["attempt"] = json!("old");
    assert!(matches!(
        accept(&mut f, stale, &caps()).unwrap(),
        Step::Ignore
    ));
    assert!(matches!(
        accept(&mut f, update(), &caps()).unwrap(),
        Step::Batch(_)
    ));
    assert!(matches!(
        accept(&mut f, update(), &caps()).unwrap(),
        Step::Ignore
    ));
    let mut next = update();
    next["sequence"] = json!(2);
    next["throughUs"] = json!(1_800_000);
    next["fraction"] = json!(0.9);
    next["tracks"][0]["notes"][0]["startUs"] = json!(1_200_000);
    next["tracks"][0]["notes"][0]["endUs"] = json!(1_400_000);
    for (path, bad) in [
        ("/sequence", json!(3)),
        ("/fraction", json!(0.4)),
        ("/throughUs", json!(500_000)),
        ("/resumePoint", json!("")),
        ("/tracks/0/program", json!(1)),
        ("/tracks/0/name", json!("Bass")),
        ("/tracks/0/index", json!(3)),
        ("/tracks/0/notes/0/pitch", json!(128)),
        ("/tracks/0/notes/0/velocity", json!(0)),
        ("/tracks/0/notes/0/startUs", json!(999_999)),
        ("/tracks/0/notes/0/endUs", json!(2_000_001)),
    ] {
        let mut invalid = next.clone();
        *invalid.pointer_mut(path).unwrap() = bad;
        assert!(accept(&mut f, invalid, &caps()).is_err(), "{path}");
        assert_eq!((f.count, f.after), (1, 1));
    }
    let mut bad = next.clone();
    bad["tracks"]
        .as_array_mut()
        .unwrap()
        .push(next["tracks"][0].clone());
    assert!(accept(&mut f, bad, &caps()).is_err());
    assert_eq!(f.state.tracks[0].notes.len(), 1);
    accept(&mut f, next, &caps()).unwrap();
    let finish = json!({"kind":"complete","attempt":"first","sequence":3,"fraction":1,
        "throughUs":2_000_000,"tracks":[]});
    let Step::Complete(score, _) = accept(&mut f, finish, &caps()).unwrap() else {
        panic!()
    };
    assert_eq!(score.tracks[0].notes.len(), 2);
}

#[test]
fn progressive_and_restart_are_independent_of_pause_and_cancel() {
    for mask in 0..16 {
        let caps = Capabilities {
            progressive: mask & 1 != 0,
            resume: mask & 2 != 0,
            pause: mask & 4 != 0,
            cancel: mask & 8 != 0,
            instrument_targeting: false,
        };
        let mut f = feed();
        let mut batch = update();
        if !caps.resume {
            assert!(accept(&mut f, batch.clone(), &caps).is_err());
            batch.as_object_mut().unwrap().remove("resumePoint");
        }
        if !caps.progressive {
            assert!(accept(&mut f, batch.clone(), &caps).is_err());
            batch["throughUs"] = json!(0);
            batch["tracks"] = json!([]);
        }
        let Step::Batch(WorkerEvent::Chunk {
            tracks,
            resume_point,
            ..
        }) = accept(&mut f, batch, &caps).unwrap()
        else {
            panic!()
        };
        assert_eq!(!resume_point.is_empty(), caps.resume);
        assert_eq!(!tracks.is_empty(), caps.progressive);
    }
}

#[test]
fn provider_must_acknowledge_the_right_attempt_and_state() {
    let ack = Ack {
        attempt: "first".into(),
        state: "paused".into(),
        capabilities: None,
        received_frames: None,
    };
    assert!(ack.check("old", "paused").is_err());
    assert!(ack.check("first", "cancelled").is_err());
    ack.check("first", "paused").unwrap();
    let mut f = feed();
    assert!(matches!(
        accept(&mut f, json!({"attempt":"first","kind":"pending"}), &caps()).unwrap(),
        Step::Pending
    ));
    let result = accept(
        &mut f,
        json!({"attempt":"first","kind":"error","message":"bad input"}),
        &caps(),
    );
    assert!(result.err().unwrap().contains("bad input"));
    assert_eq!(f.after, 0);
}
