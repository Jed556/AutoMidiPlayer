use super::Result;
use amp_core::transcription::{installed_worker, Device, FileStamp};
use serde::{Deserialize, Serialize};
use std::{
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

pub fn worker() -> Result<PathBuf> {
    // Exercise an extracted installer or ZIP in the opt-in desktop tests.
    // Shipping builds only ever launch the fixed sibling of the running app.
    #[cfg(test)]
    if let Some(root) = std::env::var_os("AMP_PACKAGED_CONVERTER_DIR") {
        let worker =
            PathBuf::from(root).join(format!("amp-muscriptor{}", std::env::consts::EXE_SUFFIX));
        if !worker.is_absolute() || !worker.is_file() {
            return Err(
                "Set AMP_PACKAGED_CONVERTER_DIR to the absolute extracted application directory."
                    .into(),
            );
        }
        return Ok(worker);
    }
    let path = installed_worker().map_err(|e| e.to_string())?;
    if path.is_file() {
        return Ok(path);
    }
    #[cfg(debug_assertions)]
    {
        let staged = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join(format!(
                "amp-muscriptor-{}{}",
                env!("AMP_WORKER_TARGET"),
                std::env::consts::EXE_SUFFIX
            ));
        if staged.is_file() {
            return Ok(staged);
        }
        Err("Build the local worker with pnpm build:transcriber before converting.".into())
    }
    #[cfg(not(debug_assertions))]
    Err("The transcription worker is missing. Reinstall AMP with Converter support.".into())
}

fn query(path: &Path, arg: &str) -> Result<String> {
    let mut command = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .arg(arg)
        .output()
        .map_err(|e| format!("Could not open the transcription worker. {e}"))?;
    if !output.status.success() {
        return Err("The transcription worker failed to start.".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

const DEVICE_TTL: Duration = Duration::from_secs(300);

struct Detection {
    when: Instant,
    stamp: FileStamp,
    hardware: Hardware,
}

#[derive(Default)]
pub(super) struct Cache(Mutex<Option<Detection>>);

impl Cache {
    pub fn clear(&self) {
        if let Ok(mut entry) = self.0.lock() {
            *entry = None;
        }
    }

    pub fn detect(&self) -> Hardware {
        let available = thread::available_parallelism()
            .map(NonZeroUsize::get)
            .unwrap_or(1);
        let result =
            worker().and_then(|path| self.probe(path, available, |path| query(path, "--runtime")));
        result.unwrap_or_else(|message| Hardware {
            warning: Some(message),
            ..Hardware::from_output("", "", available)
        })
    }

    fn probe(
        &self,
        path: PathBuf,
        available: usize,
        query: impl FnOnce(&Path) -> Result<String>,
    ) -> Result<Hardware> {
        // Only the background probe and the job preflight take this lock.
        // A Convert click during discovery shares the same child process.
        let mut cached = super::lock(&self.0)?;
        let stamp = FileStamp::read(&path);
        if let Some(entry) = cached.as_ref().filter(|entry| {
            Some(&entry.stamp) == stamp.as_ref()
                && entry.hardware.worker.as_ref() == Some(&path)
                && entry.hardware.available_threads == available
                && entry.when.elapsed() < DEVICE_TTL
        }) {
            return Ok(entry.hardware.clone());
        }
        *cached = None;
        let output = query(&path)?;
        let mut lines = output.lines();
        let id = lines.next().unwrap_or_default();
        let names = lines
            .next()
            .unwrap_or_default()
            .split_ascii_whitespace()
            .collect::<Vec<_>>();
        let devices = lines.collect::<Vec<_>>();
        if !id.starts_with("muscriptor/")
            || !id.ends_with("/amp-2")
            || names.is_empty()
            || !devices
                .iter()
                .any(|line| line.split("  ").nth(1) == Some("CPU"))
        {
            return Err("Update AMP’s transcription worker before converting.".into());
        }
        let mut hardware = Hardware::from_output(&devices.join("\n"), &names.join("\n"), available);
        hardware.engine = id.to_owned();
        hardware.worker = Some(path);
        if let Some(stamp) = stamp {
            *cached = Some(Detection {
                when: Instant::now(),
                stamp,
                hardware: hardware.clone(),
            });
        }
        Ok(hardware)
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub devices: Vec<Processor>,
    pub instruments: Vec<String>,
    pub available_threads: usize,
    pub auto_threads: usize,
    pub warning: Option<String>,
    #[serde(skip)]
    pub(super) worker: Option<PathBuf>,
    #[serde(skip)]
    pub(super) engine: String,
}

#[derive(Clone, Serialize)]
pub struct Processor {
    pub id: String,
    pub name: String,
    pub backend: String,
    #[serde(skip)]
    device: Option<u16>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Processing {
    pub processing_device: String,
    pub cpu_threads: Option<NonZeroUsize>,
}

impl Default for Processing {
    fn default() -> Self {
        Self {
            processing_device: "auto".into(),
            cpu_threads: None,
        }
    }
}

impl Processing {
    pub fn from_settings(settings: &serde_json::Value) -> Self {
        let preferences = &settings["midiTranscription"];
        Self {
            processing_device: preferences["processingDevice"]
                .as_str()
                .filter(|v| !v.is_empty() && v.len() <= 512)
                .unwrap_or("auto")
                .to_owned(),
            cpu_threads: preferences["cpuThreads"]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .and_then(NonZeroUsize::new),
        }
    }
}

fn compatible(backend: &str) -> bool {
    (cfg!(any(target_os = "windows", target_os = "linux"))
        && backend.eq_ignore_ascii_case("vulkan"))
        || (cfg!(all(target_os = "macos", target_arch = "aarch64"))
            && backend.eq_ignore_ascii_case("metal"))
}

impl Hardware {
    #[cfg(test)]
    pub fn detect() -> Self {
        Cache::default().detect()
    }

    pub fn from_output(lines: &str, names: &str, available: usize) -> Self {
        let mut devices = Vec::<Processor>::new();
        for line in lines.lines() {
            let mut fields = line.splitn(3, "  ");
            let (Some(index), Some(backend), Some(name)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let Ok(index) = index.parse() else { continue };
            if !compatible(backend) || name.trim().is_empty() {
                continue;
            }
            // Persist a stable choice across GPU reorderings. Identical cards
            // are distinguished by their occurrence within the backend.
            let n = devices
                .iter()
                .filter(|v| v.backend == backend && v.name == name)
                .count();
            devices.push(Processor {
                id: format!("{backend}:{name}:{n}"),
                name: name.to_owned(),
                backend: backend.to_owned(),
                device: Some(index),
            });
        }
        devices.push(Processor {
            id: "cpu".into(),
            name: "CPU".into(),
            backend: "CPU".into(),
            device: None,
        });
        Self {
            devices,
            instruments: names
                .lines()
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
            available_threads: available,
            auto_threads: (available / 2).max(1),
            warning: None,
            worker: None,
            engine: String::new(),
        }
    }

    pub(super) fn resolve(&self, request: &Processing) -> (Device, String, usize) {
        let choice = if request.processing_device == "auto" {
            &self.devices[0]
        } else {
            self.devices
                .iter()
                .find(|d| d.id == request.processing_device)
                .unwrap_or_else(|| self.devices.last().unwrap())
        };
        let count = request
            .cpu_threads
            .map(NonZeroUsize::get)
            .unwrap_or(self.auto_threads)
            .min(self.available_threads);
        (
            choice.device.map_or(Device::Cpu, Device::Index),
            choice.name.clone(),
            count,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_successful_current_probes_are_shared() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("worker");
        std::fs::write(&path, b"first").unwrap();
        let cache = Cache::default();
        let detect = |lines: &str| cache.probe(path.clone(), 8, |_| Ok(lines.to_string()));
        let reply = "muscriptor/test/amp-2\nacoustic_piano drums \n0  CPU  CPU\n";
        assert!(detect("bad reply").is_err());
        let hw = detect(reply).unwrap();
        assert_eq!(hw.engine, "muscriptor/test/amp-2");
        assert_eq!(hw.instruments, ["acoustic_piano", "drums"]);
        assert!(detect("invalid").is_ok());
        std::fs::write(&path, b"different").unwrap();
        assert!(detect("invalid").is_err());
        detect(reply).unwrap();
        cache.0.lock().unwrap().as_mut().unwrap().when -= DEVICE_TTL;
        assert!(detect("invalid").is_err());
        detect(reply).unwrap();
        cache.clear();
        assert!(detect("invalid").is_err());
    }
}
