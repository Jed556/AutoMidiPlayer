//! One source clock for waveform analysis, preview and model input. Only the
//! selected audio track is decoded. No temporary PCM file or video decoder.
use super::wav::{Resampler, Wav, MAX_CHANNELS, MAX_DURATION, MODEL_RATE};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read, Seek},
    path::Path,
    sync::mpsc::{sync_channel, SyncSender},
    thread::{Scope, ScopedJoinHandle},
    time::UNIX_EPOCH,
};
use symphonia::core::{
    codecs::audio::{well_known::*, AudioDecoder},
    formats::{probe::Hint, well_known::*, FormatReader, SeekMode, SeekTo, TrackType},
    io::MediaSourceStream,
    units::Timestamp,
};
use symphonia_opus::OpusDecoder;

pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "aif", "aiff", "flac", "ogg", "oga", "aac", "m4a", "opus", "webm",
];
const MAX_PEAKS: usize = 8192;

fn invalid(message: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    #[serde(default)]
    pub source_hash: String,
    pub rate: u32,
    pub channels: usize,
    pub frames: u64,
    pub duration_us: u64,
    pub peaks: Vec<[f32; 2]>,
    pub peak_bin_us: u64,
    track: u32,
    bytes: u64,
    modified_ns: Option<u64>,
    // Sparse (packet timestamp, decoded frame) pairs. Packet units vary by
    // container and are not necessarily the audio sample rate (e.g. WebM).
    anchors: Vec<(i64, u64)>,
}

fn stamp(file: &File) -> io::Result<(u64, Option<u64>)> {
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(invalid("Select a non-empty audio file."));
    }
    let modified = metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64);
    Ok((metadata.len(), modified))
}

/// Only one recording is kept in memory by Converter. At 16 kHz this
/// covers about 8m44s. Larger recordings retain the bounded streaming path.
const PCM_BUDGET: u64 = 32 * 1024 * 1024;

#[derive(Debug)]
pub struct PreparedAudio {
    source_hash: String,
    pcm: Vec<u8>,
}

impl PreparedAudio {
    pub fn as_bytes(&self) -> &[u8] {
        &self.pcm
    }

    pub fn matches(&self, info: &AudioInfo) -> bool {
        !self.source_hash.is_empty()
            && self.source_hash == info.source_hash
            && info.rate != 0
            && (u128::from(info.frames) * u128::from(MODEL_RATE)).div_ceil(u128::from(info.rate))
                * 4
                == self.pcm.len() as u128
    }
}

/// Batch decoded frames to overlap the sinc filter with the next packet.
/// One queued block keeps memory bounded even when decoding outruns the filter.
struct PcmEncoder<'scope> {
    pending: Vec<f32>,
    block_len: usize,
    sender: SyncSender<Vec<f32>>,
    worker: ScopedJoinHandle<'scope, Vec<u8>>,
}

impl<'scope> PcmEncoder<'scope> {
    fn start(scope: &'scope Scope<'scope, '_>, rate: u64, channels: usize) -> io::Result<Self> {
        let (sender, blocks) = sync_channel::<Vec<f32>>(1);
        let worker = std::thread::Builder::new()
            .name("amp-audio-prepare".into())
            .spawn_scoped(scope, move || {
                let mut pcm = Vec::new();
                let mut filter = Resampler::new(rate);
                for block in blocks {
                    filter.push_interleaved(&block, channels);
                    filter.encode(false, &mut pcm);
                }
                filter.encode(true, &mut pcm);
                pcm
            })?;
        // At most 128 KiB per block, always a whole number of frames.
        let block_len = 32_768 / channels * channels;
        Ok(Self {
            pending: Vec::with_capacity(block_len),
            block_len,
            sender,
            worker,
        })
    }

    fn push(&mut self, mut samples: &[f32]) -> io::Result<()> {
        while !samples.is_empty() {
            let count = (self.block_len - self.pending.len()).min(samples.len());
            self.pending.extend_from_slice(&samples[..count]);
            samples = &samples[count..];
            if self.pending.len() == self.block_len {
                let block =
                    std::mem::replace(&mut self.pending, Vec::with_capacity(self.block_len));
                self.sender
                    .send(block)
                    .map_err(|_| io::Error::other("Audio preparation stopped."))?;
            }
        }
        Ok(())
    }

    fn finish(self) -> io::Result<Vec<u8>> {
        if !self.pending.is_empty() {
            self.sender
                .send(self.pending)
                .map_err(|_| io::Error::other("Audio preparation stopped."))?;
        }
        drop(self.sender);
        self.worker
            .join()
            .map_err(|_| io::Error::other("Audio preparation failed."))
    }
}

impl AudioInfo {
    /// Scan once to get an exact decoded length, including VBR and unindexed
    /// streams. Never rely on video duration or a bitrate estimate.
    pub fn inspect(path: &Path) -> io::Result<Self> {
        Self::scan(path, 0).map(|(info, _)| info)
    }

    /// Downmix and resample while the import decoder already has the original
    /// frames. The returned bytes are ephemeral and never part of a draft.
    pub fn inspect_for_conversion(path: &Path) -> io::Result<(Self, Option<PreparedAudio>)> {
        Self::scan(path, PCM_BUDGET)
    }

    fn scan(path: &Path, budget: u64) -> io::Result<(Self, Option<PreparedAudio>)> {
        let mut reader = AudioReader::open(path)?;
        if !reader.fill()? {
            return Err(invalid("No decodable audio samples were found."));
        }
        let mut info = Self {
            source_hash: crate::library::compute_file_hash(path)?,
            rate: reader.rate,
            channels: reader.channels,
            track: reader.track,
            frames: 0,
            duration_us: 0,
            peaks: vec![],
            peak_bin_us: 10_000,
            bytes: reader.stamp.0,
            modified_ns: reader.stamp.1,
            anchors: vec![],
        };
        let rate = u64::from(info.rate);
        let channels = info.channels;
        let pcm = std::thread::scope(|scope| -> io::Result<_> {
            // Preparation is optional. If a thread isn't available we can
            // still import the waveform and stream the audio on Transcribe.
            let mut encoder = if budget > 0 {
                PcmEncoder::start(scope, rate, channels).ok()
            } else {
                None
            };
            loop {
                if info
                    .anchors
                    .last()
                    .is_none_or(|&(_, at)| info.frames - at >= rate)
                {
                    info.anchors.push((reader.pts, info.frames));
                }
                let samples = &reader.samples[reader.offset..];
                info.add_peaks(samples)?;
                if (info.frames * MODEL_RATE).div_ceil(rate) * 4 > budget {
                    // Disconnect immediately so the partial PCM is freed even
                    // when the remaining recording takes minutes to decode.
                    encoder = None;
                }
                if let Some(encoder) = &mut encoder {
                    encoder.push(samples)?;
                }
                if !reader.fill()? {
                    break;
                }
            }
            encoder.map(PcmEncoder::finish).transpose()
        })?;
        info.duration_us = (info.frames * 1_000_000 + rate / 2) / rate;
        info.validate_link(path)?;
        let prepared = pcm.map(|pcm| PreparedAudio {
            source_hash: info.source_hash.clone(),
            pcm,
        });
        Ok((info, prepared))
    }

    /// Process whole spans between waveform boundaries. Using integer frame
    /// positions keeps packet splits and fractional bins (e.g. 22.05 kHz) exact.
    fn add_peaks(&mut self, mut samples: &[f32]) -> io::Result<()> {
        let rate = u64::from(self.rate);
        let end = self.frames + (samples.len() / self.channels) as u64;
        if end > MAX_DURATION * rate {
            return Err(invalid(
                "Recordings longer than 24 hours are not supported.",
            ));
        }
        while self.frames < end {
            let width = rate * (self.peak_bin_us / 10_000);
            let bin = (self.frames * 100 / width) as usize;
            if bin == MAX_PEAKS {
                for i in 0..MAX_PEAKS / 2 {
                    let [a, b] = self.peaks[2 * i];
                    let [c, d] = self.peaks[2 * i + 1];
                    self.peaks[i] = [a.min(c), b.max(d)];
                }
                self.peaks.truncate(MAX_PEAKS / 2);
                self.peak_bin_us *= 2;
                continue;
            }
            if bin == self.peaks.len() {
                self.peaks.push([1., -1.]);
            }
            let next = ((bin as u64 + 1) * width).div_ceil(100).min(end);
            let (span, rest) = samples.split_at((next - self.frames) as usize * self.channels);
            let [mut low, mut high] = self.peaks[bin];
            for &v in span {
                low = low.min(v);
                high = high.max(v);
            }
            self.peaks[bin] = [low.max(-1.), high.min(1.)];
            self.frames = next;
            samples = rest;
        }
        Ok(())
    }

    pub fn verify_source(&self, path: &Path) -> io::Result<()> {
        self.validate_link(path)?;
        if !self.source_hash.is_empty()
            && self.source_hash == crate::library::compute_file_hash(path)?
        {
            return Ok(());
        }
        Err(invalid("This recording does not match the original. Locate the original file or start a new draft."))
    }

    pub fn validate_link(&self, path: &Path) -> io::Result<()> {
        if stamp(&File::open(path)?)? != (self.bytes, self.modified_ns) {
            return Err(invalid(
                "The linked recording changed. Open the audio again to refresh it.",
            ));
        }
        Ok(())
    }

    /// Seek with decoder pre-roll. Align to a known decoded packet after
    /// seeking, or decode forward for formats without a reliable seek table.
    pub fn preview(&self, path: &Path, start_us: u64) -> io::Result<AudioReader> {
        self.validate_link(path)?;
        self.position(path, AudioReader::open(path)?, start_us)
    }

    fn position(
        &self,
        path: &Path,
        mut reader: AudioReader,
        start_us: u64,
    ) -> io::Result<AudioReader> {
        if reader.track != self.track || self.channels == 0 || self.rate == 0 {
            return Err(invalid(
                "The linked audio track changed. Open the audio again.",
            ));
        }
        let frame = ((start_us.min(self.duration_us) as u128 * self.rate as u128 / 1_000_000)
            as u64)
            .min(self.frames);
        let mut skip = frame;
        if let Some(&(ts, at)) = self
            .anchors
            .iter()
            .rev()
            .find(|&&(_, at)| at <= frame && at >= self.rate as u64 * 2)
        {
            let before = self.anchors.iter().rev().find(|&&(_, f)| f < at);
            if let Some(&(pre, _)) = before {
                if reader.align(pre, ts).unwrap_or(false) {
                    skip -= at;
                } else {
                    reader = AudioReader::open(path)?;
                }
            }
        }
        while reader.offset == reader.samples.len() || skip > 0 {
            if reader.offset == reader.samples.len() && !reader.fill()? {
                if skip == 0 {
                    break;
                }
                return Err(invalid("Recording ended before the requested position."));
            }
            if reader.rate != self.rate || reader.channels != self.channels {
                return Err(invalid(
                    "The linked audio format changed. Open the audio again.",
                ));
            }
            let available = (reader.samples.len() - reader.offset) / self.channels;
            let consume = skip.min(available as u64);
            reader.offset += consume as usize * self.channels;
            skip -= consume;
        }
        Ok(reader)
    }

    pub fn inference_input(&self, path: &Path) -> io::Result<Wav<Box<dyn Read + Send>>> {
        Ok(self.input(self.preview(path, 0)?))
    }

    /// Verify and decode the same open file for a consented network transfer.
    /// A path replacement after hashing cannot select a different recording.
    pub fn upload_input(&self, path: &Path) -> io::Result<Wav<Box<dyn Read + Send>>> {
        let mut file = File::open(path)?;
        if stamp(&file)? != (self.bytes, self.modified_ns)
            || self.source_hash.is_empty()
            || crate::library::metadata::compute_reader_hash(&mut file)? != self.source_hash
        {
            return Err(invalid(
                "The selected recording changed. No audio was sent.",
            ));
        }
        file.rewind()?;
        let reader = AudioReader::from_file(path, file)?;
        Ok(self.input(self.position(path, reader, 0)?))
    }

    fn input(&self, reader: AudioReader) -> Wav<Box<dyn Read + Send>> {
        Wav::decoded(
            Box::new(FloatBytes(reader)),
            self.rate,
            self.channels,
            self.frames,
        )
    }
}

pub struct AudioReader {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    stamp: (u64, Option<u64>),
    track: u32,
    rate: u32,
    channels: usize,
    pts: i64,
    opus_skip: Option<usize>,
    samples: Vec<f32>,
    offset: usize,
}

impl AudioReader {
    fn open(path: &Path) -> io::Result<Self> {
        Self::from_file(path, File::open(path)?)
    }

    fn from_file(path: &Path, file: File) -> io::Result<Self> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !AUDIO_EXTENSIONS.contains(&ext.as_str()) {
            return Err(invalid(
                "Unsupported audio file. Choose MP3, WAV, AIFF, FLAC, Ogg, AAC, M4A, Opus or WebM.",
            ));
        }
        let stamp = stamp(&file)?;
        let mut hint = Hint::new();
        hint.with_extension(&ext);
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let format = symphonia::default::get_probe()
            .probe(&hint, stream, Default::default(), Default::default())
            .map_err(|e| invalid(format!("Cannot read this recording. {e}")))?;
        let kind = format.format_info().format;
        let preferred = format.default_track(TrackType::Audio).map(|t| t.id);
        let mut tracks = format.tracks().iter().collect::<Vec<_>>();
        tracks.sort_by_key(|t| Some(t.id) != preferred);
        let mut has_audio = false;
        let mut error = None;
        for track in tracks {
            let Some(params) = track.codec_params.as_ref().and_then(|c| c.audio()) else {
                continue;
            };
            has_audio = true;
            if matches!(kind, FORMAT_ID_MKV | FORMAT_ID_OGG)
                && !matches!(params.codec, CODEC_ID_OPUS | CODEC_ID_VORBIS)
                || kind == FORMAT_ID_ISOMP4 && !matches!(params.codec, CODEC_ID_ALAC | CODEC_ID_AAC)
            {
                continue;
            }
            let opts = Default::default();
            let result = if params.codec == CODEC_ID_OPUS {
                OpusDecoder::try_new(params, &opts).map(|d| {
                    let skip = d.pre_skip() as usize;
                    (Box::new(d) as Box<dyn AudioDecoder>, Some(skip))
                })
            } else {
                symphonia::default::get_codecs()
                    .make_audio_decoder(params, &opts)
                    .map(|d| (d, None))
            };
            let (decoder, opus_skip) = match result {
                Ok(pair) => pair,
                Err(e) => {
                    error = Some(e);
                    continue;
                }
            };
            let track = track.id;
            return Ok(Self {
                format,
                decoder,
                track,
                stamp,
                opus_skip,
                rate: 0,
                channels: 0,
                pts: 0,
                samples: vec![],
                offset: 0,
            });
        }
        if let Some(e) = error {
            return Err(invalid(format!("Unsupported audio codec. {e}")));
        }
        if !has_audio {
            return Err(invalid("No audio track was found in this file."));
        }
        Err(invalid(
            "Unsupported audio codec. Use Opus or Vorbis in WebM/Ogg, or AAC-LC or ALAC in M4A.",
        ))
    }

    fn align(&mut self, pre: i64, anchor: i64) -> io::Result<bool> {
        let target = SeekTo::Timestamp {
            ts: Timestamp::new(pre),
            track_id: self.track,
        };
        self.format
            .seek(SeekMode::Accurate, target)
            .map_err(invalid)?;
        self.decoder.reset();
        if let Some(skip) = &mut self.opus_skip {
            *skip = 0;
        }
        while self.fill()? {
            if self.pts >= anchor {
                return Ok(self.pts == anchor);
            }
        }
        Ok(false)
    }

    fn fill(&mut self) -> io::Result<bool> {
        self.samples.clear();
        self.offset = 0;
        while let Some(packet) = self.format.next_packet().map_err(invalid)? {
            if packet.track_id != self.track {
                continue;
            }
            let audio = self
                .decoder
                .decode(&packet)
                .map_err(|e| invalid(format!("Could not decode audio. {e}")))?;
            let (rate, channels) = (audio.spec().rate(), audio.spec().channels().count());
            if !(4_000..=384_000).contains(&rate)
                || !(1..=MAX_CHANNELS as usize).contains(&channels)
                || self.rate != 0 && (rate, channels) != (self.rate, self.channels)
            {
                return Err(invalid(
                    "Unsupported or changing audio sample rate or channel layout.",
                ));
            }
            self.rate = rate;
            self.channels = channels;
            self.pts = packet.pts.get();
            self.samples.resize(audio.samples_interleaved(), 0.);
            audio.copy_to_slice_interleaved(&mut self.samples);
            // The separate Opus decoder emits raw frames, unlike Symphonia's
            // built-in MP3 and Vorbis decoders which apply their own trims.
            if let Some(skip) = &mut self.opus_skip {
                let n = (*skip).min(self.samples.len() / channels);
                *skip -= n;
                self.offset = n * channels;
                let trim = (packet.trim_end.get() as usize).saturating_mul(channels);
                self.samples
                    .truncate(self.samples.len().saturating_sub(trim));
            }
            if self.offset >= self.samples.len() {
                continue;
            }
            if !self.samples.iter().all(|v| v.is_finite()) {
                return Err(invalid("Invalid audio samples."));
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// The preview resampler consumes interleaved samples one at a time.
    pub(super) fn next_sample(&mut self) -> io::Result<Option<f32>> {
        if self.offset >= self.samples.len() && !self.fill()? {
            return Ok(None);
        }
        let sample = self.samples[self.offset];
        self.offset += 1;
        Ok(Some(sample))
    }

    /// Borrow original interleaved frames from the current packet.
    pub fn next_block(&mut self, max_frames: usize) -> io::Result<Option<&[f32]>> {
        if self.offset >= self.samples.len() && !self.fill()? {
            return Ok(None);
        }
        let start = self.offset;
        self.offset +=
            (self.samples.len() - start).min(max_frames.max(1).saturating_mul(self.channels));
        Ok(Some(&self.samples[start..self.offset]))
    }
}

struct FloatBytes(AudioReader);
impl Read for FloatBytes {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let frames = bytes.len() / (self.0.channels * 4);
        if frames == 0 {
            return Err(invalid("Expected a frame-aligned input buffer."));
        }
        let Some(samples) = self.0.next_block(frames)? else {
            return Ok(0);
        };
        for (dest, v) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(samples) {
            dest.copy_from_slice(&v.to_le_bytes());
        }
        Ok(samples.len() * 4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparation_preserves_channel_order_clipping_and_partial_blocks() {
        for channels in [1, 2, 3, 6] {
            let samples: Vec<f32> = [-0., -0., -1.25, 0.75, 1.5, -0.25, 0.5]
                .into_iter()
                .cycle()
                .take(32_769 * channels)
                .collect();
            let pcm = std::thread::scope(|scope| {
                let mut encoder = PcmEncoder::start(scope, MODEL_RATE, channels).unwrap();
                for packet in samples.chunks(113 * channels) {
                    encoder.push(packet).unwrap();
                }
                encoder.finish().unwrap()
            });
            assert_eq!(pcm.len(), 32_769 * 4);
            for (frame, bytes) in samples.chunks_exact(channels).zip(pcm.chunks_exact(4)) {
                let sum = frame.iter().fold(0., |s, v| s + v.clamp(-1., 1.));
                assert_eq!(bytes, (sum / channels as f32).to_le_bytes());
            }
        }
    }

    #[test]
    fn oversized_preparation_keeps_the_complete_waveform_and_no_partial_pcm() {
        let path = std::env::temp_dir().join(format!("amp-audio-{}.wav", uuid::Uuid::new_v4()));
        // Two mono samples at 16 kHz yield exactly eight bytes of float PCM.
        let sample = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\x04\0\0\0\0\x10\0\xf0";
        std::fs::write(&path, sample).unwrap();
        let (mut info, prepared) = AudioInfo::scan(&path, 8).unwrap();
        let (fallback, skipped) = AudioInfo::scan(&path, 7).unwrap();
        std::fs::remove_file(path).unwrap();
        let prepared = prepared.unwrap();
        assert_eq!(prepared.as_bytes().len(), 8);
        assert!(prepared.matches(&info));
        assert!(skipped.is_none());
        assert_eq!(fallback.frames, 2);
        assert_eq!(fallback.peaks, info.peaks);
        info.frames = u64::MAX;
        assert!(!prepared.matches(&info));
    }
}
