use std::collections::{HashMap, HashSet};
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use crossbeam_channel::{bounded, unbounded, Receiver, RecvTimeoutError, Sender};
use rodio::cpal::{self, traits::{DeviceTrait, HostTrait}};
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use rustysynth::{SoundFont, SynthesizerSettings};
use super::font_stack::FontStack;
use super::normalization::VolumeNormalizer;
use crate::diagnostics::{ServiceState, ServiceStatus};
use super::ownership::AudioOwnership;
use super::font_loader::{FontLoader, FontInput, PreparedSoundFont, StartupFont};

pub(super) const SAMPLE_RATE: u32 = 44100;
pub(super) const BLOCK_SIZE: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SynthMode {
    Adapted,
    Raw,
}

impl Default for SynthMode {
    fn default() -> Self {
        match crate::settings::defaults::value::<String>("/ui/playback/synthMode").as_str() {
            "adapted" => Self::Adapted,
            "raw" => Self::Raw,
            value => panic!("Invalid default synth mode: {value}"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("Failed to initialize audio output stream: {0}")]
    StreamInit(String),
    #[error("Failed to initialize audio sink: {0}")]
    SinkInit(String),
    #[error("Failed to parse SoundFont: {0}")]
    SoundFontParse(String),
    #[error("SoundFont IO error: {0}")]
    Io(#[from] std::io::Error),
}

pub enum AudioCommand {
    NoteOn { channel: u8, note: u8, velocity: u8 },
    GmNoteOn { channel: u8, note: u8, velocity: u8, program: u8 },
    NoteOff { channel: u8, note: u8 },
    ControlChange { channel: u8, controller: u8, value: u8 },
    ProgramChange { channel: u8, program: u8 },
    SetEnforceNoteDurations(bool),
    SetMasterVolume(f32),
    SetVolumeNormalization(bool),
    SetTrackMuted { track_index: usize, muted: bool },
    SetTrackVolume { track_index: usize, volume: f32 },
    InstallSoundFont(Box<PreparedSoundFont>),
    ClearSoundFonts,
    AllNotesOff,
    Reset,
    ResetChannelState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParameterDataType {
    None,
    Rpn,
    Nrpn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ChannelRpnState {
    rpn: i16,
    last_data_type: ParameterDataType,
    pitch_bend_range: i16,
    coarse_tune: i16,
    fine_tune: i16,
}

impl Default for ChannelRpnState {
    fn default() -> Self {
        Self {
            rpn: -1,
            last_data_type: ParameterDataType::None,
            pitch_bend_range: 2 << 7,
            coarse_tune: 0,
            fine_tune: 8192,
        }
    }
}

impl ChannelRpnState {
    fn apply(&mut self, controller: u8, value: u8) {
        match controller {
            101 => {
                self.rpn = (self.rpn & 0x7F) | ((value as i16) << 7);
                self.last_data_type = ParameterDataType::Rpn;
            }
            100 => {
                self.rpn = (((self.rpn as i32) & 0xFF80) | (value as i32)) as i16;
                self.last_data_type = ParameterDataType::Rpn;
            }
            98 | 99 => {
                self.last_data_type = ParameterDataType::Nrpn;
            }
            6 if self.last_data_type == ParameterDataType::Rpn => match self.rpn {
                0 => self.pitch_bend_range = (self.pitch_bend_range & 0x7F) | ((value as i16) << 7),
                1 => self.fine_tune = (self.fine_tune & 0x7F) | ((value as i16) << 7),
                2 => self.coarse_tune = (value as i16) - 64,
                _ => {}
            },
            38 if self.last_data_type == ParameterDataType::Rpn => match self.rpn {
                0 => self.pitch_bend_range = (((self.pitch_bend_range as i32) & 0xFF80) | (value as i32)) as i16,
                1 => self.fine_tune = (((self.fine_tune as i32) & 0xFF80) | (value as i32)) as i16,
                _ => {}
            },
            _ => {}
        }
    }

    fn reset_selection(&mut self) {
        self.rpn = -1;
        self.last_data_type = ParameterDataType::None;
    }

    fn restore(&self, channel: i32, synth: &mut FontStack) {
        let mut sent_param = false;
        if self.pitch_bend_range != (2 << 7) {
            synth.process_midi_message(channel, 0xB0, 101, 0);
            synth.process_midi_message(channel, 0xB0, 100, 0);
            synth.process_midi_message(channel, 0xB0, 6, ((self.pitch_bend_range >> 7) & 0x7F) as i32);
            synth.process_midi_message(channel, 0xB0, 38, (self.pitch_bend_range & 0x7F) as i32);
            sent_param = true;
        }
        if self.fine_tune != 8192 {
            synth.process_midi_message(channel, 0xB0, 101, 0);
            synth.process_midi_message(channel, 0xB0, 100, 1);
            synth.process_midi_message(channel, 0xB0, 6, ((self.fine_tune >> 7) & 0x7F) as i32);
            synth.process_midi_message(channel, 0xB0, 38, (self.fine_tune & 0x7F) as i32);
            sent_param = true;
        }
        if self.coarse_tune != 0 {
            synth.process_midi_message(channel, 0xB0, 101, 0);
            synth.process_midi_message(channel, 0xB0, 100, 2);
            synth.process_midi_message(channel, 0xB0, 6, (self.coarse_tune + 64).clamp(0, 127) as i32);
            sent_param = true;
        }
        match self.last_data_type {
            ParameterDataType::Rpn if self.rpn >= 0 => {
                synth.process_midi_message(channel, 0xB0, 101, ((self.rpn >> 7) & 0x7F) as i32);
                synth.process_midi_message(channel, 0xB0, 100, (self.rpn & 0x7F) as i32);
            }
            ParameterDataType::Nrpn => {
                synth.process_midi_message(channel, 0xB0, 99, 127);
                synth.process_midi_message(channel, 0xB0, 98, 127);
            }
            _ if sent_param => {
                synth.process_midi_message(channel, 0xB0, 101, 127);
                synth.process_midi_message(channel, 0xB0, 100, 127);
            }
            _ => {}
        }
    }
}

/// Synthesizer state shared across output streams.
///
/// The OS output stream may need to be torn down and rebuilt (e.g. when the user switches
/// the system default audio device). Keeping the synth state here, behind a shared handle,
/// lets a fresh stream pick up exactly where the previous one left off (loaded SoundFont,
/// volumes, programs, sounding notes) instead of resetting everything.
struct RetiringStack { stack: Box<FontStack>, quiet_samples: u32 }

struct SynthEngine {
    synth: Option<Box<FontStack>>,
    retiring: Vec<RetiringStack>,
    reclaim_tx: Sender<Box<FontStack>>,
    tail_left: Vec<f32>,
    tail_right: Vec<f32>,
    cmd_rx: Receiver<AudioCommand>,
    sample_rate: u32,
    master_volume: f32,
    normalizer: VolumeNormalizer,
    track_volumes: HashMap<usize, f32>,
    muted_tracks: HashSet<usize>,
    channel_programs: [u8; 16],
    channel_controllers: [HashMap<u8, u8>; 16],
    channel_rpn: [ChannelRpnState; 16],
    enforce_note_durations: bool,
    left_buf: Vec<f32>,
    right_buf: Vec<f32>,
}

impl SynthEngine {
    fn new(initial_soundfont: Option<Arc<SoundFont>>, cmd_rx: Receiver<AudioCommand>) -> Self {
        let synth = initial_soundfont.and_then(|sf| {
            let settings = SynthesizerSettings::new(SAMPLE_RATE as i32);
            FontStack::new(vec![sf], &settings).ok().map(Box::new)
        });

        let (reclaim_tx, reclaim_rx) = unbounded::<Box<FontStack>>();
        std::thread::Builder::new().name("soundfont-reclaimer".into()).spawn(move || {
            while let Ok(stack) = reclaim_rx.recv() { drop(stack); }
        }).expect("start SoundFont reclaimer");
        Self {
            synth,
            retiring: Vec::with_capacity(16), reclaim_tx,
            tail_left: vec![0.0; BLOCK_SIZE], tail_right: vec![0.0; BLOCK_SIZE],
            cmd_rx,
            sample_rate: SAMPLE_RATE,
            master_volume: crate::settings::defaults::value("/ui/playback/volume"),
            normalizer: VolumeNormalizer::new(SAMPLE_RATE, crate::settings::defaults::value("/volumeNormalization")),
            track_volumes: HashMap::new(),
            muted_tracks: HashSet::new(),
            channel_programs: [0; 16],
            channel_controllers: std::array::from_fn(|_| HashMap::new()),
            channel_rpn: [ChannelRpnState::default(); 16],
            enforce_note_durations: false,
            left_buf: vec![0.0f32; BLOCK_SIZE],
            right_buf: vec![0.0f32; BLOCK_SIZE],
        }
    }

    /// Drains pending commands and renders one interleaved stereo block into `out`.
    fn render_block(&mut self, out: &mut Vec<f32>) {
        // SynthSource reuses this Vec. Keeping previous blocks would replay
        // their samples and grow playback latency on every render.
        out.clear();

        // 1. Drain pending commands
        self.process_pending_commands();

        self.left_buf.fill(0.0); self.right_buf.fill(0.0);
        if let Some(s) = &mut self.synth { s.render(&mut self.left_buf, &mut self.right_buf); }
        let mut i = 0;
        while i < self.retiring.len() {
            let tail = &mut self.retiring[i];
            tail.stack.render(&mut self.tail_left, &mut self.tail_right);
            let quiet = self.tail_left.iter().chain(&self.tail_right).all(|v| v.abs() < 0.000_031_622_778);
            if quiet && !tail.stack.has_pending_notes() { tail.quiet_samples += BLOCK_SIZE as u32; }
            else { tail.quiet_samples = 0; }
            for j in 0..BLOCK_SIZE { self.left_buf[j] += self.tail_left[j]; self.right_buf[j] += self.tail_right[j]; }
            if tail.quiet_samples >= self.sample_rate / 4 {
                let tail = self.retiring.swap_remove(i);
                let _ = self.reclaim_tx.send(tail.stack);
            } else { i += 1; }
        }
        let notes_held = self.synth.as_ref().is_some_and(|s| s.has_pending_notes())
            || self.retiring.iter().any(|tail| tail.stack.has_pending_notes());
        self.normalizer.process(&self.left_buf, &self.right_buf,
            self.master_volume, notes_held, out);
    }

    fn clear_retiring(&mut self) {
        for tail in self.retiring.drain(..) { let _ = self.reclaim_tx.send(tail.stack); }
    }

    /// Panic/stop also clears retiring voices and effect tails.
    fn silence_all(&mut self) {
        for map in &mut self.channel_controllers { map.remove(&64); }
        if let Some(mut s) = self.synth.take() {
            s.reset();
            self.restore_channels(&mut s);
            self.synth = Some(s);
        }
        self.clear_retiring();
        self.normalizer.reset();
    }

    fn process_pending_commands(&mut self) {
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                AudioCommand::NoteOn { channel, note, velocity } => {
                    if let Some(ref mut s) = self.synth {
                        s.note_on(channel as i32, note as i32, velocity as i32);
                    }
                    if velocity == 0 {
                        for tail in &mut self.retiring { tail.stack.note_off(channel as i32, note as i32); }
                    }
                }
                AudioCommand::GmNoteOn { channel, note, velocity, program } => {
                    if let Some(s) = &mut self.synth {
                        s.note_on_gm(channel, note, velocity, program);
                    }
                }
                AudioCommand::NoteOff { channel, note } => {
                    if let Some(ref mut s) = self.synth {
                        s.note_off(channel as i32, note as i32);
                    }
                    for tail in &mut self.retiring { tail.stack.note_off(channel as i32, note as i32); }
                }
                AudioCommand::ControlChange { channel, controller, value } => {
                    let ch = channel as usize;
                    if ch < 16 {
                        if controller == 121 {
                            // Preserve bank, volume and pan; clear only controllers reset by CC121.
                            self.channel_controllers[ch].retain(|cc, _| ![1, 33, 11, 43, 64, 66, 67].contains(cc));
                            self.channel_rpn[ch].reset_selection();
                        } else if matches!(controller, 6 | 38 | 96 | 97 | 98 | 99 | 100 | 101) {
                            self.channel_rpn[ch].apply(controller, value);
                        } else if controller < 120 {
                            self.channel_controllers[ch].insert(controller, value);
                        }
                    }
                    self.send_control_change(channel, controller, value);
                }
                AudioCommand::SetEnforceNoteDurations(enabled) => {
                    if self.enforce_note_durations != enabled {
                        self.enforce_note_durations = enabled;
                        // Clear an already-held pedal immediately, or restore the
                        // MIDI pedal state when returning to source durations.
                        for channel in 0..16 {
                            for controller in [64, 66] {
                                let value = self.channel_controllers[channel].get(&controller).copied().unwrap_or(0);
                                self.send_control_change(channel as u8, controller, value);
                            }
                        }
                    }
                }
                AudioCommand::ProgramChange { channel, program } => {
                    let ch = channel as usize;
                    if ch < 16 {
                        self.channel_programs[ch] = program;
                    }
                    if let Some(ref mut s) = self.synth {
                        s.process_midi_message(channel as i32, 0xC0, program as i32, 0);
                    }
                    for tail in &mut self.retiring { tail.stack.process_midi_message(channel as i32, 0xC0, program as i32, 0); }
                }
                AudioCommand::SetMasterVolume(vol) => {
                    self.master_volume = vol.clamp(0.0, 2.0);
                }
                AudioCommand::SetVolumeNormalization(enabled) => self.normalizer.set_enabled(enabled),
                AudioCommand::SetTrackMuted { track_index, muted } => {
                    if muted {
                        self.muted_tracks.insert(track_index);
                    } else {
                        self.muted_tracks.remove(&track_index);
                    }
                }
                AudioCommand::SetTrackVolume { track_index, volume } => {
                    self.track_volumes.insert(track_index, volume.clamp(0.0, 1.0));
                }
                AudioCommand::InstallSoundFont(prepared) => {
                    if !prepared.is_current() {
                        let _ = prepared.reply.send(Err("SoundFont change superseded".into()));
                        let _ = self.reclaim_tx.send(prepared.stack);
                    } else {
                        self.replace_fonts(prepared.stack);
                        let _ = prepared.reply.send(Ok(()));
                    }
                }
                AudioCommand::AllNotesOff => self.silence_all(),
                AudioCommand::ClearSoundFonts => {
                    if let Some(stack) = self.synth.take() { let _ = self.reclaim_tx.send(stack); }
                    self.clear_retiring();
                    self.normalizer.reset();
                }
                AudioCommand::Reset => {
                    self.channel_programs = [0; 16];
                    for map in &mut self.channel_controllers { map.clear(); }
                    self.channel_rpn = [ChannelRpnState::default(); 16];
                    if let Some(ref mut s) = self.synth { s.reset(); }
                    self.clear_retiring();
                    self.normalizer.reset();
                }
                AudioCommand::ResetChannelState => {
                    self.reset_channel_state();
                }
            }
        }
    }

    fn replace_fonts(&mut self, mut new_synth: Box<FontStack>) {
        self.restore_channels(&mut new_synth);
        if let Some(old) = self.synth.replace(new_synth) {
            self.retiring.push(RetiringStack { stack: old, quiet_samples: 0 });
        }
    }

    fn effective_controller_value(&self, controller: u8, value: u8) -> u8 {
        // Sustain/sostenuto must not extend explicitly scheduled preview releases.
        if self.enforce_note_durations && matches!(controller, 64 | 66) { 0 } else { value }
    }

    fn send_control_change(&mut self, channel: u8, controller: u8, value: u8) {
        let value = self.effective_controller_value(controller, value);
        if let Some(ref mut s) = self.synth {
            s.process_midi_message(channel as i32, 0xB0, controller as i32, value as i32);
        }
        for tail in &mut self.retiring {
            tail.stack.process_midi_message(channel as i32, 0xB0, controller as i32, value as i32);
        }
    }

    fn restore_channels(&self, new_synth: &mut FontStack) {
        // Re-apply cached channel state (Bank Selects, Program Changes, Continuous Controllers)
        // so changing SoundFonts during playback doesn't reset all channels to Grand Piano (Program 0)
        // or default volume/expression/pan.
        for ch in 0..16 {
            // 1. Bank Select MSB (CC 0) and LSB (CC 32)
            if let Some(&bank_msb) = self.channel_controllers[ch].get(&0) {
                new_synth.process_midi_message(ch as i32, 0xB0, 0, bank_msb as i32);
            }
            if let Some(&bank_lsb) = self.channel_controllers[ch].get(&32) {
                new_synth.process_midi_message(ch as i32, 0xB0, 32, bank_lsb as i32);
            }

            // 2. Program Change
            let prog = self.channel_programs[ch];
            new_synth.process_midi_message(ch as i32, 0xC0, prog as i32, 0);

            // 3. Continuous Controllers (volume CC 7, pan CC 10, expression CC 11, sustain CC 64, etc.)
            let mut controllers: Vec<_> = self.channel_controllers[ch]
                .iter()
                .filter(|&(&cc, _)| cc != 0 && cc != 32)
                .map(|(&cc, &val)| (cc, val))
                .collect();
            controllers.sort_unstable_by_key(|&(cc, _)| cc);
            for (cc, val) in controllers {
                new_synth.process_midi_message(ch as i32, 0xB0, cc as i32,
                    self.effective_controller_value(cc, val) as i32);
            }

            // 4. Structured RPN/NRPN tuning and parameter state
            self.channel_rpn[ch].restore(ch as i32, new_synth);
        }
    }

    fn reset_channel_state(&mut self) {
        self.channel_programs = [0; 16];
        self.channel_rpn = [ChannelRpnState::default(); 16];
        for ch in 0..16 {
            self.channel_controllers[ch].retain(|cc, _| matches!(cc, 64 | 66 | 67));
            if let Some(ref mut s) = self.synth {
                let channel = ch as i32;
                s.process_midi_message(channel, 0xB0, 0, 0);
                s.process_midi_message(channel, 0xB0, 32, 0);
                s.process_midi_message(channel, 0xC0, 0, 0);
                for &(cc, val) in &[
                    (1, 0),
                    (33, 0),
                    (7, 100),
                    (39, 0),
                    (10, 64),
                    (42, 0),
                    (11, 127),
                    (43, 0),
                    (91, 40),
                    (93, 0),
                    (101, 0),
                    (100, 0),
                    (6, 2),
                    (38, 0),
                    (101, 0),
                    (100, 1),
                    (6, 64),
                    (38, 0),
                    (101, 0),
                    (100, 2),
                    (6, 64),
                    (101, 127),
                    (100, 127),
                ] {
                    s.process_midi_message(channel, 0xB0, cc, val);
                }
            }
        }
    }

}

/// Rodio source that pulls audio blocks from the shared [`SynthEngine`].
struct SynthSource {
    engine: Arc<Mutex<SynthEngine>>,
    sample_rate: u32,
    block_buffer: Vec<f32>,
    block_pos: usize,
}

impl SynthSource {
    fn new(engine: Arc<Mutex<SynthEngine>>) -> Self {
        let sample_rate = lock_engine(&engine).sample_rate;
        Self {
            engine,
            sample_rate,
            block_buffer: Vec::with_capacity(BLOCK_SIZE * 2),
            block_pos: 0,
        }
    }

    fn render_next_block(&mut self) {
        lock_engine(&self.engine).render_block(&mut self.block_buffer);
        self.block_pos = 0;
    }
}

fn lock_engine(engine: &Mutex<SynthEngine>) -> std::sync::MutexGuard<'_, SynthEngine> {
    // A panic while rendering must not permanently silence audio.
    engine.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Source for SynthSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> NonZeroU16 {
        NonZeroU16::new(2).expect("stereo channel count is non-zero")
    }

    fn sample_rate(&self) -> NonZeroU32 {
        NonZeroU32::new(self.sample_rate).expect("synth sample rate is non-zero")
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Iterator for SynthSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.block_pos >= self.block_buffer.len() {
            self.render_next_block();
        }

        let sample = self.block_buffer[self.block_pos];
        self.block_pos += 1;
        Some(sample)
    }
}

/// How often to check whether the system default output device changed. This is a fallback
/// for backends that don't report the change through the stream error callback.
const DEVICE_POLL_INTERVAL: Duration = Duration::from_secs(2);
/// How often to retry opening an output while no device is available.
const DEVICE_RETRY_INTERVAL: Duration = Duration::from_secs(1);
/// The OS fires several notifications in a burst while switching devices; wait for it to settle.
const DEVICE_SWITCH_DEBOUNCE: Duration = Duration::from_millis(250);

enum OutputControl {
    /// The current stream is no longer usable (device switched / removed); reopen on the default device.
    Rebuild,
    Shutdown,
}

/// An open OS output stream bound to one physical device.
struct OutputSink {
    _stream: MixerDeviceSink,
    _player: Player,
    /// Id of the system default output device when this sink was opened.
    device_id: Option<cpal::DeviceId>,
}

fn current_default_device_id() -> Option<cpal::DeviceId> {
    cpal::default_host()
        .default_output_device()
        .and_then(|device| device.id().ok())
}

fn stream_error_requires_rebuild(kind: cpal::ErrorKind) -> bool {
    #[cfg(windows)]
    return matches!(kind, cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated);
    #[cfg(not(windows))]
    matches!(kind,
        cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated
        | cpal::ErrorKind::HostUnavailable | cpal::ErrorKind::DeviceBusy
        | cpal::ErrorKind::ResourceExhausted | cpal::ErrorKind::BackendError)
}

impl OutputSink {
    fn open(
        engine: &Arc<Mutex<SynthEngine>>,
        control_tx: &Sender<OutputControl>,
        status: &Arc<Mutex<ServiceStatus>>,
    ) -> Result<Self, AudioError> {
        // cpal reports a default-device switch (WASAPI) or a disconnect as a stream error;
        // the stream itself stays bound to the old device, so it has to be rebuilt.
        let error_tx = control_tx.clone();
        let error_status = Arc::clone(status);
        let error_callback = move |err: cpal::Error| match err.kind() {
            kind if stream_error_requires_rebuild(kind) => {
                *error_status.lock().unwrap_or_else(|e| e.into_inner()) = ServiceStatus::with_detail(ServiceState::Reconnecting, &err);
                log::info!("Audio output stream invalidated ({err}); reopening on default device");
                let _ = error_tx.send(OutputControl::Rebuild);
            }
            cpal::ErrorKind::Xrun => {}
            #[cfg(not(windows))]
            cpal::ErrorKind::DeviceChanged => {}
            _ => log::warn!("Audio output stream error: {err}"),
        };

        // Keep the established WASAPI selection and fallback behavior intact.
        #[cfg(windows)]
        let (device_id, mut stream) = {
            let device = cpal::default_host().default_output_device()
                .ok_or_else(|| AudioError::StreamInit("No default output device available".into()))?;
            let device_id = device.id().ok();
            let stream = DeviceSinkBuilder::from_device(device)
                .and_then(|builder| builder.with_error_callback(error_callback).open_sink_or_fallback())
                .or_else(|err| {
                    log::warn!("Failed to open default audio output ({err}); trying other devices");
                    DeviceSinkBuilder::open_default_sink()
                })
                .map_err(|e| AudioError::StreamInit(e.to_string()))?;
            (device_id, stream)
        };
        #[cfg(not(windows))]
        let (device_id, mut stream) = {
            let host = cpal::default_host();
            let default_device = host.default_output_device();
            let device_id = default_device.as_ref().and_then(|device| device.id().ok());
            let open_device = |device| DeviceSinkBuilder::from_device(device)
                .and_then(|builder| builder.with_error_callback(error_callback.clone()).open_sink_or_fallback());
            let stream = default_device
                .ok_or(rodio::DeviceSinkError::NoDevice)
                .and_then(&open_device)
                .or_else(|original_error| {
                    // Keep our recovery callback on fallback streams as well. Rodio's
                    // open_default_sink installs its own logging-only callback.
                    log::warn!("Failed to open default audio output ({original_error}); trying other devices");
                    host.output_devices().ok().and_then(|devices| devices
                        .filter(|device| device.description().ok()
                            .is_some_and(|description| description.driver() != Some("null")))
                        .find_map(|device| open_device(device).ok()))
                        .ok_or(original_error)
                })
                .map_err(|e| AudioError::StreamInit(e.to_string()))?;
            (device_id, stream)
        };
        stream.log_on_drop(false);

        let player = Player::connect_new(stream.mixer());
        player.append(SynthSource::new(engine.clone()));

        Ok(Self {
            _stream: stream,
            _player: player,
            device_id,
        })
    }

    fn default_device_changed(&self) -> bool {
        current_default_device_id() != self.device_id
    }
}

/// Keeps an output stream open on the current system default device, rebuilding it whenever
/// the device is switched, removed, or becomes available again.
fn run_output_supervisor(
    current: Option<OutputSink>,
    engine: Arc<Mutex<SynthEngine>>,
    control_tx: Sender<OutputControl>,
    control_rx: Receiver<OutputControl>,
    status: Arc<Mutex<ServiceStatus>>,
) {
    supervise_output(current, control_rx, Arc::clone(&status), || {
        OutputSink::open(&engine, &control_tx, &status).inspect(|sink| {
            log::info!("Audio output switched to device {:?}", sink.device_id);
        })
    }, OutputSink::default_device_changed, |recovered| {
        let mut engine = lock_engine(&engine);
        engine.process_pending_commands();
        if recovered { engine.silence_all(); }
    }, DEVICE_SWITCH_DEBOUNCE);
}

// The lifecycle is independent of CPAL so recovery and its observations can be
// exercised without opening an actual device.
fn supervise_output<S>(
    mut current: Option<S>,
    control_rx: Receiver<OutputControl>,
    status: Arc<Mutex<ServiceStatus>>,
    mut open: impl FnMut() -> Result<S, AudioError>,
    device_changed: impl Fn(&S) -> bool,
    mut maintain_engine: impl FnMut(bool),
    debounce: Duration,
) {
    loop {
        if current.is_none() { maintain_engine(false); }
        let timeout = if current.is_some() { DEVICE_POLL_INTERVAL } else { DEVICE_RETRY_INTERVAL };
        let rebuild = match control_rx.recv_timeout(timeout) {
            Ok(OutputControl::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                *status.lock().unwrap_or_else(|e| e.into_inner()) = ServiceStatus::new(ServiceState::Inactive);
                return;
            },
            Ok(OutputControl::Rebuild) => true,
            Err(RecvTimeoutError::Timeout) => match &current {
                Some(sink) => device_changed(sink),
                None => true,
            },
        };
        if !rebuild {
            continue;
        }

        *status.lock().unwrap_or_else(|e| e.into_inner()) = ServiceStatus::new(ServiceState::Reconnecting);
        std::thread::sleep(debounce);
        while let Ok(msg) = control_rx.try_recv() {
            if matches!(msg, OutputControl::Shutdown) {
                *status.lock().unwrap_or_else(|e| e.into_inner()) = ServiceStatus::new(ServiceState::Inactive);
                return;
            }
        }

        let recovering_from_outage = current.is_none();
        // Release the old device before opening the new one.
        drop(current.take());

        #[cfg(not(windows))]
        if recovering_from_outage {
            // Opening a sink starts its callback immediately. Clear notes queued
            // during the outage before that callback can play them in a burst.
            maintain_engine(true);
        }
        match open() {
            Ok(sink) => {
                #[cfg(windows)]
                if recovering_from_outage { maintain_engine(true); }
                current = Some(sink);
                *status.lock().unwrap_or_else(|e| e.into_inner()) = ServiceStatus::new(ServiceState::Ready);
            }
            Err(err) => {
                *status.lock().unwrap_or_else(|e| e.into_inner()) = ServiceStatus::with_detail(ServiceState::Unavailable, &err);
                log::warn!("Audio output unavailable, will retry: {err}");
            },
        }
    }
}

/// Manages the OS audio stream lifecycle. Keep this held on the host thread or state.
///
/// The output stream follows the system default device: when the user switches audio devices
/// (or the current one is unplugged), the stream is transparently reopened on the new default
/// device while the synthesizer state is preserved.
pub struct AudioDevice {
    synth: AudioSynth,
    control_tx: Sender<OutputControl>,
    supervisor: Option<std::thread::JoinHandle<()>>,
}

impl AudioDevice {
    /// On Linux and macOS, starts the synthesizer even without a usable output;
    /// the output status reports the outage while the supervisor retries devices.
    pub fn new(initial_soundfont: Option<Arc<SoundFont>>) -> Result<Self, AudioError> {
        Self::open(initial_soundfont, None)
    }

    /// Start with a playable fallback while the app restores the user's ordered stack.
    pub fn with_default_soundfont(path: Option<std::path::PathBuf>) -> Result<Self, AudioError> {
        let Some(path) = path else { return Self::new(None) };
        match StartupFont::open(path) {
            Ok((font, initial)) => Self::open(Some(font), Some(initial)),
            Err(error) => {
                log::warn!("Default SoundFont unavailable: {error}");
                Self::new(None)
            }
        }
    }

    fn open(initial_soundfont: Option<Arc<SoundFont>>, startup: Option<StartupFont>) -> Result<Self, AudioError> {
        let (cmd_tx, cmd_rx) = unbounded::<AudioCommand>();
        let engine = Arc::new(Mutex::new(SynthEngine::new(initial_soundfont, cmd_rx)));
        let preview_engine = Arc::downgrade(&engine);
        let (control_tx, control_rx) = unbounded::<OutputControl>();
        let (init_tx, init_rx) = bounded::<Result<(), AudioError>>(1);

        // The stream is created and dropped on this thread only, so it never has to be Send.
        let status = Arc::new(Mutex::new(ServiceStatus::new(ServiceState::Checking)));
        let output_status = Arc::clone(&status);
        let thread_control_tx = control_tx.clone();
        let supervisor = std::thread::Builder::new()
            .name("audio-output".into())
            .spawn(move || {
                let current = match OutputSink::open(&engine, &thread_control_tx, &status) {
                    Ok(sink) => {
                        *status.lock().unwrap_or_else(|e| e.into_inner()) = ServiceStatus::new(ServiceState::Ready);
                        Some(sink)
                    }
                    Err(err) => {
                        #[cfg(windows)]
                        {
                            let _ = init_tx.send(Err(err));
                            return;
                        }
                        #[cfg(not(windows))]
                        {
                            *status.lock().unwrap_or_else(|e| e.into_inner()) = ServiceStatus::with_detail(ServiceState::Unavailable, &err);
                            log::warn!("Audio output unavailable at startup, will retry: {err}");
                            None
                        }
                    }
                };
                let _ = init_tx.send(Ok(()));
                run_output_supervisor(current, engine, thread_control_tx, control_rx, status);
            })
            .map_err(|e| AudioError::StreamInit(e.to_string()))?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                synth: AudioSynth { loader: Arc::new(FontLoader::new(cmd_tx.clone(), SAMPLE_RATE, startup)), cmd_tx, source: 0, ownership: Arc::default(), output_status, preview_engine },
                control_tx,
                supervisor: Some(supervisor),
            }),
            Ok(Err(err)) => {
                let _ = supervisor.join();
                Err(err)
            }
            Err(_) => {
                let _ = supervisor.join();
                Err(AudioError::StreamInit("Audio output thread exited unexpectedly".into()))
            }
        }
    }

    pub fn synth(&self) -> AudioSynth {
        self.synth.clone()
    }
}

impl Drop for AudioDevice {
    fn drop(&mut self) {
        let _ = self.control_tx.send(OutputControl::Shutdown);
        if let Some(handle) = self.supervisor.take() {
            let _ = handle.join();
        }
    }
}

/// Send + Sync handle to send audio events from any playback thread without locking.
#[derive(Clone)]
pub struct AudioSynth {
    preview_engine: std::sync::Weak<Mutex<SynthEngine>>,
    loader: Arc<FontLoader>,
    cmd_tx: Sender<AudioCommand>,
    source: u8,
    ownership: Arc<Mutex<AudioOwnership>>,
    output_status: Arc<Mutex<ServiceStatus>>,
}

impl AudioSynth {
    fn preview_fonts(&self) -> Result<(Vec<Arc<SoundFont>>, bool), String> {
        let engine = self.preview_engine.upgrade().ok_or("Audio output stopped")?;
        let engine = lock_engine(&engine);
        let stack = engine.synth.as_ref().ok_or("No SoundFonts selected")?;
        Ok((stack.fonts.clone(), engine.normalizer.enabled))
    }

    pub fn open_review(&self, score: Arc<super::ReviewScore>, start_us: u64) -> Result<super::ReviewSynth, String> {
        super::ReviewSynth::new(score, self.preview_fonts()?.0, start_us)
    }

    pub fn open_midi_preview(&self, bytes: &[u8]) -> Result<super::MidiPreview, String> {
        let (fonts, normalize) = self.preview_fonts()?;
        super::MidiPreview::new(bytes, fonts, normalize)
    }

    pub fn preview_levels(&self) -> Result<(f32, bool), String> {
        let engine = self.preview_engine.upgrade().ok_or("Audio output stopped")?;
        let engine = lock_engine(&engine);
        Ok((engine.master_volume, engine.normalizer.enabled))
    }

    /// Observed output-stream state; this never opens or restarts a device.
    pub fn output_status(&self) -> ServiceStatus { self.output_status.lock().unwrap_or_else(|e| e.into_inner()).clone() }

    /// 0: song, 1: physical MIDI, 2: local previews.
    pub fn for_source(&self, source: u8) -> Self { Self { source, ..self.clone() } }

    pub fn note_on(&self, channel: u8, note: u8, velocity: u8) {
        self.note_on_with_program(channel, note, velocity, None);
    }

    pub(crate) fn note_on_with_program(&self, channel: u8, note: u8, velocity: u8, gm_program: Option<u8>) {
        if velocity == 0 { self.note_off(channel, note); return; }
        let mut ownership = self.ownership.lock().unwrap_or_else(|e| e.into_inner());
        ownership.on(self.source, channel, note);
        let command = match gm_program {
            Some(program) => AudioCommand::GmNoteOn { channel, note, velocity, program },
            _ => AudioCommand::NoteOn { channel, note, velocity },
        };
        let _ = self.cmd_tx.send(command);
    }

    pub fn note_off(&self, channel: u8, note: u8) {
        let mut ownership = self.ownership.lock().unwrap_or_else(|e| e.into_inner());
        if ownership.off(self.source, channel, note) {
            let _ = self.cmd_tx.send(AudioCommand::NoteOff { channel, note });
        }
    }

    pub fn control_change(&self, channel: u8, controller: u8, value: u8) {
        let mut ownership = self.ownership.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(controller, 120 | 121 | 123) {
            if controller != 121 {
                let notes: Vec<_> = ownership.notes.keys().filter(|(ch, _)| *ch == channel).copied().collect();
                for (ch, note) in notes {
                    if ownership.off(self.source, ch, note) {
                        let _ = self.cmd_tx.send(AudioCommand::NoteOff { channel: ch, note });
                    }
                }
            } else {
                let _ = self.cmd_tx.send(AudioCommand::ControlChange { channel, controller, value });
            }
            // Channel panic and controller resets are scoped to the caller.
            // Restore pedals still owned by a backing song or live keyboard.
            for controller in [64, 66, 67] {
                let value = ownership.pedal(self.source, channel, controller, 0);
                let _ = self.cmd_tx.send(AudioCommand::ControlChange { channel, controller, value });
            }
            return;
        }
        let value = if matches!(controller, 64 | 66 | 67) {
            ownership.pedal(self.source, channel, controller, value)
        } else { value };
        let _ = self.cmd_tx.send(AudioCommand::ControlChange { channel, controller, value });
    }

    pub fn program_change(&self, channel: u8, program: u8) {
        let _ = self.cmd_tx.send(AudioCommand::ProgramChange { channel, program });
    }

    pub fn set_enforce_note_durations(&self, enabled: bool) {
        let _ = self.cmd_tx.send(AudioCommand::SetEnforceNoteDurations(enabled));
    }

    pub fn set_master_volume(&self, volume: f32) {
        let _ = self.cmd_tx.send(AudioCommand::SetMasterVolume(volume));
    }

    pub fn set_volume_normalization(&self, enabled: bool) {
        let _ = self.cmd_tx.send(AudioCommand::SetVolumeNormalization(enabled));
    }

    pub fn set_track_muted(&self, track_index: usize, muted: bool) {
        let _ = self.cmd_tx.send(AudioCommand::SetTrackMuted { track_index, muted });
    }

    pub fn set_track_volume(&self, track_index: usize, volume: f32) {
        let _ = self.cmd_tx.send(AudioCommand::SetTrackVolume { track_index, volume });
    }

    pub fn load_soundfont(&self, soundfont: Arc<SoundFont>) -> Result<(), String> {
        self.load_soundfont_stack(vec![soundfont])
    }

    pub fn load_soundfont_stack(&self, fonts: Vec<Arc<SoundFont>>) -> Result<(), String> {
        self.loader.load(FontInput::Fonts(fonts))
    }

    /// Disk IO and synth preparation run on the loader; success means handoff completed.
    pub fn load_soundfont_paths(&self, paths: Vec<std::path::PathBuf>) -> Result<(), String> {
        self.loader.load(FontInput::Paths(paths))
    }

    pub fn all_notes_off(&self) {
        let mut ownership = self.ownership.lock().unwrap_or_else(|e| e.into_inner());
        let notes: Vec<_> = ownership.notes.keys().copied().collect();
        for (channel, note) in notes {
            if ownership.off(self.source, channel, note) {
                let _ = self.cmd_tx.send(AudioCommand::NoteOff { channel, note });
            }
        }
        for channel in 0..16 {
            for controller in [64, 66, 67] {
                let value = ownership.pedal(self.source, channel, controller, 0);
                let _ = self.cmd_tx.send(AudioCommand::ControlChange { channel, controller, value });
            }
        }
        if self.source == 0 && !ownership.has_other(self.source) { let _ = self.cmd_tx.send(AudioCommand::AllNotesOff); }
    }

    pub fn clear_soundfonts(&self) {
        self.loader.cancel_pending();
        let _ = self.cmd_tx.send(AudioCommand::ClearSoundFonts);
    }

    pub fn reset(&self) {
        self.all_notes_off();
        let ownership = self.ownership.lock().unwrap_or_else(|e| e.into_inner());
        if !ownership.has_other(self.source) {
            let _ = self.cmd_tx.send(AudioCommand::Reset);
        } else if self.source == 0 {
            let _ = self.cmd_tx.send(AudioCommand::ResetChannelState);
        }
    }
}

#[cfg(test)]
#[path = "switch_tests.rs"]
mod switch_tests;

#[cfg(test)]
#[path = "normalization_tests.rs"]
mod normalization_tests;
