//! One-shot CLI and re-usable desktop jobs use the same PCM writer, event
//! validation and cancellation loop. Only a clean "done" may park a process.
use super::*;
use crate::transcription::audio::PreparedAudio;
use std::{
    process::{Child, ChildStdin, ChildStdout},
    sync::Arc,
    thread::JoinHandle,
};

enum Input<'a> {
    Stream(Wav<Box<dyn Read + Send>>),
    Prepared(&'a [u8], u64),
}

impl<'a> Input<'a> {
    fn open(job: &Job<'_>, prepared: Option<&'a PreparedAudio>) -> Result<Self> {
        if job.instruments.len() > u8::MAX as usize
            || job.instruments.iter().any(|s| {
                s.is_empty()
                    || s.len() > 64
                    || !s.bytes().all(|v| v == b'_' || v.is_ascii_lowercase())
            })
        {
            return Err(TranscriptionError::Options("invalid instrument name"));
        }
        if let Some(info) = job.source {
            if let Some(audio) = prepared.filter(|a| a.matches(info)) {
                info.validate_link(job.audio)?;
                return Ok(Self::Prepared(audio.as_bytes(), info.duration_us));
            }
            return Ok(Self::Stream(info.inference_input(job.audio)?));
        }
        Ok(Self::Stream(
            Wav::open(BufReader::new(File::open(job.audio)?))?.boxed(),
        ))
    }

    fn duration_us(&self) -> u64 {
        match self {
            Self::Stream(wav) => wav.duration_us(),
            Self::Prepared(_, us) => *us,
        }
    }

    fn send(self, mut pipe: ChildStdin, cancel: &AtomicBool) -> io::Result<(ChildStdin, Waveform)> {
        let waveform = match self {
            Self::Stream(wav) => {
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
    Process::spawn(worker, job, false)?.exchange(input, job, cancel, notify)
}

/// A single local engine that can be re-used across completed jobs. The
/// desktop owns its idle deadline. Dropping it releases all native resources.
pub struct WorkerSession {
    verifier: Arc<ModelVerifier>,
    idle: Option<(SessionKey, Process)>,
    reused: bool,
}

#[derive(PartialEq, Eq)]
struct SessionKey {
    path: PathBuf,
    worker: Option<FileStamp>,
    model: ModelFile,
    device: Device,
}

impl WorkerSession {
    pub fn new(verifier: Arc<ModelVerifier>) -> Self {
        Self {
            verifier,
            idle: None,
            reused: false,
        }
    }

    pub fn reused(&self) -> bool {
        self.reused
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
        self.idle.as_mut().is_some_and(|(_, p)| {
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
        let key = SessionKey {
            path: worker.to_owned(),
            worker: FileStamp::read(worker),
            model: job.model.clone(),
            device: job.device,
        };
        let mut idle = self.idle.take().and_then(|(old, mut p)| {
            (key.worker.is_some() && old == key && p.running()).then_some(p)
        });
        notify(Progress::Verifying);
        self.verifier.verify(job.model, cancel)?;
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
                    Process::spawn(worker, job, true)?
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
    initial: (u8, usize),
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
    }
}

impl Process {
    fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn spawn(worker: &Path, job: &Job<'_>, framed: bool) -> Result<Self> {
        let device = match job.device {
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
        let initial = job.control();
        if framed {
            command
                .arg("--session-v1")
                .arg(job.model.path())
                .arg(device);
        } else {
            command
                .arg(job.model.path())
                .arg(job.thread_count().to_string())
                .arg(device)
                .arg(initial.0.to_string())
                .args(job.resume.map(|_| "--resume"))
                .args(job.instruments);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| TranscriptionError::Start(worker.to_owned(), e))?;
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
            framed,
            initial,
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
        thread::scope(|scope| {
            let events =
                scope.spawn(move || read_result(stdout, duration, job.resume, notify, framed));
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
