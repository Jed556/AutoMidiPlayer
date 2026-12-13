use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};
use std::sync::Arc;

// The output mixer owns Master Volume; banks must not add hidden attenuation.
const INTERNAL_GAIN: f32 = 1.0;

/// One synth per bank; each note starts in exactly one bank. Controllers and
/// releases reach every synth so fallback voices retain normal MIDI semantics.
pub(super) struct FontStack {
    pub(super) fonts: Vec<Arc<SoundFont>>,
    synths: Vec<Synthesizer>,
    banks: [i32; 16],
    programs: [i32; 16],
    left: Vec<f32>,
    right: Vec<f32>,
    held: [[bool; 128]; 16],
    sustain: [bool; 16],
    latched: [bool; 16],
}

#[cfg(test)]
#[path = "font_stack_tests.rs"]
mod tests;

impl FontStack {
    pub fn new(fonts: Vec<Arc<SoundFont>>, settings: &SynthesizerSettings) -> Result<Self, String> {
        let synths = fonts
            .iter()
            .map(|f| {
                let mut synth = Synthesizer::new(f, settings).map_err(|e| e.to_string())?;
                synth.set_master_volume(INTERNAL_GAIN);
                Ok::<_, String>(synth)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut banks = [0; 16];
        banks[9] = 128;
        if fonts.is_empty() {
            return Err("No SoundFonts selected".into());
        }
        Ok(Self {
            held: [[false; 128]; 16],
            sustain: [false; 16],
            latched: [false; 16],
            fonts,
            synths,
            banks,
            programs: [0; 16],
            left: vec![0.0; 256],
            right: vec![0.0; 256],
        })
    }

    fn covers(font: &SoundFont, bank: i32, program: i32, key: i32, velocity: i32) -> bool {
        font.get_presets()
            .iter()
            .filter(|p| p.get_bank_number() == bank && p.get_patch_number() == program)
            .any(|p| {
                p.get_regions().iter().any(|r| {
                    r.contains(key, velocity)
                        && font.get_instruments()[r.get_instrument_id()]
                            .get_regions()
                            .iter()
                            .any(|r| r.contains(key, velocity))
                })
            })
    }

    fn source(&self, channel: usize, key: i32, velocity: i32) -> Option<usize> {
        if self.fonts.len() == 1 {
            return Some(0);
        }
        let bank = self.banks[channel];
        let program = self.programs[channel];
        // Search the entire stack for the requested bank before trying GM.
        self.fonts
            .iter()
            .position(|f| Self::covers(f, bank, program, key, velocity))
            .or_else(|| {
                self.fonts.iter().position(|f| {
                    Self::covers(
                        f,
                        if bank >= 128 { 128 } else { 0 },
                        if bank >= 128 { 0 } else { program },
                        key,
                        velocity,
                    )
                })
            })
    }

    pub fn note_on(&mut self, channel: i32, key: i32, velocity: i32) {
        if !(0..16).contains(&channel) || !(0..128).contains(&key) {
            return;
        }
        if velocity == 0 {
            self.note_off(channel, key);
            return;
        }
        if let Some(i) = self.source(channel as usize, key, velocity) {
            self.held[channel as usize][key as usize] = true;
            self.synths[i].note_on(channel, key, velocity);
        }
    }

    /// RustySynth selects the sample at note-on. Apply the GM preset just
    /// for this attack so other previews and the song retain their own bank
    /// and program, even on the same channel.
    pub fn note_on_gm(&mut self, channel: u8, key: u8, velocity: u8, program: u8) {
        let ch = usize::from(channel);
        if ch >= 16 || ch == 9 {
            // The percussion channel has its own bank numbering.
            self.note_on(i32::from(channel), i32::from(key), i32::from(velocity));
            return;
        }
        let channel = i32::from(channel);
        let bank = self.banks[ch];
        let previous = self.programs[ch];
        if bank != 0 {
            self.process_midi_message(channel, 0xB0, 0, 0);
        }
        self.process_midi_message(channel, 0xC0, i32::from(program), 0);
        self.note_on(channel, i32::from(key), i32::from(velocity));
        if bank != 0 {
            self.process_midi_message(channel, 0xB0, 0, bank);
        }
        self.process_midi_message(channel, 0xC0, previous, 0);
    }

    pub fn note_off(&mut self, channel: i32, key: i32) {
        if !(0..16).contains(&channel) || !(0..128).contains(&key) {
            return;
        }
        let ch = channel as usize;
        if self.held[ch][key as usize] && self.sustain[ch] {
            self.latched[ch] = true;
        }
        self.held[ch][key as usize] = false;
        for s in &mut self.synths {
            s.note_off(channel, key);
        }
    }

    pub fn process_midi_message(&mut self, channel: i32, command: i32, a: i32, b: i32) {
        if !(0..16).contains(&channel) {
            return;
        }
        if command == 0x90 {
            self.note_on(channel, a, b);
            return;
        }
        if command == 0x80 {
            self.note_off(channel, a);
            return;
        }
        if command == 0xB0 {
            let ch = channel as usize;
            match a {
                64 => {
                    self.sustain[ch] = b >= 64;
                    if b < 64 {
                        self.latched[ch] = false;
                    }
                }
                121 => {
                    self.sustain[ch] = false;
                    self.latched[ch] = false;
                }
                120 => {
                    self.held[ch].fill(false);
                    self.latched[ch] = false;
                }
                123 => {
                    if self.sustain[ch] && self.held[ch].iter().any(|v| *v) {
                        self.latched[ch] = true;
                    }
                    self.held[ch].fill(false);
                }
                _ => {}
            }
        }
        if command == 0xC0 {
            self.programs[channel as usize] = a;
        }
        if command == 0xB0 && a == 0 {
            self.banks[channel as usize] = b + if channel == 9 { 128 } else { 0 };
        }
        for s in &mut self.synths {
            s.process_midi_message(channel, command, a, b);
        }
    }

    pub fn has_pending_notes(&self) -> bool {
        self.held.iter().flatten().any(|v| *v) || self.latched.iter().any(|v| *v)
    }

    pub fn reset(&mut self) {
        self.held = [[false; 128]; 16];
        self.sustain = [false; 16];
        self.latched = [false; 16];
        self.banks = [0; 16];
        self.banks[9] = 128;
        self.programs = [0; 16];
        for s in &mut self.synths {
            s.reset();
            s.set_master_volume(INTERNAL_GAIN);
        }
    }

    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        self.left.resize(left.len(), 0.0);
        self.right.resize(right.len(), 0.0);
        for s in &mut self.synths {
            s.render(&mut self.left, &mut self.right);
            for (out, sample) in left.iter_mut().zip(&self.left) {
                *out += sample;
            }
            for (out, sample) in right.iter_mut().zip(&self.right) {
                *out += sample;
            }
        }
    }
}
