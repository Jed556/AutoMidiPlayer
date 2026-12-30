//! Append one immutable batch per worker boundary, then atomically advance
//! the draft's cursor. A crash between writes leaves an uncommitted tail
//! that the next attempt can safely replace. No recording or PCM is copied.
use super::{
    dir,
    drafts::{validate_id, Version},
    hex, read, regular_file, write, Converter, Result, Store,
};
use amp_core::transcription::{catalog::Capabilities, Resume, TrackDelta};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Checkpoint {
    pub can_pause: bool,
    pub can_resume: bool,
    pub progressive: bool,
    pub sequence: usize,
    pub fraction: f32,
    pub through_us: u64,
    identity: String,
    digest: String,
}

fn digest(value: &impl Serialize) -> Result<String> {
    let data = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    Ok(hex(&Sha256::digest(data)))
}

impl Checkpoint {
    pub fn new(
        draft: &str,
        version: &Version,
        hash: &str,
        engine: &str,
        caps: &Capabilities,
    ) -> Result<Self> {
        // Thread count is a scheduling limit, not an inference parameter.
        let identity = digest(&(
            draft,
            &version.id,
            hash,
            engine,
            &version.model,
            &version.instruments,
            &version.processing.processing_device,
        ))?;
        Ok(Self {
            can_pause: caps.pause,
            can_resume: caps.resume,
            progressive: caps.progressive,
            sequence: 0,
            fraction: 0.,
            through_us: 0,
            digest: identity.clone(),
            identity,
        })
    }

    pub fn matches(&self, requested: &Self) -> Result<()> {
        if !self.can_resume || !requested.can_resume || self.identity != requested.identity {
            return Err("The audio, model, engine or conversion settings no longer match. The saved notes are still available.".into());
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct Batch {
    previous: String,
    fraction: f32,
    through_us: u64,
    point: String,
    tracks: Vec<TrackDelta>,
}

// A recording lasts at most 24 hours. Refuse a corrupt cursor before any
// filesystem loop, even when a draft was edited outside the app.
const LIMIT: usize = 100_000;

impl Store {
    fn batch_path(&self, id: &str, sequence: usize) -> Result<PathBuf> {
        validate_id(id)?;
        if sequence > LIMIT {
            return Err("Invalid conversion cursor.".into());
        }
        Ok(dir(&self.root, &["converter", "checkpoints"])?.join(format!("{id}-{sequence}.json")))
    }
}

impl Converter {
    pub(super) fn checkpoint(
        &self,
        key: &str,
        id: &str,
        fraction: f32,
        through_us: u64,
        point: String,
        tracks: &[TrackDelta],
    ) -> Result<()> {
        let store = self.store()?;
        let mut draft = store.draft(key)?;
        let v = draft
            .versions
            .iter_mut()
            .find(|v| v.id == id && v.status.unfinished())
            .ok_or("This version is no longer active.")?;
        self.capture_elapsed(key, v)?;
        let cursor = v.checkpoint.as_mut().ok_or("Missing conversion cursor.")?;
        if !(cursor.fraction..=1.).contains(&fraction)
            || !(cursor.through_us..=draft.duration_us).contains(&through_us)
            || cursor.sequence >= LIMIT
            || (v.remote.is_none()
                && point.is_empty()
                && (cursor.can_resume || !cursor.progressive))
        {
            return Err("Invalid conversion boundary.".into());
        }
        let batch = Batch {
            previous: cursor.digest.clone(),
            fraction,
            through_us,
            point,
            tracks: tracks.to_owned(),
        };
        cursor.sequence += 1;
        if let Some(job) = &mut v.remote {
            job.sequence = cursor.sequence;
        }
        cursor.digest = digest(&batch)?;
        cursor.fraction = fraction;
        cursor.through_us = through_us;
        v.status = super::drafts::Status::Pending;
        v.notes += tracks.iter().map(|t| t.track.notes.len()).sum::<usize>();
        v.tracks = tracks.iter().fold(v.tracks, |n, t| n.max(t.index + 1));
        write(&store.batch_path(id, cursor.sequence)?, &batch)?;
        store.save(&draft)
    }
}

impl Store {
    /// This path deliberately doesn't require source, weights or worker.
    /// Partial MIDI stays playable when dependencies have gone missing.
    pub fn recover(&self, version: &Version) -> Result<Resume> {
        let cursor = version
            .checkpoint
            .as_ref()
            .ok_or("Missing conversion cursor.")?;
        let invalid = "The saved conversion is incomplete or damaged.";
        if cursor.sequence > LIMIT {
            return Err(invalid.into());
        }
        let mut resume = Resume::default();
        let mut prior = cursor.identity.clone();
        for i in 1..=cursor.sequence {
            let batch = read::<Batch>(&self.batch_path(&version.id, i)?)?.ok_or(invalid)?;
            if batch.previous != prior
                || batch.through_us < resume.through_us
                || !(resume.fraction..=1.).contains(&batch.fraction)
            {
                return Err(invalid.into());
            }
            prior = digest(&batch)?;
            resume.point = batch.point;
            resume.through_us = batch.through_us;
            resume.fraction = batch.fraction;
            for change in batch.tracks {
                if change.index == resume.tracks.len() {
                    resume.tracks.push(change.track);
                } else {
                    let track = resume.tracks.get_mut(change.index).ok_or(invalid)?;
                    if track.program != change.track.program || track.name != change.track.name {
                        return Err(invalid.into());
                    }
                    track.notes.extend(change.track.notes);
                }
            }
        }
        if prior != cursor.digest
            || resume.through_us != cursor.through_us
            || resume.fraction != cursor.fraction
            || version.notes != resume.tracks.iter().map(|t| t.notes.len()).sum::<usize>()
            || version.tracks != resume.tracks.len()
        {
            return Err(invalid.into());
        }
        Ok(resume)
    }

    pub fn forget_batches(&self, id: &str, cursor: &Checkpoint) -> Result<()> {
        if cursor.sequence > LIMIT {
            return Err("Invalid conversion cursor.".into());
        }
        // An interrupted write can leave one uncommitted batch. Only
        // reclaim it if it belongs to this version's last saved boundary.
        if cursor.sequence < LIMIT {
            let tail = self.batch_path(id, cursor.sequence + 1)?;
            if let Ok(Some(batch)) = read::<Batch>(&tail) {
                if batch.previous == cursor.digest {
                    fs::remove_file(tail).map_err(|e| e.to_string())?;
                }
            }
        }
        for i in 1..=cursor.sequence {
            let path = self.batch_path(id, i)?;
            if regular_file(&path)? {
                fs::remove_file(path).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}
