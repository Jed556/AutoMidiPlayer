//! Only an explicit desktop command can request weights or start a job.
mod control;
mod provider;
pub(super) mod remote;
mod runner;
use super::protection::{Policy, Reason, Routes};
pub use control::Command;
#[cfg(test)]
mod tests;

use super::{
    addons::{Resolved, Runtime},
    background,
    devices::{Hardware, Processing},
    drafts::{self, Status, Version},
    lock,
    models::Revision,
    network,
    stream::{Stream, Summary},
    Converter, Result,
};
use amp_core::transcription::{
    Device, Job, Progress as WorkerEvent, TrackDelta, TranscriptionError,
};
use serde::{Deserialize, Serialize};
use std::{
    num::NonZeroUsize,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Download,
    Delete,
    Convert,
    DownloadAndConvert,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub action: Action,
    pub model_id: String,
    pub sha256: String,
    pub draft_id: Option<String>,
    pub version_id: Option<String>,
    #[serde(default)]
    pub instruments: Vec<String>,
    #[serde(default)]
    pub protect: Routes,
    pub can_pause: Option<bool>,
    pub upload: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub draft_id: Option<String>,
    pub version_id: Option<String>,
    pub(super) model_id: String,
    pub attempt: String,
    can_pause: bool,
    can_resume: bool,
    can_cancel: bool,
    reason: Option<Reason>,
    remaining_seconds: Option<u64>,
    duty: u8,
    unloaded: bool,
    stage: &'static str,
    fraction: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    elapsed_ms: Option<u64>,
    device: Option<String>,
    pub live: Option<Summary>,
}

impl Progress {
    // Policy checks run every 20 ms. Only announce a change of state, never a
    // timer tick, new batch of notes, or transfer percentage.
    fn set_stage(&mut self, stage: &'static str) {
        if let Some(message) = self.stage_message(stage) {
            log::info!(target: "transcription", "{message}");
        }
        self.stage = stage;
    }

    fn stage_message(&self, stage: &str) -> Option<&'static str> {
        if self.stage == stage {
            return None;
        }
        Some(match stage {
            "downloading" => "Downloading model",
            "uploading" => "Uploading audio",
            // After an unload the previous stage is loading. A pause before
            // the first checkpoint can leave elapsed time but no progress.
            "running"
                if matches!(self.stage, "paused" | "pausing")
                    || self.fraction > 0.
                    || self.elapsed_ms.is_some_and(|ms| ms > 0) =>
            {
                "Transcription resumed"
            }
            "running" => "Transcription started",
            "pausing" => "Pausing transcription",
            "paused" => "Transcription paused",
            "cancelling" if self.version_id.is_some() => "Stopping transcription",
            // The worker reports actual model loads separately, including
            // preloads, which can happen without an active transcription.
            _ => return None,
        })
    }
}

pub(super) struct Active {
    progress: Progress,
    running_since: Option<Instant>,
    saved_ms: u64,
    cancel: Arc<AtomicBool>,
    stream: Option<Stream>,
    policy: Policy,
    confirmed: Arc<AtomicBool>,
    started: bool,
    loaded: bool,
    cpu_threads: Option<NonZeroUsize>,
}

impl Active {
    // The saved base changes only at a boundary. Reading progress must never
    // advance it, or frequent polling would lose fractions of a millisecond.
    fn elapsed_at(&self, now: Instant) -> Option<u64> {
        let base = self.progress.elapsed_ms?;
        let running = self
            .running_since
            .map_or(0, |start| now.duration_since(start).as_millis() as u64);
        Some(base.saturating_add(running))
    }

    fn time_running(&mut self, running: bool, now: Instant) {
        if running && self.progress.fraction < 1. {
            self.running_since.get_or_insert(now);
        } else if self.running_since.is_some() {
            self.progress.elapsed_ms = self.elapsed_at(now);
            self.running_since = None;
        }
    }

    pub(super) fn stream_for(&self, draft: &str, version: &str) -> Option<&Stream> {
        if self.progress.draft_id.as_deref() == Some(draft)
            && self.progress.version_id.as_deref() == Some(version)
        {
            self.stream.as_ref()
        } else {
            None
        }
    }

    fn request_stop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.time_running(false, Instant::now());
        self.progress.set_stage("cancelling");
    }

    fn begin_version(
        &mut self,
        id: String,
        duration_us: u64,
        progressive: bool,
        elapsed_ms: Option<u64>,
    ) {
        self.started = true;
        self.running_since = None;
        self.progress.version_id = Some(id);
        self.saved_ms = elapsed_ms.unwrap_or_default();
        self.progress.elapsed_ms = Some(self.saved_ms);
        self.stream = progressive.then(|| Stream::new(duration_us));
        self.progress.live = progressive.then(Summary::default);
    }

    fn chunk(&mut self, fraction: f32, through_us: u64, tracks: Vec<TrackDelta>) -> Result<()> {
        if !self.cancel.load(Ordering::Relaxed) {
            if let Some(stream) = &mut self.stream {
                self.progress.live = Some(stream.publish(through_us, tracks)?);
            }
            self.progress.fraction = fraction;
            if fraction >= 1. {
                self.time_running(false, Instant::now());
            }
        }
        Ok(())
    }
}

struct Slot(Converter);
impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut active) = self.0 .0.operation.lock() {
            if let Some(op) = active.as_ref() {
                if op.cancel.load(Ordering::Acquire) && !op.started {
                    op.confirmed.store(true, Ordering::Release);
                }
            }
            *active = None;
        }
    }
}

impl Converter {
    // Final-only providers may not send a last chunk. Stop their clock before
    // committing the result so a slow save cannot inflate the displayed time.
    fn finish_timing(&self) -> Result<()> {
        if let Some(active) = lock(&self.0.operation)?.as_mut() {
            active.time_running(false, Instant::now());
        }
        Ok(())
    }

    pub(super) fn capture_elapsed(&self, key: &str, version: &mut Version) -> Result<()> {
        let mut slot = lock(&self.0.operation)?;
        if let Some(active) = slot.as_mut().filter(|a| {
            a.progress.draft_id.as_deref() == Some(key)
                && a.progress.version_id.as_deref() == Some(&version.id)
        }) {
            if let Some(ms) = active.elapsed_at(Instant::now()) {
                version.elapsed_ms = Some(ms);
                active.saved_ms = ms;
            }
        }
        Ok(())
    }

    pub(crate) fn save_elapsed_on_exit(&self) -> Result<()> {
        if let Some(Progress {
            draft_id: Some(key),
            version_id: Some(id),
            elapsed_ms: Some(_),
            ..
        }) = self.progress()?
        {
            self.update_version(&key, &id, |_| ())?;
        }
        Ok(())
    }

    pub fn progress(&self) -> Result<Option<Progress>> {
        Ok(lock(&self.0.operation)?.as_ref().map(|a| Progress {
            elapsed_ms: a.elapsed_at(Instant::now()),
            ..a.progress.clone()
        }))
    }

    /// Cancel is for preflight/download only. A stale click must never
    /// stop an inference job or another request that has since taken its slot.
    pub fn cancel(&self, attempt: &str) -> Result<()> {
        let mut slot = lock(&self.0.operation)?;
        let active = slot
            .as_mut()
            .filter(|a| {
                a.progress.attempt == attempt
                    && !a.started
                    && (matches!(a.progress.stage, "starting" | "downloading")
                        || a.progress.stage == "paused" && a.progress.version_id.is_none())
            })
            .ok_or("The download has already ended or changed.")?;
        active.request_stop();
        Ok(())
    }

    fn report(&self, stage: &'static str, fraction: f32, device: Option<String>) {
        if let Ok(mut op) = self.0.operation.lock() {
            if let Some(active) = op.as_mut().filter(|a| !a.cancel.load(Ordering::Relaxed)) {
                active.progress.fraction = fraction;
                active.progress.set_stage(stage);
                active.loaded = stage == "running";
                active.time_running(active.loaded, Instant::now());
                if device.is_some() {
                    active.progress.device = device;
                }
            }
        }
    }

    fn reserve(&self, request: &Request) -> Result<(Slot, Arc<AtomicBool>)> {
        let mut op = lock(&self.0.operation)?;
        if op.is_some() {
            return Err("Another model operation is already running.".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let stage = if request.action == Action::Delete {
            "deleting"
        } else {
            "starting"
        };
        let mut policy = Policy::default();
        policy.can_pause = request.can_pause.unwrap_or(false);
        policy.arm(request.protect, true, Instant::now());
        *op = Some(Active {
            started: false,
            running_since: None,
            saved_ms: 0,
            loaded: false,
            confirmed: Arc::new(AtomicBool::new(false)),
            cpu_threads: None,
            progress: Progress {
                attempt: drafts::id()?,
                can_pause: policy.can_pause,
                can_resume: false,
                can_cancel: true,
                reason: None,
                remaining_seconds: None,
                duty: 100,
                unloaded: false,
                draft_id: request.draft_id.clone(),
                version_id: request.version_id.clone(),
                model_id: request.model_id.clone(),
                stage,
                fraction: 0.,
                elapsed_ms: None,
                device: None,
                live: None,
            },
            policy,
            cancel: cancel.clone(),
            stream: None,
        });
        Ok((Slot(self.clone()), cancel))
    }

    pub(super) async fn execute(&self, request: Request, settings: Processing) -> Result<()> {
        // An approval is good for one submission, even when a different
        // operation has taken the slot or the catalog has changed since then.
        let permit = if request.upload.is_some() {
            Some(
                lock(&self.0.offer)?
                    .take()
                    .ok_or("Approve this upload first.")?,
            )
        } else {
            None
        };
        let (_slot, cancel) = self.reserve(&request)?;
        self.0
            .startup
            .before_request(request.action, &request.model_id, &request.sha256);
        let c = self.clone();
        if super::published::split(&request.model_id).is_some() {
            let existing =
                if let (Some(key), Some(version)) = (&request.draft_id, &request.version_id) {
                    self.store()?
                        .draft(key)?
                        .versions
                        .iter()
                        .any(|v| &v.id == version && v.remote.is_some())
                } else {
                    false
                };
            if existing {
                return background(move || c.resume_remote(request, &cancel)).await;
            }
            if matches!(
                self.store()?.published_entry(&request.model_id),
                Ok(super::published::Entry::Remote(_))
            ) {
                let permit = permit.ok_or("Approve this upload first.")?;
                return background(move || c.start_remote(request, settings, &cancel, permit))
                    .await;
            }
        }
        if request.upload.is_some() {
            return Err("The selected provider changed. No audio was sent.".into());
        }
        let local = if request.model_id.starts_with("local:") {
            if request.action != Action::Convert {
                return Err("Linked models cannot be downloaded or deleted.".into());
            }
            let root = self.store()?.root.clone();
            Some(
                self.0
                    .addons
                    .resolve(&root, &request.model_id, &request.sha256)?,
            )
        } else {
            None
        };
        if request.action == Action::Delete {
            return background(move || {
                let store = c.store()?;
                store.delete(&request.model_id, &request.sha256, &store.used()?)
            })
            .await;
        }
        let converting = matches!(request.action, Action::Convert | Action::DownloadAndConvert);
        let service = local.as_ref().and_then(|item| match &item.runtime {
            Runtime::Api(service) => Some(service),
            _ => None,
        });
        let provider = service.is_some();
        if converting {
            let key = request
                .draft_id
                .clone()
                .ok_or("Select a recording first.")?;
            background(move || {
                let (info, path) = {
                    let store = c.store()?;
                    (store.info(&key)?, store.draft(&key)?.path)
                };
                info.verify_source(&path).map_err(|e| e.to_string())
            })
            .await?;
        }

        if matches!(
            request.action,
            Action::Download | Action::DownloadAndConvert
        ) {
            let c = self.clone();
            let id = request.model_id.clone();
            let digest = request.sha256.clone();
            let retry = request.version_id.clone().zip(request.draft_id.clone());
            let custom = super::published::split(&id).is_some();
            let (library, entry, weight, package) = background(move || {
                let store = c.store()?;
                let entry = if custom {
                    match store.published_entry(&id)? {
                        super::published::Entry::Weights(m) if m.sha256 == digest => *m,
                        _ => {
                            return Err("The publication changed. Check the download again.".into())
                        }
                    }
                } else {
                    store.advertised(&id, &digest)?
                };
                if let Some((version, draft)) = retry {
                    let original = store
                        .draft(&draft)?
                        .versions
                        .into_iter()
                        .find(|v| v.id == version && v.status.unfinished())
                        .and_then(|v| v.model);
                    if original != Some(Revision::scoped(&id, &entry)) {
                        return Err(
                            "The original model revision is no longer available to download."
                                .into(),
                        );
                    }
                }
                let library = store.installations(&id)?;
                let files = library.receipts()?;
                let current = files
                    .iter()
                    .find(|f| f.current && f.model.id == entry.id)
                    .map(|f| &f.model);
                let plan = super::packages::plan(&library.root, current, &entry);
                let weight = if current.is_some_and(|m| m.same_weights(&entry)) {
                    0
                } else {
                    entry.bytes
                };
                Ok((
                    library,
                    entry,
                    weight as f32,
                    (plan.download_bytes - weight) as f32,
                ))
            })
            .await?;
            let root = library.root.clone();
            let total = (weight + package).max(1.);
            self.report("downloading", 0., None);
            super::packages::ensure(&root, &entry, custom, &cancel, |p| {
                self.report("downloading", p * package / total, None);
            })
            .await?;
            // A new worker can reuse already verified weights. In particular,
            // never replace a manually supplied GGUF with a managed download.
            let model = entry.clone();
            let token = cancel.clone();
            let reused = background(move || library.update_worker(&model, &token)).await?;
            if !reused {
                let report = |p| self.report("downloading", (p * weight + package) / total, None);
                let verified = if custom {
                    network::fetch_weight(&root, entry, &cancel, report, true).await?
                } else {
                    network::download(&root, entry, &cancel, report).await?
                };
                if cancel.load(Ordering::Relaxed) {
                    return Err("Download cancelled.".into());
                }
                let c = self.clone();
                let id = request.model_id.clone();
                background(move || {
                    if custom && verified.model.engine == "muscriptor.cpp" {
                        amp_core::transcription::gguf::inspect(verified.file.path())
                            .map_err(str::to_string)?;
                    }
                    let store = c.store()?;
                    if custom {
                        store.installations(&id)?.install(verified)?;
                    } else {
                        store.install(verified)?;
                    }
                    store.prune_unused()
                })
                .await?;
            }
            log::info!(target: "transcription", "Model downloaded");
        }
        let hardware = if converting {
            let hw = if provider {
                None
            } else {
                let c = self.clone();
                let key = request.model_id.clone();
                let digest = request.sha256.clone();
                Some(background(move || c.engine_hardware(&key, &digest)).await?)
            };
            let instruments = service
                .map(|s| &s.instruments)
                .or_else(|| hw.as_ref().map(|h| &h.instruments))
                .ok_or("The selected model is unavailable.")?;
            if request.instruments.len() > instruments.len()
                || request
                    .instruments
                    .iter()
                    .any(|name| !instruments.contains(name))
                || request
                    .instruments
                    .iter()
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    != request.instruments.len()
            {
                return Err("An instrument is not supported by this model.".into());
            }
            hw
        } else {
            None
        };

        if converting {
            let c = self.clone();
            background(move || c.convert(request, settings, hardware.as_ref(), local, &cancel))
                .await?;
        }
        Ok(())
    }

    fn convert(
        &self,
        request: Request,
        settings: Processing,
        hw: Option<&Hardware>,
        local: Option<Resolved>,
        cancel: &AtomicBool,
    ) -> Result<()> {
        if cancel.load(Ordering::Relaxed) {
            return Err("Conversion cancelled.".into());
        }
        let key = request
            .draft_id
            .as_deref()
            .ok_or("Select a recording first.")?;
        let worker = hw.and_then(|h| h.worker.as_deref());
        let engine = hw.map_or("amp-provider/1", |h| &h.engine);
        let (runtime, info, path, version, device) = {
            let store = self.store()?;
            let mut draft = store.draft(key)?;
            let info = store.info(key)?;
            let pending = request
                .version_id
                .as_ref()
                .map(|id| {
                    draft
                        .versions
                        .iter()
                        .find(|v| v.id == *id && v.status.unfinished())
                        .cloned()
                        .ok_or("This conversion is no longer pending.")
                })
                .transpose()?;
            let expected_revision = pending.as_ref().and_then(|v| v.model.as_ref());
            let model = if let Some(local) = local {
                local
            } else {
                let record = store.installed(&request.model_id, expected_revision)?;
                Resolved {
                    instruments: record.model.instruments.names().to_vec(),
                    revision: Revision::scoped(&request.model_id, &record.model),
                    runtime: Runtime::File(
                        record.file(&store.installations(&request.model_id)?.root)?,
                    ),
                    caps: record.model.capabilities,
                    name: record.model.name,
                }
            };
            if request.sha256 != model.revision.sha256
                || expected_revision.is_some_and(|r| *r != model.revision)
            {
                return Err(
                    "The selected model changed. Check your selection and try again.".into(),
                );
            }
            let caps = &model.caps;
            if !caps.instrument_targeting && !request.instruments.is_empty() {
                return Err("This model only supports automatic instrument detection.".into());
            }
            if request.can_pause.is_some_and(|value| value != caps.pause) {
                return Err("The selected model capabilities changed. Start again.".into());
            }
            let mut processing = pending
                .as_ref()
                .map_or_else(|| settings.clone(), |v| v.processing.clone());
            processing.cpu_threads = settings.cpu_threads;
            let (device, name, threads) = match hw {
                Some(hw) => hw.resolve(&processing),
                None => (Device::Cpu, "Local API".to_owned(), 0),
            };
            let mut version = if let Some(mut v) = pending {
                if v.instruments != request.instruments {
                    return Err("Use this version’s original instruments to continue.".into());
                }
                v.processing = processing;
                v.status = Status::Pending;
                v.error = None;
                v.device = name;
                v.threads = threads;
                v
            } else {
                Version {
                    id: drafts::id()?,
                    model: Some(model.revision),
                    number: draft.next_number(),
                    custom_name: None,
                    parts: vec![],
                    name: model.name,
                    processing: settings,
                    instruments: request.instruments,
                    device: name,
                    threads,
                    status: Status::Pending,
                    elapsed_ms: Some(0),
                    checkpoint: None,
                    remote: None,
                    notes: 0,
                    tracks: 0,
                    error: None,
                }
            };
            let expected =
                super::recovery::Checkpoint::new(key, &version, &info.source_hash, engine, caps)?;
            let seed = if let Some(cursor) = &version.checkpoint {
                cursor.matches(&expected)?;
                Some(store.recover(&version)?)
            } else {
                version.checkpoint = Some(expected);
                None
            };
            // Close the unconfirmed download-cancel window before creating
            // the durable version. From here, only a confirmed Stop applies.
            {
                let mut slot = lock(&self.0.operation)?;
                if cancel.load(Ordering::Acquire) {
                    return Err("Conversion cancelled.".into());
                }
                if let Some(active) = slot.as_mut() {
                    active.progress.set_stage("verifying");
                    active.progress.fraction = 0.;
                }
            }
            if let Some(slot) = draft.versions.iter_mut().find(|v| v.id == version.id) {
                *slot = version.clone();
            } else {
                draft.versions.push(version.clone());
            }
            store.save(&draft)?;
            self.clear_review(key, Some(&version.id))?;
            if let Some(active) = lock(&self.0.operation)?.as_mut() {
                active.policy.can_pause = caps.pause;
                active.policy.can_resume = caps.resume;
                active.policy.gpu = matches!(device, Device::Index(_));
                active.progress.can_pause = caps.pause;
                active.progress.can_resume = caps.resume;
                active.progress.can_cancel = caps.cancel;
                active.progress.device = Some(version.device.clone());
                active.cpu_threads = version.processing.cpu_threads;
                active.begin_version(
                    version.id.clone(),
                    info.duration_us,
                    caps.progressive,
                    version.elapsed_ms,
                );
                if let Some(seed) = seed.filter(|s| !s.point.is_empty()) {
                    let tracks = seed
                        .tracks
                        .into_iter()
                        .enumerate()
                        .map(|(index, track)| TrackDelta { index, track })
                        .collect();
                    active.chunk(seed.fraction, seed.through_us, tracks)?;
                }
            }
            (model.runtime, info, draft.path, version, device)
        };
        let mut version = version;
        let mut finished = None;
        let outcome = match runtime {
            Runtime::Api(service) => {
                self.run_provider(key, &path, &info, &version, &service, cancel)
            }
            Runtime::File(file) => {
                let session = runner::Session {
                    key,
                    path: &path,
                    info: &info,
                    worker: worker.ok_or("Missing transcription worker.")?,
                    file: &file,
                    cancel,
                    hw: hw.ok_or("Missing worker configuration.")?,
                };
                self.run_until_done(&session, &mut version, device, &mut finished)
            }
        };
        let device = version.processing.processing_device.clone();
        self.finish_run(key, version, outcome)?;
        if let Some(worker) = finished {
            self.keep_worker(worker, &request.model_id, &request.sha256, &device);
        }
        Ok(())
    }
}
