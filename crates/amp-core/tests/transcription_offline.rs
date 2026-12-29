//! Exercise a packaged worker. These tests never download weights or play audio.
use amp_core::{
    audio::MidiPreview,
    parse_midi_file,
    transcription::{export_midi, ChannelPolicy, Note, Track, Transcription, TICK_US},
    SoundFont,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("AMP conversion – {}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn render(bytes: &[u8], font: &Arc<SoundFont>) -> Vec<f32> {
    let mut player = MidiPreview::new(bytes, vec![font.clone()], false).unwrap();
    let mut out = Vec::new();
    loop {
        let chunk = player.read(1., false);
        if chunk.is_empty() {
            break;
        }
        out.extend(chunk);
    }
    assert!(out.iter().all(|s: &f32| s.is_finite()));
    assert!(out.iter().any(|s| s.abs() > 0.001), "silent instrument");
    out
}

fn font() -> Arc<SoundFont> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src-tauri/resources/soundfonts/GeneralUser GS.sf2"
    );
    Arc::new(SoundFont::new(&mut fs::File::open(path).unwrap()).unwrap())
}

#[test]
fn amp_preview_renders_distinct_instruments_and_percussion() {
    let bank = font();
    let test = |program: Option<u8>| {
        let track = Track {
            name: "Test".into(),
            program,
            notes: vec![Note {
                start_us: 0,
                end_us: 300_000,
                pitch: if program.is_some() { 60 } else { 38 },
                velocity: Some(95),
            }],
        };
        render(
            &export_midi("Test", &[&track], ChannelPolicy::RequireDistinct).unwrap(),
            &bank,
        )
    };
    let piano = test(Some(0));
    let trumpet = test(Some(56));
    let drums = test(None);
    assert_ne!(piano, trumpet);
    assert_ne!(piano, drums);
}

fn silence(path: &Path) {
    let mut data = Vec::new();
    data.extend(b"RIFF");
    data.extend(32036u32.to_le_bytes());
    data.extend(b"WAVEfmt ");
    data.extend(16u32.to_le_bytes());
    data.extend([1, 0, 1, 0]);
    data.extend(16000u32.to_le_bytes());
    data.extend(32000u32.to_le_bytes());
    data.extend([2, 0, 16, 0]);
    data.extend(b"data");
    data.extend(32000u32.to_le_bytes());
    data.resize(32044, 0);
    fs::write(path, data).unwrap();
}

fn binary(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

#[test]
fn missing_worker_or_corrupt_model_cannot_create_or_replace_an_export() {
    let root = Scratch::new();
    let cli = root.0.join(binary("amp-convert"));
    fs::copy(env!("CARGO_BIN_EXE_amp-convert"), &cli).unwrap();
    let manifest = root.0.join("manifest.json");
    let input = root.0.join("silence.wav");
    let output = root.0.join("test.mid");
    let weights = root.0.join("test.gguf");
    silence(&input);
    fs::write(&weights, b"abc").unwrap();
    fs::write(&manifest, include_bytes!("fixtures/transcription.json")).unwrap();
    let run = || {
        let result = Command::new(&cli)
            .arg("--catalog")
            .arg(&manifest)
            .arg(&input)
            .arg(&output)
            .output()
            .unwrap();
        assert!(!result.status.success());
        String::from_utf8(result.stderr).unwrap()
    };
    assert!(run().contains("could not start"));
    assert!(!output.exists());
    fs::write(&weights, b"bad").unwrap();
    assert!(run().contains("SHA-256 mismatch"));
    assert!(!output.exists());
    fs::write(&output, b"prior result").unwrap();
    assert!(run().contains("already exists"));
    assert_eq!(fs::read(output).unwrap(), b"prior result");
}

#[test]
#[ignore = "set AMP_TRANSCRIBER_KIT to the staged directory"]
fn packaged_worker_rejects_a_malformed_gguf() {
    let kit = PathBuf::from(std::env::var_os("AMP_TRANSCRIBER_KIT").unwrap());
    let root = Scratch::new();
    let wrong = root.0.join("damaged.gguf");
    fs::write(&wrong, b"damaged weights").unwrap();
    let mut child = Command::new(kit.join(binary("amp-muscriptor")))
        .arg(wrong)
        .args(["1", "cpu", "100"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    use std::io::Write;
    pipe.write_all(&1u64.to_le_bytes()).unwrap();
    pipe.write_all(&0f32.to_le_bytes()).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(!result.status.success());
    assert!(!String::from_utf8_lossy(&result.stdout).contains("done"));
}

#[test]
#[ignore = "requires an offline kit, installed Medium and the generated WAV probe"]
fn packaged_medium_transcribes_and_reopens_in_amp() {
    let kit = PathBuf::from(std::env::var_os("AMP_TRANSCRIBER_KIT").unwrap());
    let manifest = PathBuf::from(std::env::var_os("AMP_TRANSCRIBER_CATALOG").unwrap());
    let probe = PathBuf::from(std::env::var_os("AMP_TRANSCRIBER_PROBE").unwrap());
    let root = Scratch::new();
    let silent = root.0.join("silent.wav");
    silence(&silent);
    let bank = font();
    let percussion = std::env::var_os("AMP_TRANSCRIBER_DRUM_PROBE").map(PathBuf::from);
    let mut cases = vec![
        ("silence", &silent, &[][..]),
        ("automatic", &probe, &[][..]),
        ("targeted", &probe, &["--instrument", "acoustic_piano"][..]),
    ];
    if let Some(wav) = percussion.as_ref() {
        cases.push((
            "percussion",
            wav,
            &["--instrument", "acoustic_piano", "--instrument", "drums"][..],
        ));
    }
    for (name, input, targets) in cases {
        let dest = root.0.join(format!("{name}.mid"));
        let result = Command::new(kit.join(binary("amp-convert")))
            .arg("--catalog")
            .arg(&manifest)
            .args(["--model", "medium", "--device", "cpu", "--json"])
            .args(targets)
            .arg(input)
            .arg(&dest)
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{log}");
        println!("{log}");
        let decoded: Transcription = serde_json::from_slice(&result.stdout).unwrap();
        if name == "silence" {
            assert!(decoded.tracks.is_empty());
            assert!(!dest.exists());
            continue;
        }
        assert!(!decoded.tracks.is_empty());
        if name == "targeted" {
            assert!(decoded.tracks.iter().all(|part| part.program == Some(0)));
        }
        if name == "percussion" {
            assert!(decoded.tracks.iter().any(|part| part.program.is_none()));
            assert!(decoded.tracks.iter().any(|part| part.program == Some(0)));
        }
        let parsed = parse_midi_file(&dest).unwrap();
        assert_eq!(parsed.tracks.len(), decoded.tracks.len() + 1);
        for (i, t) in decoded.tracks.iter().enumerate() {
            let row = &parsed.tracks[i + 1];
            assert_eq!(row.name, t.name);
            if t.program.is_some() {
                assert_eq!(row.program_id, t.program);
                assert_ne!(row.channel, 9);
            } else {
                assert_eq!(row.channel, 9);
                assert_eq!(row.instrument_name, "Standard Drum Kit");
            }
            assert_eq!(row.note_count, t.notes.len());
            for n in &t.notes {
                for (on, time) in [(true, n.start_us), (false, n.end_us)] {
                    assert!(parsed.events.iter().any(|e| e.track_index == i + 1
                        && e.note == n.pitch
                        && e.is_note_on == on
                        && e.time_us.abs_diff(time) <= TICK_US));
                }
            }
        }
        render(&fs::read(dest).unwrap(), &bank);
    }
}
