//! Hosted jobs have three identities. The single-use upload offer never goes
//! on disk. The stable attempt lets us recover a lost creation reply. The
//! server job ID and confirmed event cursor belong to the saved version.
mod protocol;
mod restore;
pub use restore::Action;
#[cfg(test)]
mod tests;
use super::{
    provider::events::{Feed, Step},
    runner::Outcome,
    *,
};
use crate::converter::{addons::http::Api, published::Service, recovery::Checkpoint};
use amp_core::transcription::{
    audio::AudioInfo,
    catalog::{local::PCM, Capabilities},
};
use protocol::{State, Upload};
use std::{
    io::BufWriter,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::converter) struct JobRecord {
    pub attempt: String,
    pub job_id: Option<String>,
    pub endpoint: String,
    pub provider: String,
    pub capabilities: Capabilities,
    pub sequence: usize,
    pub uploaded: bool,
    pub stop: Option<Stop>,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(in crate::converter) enum Stop {
    Pending,
    Rejected,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    token: String,
    draft_id: String,
    recording: String,
    model: String,
    provider: String,
    endpoint: String,
    privacy: Option<String>,
    retention: Option<String>,
}

#[derive(PartialEq)]
pub(in crate::converter) struct Permit {
    token: String,
    key: String,
    path: PathBuf,
    hash: String,
    model: String,
    digest: String,
    instruments: Vec<String>,
}

impl Permit {
    fn new(
        request: &Request,
        draft: &drafts::Draft,
        info: &AudioInfo,
        service: &Service,
        token: String,
    ) -> Result<Self> {
        let targets = &request.instruments;
        if request.action != super::Action::Convert
            || request.version_id.is_some()
            || request.draft_id.as_deref() != Some(&draft.id)
            || request.sha256 != service.digest
            || targets.len() > service.instruments.len()
            || targets.iter().any(|s| !service.instruments.contains(s))
            || targets
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != targets.len()
            || request
                .can_pause
                .is_some_and(|p| p != service.capabilities.pause)
        {
            return Err(
                "Check the selected recording, model and instruments before uploading.".into(),
            );
        }
        Ok(Self {
            token,
            key: draft.id.clone(),
            path: draft.path.clone(),
            hash: info.source_hash.clone(),
            model: request.model_id.clone(),
            digest: service.digest.clone(),
            instruments: targets.clone(),
        })
    }
}

impl Converter {
    pub(in crate::converter) fn upload_offer(&self, request: &Request) -> Result<Offer> {
        let store = self.store()?;
        let key = request
            .draft_id
            .as_deref()
            .ok_or("Choose a recording first.")?;
        let draft = store.draft(key)?;
        let service = store.hosted(&request.model_id, &request.sha256)?;
        let token = drafts::id()?;
        let info = store.info(key)?;
        info.validate_link(&draft.path).map_err(|e| e.to_string())?;
        *lock(&self.0.offer)? = Some(Permit::new(
            request,
            &draft,
            &info,
            &service,
            token.clone(),
        )?);
        Ok(Offer {
            token,
            draft_id: key.into(),
            recording: draft.name,
            model: service.name,
            provider: service.provider,
            endpoint: service.endpoint,
            privacy: service.privacy,
            retention: service.retention,
        })
    }

    pub(super) fn start_remote(
        &self,
        request: Request,
        settings: Processing,
        cancel: &AtomicBool,
        permit: Permit,
    ) -> Result<()> {
        let key = request
            .draft_id
            .as_deref()
            .ok_or("Choose a recording first.")?;
        let (service, info) = {
            let store = self.store()?;
            let service = store.hosted(&request.model_id, &request.sha256)?;
            let info = store.info(key)?;
            let token = request.upload.clone().ok_or("Approve this upload first.")?;
            if permit != Permit::new(&request, &store.draft(key)?, &info, &service, token)? {
                return Err("This upload approval no longer matches the selection.".into());
            }
            (service, info)
        };
        if cancel.load(Ordering::Acquire) {
            return Err("Upload cancelled.".into());
        }
        // No job exists yet. A protected game session may defer the start.
        while self.plan(true)?.reason.is_some() {
            if cancel.load(Ordering::Acquire) {
                return Err("Upload cancelled.".into());
            }
            thread::sleep(Duration::from_millis(80));
        }
        // A protected game session can defer an approved upload for minutes.
        // Recheck both ends of the transfer only after that wait.
        self.store()?.hosted(&request.model_id, &request.sha256)?;
        let api = service.connect()?;
        let input = info.upload_input(&permit.path).map_err(|e| e.to_string())?;
        let frames = input.sample_count();
        let source = crate::converter::published::split(&request.model_id)
            .ok_or("Invalid hosted model ID.")?
            .0;
        let job = JobRecord {
            attempt: drafts::id()?,
            job_id: None,
            endpoint: service.endpoint.clone(),
            provider: service.provider.clone(),
            capabilities: service.capabilities.clone(),
            sequence: 0,
            uploaded: false,
            stop: None,
        };
        let version = {
            let store = self.store()?;
            let mut draft = store.draft(key)?;
            let current = store.hosted(&request.model_id, &request.sha256)?;
            if current.endpoint != service.endpoint
                || draft.path != permit.path
                || cancel.load(Ordering::Acquire)
            {
                return Err("Upload cancelled before any audio was sent.".into());
            }
            let mut v = Version {
                id: drafts::id()?,
                number: draft.next_number(),
                custom_name: None,
                name: service.name.clone(),
                model: Some(Revision {
                    source: source.to_owned(),
                    model: request.model_id.clone(),
                    revision: service.revision.clone(),
                    sha256: service.digest.clone(),
                }),
                instruments: request.instruments,
                processing: settings,
                device: service.endpoint.clone(),
                threads: 0,
                status: Status::Pending,
                elapsed_ms: Some(0),
                checkpoint: None,
                remote: Some(job.clone()),
                error: None,
                notes: 0,
                tracks: 0,
                parts: vec![],
            };
            v.checkpoint = Some(Checkpoint::new(
                key,
                &v,
                &info.source_hash,
                "amp-hosted/1",
                &service.capabilities,
            )?);
            draft.versions.push(v.clone());
            // This write must precede POST /jobs, even when that reply gets lost.
            store.save(&draft)?;
            v
        };
        let mut session = Session {
            owner: self,
            key,
            version: &version,
            job,
            api,
            cancel,
            duration: info.duration_us,
        };
        let result = (|| {
            let feed = session.activate(false)?;
            if cancel.load(Ordering::Acquire) {
                return Ok(Outcome::Stopped);
            }
            session.create(&service, frames, info.duration_us)?;
            // Recheck the approved identity after the handshake. A catalog refresh
            // while the dialog was open or the job was created invalidates it.
            self.store()?.hosted(&request.model_id, &request.sha256)?;
            self.report("uploading", 0., None);
            let mut upload = Upload {
                session: &mut session,
                info: &info,
                path: &permit.path,
                frames: 0,
                early: None,
            };
            let mut writer = BufWriter::with_capacity(256 * 1024, &mut upload);
            let sent = input.stream(&mut writer, cancel);
            let _ = writer.into_parts(); // no implicit retries on an unconfirmed chunk
            if let Some(result) = upload.early {
                return result;
            }
            let count = upload.frames;
            if cancel.load(Ordering::Acquire) {
                return session.stop();
            }
            sent.map_err(|e| e.to_string())?;
            if count != frames {
                return Err("Incomplete audio upload.".into());
            }
            session.job.uploaded = true;
            session.save(Status::Pending)?;
            if let Some(outcome) = session.gate()? {
                return Ok(outcome);
            }
            session.confirm("start", State::Running)?;
            if let Some(active) = lock(&self.0.operation)?.as_mut() {
                active.progress.can_resume = service.capabilities.resume;
                active.policy.can_resume = service.capabilities.resume;
            }
            session.receive(feed, false)
        })();
        session.finish(result)
    }
}

struct Session<'a> {
    owner: &'a Converter,
    key: &'a str,
    version: &'a Version,
    job: JobRecord,
    api: Api,
    cancel: &'a AtomicBool,
    duration: u64,
}

impl Session<'_> {
    fn save(&self, status: Status) -> Result<()> {
        self.owner.update_version(self.key, &self.version.id, |v| {
            v.remote = Some(self.job.clone());
            v.status = status;
            v.error = None;
        })
    }

    fn activate(&self, observing: bool) -> Result<Feed> {
        let seed = self.owner.store()?.recover(self.version)?;
        let cursor = self
            .version
            .checkpoint
            .as_ref()
            .ok_or("Missing job cursor.")?;
        if self.job.sequence != cursor.sequence {
            return Err("The saved job cursor is inconsistent.".into());
        }
        self.owner.clear_review(self.key, Some(&self.version.id))?;
        let mut slot = lock(&self.owner.0.operation)?;
        let active = slot.as_mut().ok_or("The conversion has changed.")?;
        let caps = &self.job.capabilities;
        active.policy.can_pause = caps.pause;
        active.policy.can_resume = observing && caps.resume;
        active.progress.can_resume = active.policy.can_resume;
        active.progress.can_pause = caps.pause;
        active.progress.can_cancel = caps.cancel;
        active.progress.device = Some(self.job.endpoint.clone());
        active.progress.stage = "loading";
        active.begin_version(
            self.version.id.clone(),
            self.duration,
            caps.progressive,
            self.version.elapsed_ms,
        );
        if cursor.sequence > 0 {
            let changes = seed
                .tracks
                .iter()
                .cloned()
                .enumerate()
                .map(|(index, track)| amp_core::transcription::TrackDelta { index, track })
                .collect();
            active.chunk(seed.fraction, seed.through_us, changes)?;
        }
        Ok(Feed {
            state: seed,
            count: self.version.notes,
            after: cursor.sequence,
            duration: self.duration,
        })
    }

    fn finish(&self, result: Result<Outcome>) -> Result<()> {
        match result {
            Ok(outcome) => self
                .owner
                .finish_run(self.key, self.version.clone(), Ok(outcome)),
            Err(error) => {
                // Disconnection is neither a successful control nor a reason
                // to discard an already confirmed preview.
                self.owner.finish_timing()?;
                self.owner.update_version(self.key, &self.version.id, |v| {
                    if v.status.unfinished() {
                        v.status = Status::Unknown;
                    }
                    v.error = Some(error.clone());
                })?;
                Err(error)
            }
        }
    }

    fn confirm(&self, action: &str, expected: State) -> Result<()> {
        if self.job.command(&self.api, action)? != expected {
            return Err(format!(
                "The provider did not confirm {action}. Check the job status."
            ));
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<Outcome> {
        if !self.job.capabilities.cancel {
            return Err("The provider cannot cancel this job.".into());
        }
        self.job.stop = Some(Stop::Pending);
        self.save(Status::Unknown)?;
        match self.job.command(&self.api, "cancel")? {
            State::Cancelled => Ok(Outcome::Stopped),
            State::Rejected => {
                self.job.stop = Some(Stop::Rejected);
                self.save(Status::Unknown)?;
                Err("The provider rejected Stop. The job may still be running.".into())
            }
            _ => Err("Stop is pending. Check the job status before continuing.".into()),
        }
    }

    fn gate(&mut self) -> Result<Option<Outcome>> {
        let mut paused = false;
        loop {
            if self.cancel.load(Ordering::Acquire) {
                return self.stop().map(Some);
            }
            if self.owner.plan(false)?.reason.is_none() {
                if paused {
                    self.confirm("continue", State::Running)?;
                    self.save(Status::Pending)?;
                }
                return Ok(None);
            }
            if !paused {
                self.confirm("pause", State::Paused)?;
                self.owner
                    .worker_event(self.key, &self.version.id, WorkerEvent::Paused, 0.)?;
                paused = true;
            }
            if lock(&self.owner.0.operation)?
                .as_ref()
                .is_some_and(|op| op.policy.park)
            {
                // Leave this exact server job paused for a later Continue.
                return Ok(Some(Outcome::Parked));
            }
            thread::sleep(Duration::from_millis(80));
        }
    }

    fn receive(&mut self, mut feed: Feed, complete: bool) -> Result<Outcome> {
        if !complete {
            self.owner.report("running", feed.state.fraction, None);
        }
        let path = self.job.path()?;
        let mut stale = 0;
        let mut delay = 200;
        loop {
            if !complete {
                if let Some(outcome) = self.gate()? {
                    return Ok(outcome);
                }
            }
            let event = self
                .api
                .event(&format!("{path}/events?after={}", feed.after))?;
            match feed.accept(event, &self.job.attempt, &self.job.capabilities)? {
                Step::Pending if complete => {
                    return Err("The finished result is not available yet.".into())
                }
                Step::Pending => {
                    // Keep controls responsive during a slow provider's idle periods.
                    let until = Instant::now() + Duration::from_millis(delay);
                    while Instant::now() < until {
                        if let Some(outcome) = self.gate()? {
                            return Ok(outcome);
                        }
                        thread::sleep(Duration::from_millis(60));
                    }
                    delay = (delay * 2).min(2000);
                }
                Step::Ignore => {
                    stale += 1;
                    if stale > 8 {
                        return Err("The provider repeatedly returned stale updates.".into());
                    }
                    thread::sleep(Duration::from_millis(150));
                }
                Step::Batch(WorkerEvent::Chunk {
                    fraction,
                    through_us,
                    tracks,
                    resume_point,
                }) => {
                    self.owner.checkpoint(
                        self.key,
                        &self.version.id,
                        fraction,
                        through_us,
                        resume_point,
                        &tracks,
                    )?;
                    self.job.sequence = feed.after;
                    let mut slot = lock(&self.owner.0.operation)?;
                    let active = slot.as_mut().ok_or("The conversion has ended.")?;
                    active.chunk(fraction, through_us, tracks)?;
                    delay = 200;
                    stale = 0;
                }
                Step::Batch(_) => return Err("Invalid provider batch.".into()),
                Step::Complete(result, tracks) => {
                    if self.job.capabilities.progressive {
                        self.owner.worker_event(
                            self.key,
                            &self.version.id,
                            WorkerEvent::Chunk {
                                fraction: 1.,
                                through_us: feed.duration,
                                tracks,
                                resume_point: String::new(),
                            },
                            0.,
                        )?;
                    }
                    // The final sequence is published atomically with the complete score.
                    return Ok(Outcome::Complete(result));
                }
            }
        }
    }
}
