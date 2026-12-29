//! Local transcription and the provider-independent MIDI export boundary.
//! Times stay in source microseconds until export. Track selection is explicit,
//! so monitor gain, solo and mute can never leak into the written file.

pub mod audio;
pub mod catalog;
mod export;
pub mod gguf;
mod preview;
pub use preview::{AudioPreview, PreviewMix};
pub mod wav;
mod worker;

pub use export::{export_midi, ChannelPolicy, ExportError, TICK_US};
pub use worker::{
    installed_worker, transcribe, transcribe_with_worker, Device, FileStamp, Job, ModelFile,
    ModelVerifier, Progress, Resume, TrackDelta, TranscriptionError, WorkerSession,
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub start_us: u64,
    pub end_us: u64,
    pub pitch: u8,
    /// Missing velocities (including MuScriptor) are filled in only on export.
    pub velocity: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub name: String,
    /// Zero-based General MIDI program. None means unpitched percussion.
    pub program: Option<u8>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcription {
    pub duration_us: u64,
    pub tracks: Vec<Track>,
}
