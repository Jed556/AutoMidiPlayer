//! One supervisor per reserved attempt. A cooperative worker shutdown can
//! release RAM without ending the run, changing version or starting a timer
//! owned by a different draft.
use super::*;
use amp_core::transcription::{audio::AudioInfo, ModelFile, Resume, Transcription, WorkerSession};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(super) struct Session<'a> {
    pub key: &'a str,
    pub path: &'a Path,
    pub info: &'a AudioInfo,
    pub worker: &'a Path,
    pub file: &'a ModelFile,
    pub cancel: &'a AtomicBool,
    pub hw: &'a Hardware,
}

pub(super) enum Outcome {
    Complete(Transcription),
    Parked,
    Stopped,
}

impl Converter {
    pub(super) fn update_version<T>(
        &self,
        key: &str,
        id: &str,
        update: impl FnOnce(&mut Version) -> T,
    ) -> Result<T> {
        let store = self.store()?;
        let mut draft = store.draft(key)?;
        let version = draft
            .versions
            .iter_mut()
            .find(|v| v.id == id)
            .ok_or("Conversion version is missing.")?;
        self.capture_elapsed(key, version)?;
        let result = update(version);
        store.save(&draft)?;
        Ok(result)
    }

    pub(super) fn finish_run(
        &self,
        key: &str,
        version: Version,
        outcome: Result<Outcome>,
    ) -> Result<()> {
        let stopped = matches!(outcome, Ok(Outcome::Stopped));
        self.persist_outcome(key, version, outcome)?;
        if stopped {
            // The initiating command must not announce a successful conversion.
            return Err("Conversion cancelled.".into());
        }
        Ok(())
    }

    pub(super) fn persist_outcome(
        &self,
        key: &str,
        version: Version,
        outcome: Result<Outcome>,
    ) -> Result<()> {
        self.finish_timing()?;
        let id = version.id.clone();
        let store = self.store()?;
        let mut draft = store.draft(key)?;
        let current = draft
            .versions
            .iter_mut()
            .find(|v| v.id == id)
            .ok_or("Conversion version is missing.")?;
        self.capture_elapsed(key, current)?;
        current.device = version.device;
        let mut cleanup = None;
        let result = match outcome {
            Ok(Outcome::Complete(transcription)) => {
                if let Some(score) = self.live_score(key, &id)? {
                    score.confirm(transcription.duration_us, &[])?;
                }
                store.save_result(&id, &transcription)?;
                cleanup = current.checkpoint.take();
                if let Some(job) = &mut current.remote {
                    job.sequence += 1;
                    job.stop = None;
                }
                current.finish(&transcription);
                Ok(())
            }
            Ok(Outcome::Parked) => {
                current.status = Status::Paused;
                Ok(())
            }
            Err(error) => {
                current.status = if current.checkpoint.as_ref().is_some_and(|c| c.can_resume) {
                    Status::Interrupted
                } else {
                    Status::Failed
                };
                current.error = Some(error.clone());
                Err(error)
            }
            Ok(Outcome::Stopped) => {
                current.status = Status::Stopped;
                if let Some(job) = &mut current.remote {
                    job.stop = None;
                }
                cleanup = current.checkpoint.take();
                current.tracks = 0;
                current.notes = 0;
                current.error = None;
                Ok(())
            }
        };
        let status = current.status.clone();
        store.save(&draft)?;
        match status {
            Status::Complete => log::info!(target: "transcription", "Transcription completed"),
            Status::Stopped => log::info!(target: "transcription", "Transcription stopped"),
            Status::Interrupted => log::warn!(target: "transcription", "Transcription interrupted"),
            Status::Failed => log::error!(target: "transcription", "Transcription failed"),
            _ => {}
        }
        if matches!(status, Status::Paused | Status::Stopped) {
            if let Some(active) = lock(&self.0.operation)?.as_ref() {
                active.confirmed.store(true, Ordering::Release);
            }
        }
        if let Some(cursor) = cleanup {
            store.forget_batches(&id, &cursor)?;
        }
        store.prune_unused()?;
        result
    }

    pub(super) fn run_until_done(
        &self,
        s: &Session<'_>,
        version: &mut Version,
        mut device: Device,
        finished: &mut Option<WorkerSession>,
    ) -> Result<Outcome> {
        let mut first = true;
        loop {
            let mut recorded_pause = false;
            let plan = loop {
                if s.cancel.load(Ordering::Acquire) {
                    return Ok(Outcome::Stopped);
                }
                let plan = self.plan(true)?;
                let (park, threads) = {
                    let slot = lock(&self.0.operation)?;
                    let active = slot.as_ref().ok_or("Conversion slot closed.")?;
                    (active.policy.park, active.cpu_threads)
                };
                if park {
                    return Ok(Outcome::Parked);
                }
                if plan.reason.is_none() {
                    version.processing.cpu_threads = threads;
                    version.threads = s.hw.resolve(&version.processing).2;
                    break plan;
                }
                if !recorded_pause {
                    self.update_version(s.key, &version.id, |v| v.status = Status::Paused)?;
                    recorded_pause = true;
                }
                thread::sleep(Duration::from_millis(50));
            };
            if !first {
                s.info.verify_source(s.path).map_err(|e| e.to_string())?;
            }
            first = false;
            let seed = self.update_version(s.key, &version.id, |v| {
                v.status = Status::Pending;
                v.processing.cpu_threads = version.processing.cpu_threads;
                v.threads = version.threads;
                v.device.clone_from(&version.device);
                v.clone()
            })?;
            let resume = self.store()?.recover(&seed)?;
            let mut job = Job::new(s.file, s.path);
            job.source = Some(s.info);
            job.instruments = &version.instruments;
            job.device = device;
            job.threads = NonZeroUsize::new(version.threads);
            job.resume = (!resume.point.is_empty()).then_some(&resume);
            job.set_gpu_duty(plan.duty).map_err(|e| e.to_string())?;
            if let Some(active) = lock(&self.0.operation)?.as_mut() {
                active.loaded = false;
                active.progress.device = Some(version.device.clone());
            }
            let mut worker = self.0.startup.checkout();
            let result = self.run_process(s, version, &job, &resume, &mut worker);
            if s.cancel.load(Ordering::Acquire) {
                return Ok(Outcome::Stopped);
            }
            match result {
                Ok(transcription) => {
                    *finished = Some(worker);
                    return Ok(Outcome::Complete(transcription));
                }
                Err(TranscriptionError::Cancelled) => continue,
                Err(TranscriptionError::Worker(error)) if matches!(device, Device::Index(_)) => {
                    self.0.startup.hardware.clear();
                    let mut slot = lock(&self.0.operation)?;
                    let active = slot.as_mut().ok_or("Conversion slot closed.")?;
                    if active.loaded {
                        return Err(error);
                    }
                    // Driver initialization failed before inference. Keep the
                    // same seed, revision and instrument selection on CPU.
                    active.policy.gpu = false;
                    device = Device::Cpu;
                    version.device = "CPU".into();
                }
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    fn run_process(
        &self,
        s: &Session<'_>,
        v: &Version,
        job: &Job<'_>,
        resume: &Resume,
        worker: &mut WorkerSession,
    ) -> std::result::Result<Transcription, TranscriptionError> {
        let shutdown = AtomicBool::new(false);
        thread::scope(|scope| {
            let task = scope.spawn(|| {
                let mut failure = None;
                let audio = self.0.startup.audio(s.key, s.info);
                let result =
                    worker.transcribe(s.worker, job, audio.as_deref(), &shutdown, |event| {
                        if failure.is_some() {
                            return;
                        }
                        if let Err(e) = self.worker_event(s.key, &v.id, event, resume.fraction) {
                            failure = Some(e);
                            shutdown.store(true, Ordering::Release);
                        }
                    });
                if let Some(error) = failure {
                    return Err(TranscriptionError::Protocol(error));
                }
                result
            });
            let mut next_check = Instant::now();
            while !task.is_finished() {
                if let Err(error) = self.observe_worker(job, &shutdown, &mut next_check) {
                    shutdown.store(true, Ordering::Release);
                    return Err(TranscriptionError::Protocol(error));
                }
                thread::sleep(Duration::from_millis(20));
            }
            task.join()
                .map_err(|_| TranscriptionError::Worker("Worker thread interrupted.".into()))?
        })
    }

    pub(super) fn worker_event(
        &self,
        key: &str,
        id: &str,
        event: WorkerEvent,
        initial: f32,
    ) -> Result<()> {
        match event {
            WorkerEvent::Verifying => self.report("verifying", initial, None),
            WorkerEvent::Loading => self.report("loading", initial, None),
            WorkerEvent::Loaded { gpu } => {
                if let Some(active) = lock(&self.0.operation)?.as_mut() {
                    active.policy.gpu = gpu;
                }
                self.report("running", initial, None);
            }
            WorkerEvent::Paused => {
                self.update_version(key, id, |v| v.status = Status::Paused)?;
                if let Some(active) = lock(&self.0.operation)?.as_mut() {
                    active.policy.acknowledged = Some(Instant::now());
                }
            }
            WorkerEvent::Chunk {
                fraction,
                through_us,
                resume_point,
                tracks,
            } => {
                // The final assembler flush has no restart token. Keep the
                // previous durable boundary until the whole result commits.
                if !resume_point.is_empty() {
                    self.checkpoint(key, id, fraction, through_us, resume_point, &tracks)?;
                }
                let mut slot = lock(&self.0.operation)?;
                let active = slot.as_mut().ok_or("Conversion slot closed.")?;
                active.policy.acknowledged = None;
                active.chunk(fraction, through_us, tracks)?;
            }
        }
        Ok(())
    }
}
