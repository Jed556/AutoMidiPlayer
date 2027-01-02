//! Draft metadata stays small. Waveforms and completed versions are read on
//! demand, and the original recording is never copied into AMP's storage.
use super::{devices::Processing, dir, models::Revision, read, regular_file, write, Result, Store};
use amp_core::transcription::{audio::AudioInfo, Track, Transcription};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

pub(super) fn id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

pub(super) fn validate_id(value: &str) -> Result<()> {
    if value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        Ok(())
    } else {
        Err("Invalid draft or version ID.".into())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Status {
    // On restart a persisted pending record has no matching running worker.
    Pending,
    Paused,
    Interrupted,
    Unknown,
    Incomplete,
    Expired,
    Stopped,
    Complete,
    Cancelled,
    Failed,
}

impl Status {
    pub fn unfinished(&self) -> bool {
        matches!(
            self,
            Self::Pending | Self::Paused | Self::Interrupted | Self::Unknown | Self::Incomplete
        )
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Version {
    pub id: String,
    #[serde(default)]
    pub number: usize,
    // The renderer localizes the numbered default when no label was chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_name: Option<String>,
    // Combined versions own their notes and have no model job.
    pub model: Option<Revision>,
    pub name: String,
    pub instruments: Vec<String>,
    pub processing: Processing,
    pub device: String,
    pub threads: usize,
    pub status: Status,
    // The total outlives the recovery cursor, including after the result is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    #[serde(default)]
    pub checkpoint: Option<super::recovery::Checkpoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<super::jobs::remote::JobRecord>,
    pub error: Option<String>,
    pub notes: usize,
    pub tracks: usize,
    #[serde(default)]
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Controls {
    pub save: bool,
    pub volume: f32,
    pub muted: bool,
    pub solo: bool,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            save: true,
            volume: 1.,
            muted: false,
            solo: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Part {
    pub id: String,
    pub name: String,
    pub notes: usize,
    pub source: Option<usize>,
    pub controls: Controls,
}

impl Version {
    pub fn finish(&mut self, result: &Transcription) {
        self.parts = result
            .tracks
            .iter()
            .enumerate()
            .map(|(index, track)| Part {
                id: format!("{}-{index}", self.id),
                name: track.name.clone(),
                notes: track.notes.len(),
                source: None,
                controls: Controls::default(),
            })
            .collect();
        self.tracks = self.parts.len();
        self.notes = self.parts.iter().map(|p| p.notes).sum();
        self.status = Status::Complete;
        self.error = None;
        self.checkpoint = None;
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Draft {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub created_ms: i64,
    pub duration_us: u64,
    pub rate: u32,
    pub channels: usize,
    pub versions: Vec<Version>,
    #[serde(default)]
    pub last_number: usize,
}

impl Draft {
    pub fn next_number(&mut self) -> usize {
        self.last_number += 1;
        self.last_number
    }
}

#[derive(Default, Serialize)]
pub struct Import {
    pub ids: Vec<String>,
    pub errors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waveform: Option<super::Waveform>,
}

impl Store {
    fn draft_file(&self, key: &str, section: &str) -> Result<PathBuf> {
        validate_id(key)?;
        Ok(dir(&self.root, &["converter", section])?.join(format!("{key}.json")))
    }

    pub fn draft(&self, key: &str) -> Result<Draft> {
        let mut draft =
            read::<Draft>(&self.draft_file(key, "drafts")?)?.ok_or("Draft no longer exists.")?;
        if draft.id != key {
            return Err("Draft ID does not match its file.".into());
        }
        let mut ids = HashSet::new();
        for (i, v) in draft.versions.iter_mut().enumerate() {
            validate_id(&v.id)?;
            if !ids.insert(v.id.clone()) || (v.status.unfinished() && v.model.is_none()) {
                return Err("This draft has an incomplete conversion record.".into());
            }
            if v.number == 0 {
                v.number = i + 1;
            }
            draft.last_number = draft.last_number.max(v.number);
            // Early drafts predate the small per-track index. Recover it from
            // the immutable result without rewriting or replacing that file.
            if v.status == Status::Complete && v.parts.is_empty() && v.tracks != 0 {
                if let Ok(result) = self.read_result(&v.id) {
                    v.finish(&result);
                }
            }
        }
        Ok(draft)
    }

    pub fn drafts(&self) -> Result<Vec<Draft>> {
        Ok(self.scan_drafts()?.0)
    }

    pub fn scan_drafts(&self) -> Result<(Vec<Draft>, Option<String>)> {
        let mut drafts = vec![];
        let mut warning = None;
        for item in
            fs::read_dir(dir(&self.root, &["converter", "drafts"])?).map_err(|e| e.to_string())?
        {
            let path = item.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let Some(key) = path
                .file_stem()
                .and_then(|v| v.to_str())
                .filter(|v| validate_id(v).is_ok())
            else {
                continue;
            };
            match self.draft(key) {
                Ok(draft) => drafts.push(draft),
                Err(error) => warning = Some(error),
            }
        }
        drafts.sort_by_key(|d| std::cmp::Reverse(d.created_ms));
        Ok((drafts, warning))
    }

    pub fn used(&self) -> Result<HashSet<Revision>> {
        let (drafts, warning) = self.scan_drafts()?;
        if let Some(error) = warning {
            return Err(format!(
                "Cleanup deferred until all drafts are readable. {error}"
            ));
        }
        Ok(references(&drafts))
    }

    pub fn prune_unused(&self) -> Result<()> {
        if let Ok(used) = self.used() {
            self.prune(&used)?;
        }
        Ok(())
    }

    pub fn save(&self, draft: &Draft) -> Result<()> {
        write(&self.draft_file(&draft.id, "drafts")?, draft)
    }

    pub fn info(&self, key: &str) -> Result<AudioInfo> {
        read(&self.draft_file(key, "waveforms")?)?
            .ok_or_else(|| "The draft waveform is missing.".into())
    }

    /// Return the draft ID and whether we just wrote its waveform.
    pub fn import(&self, path: &Path, info: &AudioInfo) -> Result<(String, bool)> {
        info.validate_link(path).map_err(|e| e.to_string())?;
        for draft in self.drafts()? {
            if draft.path == path
                && self.info(&draft.id).is_ok_and(|saved| {
                    saved.source_hash == info.source_hash && saved.validate_link(path).is_ok()
                })
            {
                return Ok((draft.id, false));
            }
        }
        let key = id()?;
        let draft = Draft {
            id: key.clone(),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path: path.to_owned(),
            created_ms: chrono::Utc::now().timestamp_millis(),
            duration_us: info.duration_us,
            rate: info.rate,
            channels: info.channels,
            versions: vec![],
            last_number: 0,
        };
        let waveform = self.draft_file(&key, "waveforms")?;
        write(&waveform, info)?;
        if let Err(e) = self.save(&draft) {
            let _ = fs::remove_file(waveform);
            return Err(e);
        }
        Ok((key, true))
    }

    pub fn locate(&self, key: &str, path: &Path, info: AudioInfo) -> Result<bool> {
        let mut draft = self.draft(key)?;
        let old = self.info(key)?;
        if old.source_hash.is_empty() || old.source_hash != info.source_hash {
            return Ok(false);
        }
        info.validate_link(path).map_err(|e| e.to_string())?;
        draft.path = path.to_owned();
        draft.name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        write(&self.draft_file(key, "waveforms")?, &info)?;
        if let Err(e) = self.save(&draft) {
            write(&self.draft_file(key, "waveforms")?, &old)?;
            return Err(e);
        }
        Ok(true)
    }

    pub fn preview_result(&self, key: &str, version_id: &str) -> Result<Transcription> {
        let draft = self.draft(key)?;
        let v = draft
            .versions
            .iter()
            .find(|v| v.id == version_id)
            .ok_or("Version no longer exists.")?;
        if v.status == Status::Complete {
            return self.read_result(version_id);
        }
        if v.checkpoint.as_ref().is_none_or(|c| !c.progressive) {
            return Err("No partial preview is available.".into());
        }
        let resume = self.recover(v)?;
        Ok(Transcription {
            duration_us: resume.through_us,
            tracks: resume.tracks,
        })
    }

    /// Assemble an audition in mixer order without creating a saved version.
    pub(super) fn comparison_result(
        &self,
        key: &str,
        versions: &[String],
    ) -> Result<Transcription> {
        let draft = self.draft(key)?;
        let mut available: HashMap<_, _> = draft
            .versions
            .iter()
            .filter(|v| v.status == Status::Complete && !v.parts.is_empty())
            .map(|v| (&v.id, v.parts.len()))
            .collect();
        let mut tracks = Vec::new();
        for id in versions {
            // Removing the entry also excludes duplicate versions.
            let count = available
                .remove(id)
                .ok_or("Choose distinct completed versions of this recording.")?;
            let result = self.read_result(id)?;
            if result.duration_us != draft.duration_us || result.tracks.len() != count {
                return Err("The saved tracks do not match this version.".into());
            }
            tracks.extend(result.tracks);
        }
        Ok(Transcription {
            duration_us: draft.duration_us,
            tracks,
        })
    }

    pub fn save_result(&self, version_id: &str, result: &Transcription) -> Result<()> {
        write(&self.draft_file(version_id, "results")?, result)
    }

    #[cfg(test)]
    pub fn result(&self, key: &str, version_id: &str) -> Result<Transcription> {
        if !self
            .draft(key)?
            .versions
            .iter()
            .any(|v| v.id == version_id && v.status == Status::Complete)
        {
            return Err("This version is not complete.".into());
        }
        self.read_result(version_id)
    }

    pub(super) fn read_result(&self, version_id: &str) -> Result<Transcription> {
        read(&self.draft_file(version_id, "results")?)?
            .ok_or_else(|| "The conversion result is missing.".into())
    }

    pub fn review(&self, key: &str, version_id: &str, controls: Vec<Controls>) -> Result<()> {
        let mut draft = self.draft(key)?;
        let v = draft
            .versions
            .iter_mut()
            .find(|v| v.id == version_id && v.status == Status::Complete)
            .ok_or("Only a finished version can be reviewed.")?;
        if controls.len() != v.parts.len()
            || controls.iter().any(|c| !(0. ..=1.).contains(&c.volume))
        {
            return Err("Invalid track controls.".into());
        }
        for (part, state) in v.parts.iter_mut().zip(controls) {
            part.controls = state;
        }
        self.save(&draft)
    }

    pub fn combine(&self, key: &str, part_ids: &[String]) -> Result<String> {
        let mut draft = self.draft(key)?;
        let mut wanted: HashSet<_> = part_ids.iter().collect();
        let mut tracks = Vec::<Track>::new();
        let mut sources = Vec::new();
        let mut versions = 0;
        // Read each contributing version once. No caller-provided path,
        // program, timings or labels can override the source recording.
        for v in &draft.versions {
            if v.status != Status::Complete || !v.parts.iter().any(|p| wanted.contains(&p.id)) {
                continue;
            }
            let result = self.read_result(&v.id)?;
            if result.duration_us != draft.duration_us || v.parts.len() != result.tracks.len() {
                return Err("This result does not match its draft.".into());
            }
            versions += 1;
            for (part, track) in v.parts.iter().zip(result.tracks) {
                if wanted.remove(&part.id) {
                    tracks.push(track);
                    sources.push(part.source.unwrap_or(v.number));
                }
            }
        }
        if versions < 2 || !wanted.is_empty() || tracks.len() != part_ids.len() {
            return Err(
                "Choose distinct tracks from at least two completed versions of this draft.".into(),
            );
        }
        let result = Transcription {
            duration_us: draft.duration_us,
            tracks,
        };
        let version_id = id()?;
        let mut combined = Version {
            id: version_id.clone(),
            number: draft.next_number(),
            custom_name: None,
            model: None,
            name: "Combined".into(),
            instruments: vec![],
            processing: Processing::default(),
            device: String::new(),
            threads: 0,
            status: Status::Complete,
            elapsed_ms: None,
            checkpoint: None,
            remote: None,
            error: None,
            notes: 0,
            tracks: 0,
            parts: vec![],
        };
        combined.finish(&result);
        for (part, source) in combined.parts.iter_mut().zip(sources) {
            part.source = Some(source);
        }
        draft.versions.push(combined);
        self.save_result(&version_id, &result)?;
        if let Err(e) = self.save(&draft) {
            let _ = fs::remove_file(self.draft_file(&version_id, "results")?);
            return Err(e);
        }
        Ok(version_id)
    }

    pub fn rename_version(&self, key: &str, version_id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.chars().count() > 100 || name.contains(char::is_control) {
            return Err(
                "Use a single line of up to 100 characters for the transcription name.".into(),
            );
        }
        let mut draft = self.draft(key)?;
        let version = draft
            .versions
            .iter_mut()
            .find(|v| v.id == version_id)
            .ok_or("Version no longer exists.")?;
        version.custom_name = (!name.is_empty()).then(|| name.to_owned());
        self.save(&draft)
    }

    pub fn remove_version(&self, key: &str, version_id: &str) -> Result<()> {
        let mut draft = self.draft(key)?;
        let index = draft
            .versions
            .iter()
            .position(|v| v.id == version_id)
            .ok_or("Version no longer exists.")?;
        let result = self.draft_file(version_id, "results")?;
        let exists = regular_file(&result)?;
        let removed = draft.versions.remove(index);
        self.save(&draft)?;
        if let Some(cursor) = removed.checkpoint {
            self.forget_batches(version_id, &cursor)?;
        }
        if exists {
            fs::remove_file(result).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn discard(&self, key: &str) -> Result<()> {
        let draft = self.draft(key)?;
        let mut artifacts = vec![self.draft_file(key, "waveforms")?];
        for v in &draft.versions {
            artifacts.push(self.draft_file(&v.id, "results")?);
        }
        // Remove only known AMP files. Never follow the recording link.
        fs::remove_file(self.draft_file(key, "drafts")?).map_err(|e| e.to_string())?;
        for v in &draft.versions {
            if let Some(cursor) = &v.checkpoint {
                self.forget_batches(&v.id, cursor)?;
            }
        }
        for path in artifacts {
            if regular_file(&path)? {
                fs::remove_file(path).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}

pub fn references(drafts: &[Draft]) -> HashSet<Revision> {
    drafts
        .iter()
        .flat_map(|d| &d.versions)
        .filter(|v| {
            v.status.unfinished()
                && (v.remote.is_some() || v.checkpoint.as_ref().is_none_or(|c| c.can_resume))
        })
        .filter_map(|v| v.model.clone())
        .collect()
}
