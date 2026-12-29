//! Reconnection is read-only until the user asks to resume or stop.
//! This path has no audio input, upload permit or job creation operation.
use super::*;

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    Sync,
    Check {
        draft_id: String,
        version_id: String,
    },
    Stop {
        draft_id: String,
        version_id: String,
    },
    Revoke {
        token: String,
    },
}

impl Converter {
    pub(in crate::converter) fn remote_action(&self, action: Action) -> Result<()> {
        match action {
            Action::Revoke { token } => {
                let mut permit = lock(&self.0.offer)?;
                if permit.as_ref().is_some_and(|p| p.token == token) {
                    *permit = None;
                }
                Ok(())
            }
            Action::Sync => {
                let drafts = self.store()?.scan_drafts()?.0;
                for draft in drafts {
                    for v in draft.versions {
                        if v.remote.is_some() && v.status.unfinished() {
                            if self.progress()?.is_some() {
                                return Ok(());
                            }
                            // One offline provider must not prevent other status checks.
                            let _ = self.reconnect(&draft.id, &v.id, false);
                        }
                    }
                }
                Ok(())
            }
            Action::Check {
                draft_id,
                version_id,
            } => self.reconnect(&draft_id, &version_id, false),
            Action::Stop {
                draft_id,
                version_id,
            } => self.reconnect(&draft_id, &version_id, true),
        }
    }

    fn saved_job(&self, key: &str, id: &str) -> Result<(Version, JobRecord, u64)> {
        let store = self.store()?;
        let draft = store.draft(key)?;
        let v = draft
            .versions
            .into_iter()
            .find(|v| v.id == id && v.status.unfinished())
            .ok_or("This hosted job is no longer active.")?;
        let job = v.remote.clone().ok_or("Missing hosted job.")?;
        let revision = v.model.as_ref().ok_or("Missing hosted job model.")?;
        let (source, _) =
            crate::converter::published::split(&revision.model).ok_or("Invalid hosted model.")?;
        if source != revision.source || !crate::converter::published::approved(&store.root, source)?
        {
            return Err("Restore the original model source to check this job.".into());
        }
        Ok((v, job, draft.duration_us))
    }

    fn reconnect(&self, key: &str, id: &str, stop: bool) -> Result<()> {
        let (version, mut job, duration) = self.saved_job(key, id)?;
        if stop && (!job.capabilities.cancel || job.stop == Some(Stop::Pending)) {
            return Err("Stop is unavailable or already pending for this job.".into());
        }
        let model = version.model.as_ref().ok_or("Missing job model.")?;
        let (slot, cancel) = self.reserve(&Request {
            action: super::super::Action::Convert,
            model_id: model.model.clone(),
            sha256: model.sha256.clone(),
            draft_id: Some(key.into()),
            version_id: Some(id.into()),
            instruments: version.instruments.clone(),
            can_pause: Some(false),
            protect: Default::default(),
            upload: None,
        })?;
        if let Some(active) = lock(&self.0.operation)?.as_mut() {
            active.started = true;
            active.progress.can_cancel = false;
            active.progress.stage = "checking";
        }
        let api = Api::hosted(&job.endpoint)?;
        let status = job.status(&api);
        let mut session = Session {
            owner: self,
            key,
            version: &version,
            job: job.clone(),
            api,
            cancel: &cancel,
            duration,
        };
        let state = match status {
            Ok(state) => state,
            Err(e) => return session.finish(Err(e)),
        };
        if stop
            && !matches!(
                state,
                State::Complete
                    | State::Cancelled
                    | State::Failed
                    | State::Expired
                    | State::Cancelling
            )
        {
            let result = session.stop();
            if matches!(result, Ok(Outcome::Stopped)) {
                return self.persist_outcome(key, version.clone(), result);
            }
            return session.finish(result);
        }
        match state {
            State::Running | State::Complete | State::Rejected => {
                if state == State::Rejected {
                    session.job.stop = Some(Stop::Rejected);
                }
                if state == State::Running && job.stop == Some(Stop::Pending) {
                    session.save(Status::Unknown)?;
                    return Ok(());
                }
                let feed = session.activate(true)?;
                if let Some(active) = lock(&self.0.operation)?.as_mut() {
                    active.progress.can_cancel =
                        state != State::Complete && job.capabilities.cancel;
                    active.progress.can_pause = state != State::Complete && job.capabilities.pause;
                }
                session.save(Status::Pending)?;
                let c = self.clone();
                let key = key.to_string();
                let api = session.api;
                let current = session.job;
                // Own the native slot until the original job finishes, including
                // after the user leaves Converter or minimizes the window.
                tauri::async_runtime::spawn_blocking(move || {
                    let _slot = slot;
                    let mut session = Session {
                        owner: &c,
                        key: &key,
                        version: &version,
                        job: current,
                        api,
                        cancel: &cancel,
                        duration,
                    };
                    let result = session.receive(feed, state == State::Complete);
                    let _ = session.finish(result);
                });
                Ok(())
            }
            other => session.record_state(other),
        }
    }

    pub(in crate::converter::jobs) fn resume_remote(
        &self,
        request: Request,
        cancel: &AtomicBool,
    ) -> Result<()> {
        if request.action != super::super::Action::Convert || request.upload.is_some() {
            return Err("An existing job cannot receive a new upload.".into());
        }
        let key = request.draft_id.as_deref().ok_or("Missing draft.")?;
        let id = request.version_id.as_deref().ok_or("Missing version.")?;
        let (version, job, duration) = self.saved_job(key, id)?;
        if !matches!(version.status, Status::Paused | Status::Interrupted)
            || !job.uploaded
            || job.stop == Some(Stop::Pending)
            || version
                .model
                .as_ref()
                .is_none_or(|v| v.model != request.model_id || v.sha256 != request.sha256)
            || request.instruments != version.instruments
        {
            return Err("Check the original job status before continuing.".into());
        }
        let api = Api::hosted(&job.endpoint)?;
        let mut session = Session {
            owner: self,
            key,
            version: &version,
            job,
            api,
            cancel,
            duration,
        };
        let state = match session.job.status(&session.api) {
            Ok(state) => state,
            Err(error) => return session.finish(Err(error)),
        };
        let resume = match state {
            State::Paused if session.job.capabilities.pause => true,
            State::Interrupted if session.job.capabilities.resume => true,
            State::Running | State::Complete => false,
            _ => {
                // This is a confirmed state. Do not overwrite it with Unknown.
                session.record_state(state)?;
                return Err("This hosted job cannot continue.".into());
            }
        };
        let result = (|| {
            let feed = session.activate(true)?;
            if resume {
                while self.plan(true)?.reason.is_some() {
                    if cancel.load(Ordering::Acquire) {
                        return session.stop();
                    }
                    if lock(&self.0.operation)?
                        .as_ref()
                        .is_some_and(|op| op.policy.park)
                    {
                        return Ok(Outcome::Parked);
                    }
                    thread::sleep(Duration::from_millis(80));
                }
                if cancel.load(Ordering::Acquire) {
                    return session.stop();
                }
                session.confirm("continue", State::Running)?;
            }
            session.save(Status::Pending)?;
            session.receive(feed, state == State::Complete)
        })();
        session.finish(result)
    }
}

impl Session<'_> {
    fn record_state(&mut self, state: State) -> Result<()> {
        // While cancellation is outstanding a nonterminal status is not
        // confirmation that the provider stopped or rejected the request.
        if self.job.stop == Some(Stop::Pending)
            && matches!(state, State::Paused | State::Ready | State::Interrupted)
        {
            return self.save(Status::Unknown);
        }
        if matches!(state, State::Expired | State::Failed) {
            self.job.stop = None;
        }
        let status = match state {
            State::Paused if self.job.uploaded => Status::Paused,
            State::Interrupted if self.job.uploaded && self.job.capabilities.resume => {
                Status::Interrupted
            }
            State::Paused | State::Ready | State::Interrupted => Status::Incomplete,
            State::Cancelling => {
                self.job.stop = Some(Stop::Pending);
                Status::Unknown
            }
            State::Expired => Status::Expired,
            State::Failed => Status::Failed,
            State::Cancelled => {
                self.job.stop = None;
                self.save(Status::Pending)?;
                return self.owner.persist_outcome(
                    self.key,
                    self.version.clone(),
                    Ok(Outcome::Stopped),
                );
            }
            _ => return Err("Unexpected provider response.".into()),
        };
        self.save(status)
    }
}
