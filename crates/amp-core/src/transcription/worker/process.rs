//! One-shot CLI and re-usable desktop jobs use the same PCM writer, event
//! validation and cancellation loop. Only an acknowledged preload or a
//! clean "done" may park a process.
use super::*;
use crate::transcription::audio::PreparedAudio;
use std::{
    process::{Child, ChildStdin, ChildStdout},
    sync::{mpsc, Arc},
    thread::JoinHandle,
};

enum Input<'a> {
    Stream {
        wav: Wav<Box<dyn Read + Send>>,
        source_rate: Option<u32>,
    },
    Prepared(&'a [u8], u64),
}

impl<'a> Input<'a> {
    fn open(job: &Job<'_>, prepared: Option<&'a PreparedAudio>) -> Result<Self> {
        if !crate::transcription::catalog::valid_targets(job.instruments) {
            return Err(TranscriptionError::Options("invalid instrument name"));
        }
        let rate = job.model.output_rate();
        let standard = u64::from(rate) == MODEL_RATE;
        let wav = if let Some(info) = job.source {
            if let Some(audio) = prepared.filter(|a| standard && a.matches(info)) {
                info.validate_link(job.audio)?;
                return Ok(Self::Prepared(audio.as_bytes(), info.duration_us));
            }
            info.inference_input(job.audio)?
        } else {
            Wav::open(BufReader::new(File::open(job.audio)?))?.boxed()
        };
        Ok(Self::Stream {
            source_rate: (!standard).then(|| wav.source_rate()),
            wav: wav.with_output_rate(rate)?,
        })
    }

    fn duration_us(&self) -> u64 {
        match self {
            Self::Stream { wav, .. } => wav.duration_us(),
            Self::Prepared(_, us) => *us,
        }
    }

    fn send<W: Write>(self, mut pipe: W, cancel: &AtomicBool) -> io::Result<(W, Waveform)> {
        let waveform = match self {
            Self::Stream { wav, source_rate } => {
                // Only alternate-rate workers expect this field. Keep the
                // original 16 kHz count and PCM framing byte-for-byte.
                if let Some(rate) = source_rate {
                    pipe.write_all(&rate.to_le_bytes())?;
                }
                pipe.write_all(&wav.sample_count().to_le_bytes())?;
                wav.stream(&mut pipe, cancel)?
            }
            Self::Prepared(pcm, _) => {
                pipe.write_all(&((pcm.len() / 4) as u64).to_le_bytes())?;
                for chunk in pcm.chunks(256 * 1024) {
                    if cancel.load(Ordering::Acquire) {
                        return Err(io::ErrorKind::Interrupted.into());
                    }
                    pipe.write_all(chunk)?;
                }
                // The desktop already has display peaks from import.
                Waveform::default()
            }
        };
        Ok((pipe, waveform))
    }
}

pub(super) fn run_once(
    worker: &Path,
    job: &Job<'_>,
    cancel: &AtomicBool,
    notify: &mut (impl FnMut(Progress) + Send),
) -> Result<(Transcription, Waveform)> {
    let input = Input::open(job, None)?;
    notify(Progress::Verifying);
    job.model.verify(cancel)?;
    notify(Progress::Loading);
    Process::spawn(worker, job.model, job.device, Some(job))?.exchange(input, job, cancel, notify)
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod input_tests;

/// A single local engine that can be re-used across completed jobs. The
/// desktop owns its idle deadline. Dropping it releases all native resources.
pub struct WorkerSession {
    verifier: Arc<ModelVerifier>,
    idle: Option<(SessionKey, Process)>,
    pending: Option<Preload>,
    reused: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct SessionKey {
    path: PathBuf,
    worker: Option<FileStamp>,
    model: ModelFile,
    device: Device,
}

impl SessionKey {
    fn new(path: &Path, model: &ModelFile, device: Device) -> Self {
        Self {
            path: path.to_owned(),
            worker: FileStamp::read(path),
            model: model.clone(),
            device,
        }
    }
}

struct Preload {
    key: SessionKey,
    cancel: Arc<AtomicBool>,
    ready: mpsc::Receiver<Process>,
}

impl Drop for Preload {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl WorkerSession {
    pub fn new(verifier: Arc<ModelVerifier>) -> Self {
        Self {
            verifier,
            idle: None,
            pending: None,
            reused: false,
        }
    }

    pub fn reused(&self) -> bool {
        self.reused
    }

    /// A saved version may use another device or an older installation
    /// even when the picker shows the same model name.
    pub fn matches(&self, worker: &Path, model: &ModelFile, device: Device) -> bool {
        let key = SessionKey::new(worker, model, device);
        key.worker.is_some()
            && (self.pending.as_ref().is_some_and(|p| p.key == key)
                || self.idle.as_ref().is_some_and(|(old, _)| *old == key))
    }

    /// Prepare only verified local weights. A caller can immediately hand
    /// this session to transcribe, or drop it to cancel the speculative work.
    pub fn preload(
        verifier: Arc<ModelVerifier>,
        worker: &Path,
        model: ModelFile,
        device: Device,
    ) -> Result<Self> {
        Self::preload_with_guard(verifier, worker, model, device, ())
    }

    /// Keep the caller's verified executable handle alive across background
    /// weight verification and process creation, even if the hint is cancelled.
    pub fn preload_with_guard(
        verifier: Arc<ModelVerifier>,
        worker: &Path,
        model: ModelFile,
        device: Device,
        guard: impl Send + 'static,
    ) -> Result<Self> {
        let mut session = Self::new(verifier.clone());
        let key = SessionKey::new(worker, &model, device);
        let path = key.path.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (send, ready) = mpsc::channel();
        thread::Builder::new()
            .name("model-preload".into())
            .spawn(move || {
                let _guard = guard;
                // A failed hint just closes the channel. Only a user request
                // reports errors, using the normal verification and retry path.
                if verifier.verify(&model, &stop).is_err() || stop.load(Ordering::Acquire) {
                    return;
                }
                if let Ok(mut process) = Process::spawn(&path, &model, device, None) {
                    if process.preload(&stop).is_ok() {
                        mark_loaded(&mut process.loaded);
                        let _ = send.send(process);
                    }
                }
            })?;
        session.pending = Some(Preload { key, cancel, ready });
        Ok(session)
    }

    /// An idle check must never write a control byte while loading.
    pub fn preloading(&mut self) -> bool {
        if let Some(load) = &self.pending {
            match load.ready.try_recv() {
                Ok(process) => self.idle = Some((load.key.clone(), process)),
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
            self.pending = None;
        }
        false
    }

    #[cfg(test)]
    pub(super) fn simulate_exit(&mut self) {
        let child = &mut self.idle.as_mut().unwrap().1.child;
        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// The Vulkan allocator can observe its own device's memory budget.
    /// Check only between jobs. A worker may exit cleanly at this point.
    pub fn check_idle(&mut self) -> bool {
        self.preloading()
            || self.idle.as_mut().is_some_and(|(_, p)| {
                p.running()
                    && p.stdin
                        .as_mut()
                        .is_some_and(|pipe| pipe.write_all(&[254]).is_ok())
            })
    }

    pub fn transcribe(
        &mut self,
        worker: &Path,
        job: &Job<'_>,
        prepared: Option<&PreparedAudio>,
        cancel: &AtomicBool,
        mut notify: impl FnMut(Progress) + Send,
    ) -> Result<Transcription> {
        let _slot = claim_worker()?;
        let key = SessionKey::new(worker, job.model, job.device);
        if self
            .pending
            .as_ref()
            .is_some_and(|p| key.worker.is_none() || p.key != key)
        {
            self.pending = None;
        }
        notify(Progress::Verifying);
        self.verifier.verify(job.model, cancel)?;
        if self.preloading() {
            notify(Progress::Loading);
            while self.preloading() {
                if cancel.load(Ordering::Acquire) {
                    self.pending = None;
                    return Err(TranscriptionError::Cancelled);
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
        let mut idle = self.idle.take().and_then(|(old, mut p)| {
            (key.worker.is_some() && old == key && p.running()).then_some(p)
        });
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(TranscriptionError::Cancelled);
            }
            let input = Input::open(job, prepared)?;
            self.reused = idle.is_some();
            let mut process = match idle.take() {
                Some(proc) => proc,
                None => {
                    notify(Progress::Loading);
                    Process::spawn(worker, job.model, job.device, None)?
                }
            };
            let mut started = false;
            let result = process.exchange(input, job, cancel, &mut |event| {
                started |= matches!(event, Progress::Loaded { .. });
                notify(event);
            });
            match result {
                Ok((transcription, _)) => {
                    self.idle = Some((key, process));
                    return Ok(transcription);
                }
                // A pressure check may have retired the process just as we
                // took it back. Only retry once and never replay a note.
                Err(TranscriptionError::Worker(_)) if self.reused && !started => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

struct Process {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
    diagnostics: Option<JoinHandle<String>>,
    framed: bool,
    loaded: bool,
    initial: (u8, usize),
}

// A preloaded worker acknowledges each new recording, even when it still
// has the same weights. Log residency once for the lifetime of this process.
fn mark_loaded(loaded: &mut bool) {
    if !*loaded {
        *loaded = true;
        log::info!(target: "transcription", "Model loaded");
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        drop(self.stdin.take());
        if self.running() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        if let Some(diagnostics) = self.diagnostics.take() {
            let _ = diagnostics.join();
        }
        if self.loaded {
            log::info!(target: "transcription", "Model unloaded");
        }
    }
}

impl Process {
    fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn spawn(
        worker: &Path,
        model: &ModelFile,
        device: Device,
        standalone: Option<&Job<'_>>,
    ) -> Result<Self> {
        let device = match device {
            Device::Cpu => "cpu".to_owned(),
            Device::Auto => "auto".to_owned(),
            Device::Index(i) => i.to_string(),
        };
        let mut command = Command::new(worker);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let initial = standalone.map_or((100, 0), Job::control);
        if let Some(job) = standalone {
            command
                .arg(model.path())
                .arg(job.thread_count().to_string())
                .arg(device)
                .arg(initial.0.to_string())
                .args(job.resume.map(|_| "--resume"))
                .args(job.instruments);
        } else {
            command.arg("--session-v1").arg(model.path()).arg(device);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| TranscriptionError::Start(worker.to_owned(), e))?;
        if standalone.is_none() {
            log::info!(target: "transcription", "Loading model");
        }
        let mut stderr = child.stderr.take().unwrap();
        let diagnostics = thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stderr.by_ref().take(8192).read_to_end(&mut bytes);
            let _ = io::copy(&mut stderr, &mut io::sink());
            String::from_utf8_lossy(&bytes).trim().to_string()
        });
        Ok(Self {
            stdin: child.stdin.take(),
            stdout: child.stdout.take().unwrap(),
            diagnostics: Some(diagnostics),
            child,
            framed: standalone.is_none(),
            loaded: false,
            initial,
        })
    }

    fn preload(&mut self, cancel: &AtomicBool) -> Result<()> {
        self.stdin.as_mut().unwrap().write_all(&[253])?;
        let deadline = Instant::now() + Duration::from_secs(60);
        thread::scope(|scope| {
            let ack = scope.spawn(|| {
                let mut byte = [0];
                self.stdout.read_exact(&mut byte)?;
                if byte != *b"P" {
                    return Err(protocol("invalid preload acknowledgement"));
                }
                Ok(())
            });
            while !ack.is_finished() {
                if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
                    drop(self.stdin.take());
                    let _ = self.child.kill();
                    return Err(TranscriptionError::Cancelled);
                }
                thread::sleep(Duration::from_millis(10));
            }
            ack.join()
                .map_err(|_| protocol("preload reader interrupted"))?
        })
    }

    fn exchange(
        &mut self,
        input: Input<'_>,
        job: &Job<'_>,
        cancel: &AtomicBool,
        notify: &mut (impl FnMut(Progress) + Send),
    ) -> Result<(Transcription, Waveform)> {
        let duration = input.duration_us();
        let resume = job.resume.map(Resume::bytes).transpose()?;
        let framed = self.framed;
        let mut last_control = if framed { job.control() } else { self.initial };
        let mut header = Vec::new();
        if framed {
            // Begin job, threads, duty, length-prefixed ASCII targets.
            header.push(255);
            header.extend_from_slice(&(job.thread_count() as u16).to_le_bytes());
            header.extend_from_slice(&[last_control.0, job.instruments.len() as u8]);
            for name in job.instruments {
                header.push(name.len() as u8);
                header.extend_from_slice(name.as_bytes());
            }
        }
        if framed || resume.is_some() {
            let bytes = resume.as_deref().unwrap_or(&[]);
            header.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            header.extend_from_slice(bytes);
        }
        let mut pipe = self
            .stdin
            .take()
            .ok_or_else(|| protocol("worker input closed"))?;
        let child = &mut self.child;
        let stdout = &mut self.stdout;
        let loaded = &mut self.loaded;
        thread::scope(|scope| {
            let events = scope.spawn(move || {
                let mut forward = |event| {
                    if framed && matches!(event, Progress::Loaded { .. }) {
                        mark_loaded(loaded);
                    }
                    notify(event);
                };
                read_result(stdout, duration, job.resume, &mut forward, framed)
            });
            let input = scope.spawn(move || {
                pipe.write_all(&header)?;
                input.send(pipe, cancel)
            });
            let mut waveform = None;
            let mut input_error = None;
            let mut input = Some(input);
            let mut cancelling = None;
            let mut result = None;
            let mut events = Some(events);
            let status = loop {
                let status = match child.try_wait() {
                    Ok(status) => status,
                    Err(e) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(e.into());
                    }
                };
                if input
                    .as_ref()
                    .is_some_and(|i| i.is_finished() || status.is_some())
                {
                    match input.take().unwrap().join().expect("PCM writer panicked") {
                        Ok((pipe, peaks)) => {
                            self.stdin = Some(pipe);
                            waveform = Some(peaks);
                        }
                        Err(e) => input_error = Some(e),
                    }
                }
                if events
                    .as_ref()
                    .is_some_and(|e| e.is_finished() || status.is_some())
                {
                    result = Some(
                        events
                            .take()
                            .unwrap()
                            .join()
                            .expect("event reader panicked"),
                    );
                }
                if let Some(status) = status {
                    break Some(status);
                }
                if cancel.load(Ordering::Acquire)
                    || input_error.is_some()
                    || result.as_ref().is_some_and(Result::is_err)
                {
                    // Closing the pipe cancels cooperatively, including while
                    // loading. Bound a blocked PCM send or faulty worker.
                    drop(self.stdin.take());
                    if cancelling.get_or_insert_with(Instant::now).elapsed()
                        > Duration::from_secs(2)
                    {
                        let _ = child.kill();
                    }
                } else if framed && result.is_some() && waveform.is_some() {
                    break None;
                } else if let Some(pipe) = self.stdin.as_mut() {
                    let control = job.control();
                    if control != last_control {
                        if let Err(e) = pipe.write_all(&[control.0]) {
                            input_error = Some(e);
                        }
                        last_control = control;
                    }
                }
                thread::sleep(Duration::from_millis(10));
            };
            if cancel.load(Ordering::Acquire) {
                return Err(TranscriptionError::Cancelled);
            }
            if let Some(e) = input_error {
                if e.kind() != io::ErrorKind::BrokenPipe {
                    return Err(e.into());
                }
            }
            if let Some(status) = status {
                if !status.success() || framed {
                    let diagnostic = self.diagnostics.take().unwrap().join().unwrap_or_default();
                    return Err(TranscriptionError::Worker(format!(
                        "{status}: {diagnostic}"
                    )));
                }
            }
            Ok((
                result.ok_or_else(|| protocol("missing result"))??,
                waveform.ok_or_else(|| protocol("worker exited before PCM was sent"))?,
            ))
        })
    }
}
