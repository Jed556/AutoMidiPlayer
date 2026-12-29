//! Make an offline test signal from the bundled GeneralUser GS soundfont.
//! Repeated isolated piano attacks exercise onset, silence and release timing.
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};
use std::{fs::File, io::Write, sync::Arc};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or("expected output WAV path")?;
    let mut drums = false;
    let mut seconds = 7usize;
    while let Some(flag) = args.next() {
        if flag == "--drums" {
            drums = true;
        } else if flag == "--seconds" {
            seconds = args
                .next()
                .and_then(|s| s.to_str()?.parse().ok())
                .filter(|n| (1..=3600).contains(n))
                .ok_or("--seconds requires an integer between 1 and 3600")?;
        } else {
            return Err("expected WAV path, optional --drums and --seconds N".into());
        }
    }
    let mut file = File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src-tauri/resources/soundfonts/GeneralUser GS.sf2"
    ))?;
    let font = Arc::new(SoundFont::new(&mut file)?);
    const RATE: usize = 44100;
    let settings = SynthesizerSettings::new(RATE as i32);
    let mut synth = Synthesizer::new(&font, &settings)?;
    let mut left = vec![0.0f32; 7 * RATE];
    let mut right = left.clone();
    for (i, (l, r)) in left
        .chunks_mut(RATE / 4)
        .zip(right.chunks_mut(RATE / 4))
        .enumerate()
    {
        match i % 6 {
            1 => {
                for key in [48, 60, 67] {
                    synth.note_on(0, key, 104);
                }
            }
            4 => {
                for key in [48, 60, 67] {
                    synth.note_off(0, key);
                }
            }
            _ => {}
        }
        if drums {
            // Alternating percussion samples identify drum channel routing.
            match i % 4 {
                0 => synth.note_on(9, 36, 115),
                1 => synth.note_off(9, 36),
                2 => synth.note_on(9, 38, 112),
                _ => synth.note_off(9, 38),
            }
        }
        synth.render(l, r);
    }
    let mut wav = std::io::BufWriter::new(File::create_new(path)?);
    // Repeat one bounded signal in the file. Even the one-hour probe only
    // allocates seven seconds of synthesis buffers.
    let size = (seconds * RATE * 4) as u32;
    wav.write_all(b"RIFF")?;
    wav.write_all(&(size + 36).to_le_bytes())?;
    wav.write_all(b"WAVEfmt ")?;
    wav.write_all(&16u32.to_le_bytes())?;
    wav.write_all(&1u16.to_le_bytes())?;
    wav.write_all(&2u16.to_le_bytes())?;
    wav.write_all(&(RATE as u32).to_le_bytes())?;
    wav.write_all(&(RATE as u32 * 4).to_le_bytes())?;
    wav.write_all(&4u16.to_le_bytes())?;
    wav.write_all(&16u16.to_le_bytes())?;
    wav.write_all(b"data")?;
    wav.write_all(&size.to_le_bytes())?;
    let peak = left
        .iter()
        .chain(&right)
        .map(|x| x.abs())
        .fold(0.0f32, f32::max);
    assert!(peak > 0.);
    for (l, r) in left
        .iter()
        .copied()
        .zip(right.iter().copied())
        .cycle()
        .take(seconds * RATE)
    {
        for sample in [l, r] {
            wav.write_all(&((sample / peak * 25000.0) as i16).to_le_bytes())?;
        }
    }
    wav.flush()?;
    Ok(())
}
