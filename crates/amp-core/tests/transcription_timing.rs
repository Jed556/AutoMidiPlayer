//! Optional local measurement, without a physical audio device or game input.
//! Keep the inference worker separate from the render loop, just as in AMP.
use amp_core::{
    audio::MidiPreview,
    transcription::{export_midi, wav::Wav, ChannelPolicy, Job, ModelFile, Note, Track},
    SoundFont,
};
use std::{
    fs::File,
    io::{BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{atomic::AtomicBool, Arc},
    thread,
    time::{Duration, Instant},
};

fn preview() -> MidiPreview {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src-tauri/resources/soundfonts/GeneralUser GS.sf2"
    );
    let bank = Arc::new(SoundFont::new(&mut File::open(path).unwrap()).unwrap());
    let track = Track {
        name: "Timing probe".into(),
        program: Some(0),
        notes: (0..1200)
            .map(|i| Note {
                pitch: 60,
                start_us: i * 500_000,
                end_us: i * 500_000 + 350_000,
                velocity: Some(80),
            })
            .collect(),
    };
    let bytes = export_midi("Probe", &[&track], ChannelPolicy::RequireDistinct).unwrap();
    MidiPreview::new(&bytes, vec![bank], false).unwrap()
}

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")))
}

#[test]
#[ignore = "run manually on an idle machine with the verified Medium kit and probe"]
fn compare_auto_and_engine_default_while_rendering() {
    let worker = env_path("AMP_TRANSCRIBER_KIT")
        .join(format!("amp-muscriptor{}", std::env::consts::EXE_SUFFIX));
    let catalog = env_path("AMP_TRANSCRIBER_CATALOG");
    let probe = env_path("AMP_TRANSCRIBER_PROBE");
    let model = ModelFile::installed(&catalog, Some("medium")).unwrap();
    let cancel = AtomicBool::new(false);
    model.verify(&cancel).unwrap();
    let auto = Job::new(&model, &probe).thread_count();
    assert!(auto > 0);
    let period = Duration::from_secs_f64(
        MidiPreview::CHUNK_FRAMES as f64 / f64::from(MidiPreview::SAMPLE_RATE),
    );
    // Reverse the second pair to reduce bias from disk cache and CPU boost.
    for threads in [auto, 0, 0, auto] {
        let mut player = preview();
        let wav = Wav::open(BufReader::new(File::open(&probe).unwrap())).unwrap();
        let start = Instant::now();
        let mut child = Command::new(&worker)
            .arg(model.path())
            .arg(threads.to_string())
            .args(["cpu", "100"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut pipe = child.stdin.take().unwrap();
        pipe.write_all(&wav.sample_count().to_le_bytes()).unwrap();
        wav.stream(&mut pipe, &cancel).unwrap();
        let wait = thread::spawn(move || (child.wait_with_output().unwrap(), start.elapsed()));
        let mut next = Instant::now();
        let mut misses = 0;
        let mut wakeups = Vec::new();
        let mut delays = Vec::new();
        while !wait.is_finished() {
            thread::sleep(next.saturating_duration_since(Instant::now()));
            wakeups.push(next.elapsed().as_secs_f64() * 1000.);
            let chunk = player.read(1., false);
            assert_eq!(chunk.len(), MidiPreview::CHUNK_FRAMES * 2);
            let delay = next.elapsed();
            delays.push(delay.as_secs_f64() * 1000.);
            // A single prebuffered block ran out before this one was ready.
            if delay > period {
                misses += 1;
            }
            next += period;
        }
        let (output, elapsed) = wait.join().unwrap();
        drop(pipe);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let log = String::from_utf8(output.stdout).unwrap();
        assert!(log.contains(r#""event":"done""#));
        let notes = log.matches(r#""event":"note""#).count();
        assert!(notes > 0);
        delays.sort_by(f64::total_cmp);
        wakeups.sort_by(f64::total_cmp);
        let p95 = (delays.len() * 95).div_ceil(100) - 1;
        println!(
            "threads={threads} notes={notes} elapsed={:.3}s blocks={} block={:.3}ms \
             wake_p95={:.3}ms ready_p95={:.3}ms max={:.3}ms simulated_underruns={misses}",
            elapsed.as_secs_f64(),
            delays.len(),
            period.as_secs_f64() * 1000.,
            wakeups[p95],
            delays[p95],
            delays.last().unwrap()
        );
    }
}
