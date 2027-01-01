//! Local provider protocol v1. The provider is an independent application.
//! Only the selected take's mono samples cross this boundary. No local
//! paths, persistent draft IDs, library, or commands are exchanged.
pub(super) mod events;
#[cfg(test)]
mod tests;

use super::{runner::Outcome, *};
use crate::converter::addons::{http::Api, Service};
use amp_core::transcription::{
    audio::AudioInfo,
    catalog::{local::PCM, Capabilities},
};
use events::{Feed, Step};
use serde_json::json;
use std::{
    io::{self, BufWriter, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Ack {
    attempt: String,
    state: String,
    capabilities: Option<Capabilities>,
    received_frames: Option<u64>,
}

impl Ack {
    fn check(&self, attempt: &str, expected: &str) -> Result<()> {
        if self.attempt != attempt || self.state != expected {
            return Err(format!(
                "The provider did not confirm the {expected} state for this job."
            ));
        }
        Ok(())
    }
}

struct Run<'a> {
    owner: &'a Converter,
    key: &'a str,
    version: &'a Version,
    service: &'a Service,
    api: Api,
    attempt: String,
    cancel: &'a AtomicBool,
}

impl Converter {
    pub(super) fn run_provider(
        &self,
        key: &str,
        path: &Path,
        info: &AudioInfo,
        version: &Version,
        service: &Service,
        cancel: &AtomicBool,
    ) -> Result<Outcome> {
        let progress = self.progress()?.ok_or("Conversion slot closed.")?;
        let seed = self.store()?.recover(version)?;
        let cursor = version
            .checkpoint
            .as_ref()
            .ok_or("Missing conversion cursor.")?;
        self.report("loading", seed.fraction, None);
        let input = info.inference_input(path).map_err(|e| e.to_string())?;
        if cancel.load(Ordering::Acquire) {
            return Ok(Outcome::Stopped);
        }
        let (api, entry) = service.connect()?;
        let rate = entry
            .sample_rate()
            .ok_or("Invalid local provider sample rate.")?;
        let input = input.with_output_rate(rate).map_err(|e| e.to_string())?;
        let frames = input.sample_count();
        let run = Run {
            owner: self,
            key,
            version,
            service,
            api,
            attempt: progress.attempt,
            cancel,
        };
        if cancel.load(Ordering::Acquire) {
            return Ok(Outcome::Stopped);
        }
        let resume = (!seed.point.is_empty()).then(|| {
            json!({
                "point": seed.point, "sequence": cursor.sequence,
                "fraction": seed.fraction, "throughUs": seed.through_us,
            })
        });
        let mut request = json!({
            "protocolVersion": 1, "attempt": run.attempt,
            "catalogId": service.catalog, "modelId": service.id, "revision": service.revision,
            "input": entry.input, "sampleCount": frames, "durationUs": info.duration_us,
            "instruments": version.instruments, "resume": resume,
        });
        // Avoid changing the v1 handshake for existing 16 kHz providers.
        // Upsampling cannot restore frequencies absent from the recording.
        if entry.input.as_deref() != Some(PCM) {
            request["sourceSampleRate"] = json!(info.rate);
        }
        let ready: Ack = run.api.post("jobs", &request)?;
        ready.check(&run.attempt, "ready")?;
        if ready.capabilities.as_ref() != Some(&service.caps) {
            return Err("Provider capabilities changed. No audio was sent. Refresh Models.".into());
        }

        let mut upload = Upload {
            run: &run,
            frames: 0,
            early: None,
        };
        let mut writer = BufWriter::with_capacity(256 * 1024, &mut upload);
        let sent = input.stream(&mut writer, cancel);
        // Wav::stream flushes on success. Never retry an unconfirmed write
        // implicitly on drop, especially if Stop won during the last chunk.
        let _ = writer.into_parts();
        if let Some(result) = upload.early {
            return result;
        }
        if cancel.load(Ordering::Acquire) {
            return run.stop();
        }
        sent.map_err(|e| e.to_string())?;
        if upload.frames != frames {
            return Err("Incomplete audio transfer.".into());
        }
        if let Some(outcome) = run.gate()? {
            return Ok(outcome);
        }
        run.command("start", "running")?;
        self.report("running", seed.fraction, None);
        run.receive(Feed {
            state: seed,
            count: version.notes,
            after: cursor.sequence,
            duration: info.duration_us,
        })
    }
}

impl Run<'_> {
    fn command(&self, action: &str, expected: &str) -> Result<()> {
        let reply: Ack = self
            .api
            .post(&format!("jobs/{}/{action}", self.attempt), &json!({}))?;
        reply.check(&self.attempt, expected)
    }

    fn stop(&self) -> Result<Outcome> {
        if !self.service.caps.cancel {
            return Err("This provider cannot cancel.".into());
        }
        self.command("cancel", "cancelled")?;
        Ok(Outcome::Stopped)
    }

    fn gate(&self) -> Result<Option<Outcome>> {
        let mut paused = false;
        let mut heartbeat = Instant::now();
        loop {
            if self.cancel.load(Ordering::Acquire) {
                return self.stop().map(Some);
            }
            let plan = self.owner.plan(false)?;
            if plan.reason.is_none() {
                if paused {
                    self.command("continue", "running")?;
                    self.owner.update_version(self.key, &self.version.id, |v| {
                        v.status = Status::Pending
                    })?;
                }
                return Ok(None);
            }
            // Reaffirm the paused lease while AMP is minimized. Providers
            // can expire jobs after a crash without losing long game pauses.
            if !paused || heartbeat.elapsed() >= Duration::from_secs(30) {
                self.command("pause", "paused")?;
                heartbeat = Instant::now();
            }
            if !paused {
                self.owner
                    .worker_event(self.key, &self.version.id, WorkerEvent::Paused, 0.)?;
                paused = true;
            }
            let park = lock(&self.owner.0.operation)?
                .as_ref()
                .is_some_and(|a| a.policy.park);
            if park {
                self.command("release", "released")?;
                return Ok(Some(Outcome::Parked));
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn receive(&self, mut feed: Feed) -> Result<Outcome> {
        let mut ignored = 0;
        loop {
            if let Some(outcome) = self.gate()? {
                return Ok(outcome);
            }
            let event = self.api.event(&format!(
                "jobs/{}/events?after={}",
                self.attempt, feed.after
            ))?;
            match feed.accept(event, &self.attempt, &self.service.caps)? {
                Step::Ignore => {
                    ignored += 1;
                    if ignored > 8 {
                        return Err("The provider repeatedly returned stale updates.".into());
                    }
                    thread::sleep(Duration::from_millis(80));
                }
                Step::Pending => thread::sleep(Duration::from_millis(100)),
                Step::Batch(event) => {
                    ignored = 0;
                    // A live-only provider may confirm playable notes without
                    // being able to restore inference after a restart.
                    if self.service.caps.progressive && !self.service.caps.resume {
                        if let WorkerEvent::Chunk {
                            fraction,
                            through_us,
                            ref tracks,
                            ..
                        } = event
                        {
                            self.owner.checkpoint(
                                self.key,
                                &self.version.id,
                                fraction,
                                through_us,
                                String::new(),
                                tracks,
                            )?;
                        }
                    }
                    self.owner
                        .worker_event(self.key, &self.version.id, event, 0.)?;
                }
                Step::Complete(result, tracks) => {
                    if self.service.caps.progressive {
                        self.owner.worker_event(
                            self.key,
                            &self.version.id,
                            WorkerEvent::Chunk {
                                fraction: 1.,
                                through_us: feed.duration,
                                resume_point: String::new(),
                                tracks,
                            },
                            0.,
                        )?;
                    }
                    return Ok(Outcome::Complete(result));
                }
            }
        }
    }
}

struct Upload<'a> {
    run: &'a Run<'a>,
    frames: u64,
    early: Option<Result<Outcome>>,
}

impl Write for Upload<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        match self.run.gate() {
            Ok(None) => {}
            other => {
                self.early = Some(other.map(Option::unwrap));
                return Err(io::Error::other("Audio transfer ended."));
            }
        }
        let path = format!("jobs/{}/audio?offset={}", self.run.attempt, self.frames);
        let ack: Ack = self.run.api.audio(&path, data).map_err(io::Error::other)?;
        ack.check(&self.run.attempt, "accepted")
            .map_err(io::Error::other)?;
        self.frames += data.len() as u64 / 4;
        if ack.received_frames != Some(self.frames) {
            return Err(io::Error::other(
                "The provider accepted an incorrect number of audio frames.",
            ));
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
