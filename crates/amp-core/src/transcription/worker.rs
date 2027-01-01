use super::{
    audio::AudioInfo,
    wav::{Wav, Waveform, MODEL_RATE},
    Note, Track, Transcription,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
        Mutex, TryLockError,
    },
    thread,
    time::{Duration, Instant},
};
use thiserror::Error;

mod process;
#[cfg(test)]
mod tests;
mod verification;
pub use process::WorkerSession;
pub use verification::{FileStamp, ModelVerifier};

#[derive(Debug, Error)]
pub enum TranscriptionError {
    #[error("another local conversion is already running")]
    Busy,
    #[error("invalid or unsupported model manifest: {0}")]
    Manifest(String),
    #[error("model catalog missing at {0}. Install manifest.json or use --catalog PATH")]
    MissingCatalog(PathBuf),
    #[error("model weights are not installed at {0}. See the selected catalog entry for the file and license")]
    MissingWeights(PathBuf),
    #[error("invalid transcription options: {0}")]
    Options(&'static str),
    #[error("model size or SHA-256 mismatch: {0}")]
    Integrity(PathBuf),
    #[error("could not start the transcription worker at {0}: {1}")]
    Start(PathBuf, io::Error),
    #[error("worker failed: {0}")]
    Worker(String),
    #[error("invalid worker output: {0}")]
    Protocol(String),
    #[error("conversion cancelled")]
    Cancelled,
    #[error(transparent)]
    Io(#[from] io::Error),
}

type Result<T> = std::result::Result<T, TranscriptionError>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelFile {
    pub id: String,
    pub revision: String,
    engine: String,
    output_rate: u32,
    path: PathBuf,
    bytes: u64,
    sha256: String,
}

impl ModelFile {
    pub fn engine(&self) -> &str {
        &self.engine
    }

    pub fn output_rate(&self) -> u32 {
        self.output_rate
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The standalone CLI uses only the bundled MuScriptor worker.
    pub fn installed(manifest: &Path, id: Option<&str>) -> Result<Self> {
        let catalog = super::catalog::Catalog::open(manifest).map_err(|e| match e {
            TranscriptionError::Io(ref cause) if cause.kind() == io::ErrorKind::NotFound => {
                TranscriptionError::MissingCatalog(manifest.to_path_buf())
            }
            other => other,
        })?;
        let id = id.unwrap_or(&catalog.default_model);
        let model = catalog
            .models
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| TranscriptionError::Manifest(format!("unknown model {id}")))?;
        if model.engine != "muscriptor.cpp" {
            return Err(TranscriptionError::Manifest(format!(
                "the standalone CLI does not support the {} engine",
                model.engine
            )));
        }
        let path = manifest.with_file_name(&model.file_name);
        Self::at_path(&model, path)
    }

    /// A revision may live in a separate managed directory. Its size and
    /// expected digest stay pinned to this exact catalog entry.
    pub fn at_path(model: &super::catalog::Model, path: PathBuf) -> Result<Self> {
        Ok(Self {
            id: model.id.clone(),
            revision: model.revision.clone(),
            engine: model.engine.clone(),
            output_rate: model.sample_rate().ok_or(TranscriptionError::Options(
                "unsupported worker sample rate",
            ))?,
            path,
            bytes: model.bytes,
            sha256: model.sha256.clone(),
        })
    }

    /// A locally linked MuScriptor checkpoint has no download URL. It still
    /// has to pass the same digest and length checks as a managed file.
    pub fn linked(path: PathBuf, id: String, revision: String, bytes: u64, sha256: String) -> Self {
        Self {
            path,
            id,
            revision,
            engine: "muscriptor.cpp".into(),
            output_rate: MODEL_RATE as u32,
            bytes,
            sha256,
        }
    }

    pub fn verify(&self, cancel: &AtomicBool) -> Result<()> {
        self.verify_file(&mut self.open()?, cancel)
    }

    fn open(&self) -> Result<File> {
        let file = File::open(&self.path).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => TranscriptionError::MissingWeights(self.path.clone()),
            _ => e.into(),
        })?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() != self.bytes {
            return Err(TranscriptionError::Integrity(self.path.clone()));
        }
        Ok(file)
    }

    fn verify_file(&self, file: &mut File, cancel: &AtomicBool) -> Result<()> {
        let mut hasher = Sha256::new();
        let mut buffer = vec![0; 256 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(TranscriptionError::Cancelled);
            }
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }
        let digest = hasher
            .finalize()
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect::<String>();
        if !self.sha256.eq_ignore_ascii_case(&digest) {
            return Err(TranscriptionError::Integrity(self.path.clone()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Cpu,
    Auto,
    Index(u16),
}

/// A complete engine boundary. The engine only emits the suffix on resume.
#[derive(Clone, Debug, Default)]
pub struct Resume {
    pub point: String,
    pub tracks: Vec<Track>,
    pub fraction: f32,
    pub through_us: u64,
}

impl Resume {
    pub fn bytes(&self) -> Result<Vec<u8>> {
        if self.point.is_empty()
            || self.point.len() > 16 * 1024 * 1024
            || !self.point.len().is_multiple_of(2)
            || !self.point.is_ascii()
        {
            return Err(protocol("invalid resume point size"));
        }
        (0..self.point.len())
            .step_by(2)
            .map(|i| {
                u8::from_str_radix(&self.point[i..i + 2], 16)
                    .map_err(|_| protocol("invalid resume point"))
            })
            .collect()
    }
}

pub struct Job<'a> {
    pub resume: Option<&'a Resume>,
    pub model: &'a ModelFile,
    pub audio: &'a Path,
    pub source: Option<&'a AudioInfo>,
    pub instruments: &'a [String],
    pub threads: Option<NonZeroUsize>,
    pub device: Device,
    gpu_duty_percent: AtomicU8,
    // Odd generations are paused. A quick resume and re-pause between
    // pipe polls must still send a new pause and receive a new acknowledgment.
    pause_generation: AtomicUsize,
}

impl<'a> Job<'a> {
    pub fn new(model: &'a ModelFile, audio: &'a Path) -> Self {
        Self {
            model,
            audio,
            resume: None,
            source: None,
            instruments: &[],
            threads: None,
            device: Device::Auto,
            gpu_duty_percent: AtomicU8::new(100),
            pause_generation: AtomicUsize::new(0),
        }
    }

    /// Change the live GPU time target. A value of 100 ends a pacing wait.
    /// CPU work ignores the target. No system-wide GPU settings are changed.
    pub fn set_gpu_duty(&self, percent: u8) -> Result<()> {
        if !(1..=100).contains(&percent) {
            return Err(TranscriptionError::Options("GPU duty must be 1..100"));
        }
        self.gpu_duty_percent.store(percent, Ordering::Relaxed);
        Ok(())
    }

    /// Interrupt the current chunk and keep the worker at its last completed update.
    pub fn set_paused(&self, paused: bool) {
        let mut current = self.pause_generation.load(Ordering::Relaxed);
        while (current & 1 != 0) != paused {
            match self.pause_generation.compare_exchange_weak(
                current,
                current.wrapping_add(1),
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return,
                Err(updated) => current = updated,
            }
        }
    }

    fn control(&self) -> (u8, usize) {
        let generation = self.pause_generation.load(Ordering::Relaxed);
        let duty = if generation & 1 != 0 {
            0
        } else {
            self.gpu_duty_percent.load(Ordering::Relaxed)
        };
        (duty, generation)
    }

    pub fn thread_count(&self) -> usize {
        let available = thread::available_parallelism()
            .map(NonZeroUsize::get)
            .unwrap_or(1);
        self.threads
            .map(NonZeroUsize::get)
            .unwrap_or(available / 2)
            .clamp(1, available)
    }
}

/// Each instrument keeps its first-seen slot for the entire run, even when a
/// lower numbered program appears later. Notes are sent once, on confirmation.
#[derive(Debug, Clone, serde::Serialize, Deserialize)]
pub struct TrackDelta {
    pub index: usize,
    #[serde(flatten)]
    pub track: Track,
}

#[derive(Debug)]
pub enum Progress {
    Verifying,
    Loading,
    Loaded {
        gpu: bool,
    },
    Paused,
    Chunk {
        resume_point: String,
        fraction: f32,
        through_us: u64,
        tracks: Vec<TrackDelta>,
    },
}

pub fn installed_worker() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?
        .with_file_name(format!("amp-muscriptor{}", std::env::consts::EXE_SUFFIX)))
}

#[derive(Deserialize)]
#[serde(
    tag = "event",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Message {
    Paused,
    Loaded {
        gpu: bool,
    },
    Note {
        track: Option<u8>,
        program: u8,
        label: String,
        pitch: u8,
        velocity: Option<u8>,
        start_us: u64,
        end_us: u64,
    },
    Progress {
        #[serde(default)]
        resume_point: String,
        fraction: f32,
        through_us: u64,
    },
    Done {
        count: usize,
    },
}

fn protocol(message: &str) -> TranscriptionError {
    TranscriptionError::Protocol(message.into())
}

#[cfg(test)]
fn read_events(
    input: impl Read,
    duration_us: u64,
    resume: Option<&Resume>,
    notify: &mut impl FnMut(Progress),
) -> Result<Transcription> {
    read_result(input, duration_us, resume, notify, false)
}

fn read_result(
    input: impl Read,
    duration_us: u64,
    resume: Option<&Resume>,
    notify: &mut impl FnMut(Progress),
    framed: bool,
) -> Result<Transcription> {
    let mut input = BufReader::new(input);
    let mut tracks = resume.map(|seed| seed.tracks.clone()).unwrap_or_default();
    let mut slots = BTreeMap::new();
    let mut indexed = None;
    for (index, track) in tracks.iter().enumerate() {
        if slots.insert(track.program.unwrap_or(128), index).is_some() {
            // Two tracks with the same program can only be addressed by
            // explicit index, never by the original program-based protocol.
            indexed = Some(true);
        }
    }
    let mut pending = BTreeMap::<usize, usize>::new();
    let mut loaded = false;
    let mut count = 0usize;
    let mut complete = false;
    let mut progress = resume.map_or(0., |seed| seed.fraction);
    let mut finalized = resume.map_or(0, |seed| seed.through_us);
    let mut line = String::new();
    loop {
        line.clear();
        if input
            .by_ref()
            .take(16 * 1024 * 1024 + 4096)
            .read_line(&mut line)?
            == 0
        {
            break;
        }
        if !line.ends_with('\n') || complete {
            return Err(protocol("unexpected or incomplete message"));
        }
        let msg: Message = serde_json::from_str(&line).map_err(|e| protocol(&e.to_string()))?;
        match msg {
            Message::Loaded { gpu } if !loaded => {
                loaded = true;
                notify(Progress::Loaded { gpu });
            }
            Message::Paused if loaded && pending.is_empty() => notify(Progress::Paused),
            Message::Note {
                track,
                program,
                label,
                pitch,
                velocity,
                start_us,
                end_us,
            } if loaded
                && program <= 128
                && pitch < 128
                && velocity.is_none_or(|v| (1..=127).contains(&v))
                && start_us < end_us
                && !label.trim().is_empty()
                && label.chars().count() <= 200
                && !label.chars().any(char::is_control)
                && end_us <= duration_us + 5_000_000 =>
            {
                let explicit = track.is_some();
                if indexed
                    .replace(explicit)
                    .is_some_and(|prior| prior != explicit)
                {
                    return Err(protocol("worker changed track addressing"));
                }
                let index = match track {
                    Some(n) => usize::from(n),
                    None => *slots.entry(program).or_insert(tracks.len()),
                };
                let program = (program != 128).then_some(program);
                if index > tracks.len() || (explicit && start_us >= duration_us) {
                    return Err(protocol("invalid worker track index or note start"));
                }
                if index == tracks.len() {
                    let name = if explicit {
                        label
                    } else {
                        label
                            .split('_')
                            .map(|part| {
                                let mut s = part.to_owned();
                                if let Some(c) = s.get_mut(..1) {
                                    c.make_ascii_uppercase();
                                }
                                s
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    tracks.push(Track {
                        name,
                        program,
                        notes: Vec::new(),
                    });
                } else if explicit
                    && (tracks[index].program != program || tracks[index].name != label)
                {
                    return Err(protocol("worker changed track name or program"));
                }
                let track = &mut tracks[index];
                pending.entry(index).or_insert(track.notes.len());
                track.notes.push(Note {
                    start_us,
                    // The resampled frame count can extend very slightly
                    // beyond the source. Preserve legacy MuScriptor timing.
                    end_us: if explicit {
                        end_us.min(duration_us)
                    } else {
                        end_us
                    },
                    pitch,
                    velocity,
                });
                count += 1;
            }
            Message::Progress {
                resume_point,
                fraction,
                through_us,
            } if loaded && (progress..=1.).contains(&fraction) && through_us >= finalized => {
                progress = fraction;
                finalized = through_us;
                // The last two callbacks can both be at 100%. The second
                // flushes late notes, including notes that began much earlier.
                let changes = std::mem::take(&mut pending)
                    .into_iter()
                    .map(|(index, first)| {
                        let part = &tracks[index];
                        TrackDelta {
                            index,
                            track: Track {
                                name: part.name.clone(),
                                program: part.program,
                                notes: part.notes[first..].to_vec(),
                            },
                        }
                    })
                    .collect();
                notify(Progress::Chunk {
                    resume_point,
                    fraction,
                    through_us: through_us.min(duration_us),
                    tracks: changes,
                });
            }
            Message::Done { count: actual }
                if loaded && progress == 1. && actual == count && pending.is_empty() =>
            {
                complete = true;
                if framed {
                    break;
                }
            }
            _ => {
                return Err(protocol(
                    "out-of-order event, invalid note or wrong note count",
                ))
            }
        }
    }
    if !complete {
        return Err(protocol("missing completion message"));
    }
    Ok(Transcription {
        duration_us,
        tracks,
    })
}

// A paused job still owns its model and the inference budget. Reject a
// duplicate request immediately so the caller can leave its draft queued.
static LOCAL_WORKER: Mutex<()> = Mutex::new(());

/// Blocking entry point for the desktop job manager or standalone CLI.
/// The helper receives no audio paths or provider-controlled commands.
pub fn transcribe(
    job: &Job<'_>,
    cancel: &AtomicBool,
    notify: impl FnMut(Progress) + Send,
) -> Result<(Transcription, Waveform)> {
    if job.model.engine() != "muscriptor.cpp" || u64::from(job.model.output_rate()) != MODEL_RATE {
        return Err(TranscriptionError::Options(
            "the bundled worker requires a 16 kHz MuScriptor model",
        ));
    }
    transcribe_with_worker(&installed_worker()?, job, cancel, notify)
}

/// Use the trusted staged binary during development. The path is supplied by
/// the native application, never by a model catalog or an IPC request.
pub fn transcribe_with_worker(
    worker: &Path,
    job: &Job<'_>,
    cancel: &AtomicBool,
    mut notify: impl FnMut(Progress) + Send,
) -> Result<(Transcription, Waveform)> {
    let _slot = claim_worker()?;
    run(worker, job, cancel, &mut notify)
}

fn claim_worker() -> Result<std::sync::MutexGuard<'static, ()>> {
    Ok(match LOCAL_WORKER.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::WouldBlock) => return Err(TranscriptionError::Busy),
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
    })
}

fn run(
    worker: &Path,
    job: &Job<'_>,
    cancel: &AtomicBool,
    notify: &mut (impl FnMut(Progress) + Send),
) -> Result<(Transcription, Waveform)> {
    process::run_once(worker, job, cancel, notify)
}
