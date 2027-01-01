//! Offline Phase 1 entry point. No keyboard simulation or background downloads.
use amp_core::transcription::{
    export_midi, transcribe, ChannelPolicy, Device, Job, ModelFile, Progress,
};
use std::{
    error::Error,
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

const HELP: &str = "amp-convert [options] INPUT.wav OUTPUT.mid
  --catalog PATH          Installed manifest.json (default: app data/Models/MuScriptor)
  --model ID              Default catalog selection if omitted
  --instrument NAME       Target a MuScriptor group, e.g. acoustic_piano (repeatable)
  --threads N             CPU thread limit (default: half of available threads)
  --device auto|cpu|N     Auto, CPU or the engine's device index
  --gpu-duty N            Experimental GPU processing time target, 1-100 percent
  --allow-channel-reuse   Accept sharing sounds above 15 simultaneous melodic programs
  --json                  Print timed note data to stdout
Ctrl+C cancels. Existing output files are never replaced.";

fn main() {
    if let Err(e) = convert() {
        eprintln!("amp-convert: {e}");
        std::process::exit(1);
    }
}

fn default_manifest(models: PathBuf) -> std::io::Result<PathBuf> {
    let preferred = models
        .join(amp_core::paths::MUSCRIPTOR_MODELS_DIR)
        .join("manifest.json");
    let legacy = models
        .join(amp_core::paths::DEFAULT_MODELS_DIR)
        .join("manifest.json");
    if !preferred.try_exists()? && legacy.try_exists()? {
        return Ok(legacy);
    }
    Ok(preferred)
}

#[test]
fn choose_muscriptor_manifest_before_legacy_default() {
    let root = std::env::temp_dir().join(format!("amp-catalog-{}", uuid::Uuid::new_v4()));
    let current = root.join("MuScriptor").join("manifest.json");
    let legacy = root.join("Default").join("manifest.json");
    assert_eq!(default_manifest(root.clone()).unwrap(), current);
    for manifest in [&legacy, &current] {
        std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        std::fs::write(manifest, b"{}").unwrap();
        assert_eq!(&default_manifest(root.clone()).unwrap(), manifest);
    }
    std::fs::remove_dir_all(root).unwrap();
}

fn convert() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut files = Vec::new();
    let mut catalog = None;
    let mut id = None;
    let mut instruments = Vec::new();
    let mut threads = None;
    let mut device = Device::Auto;
    let mut duty = 100;
    let mut policy = ChannelPolicy::RequireDistinct;
    let mut json = false;
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or("missing option value");
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{HELP}");
                return Ok(());
            }
            Some("--catalog") => catalog = Some(PathBuf::from(value()?)),
            Some("--model") => id = Some(value()?.into_string().map_err(|_| "invalid model ID")?),
            Some("--instrument") => {
                instruments.push(value()?.into_string().map_err(|_| "invalid instrument")?)
            }
            Some("--threads") => threads = Some(value()?.to_string_lossy().parse()?),
            Some("--device") => {
                device = match value()?.to_string_lossy().as_ref() {
                    "cpu" => Device::Cpu,
                    "auto" => Device::Auto,
                    index => Device::Index(index.parse()?),
                }
            }
            Some("--gpu-duty") => duty = value()?.to_string_lossy().parse()?,
            Some("--allow-channel-reuse") => policy = ChannelPolicy::AllowSharing,
            Some("--json") => json = true,
            Some(option) if option.starts_with('-') => {
                return Err(format!("unknown option {option}\n{HELP}").into())
            }
            _ => files.push(PathBuf::from(arg)),
        }
    }
    let [audio, output] = files.as_slice() else {
        return Err(HELP.into());
    };
    if output.try_exists()? {
        return Err(format!("output already exists: {}", output.display()).into());
    }
    let manifest = match catalog {
        Some(path) => path,
        None => {
            default_manifest(amp_core::paths::app_data_dir().join(amp_core::paths::MODELS_DIR))?
        }
    };
    let model = ModelFile::installed(&manifest, id.as_deref())?;
    let mut job = Job::new(&model, audio);
    job.instruments = &instruments;
    job.threads = threads;
    job.device = device;
    job.set_gpu_duty(duty)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = cancel.clone();
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    eprintln!(
        "Model {} ({}) · {} CPU threads",
        model.id,
        model.revision,
        job.thread_count()
    );
    let start = std::time::Instant::now();
    let (result, waveform) = transcribe(&job, &cancel, |progress| {
        let elapsed = start.elapsed().as_secs_f64();
        match progress {
            Progress::Verifying => eprintln!("Verifying installed weights"),
            Progress::Loading => eprintln!("{elapsed:.2}s · Loading"),
            Progress::Loaded { gpu } => eprintln!(
                "{elapsed:.2}s · Transcribing on {}",
                if gpu { "GPU" } else { "CPU" }
            ),
            Progress::Paused => eprintln!("Paused"),
            Progress::Chunk {
                fraction,
                through_us,
                ..
            } => eprintln!(
                "{elapsed:.2}s · {:.1}% · {:.3}s finalized",
                100.0 * fraction,
                through_us as f64 / 1e6
            ),
        }
    })?;
    if json {
        println!("{}", serde_json::to_string(&result)?);
    }
    if result.tracks.is_empty() {
        eprintln!("No notes detected. No MIDI file was created.");
        return Ok(());
    }
    let selected = result.tracks.iter().collect::<Vec<_>>();
    let title = audio
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Transcription");
    let bytes = export_midi(title, &selected, policy)?;
    let parsed = amp_core::parse_midi_bytes(&bytes)?;
    let notes = result.tracks.iter().map(|t| t.notes.len()).sum::<usize>();
    if parsed.tracks.len() != selected.len() + 1
        || parsed.tracks.iter().map(|t| t.note_count).sum::<usize>() != notes
    {
        return Err("round-trip note or track count mismatch".into());
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("conversion cancelled".into());
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    eprintln!(
        "{} · {} tracks, {notes} notes, {} waveform bins · {:.2}s",
        output.display(),
        selected.len(),
        waveform.peaks.len(),
        start.elapsed().as_secs_f64()
    );
    Ok(())
}
