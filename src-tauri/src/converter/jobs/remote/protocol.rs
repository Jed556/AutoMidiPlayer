//! Uploading and reading a job are deliberately separate operations. Status
//! checks can only use the saved identity and never open the source recording.
use super::*;
use serde_json::json;
use std::io::{self, Write};

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) enum State {
    Ready,
    Accepted,
    Running,
    Complete,
    Paused,
    Interrupted,
    Cancelled,
    Cancelling,
    Rejected,
    Expired,
    Failed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reply {
    pub attempt: String,
    pub job_id: String,
    pub state: State,
    pub capabilities: Option<Capabilities>,
    pub received_frames: Option<u64>,
}

impl Reply {
    pub fn validate(&self, job: &JobRecord) -> Result<()> {
        if !valid_id(&self.job_id)
            || self.attempt != job.attempt
            || job.job_id.as_ref().is_some_and(|id| id != &self.job_id)
            || self
                .capabilities
                .as_ref()
                .is_some_and(|caps| caps != &job.capabilities)
        {
            return Err("The provider response does not match this job.".into());
        }
        Ok(())
    }
}

fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

impl JobRecord {
    pub(super) fn path(&self) -> Result<String> {
        let id = self
            .job_id
            .as_deref()
            .filter(|id| valid_id(id))
            .ok_or("Missing server job ID.")?;
        Ok(format!("jobs/{id}"))
    }

    pub(super) fn status(&mut self, api: &Api) -> Result<State> {
        drafts::validate_id(&self.attempt)?;
        let path = if self.job_id.is_none() {
            format!("jobs/by-attempt/{}", self.attempt)
        } else {
            self.path()?
        };
        let ack: Reply = api.query(&path, 12)?;
        ack.validate(self)?;
        if !matches!(
            ack.state,
            State::Ready
                | State::Running
                | State::Complete
                | State::Paused
                | State::Interrupted
                | State::Cancelled
                | State::Cancelling
                | State::Rejected
                | State::Expired
                | State::Failed
        ) {
            return Err("Unexpected job status.".into());
        }
        if (matches!(
            ack.state,
            State::Running | State::Complete | State::Interrupted
        ) && !self.uploaded)
            || (ack.state == State::Rejected && self.stop.is_none())
        {
            return Err("The provider status is inconsistent with this job.".into());
        }
        self.job_id = Some(ack.job_id);
        Ok(ack.state)
    }

    pub(super) fn command(&self, api: &Api, action: &str) -> Result<State> {
        let reply: Reply = api.post(&format!("{}/{action}", self.path()?), &json!({}))?;
        reply.validate(self)?;
        Ok(reply.state)
    }
}

impl Session<'_> {
    pub(super) fn create(&mut self, service: &Service, frames: u64, duration: u64) -> Result<()> {
        let ack: Reply = self.api.post(
            "jobs",
            &json!({
                "protocolVersion":1, "attempt":self.job.attempt,
                "catalogId":service.catalog, "modelId":service.id, "revision":service.revision,
                "input":PCM, "sampleCount":frames, "durationUs":duration,
                "instruments":self.version.instruments, "resume":null,
            }),
        )?;
        ack.validate(&self.job)?;
        if ack.state != State::Ready || ack.capabilities.as_ref() != Some(&service.capabilities) {
            return Err(
                "The provider did not confirm the model capabilities. No audio was sent.".into(),
            );
        }
        self.job.job_id = Some(ack.job_id);
        self.save(Status::Pending)
    }
}

pub(super) struct Upload<'a, 'b> {
    pub session: &'a mut Session<'b>,
    pub info: &'a AudioInfo,
    pub path: &'a std::path::Path,
    pub frames: u64,
    pub early: Option<Result<Outcome>>,
}

impl Write for Upload<'_, '_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        match self.session.gate() {
            Ok(None) => {}
            other => {
                self.early = Some(other.map(Option::unwrap));
                return Err(io::Error::other("Upload interrupted."));
            }
        }
        // The user may have edited or moved the file during a long pause.
        self.info.validate_link(self.path)?;
        let job = &self.session.job;
        let path = format!(
            "{}/audio?offset={}",
            job.path().map_err(io::Error::other)?,
            self.frames
        );
        let reply: Reply = self
            .session
            .api
            .audio(&path, data)
            .map_err(io::Error::other)?;
        reply.validate(job).map_err(io::Error::other)?;
        self.frames += data.len() as u64 / 4;
        if reply.state != State::Accepted || reply.received_frames != Some(self.frames) {
            return Err(io::Error::other(
                "The provider did not confirm the audio offset.",
            ));
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
