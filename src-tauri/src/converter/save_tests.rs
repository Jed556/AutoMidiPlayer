use super::*;
use crate::converter::{
    devices::Processing,
    drafts::{Controls, Draft, Status, Version},
    models::Revision,
    PreviewAction, ReviewSource,
};
use amp_core::{
    parse_midi_bytes,
    transcription::{Note, Track, Transcription},
};
use serde_json::json;
use std::sync::Arc;

struct Review {
    root: tempfile::TempDir,
    service: Converter,
    db: LibraryDatabase,
    draft: String,
}

fn track(name: &str, program: Option<u8>, pitch: u8) -> Track {
    Track {
        name: name.into(),
        program,
        notes: vec![Note {
            start_us: 105_000,
            end_us: 525_000,
            pitch,
            velocity: Some(87),
        }],
    }
}

fn duet() -> Vec<Track> {
    vec![track("Piano", Some(0), 63), track("Drums", None, 36)]
}

impl Review {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let db = LibraryDatabase::new(Some(root.path().join("test.db"))).unwrap();
        let service = Converter::new(root.path().into());
        let draft = drafts::id().unwrap();
        service
            .store()
            .unwrap()
            .save(&Draft {
                id: draft.clone(),
                path: root.path().join("Example.wav"),
                name: "Example.wav".into(),
                created_ms: 0,
                channels: 1,
                rate: 44100,
                duration_us: 1_000_000,
                versions: vec![],
                last_number: 0,
            })
            .unwrap();
        Self {
            root,
            service,
            db,
            draft,
        }
    }

    fn add(&self, tracks: Vec<Track>) -> Version {
        let store = self.service.store().unwrap();
        let mut d = store.draft(&self.draft).unwrap();
        let mut version = Version {
            id: drafts::id().unwrap(),
            number: d.next_number(),
            custom_name: None,
            model: Some(Revision {
                source: "testing".into(),
                model: "medium".into(),
                revision: "1".into(),
                sha256: "0".repeat(64),
            }),
            name: "Medium".into(),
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
            parts: vec![],
        };
        let result = Transcription {
            duration_us: d.duration_us,
            tracks,
        };
        version.finish(&result);
        store.save_result(&version.id, &result).unwrap();
        d.versions.push(version.clone());
        store.save(&d).unwrap();
        version
    }

    fn edit(&self, v: &Version, controls: Vec<Controls>) {
        self.service
            .store()
            .unwrap()
            .review(&self.draft, &v.id, controls)
            .unwrap();
    }

    fn action(&self, version: &Version, destination: Destination, allow_sharing: bool) -> Request {
        let draft = self.service.store().unwrap().draft(&self.draft).unwrap();
        let current = draft.versions.iter().find(|v| v.id == version.id).unwrap();
        Request::Save {
            draft_id: self.draft.clone(),
            version_id: version.id.clone(),
            destination,
            part_ids: current
                .parts
                .iter()
                .filter(|p| p.controls.save)
                .map(|p| p.id.clone())
                .collect(),
            allow_sharing,
            title: "Export MIDI".into(),
        }
    }

    fn save(
        &self,
        request: Request,
        settings: &serde_json::Value,
        picker: Option<&Path>,
    ) -> Result<Outcome> {
        match self.service.prepare_save(request, settings, |name, _| {
            assert_eq!(name, "Example.mid");
            Ok(picker.map(Path::to_path_buf))
        })? {
            Preparation::Ready(p, keep) => {
                self.service
                    .publish(p, keep, &self.db, &SongDefaults::default())
            }
            Preparation::Done(result) => Ok(result),
        }
    }
}

#[test]
fn renaming_only_changes_the_selected_version_label_and_blank_restores_the_default() {
    let r = Review::new();
    r.add(duet());
    let second = r.add(duet());
    let store = r.service.store().unwrap();
    let read = || serde_json::to_value(store.draft(&r.draft).unwrap()).unwrap();
    let before = read();
    assert!(before["versions"][1].get("customName").is_none());

    let rename = |name: &str| store.rename_version(&r.draft, &second.id, name);
    let name = "音".repeat(100);
    rename(&format!("  {name}  ")).unwrap();
    let mut expected = before.clone();
    expected["versions"][1]["customName"] = json!(name);
    assert_eq!(read(), expected);

    assert!(rename(&"音".repeat(101)).is_err());
    assert!(rename("a\nb").is_err());
    assert!(store.rename_version(&r.draft, "missing", "Test").is_err());
    assert_eq!(read(), expected);
    rename("  ").unwrap();
    assert_eq!(read(), before);
}

#[test]
fn comparison_audition_follows_mixer_order_without_saving_a_version() {
    let r = Review::new();
    let bass = track("Bass", Some(33), 39);
    let piano = track("Piano", Some(0), 75);
    let first = r.add(vec![bass.clone()]);
    let current = r.add(duet());
    let last = r.add(vec![piano.clone()]);
    let store = r.service.store().unwrap();
    let before = serde_json::to_value(store.draft(&r.draft).unwrap()).unwrap();
    let mut source = ReviewSource {
        draft_id: r.draft.clone(),
        versions: vec![current.id, last.id, first.id.clone()],
    };
    let result = store.comparison_result(&r.draft, &source.versions).unwrap();
    assert_eq!(result.tracks, [duet(), vec![piano, bass]].concat());
    let score = r.service.score(&store, &source).unwrap();
    assert!(Arc::ptr_eq(
        &score,
        &r.service.score(&store, &source).unwrap()
    ));
    source.versions.swap(1, 2);
    let reordered = r.service.score(&store, &source).unwrap();
    assert!(!Arc::ptr_eq(&score, &reordered));
    r.service.clear_review(&r.draft, Some("other")).unwrap();
    assert!(Arc::ptr_eq(
        &reordered,
        &r.service.score(&store, &source).unwrap()
    ));
    r.service.clear_review(&r.draft, Some(&first.id)).unwrap();
    assert!(!Arc::ptr_eq(
        &reordered,
        &r.service.score(&store, &source).unwrap()
    ));
    source.versions.truncate(1);
    let single = r.service.score(&store, &source).unwrap();
    assert!(!Arc::ptr_eq(&reordered, &single));
    assert_eq!(
        before,
        serde_json::to_value(store.draft(&r.draft).unwrap()).unwrap()
    );
}

#[test]
fn comparison_rejects_duplicate_foreign_empty_unfinished_or_mismatched_versions() {
    let r = Review::new();
    let a = r.add(duet());
    let b = r.add(duet());
    let empty = r.add(vec![]);
    let unfinished = r.add(duet());
    let store = r.service.store().unwrap();
    let mut draft = store.draft(&r.draft).unwrap();
    draft.versions.last_mut().unwrap().status = Status::Paused;
    store.save(&draft).unwrap();
    let compare =
        |other: &str| store.comparison_result(&r.draft, &[a.id.clone(), other.to_owned()]);
    assert!(compare(&a.id).is_err());
    assert!(compare(&drafts::id().unwrap()).is_err());
    assert!(compare(&empty.id).is_err());
    assert!(compare(&unfinished.id).is_err());
    let mut invalid = store.read_result(&b.id).unwrap();
    invalid.duration_us += 1;
    store.save_result(&b.id, &invalid).unwrap();
    assert!(compare(&b.id).is_err());
    invalid.duration_us -= 1;
    invalid.tracks.pop();
    store.save_result(&b.id, &invalid).unwrap();
    assert!(compare(&b.id).is_err());
}

#[test]
fn original_only_playback_cannot_supply_extra_versions() {
    let r = Review::new();
    let mut request = json!({"action": "play", "volume": 1, "startUs": 0});
    let play = serde_json::from_value::<PreviewAction>(request.clone()).unwrap();
    assert!(
        matches!(play, PreviewAction::Play { extra_version_ids, .. } if extra_version_ids.is_empty())
    );
    request["extraVersionIds"] = json!(["v2"]);
    let play = serde_json::from_value::<PreviewAction>(request).unwrap();
    assert!(r
        .service
        .preview(r.draft, play, None)
        .err()
        .unwrap()
        .contains("Choose a version"));
}

#[test]
fn combine_copies_notes_independently_and_keeps_stable_source_labels_after_restart() {
    let r = Review::new();
    let v1 = r.add(duet());
    let v2 = r.add(vec![track("Bass", Some(33), 39), track("Drums", None, 42)]);
    let off = Controls {
        save: false,
        muted: true,
        volume: 0.,
        ..Default::default()
    };
    r.edit(&v1, vec![Controls::default(), off.clone()]);
    r.edit(&v2, vec![off, Controls::default()]);
    let store = r.service.store().unwrap();
    let before = serde_json::to_value(store.draft(&r.draft).unwrap().versions).unwrap();
    let ids = [
        v1.parts[0].id.clone(),
        v2.parts[0].id.clone(),
        v2.parts[1].id.clone(),
    ];
    assert!(store.combine(&r.draft, &ids[1..]).is_err());
    assert!(store
        .combine(&r.draft, &[ids[0].clone(), ids[1].clone(), ids[0].clone()])
        .is_err());
    assert!(store
        .combine(
            &r.draft,
            &[ids[0].clone(), ids[1].clone(), "another draft".into()]
        )
        .is_err());
    let combined = store.combine(&r.draft, &ids).unwrap();
    let draft = store.draft(&r.draft).unwrap();
    assert_eq!(before, serde_json::to_value(&draft.versions[..2]).unwrap());
    let v3 = &draft.versions[2];
    assert!(v3.model.is_none());
    assert!(v3.custom_name.is_none());
    assert_eq!(v3.number, 3);
    assert!(v3.parts.iter().all(|p| !ids.contains(&p.id)
        && p.controls.save
        && !p.controls.muted
        && p.controls.volume == 1.));
    assert_eq!(
        v3.parts
            .iter()
            .map(|p| p.source.unwrap())
            .collect::<Vec<_>>(),
        [1, 2, 2]
    );
    store
        .rename_version(&r.draft, &combined, "Full mix")
        .unwrap();
    store.remove_version(&r.draft, &v1.id).unwrap();
    store.remove_version(&r.draft, &v2.id).unwrap();
    drop(store);
    let reopened = Converter::new(r.root.path().into());
    let store = reopened.store().unwrap();
    let notes = store.result(&r.draft, &combined).unwrap();
    assert_eq!(
        notes.tracks,
        [
            duet().remove(0),
            track("Bass", Some(33), 39),
            track("Drums", None, 42)
        ]
    );
    let version = &store.draft(&r.draft).unwrap().versions[0];
    assert_eq!(version.number, 3);
    assert_eq!(version.custom_name.as_deref(), Some("Full mix"));
    let bytes = store
        .selection(
            &r.draft,
            &combined,
            &v3.parts.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
        )
        .unwrap()
        .encode(false)
        .unwrap()
        .unwrap();
    assert_eq!(parse_midi_bytes(&bytes).unwrap().tracks.len(), 4);
    assert!(reopened.progress().unwrap().is_none());
    assert!(!r.root.path().join("Models").exists());
    assert!(!r.root.path().join("Example.wav").exists());
    assert_eq!(r.add(duet()).number, 4);
}

#[test]
fn displayed_version_only_preview_controls_do_not_change_either_output() {
    let r = Review::new();
    let v = r.add(duet());
    r.add(vec![track("Hidden", Some(48), 72)]);
    let export = r.root.path().join("Export");
    let empty = json!({});
    let request = || r.action(&v, Destination::Export, false);
    let Outcome::Saved {
        path,
        song_id: None,
    } = r.save(request(), &empty, Some(&export)).unwrap()
    else {
        panic!()
    };
    let first = fs::read(path).unwrap();
    assert!(r.db.get_all_songs().unwrap().is_empty());
    let quiet = Controls {
        volume: 0.,
        muted: true,
        ..Default::default()
    };
    let solo = Controls {
        solo: true,
        volume: 0.25,
        ..Default::default()
    };
    r.edit(&v, vec![quiet.clone(), solo.clone()]);
    let second = r.root.path().join("Export 2.midi");
    r.save(request(), &empty, Some(&second)).unwrap();
    assert_eq!(fs::read(second).unwrap(), first);
    let Outcome::Saved {
        path,
        song_id: Some(id),
    } = r
        .save(r.action(&v, Destination::Songs, false), &empty, None)
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(path, r.root.path().join("MIDIs/Example.mid"));
    assert_eq!(fs::read(path).unwrap(), first);
    assert_eq!(
        r.db.get_song_by_id(&id)
            .unwrap()
            .unwrap()
            .file_hash
            .unwrap(),
        hex(&Sha256::digest(&first))
    );
    let parsed = parse_midi_bytes(&first).unwrap();
    assert_eq!(parsed.tracks.len(), 3);
    assert_eq!(parsed.tracks[2].channel, 9);
    assert!(parsed
        .events
        .iter()
        .filter(|e| e.is_note_on)
        .all(|e| e.velocity == 87 && e.time_us == 105_000));
    assert!(
        matches!(r.save(r.action(&v, Destination::Songs, false), &empty, None).unwrap(), Outcome::Duplicate {song_id, ..} if song_id == id)
    );
    assert_eq!(r.db.get_all_songs().unwrap().len(), 1);
    let changed = r.root.path().join("MIDIs/Example.mid");
    fs::write(&changed, b"changed outside AMP").unwrap();
    assert!(r
        .save(r.action(&v, Destination::Songs, false), &empty, None)
        .err()
        .unwrap()
        .contains("Rescan"));
    assert_eq!(fs::read(changed).unwrap(), b"changed outside AMP");
    let stale = request();
    let excluded = Controls {
        save: false,
        ..Default::default()
    };
    r.edit(&v, vec![quiet, excluded.clone()]);
    assert!(r.save(stale, &empty, None).is_err());
    let out = r.root.path().join("Piano.mid");
    r.save(request(), &empty, Some(&out)).unwrap();
    let parsed = parse_midi_bytes(&fs::read(out).unwrap()).unwrap();
    assert_eq!(parsed.tracks.len(), 2);
    assert_eq!(parsed.tracks[1].name, "Piano");
    r.edit(&v, vec![excluded.clone(), excluded]);
    assert!(r.save(request(), &empty, Some(&export)).is_err());
    assert!(r
        .save(r.action(&v, Destination::Songs, false), &empty, None)
        .is_err());
}

#[test]
fn both_destinations_warn_only_when_the_selected_sounds_require_sharing() {
    for destination in [Destination::Songs, Destination::Export] {
        let r = Review::new();
        let mut tracks = (0..16)
            .map(|i| track(&format!("Part {i}"), Some(i), 50 + i))
            .collect::<Vec<_>>();
        tracks.push(track("Drums", None, 36));
        let version = r.add(tracks);
        let output = r.root.path().join("Rendered.mid");
        let save = |allow| {
            r.save(
                r.action(&version, destination, allow),
                &json!({}),
                Some(&output),
            )
            .unwrap()
        };
        assert!(matches!(save(false), Outcome::ChannelWarning));
        assert!(!output.exists() && !r.root.path().join("MIDIs").exists());
        assert!(r.db.get_all_songs().unwrap().is_empty());
        let Outcome::Saved { path, .. } = save(true) else {
            panic!()
        };
        let parsed = parse_midi_bytes(&fs::read(path).unwrap()).unwrap();
        assert_eq!(parsed.tracks.len(), 18);
        assert_eq!(parsed.tracks[17].channel, 9);
        assert_eq!(parsed.events.iter().filter(|e| e.is_note_on).count(), 17);
        let mut controls = vec![Controls::default(); 17];
        controls[14].save = false;
        r.edit(&version, controls);
        let Outcome::Conflict { token, .. } = save(false) else {
            panic!()
        };
        let Outcome::Saved { path, .. } = r
            .save(
                Request::Resolve {
                    token,
                    keep_both: true,
                },
                &json!({}),
                None,
            )
            .unwrap()
        else {
            panic!()
        };
        let parsed = parse_midi_bytes(&fs::read(path).unwrap()).unwrap();
        assert_eq!(parsed.tracks.len(), 17);
        assert_eq!(parsed.tracks[16].channel, 9);
    }
}

#[test]
fn destinations_respect_the_folder_toggle_picker_cancellation_and_name_collisions() {
    for (enabled, configured) in [(true, true), (true, false), (false, true)] {
        let r = Review::new();
        let dir = r.root.path().join("Library");
        let v = r.add(duet());
        let settings = json!({"downloadToMidiFolder": enabled, "midiFolder": if configured {dir.to_str().unwrap()} else {""}});
        let library = || r.action(&v, Destination::Songs, false);
        let export = || r.action(&v, Destination::Export, false);
        if enabled && configured {
            assert!(r.save(library(), &settings, None).is_err());
            assert!(!dir.exists());
        }
        assert!(matches!(
            r.save(export(), &settings, None).unwrap(),
            Outcome::Cancelled
        ));
        let other = r.root.path().join("elsewhere.mid");
        fs::write(&other, b"keep").unwrap();
        let Outcome::Conflict { token, .. } = r.save(export(), &settings, Some(&other)).unwrap()
        else {
            panic!()
        };
        assert!(matches!(
            r.save(
                Request::Resolve {
                    token: token.clone(),
                    keep_both: false
                },
                &settings,
                None
            )
            .unwrap(),
            Outcome::Cancelled
        ));
        assert!(r
            .save(
                Request::Resolve {
                    token,
                    keep_both: true
                },
                &settings,
                None
            )
            .is_err());
        assert_eq!(fs::read(&other).unwrap(), b"keep");
        assert!(r.db.get_all_songs().unwrap().is_empty());
        let target = if enabled && configured {
            dir
        } else {
            r.root.path().join("MIDIs")
        };
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("Example.mid"), b"Discovery").unwrap();
        fs::write(target.join("Example (2).mid"), b"Existing").unwrap();
        let Outcome::Conflict { token, .. } = r.save(library(), &settings, None).unwrap() else {
            panic!()
        };
        let Outcome::Saved { path, .. } = r
            .save(
                Request::Resolve {
                    token,
                    keep_both: true,
                },
                &settings,
                None,
            )
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(path, target.join("Example (3).mid"));
        assert_eq!(fs::read(target.join("Example.mid")).unwrap(), b"Discovery");
        assert_eq!(
            fs::read(target.join("Example (2).mid")).unwrap(),
            b"Existing"
        );
    }
}
