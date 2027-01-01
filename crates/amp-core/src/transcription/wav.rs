//! Phase 1 PCM / float WAV input. Keep the full-rate original on disk.
//! Mono downmix, display peaks and the inference stream share a bounded read.
use std::f64::consts::PI;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};

pub(super) const MODEL_RATE: u64 = 16_000;
pub(super) const SAMPLE_RATES: std::ops::RangeInclusive<u32> = 4_000..=384_000;
const BLOCK: usize = 4096;
pub(super) const MAX_CHANNELS: u16 = 32;
pub(super) const MAX_DURATION: u64 = 24 * 3600;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn u16le(bytes: &[u8]) -> u16 {
    u16::from_le_bytes(bytes[..2].try_into().unwrap())
}
fn u32le(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

#[derive(Clone, Copy, Debug)]
struct Format {
    rate: u64,
    channels: usize,
    width: usize,
    float: bool,
}

impl Format {
    fn parse(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < 16 {
            return Err(invalid("missing WAV format fields"));
        }
        let mut kind = u16le(bytes);
        let channels = u16le(&bytes[2..]);
        let rate = u32le(&bytes[4..]);
        let bits = u16le(&bytes[14..]);
        if kind == 0xfffe {
            // WAVE_FORMAT_EXTENSIBLE, PCM or IEEE float sub-format GUID.
            if bytes.len() < 40
                || u16le(&bytes[16..]) < 22
                || bytes[26..40] != [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
            {
                return Err(invalid("unrecognized extensible WAV format"));
            }
            kind = u16le(&bytes[24..]);
        }
        if !(1..=MAX_CHANNELS).contains(&channels)
            || !SAMPLE_RATES.contains(&rate)
            || !matches!((kind, bits), (1, 8 | 16 | 24 | 32) | (3, 32))
            || u16le(&bytes[12..]) != channels * (bits / 8)
        {
            return Err(invalid("expected 8/16/24/32-bit PCM or 32-bit float WAV"));
        }
        Ok(Self {
            rate: rate.into(),
            channels: channels as usize,
            width: (bits / 8) as usize,
            float: kind == 3,
        })
    }

    fn sample(self, b: &[u8]) -> io::Result<f32> {
        let v = match self.width {
            1 => (b[0] as f32 - 128.0) / 128.0,
            2 => (u16le(b) as i16) as f32 / 32768.0,
            3 => i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2147483648.0,
            _ if self.float => f32::from_bits(u32le(b)),
            _ => (u32le(b) as i32) as f32 / 2147483648.0,
        };
        if !v.is_finite() {
            return Err(invalid("non-finite WAV sample"));
        }
        Ok(v)
    }

    fn mono_and_peaks(self, frame: &[u8]) -> io::Result<(f32, [f32; 2])> {
        let mut sum = 0.0;
        let mut peaks = [f32::INFINITY, f32::NEG_INFINITY];
        for b in frame.chunks_exact(self.width) {
            let sample = self.sample(b)?;
            peaks[0] = peaks[0].min(sample);
            peaks[1] = peaks[1].max(sample);
            sum += sample.clamp(-1., 1.);
        }
        Ok((sum / self.channels as f32, peaks))
    }
}

pub struct Wav<R> {
    reader: R,
    format: Format,
    frames: u64,
    output_rate: u64,
}

/// Min and max values in consecutive 10 ms bins of the original time axis.
#[derive(Debug, Default)]
pub struct Waveform {
    pub peaks: Vec<[f32; 2]>,
}

/// Interleaved source samples at their original rate and channel count.
/// Dropping the receiver stops the reader, including while its queue is full.
pub struct SourcePreview {
    pub sample_rate: u32,
    pub channels: usize,
    pub blocks: Receiver<io::Result<Vec<f32>>>,
}

impl<R: Read + Seek + Send + 'static> Wav<R> {
    /// Start a separate read of the linked WAV at the given source time.
    /// Three 20 ms blocks bound the queue even if the mixer is paused.
    pub fn preview(mut self, start_us: u64) -> io::Result<SourcePreview> {
        let format = self.format;
        let stride = format.channels * format.width;
        let start = (start_us.saturating_mul(format.rate) / 1_000_000).min(self.frames);
        self.reader
            .seek(SeekFrom::Current((start * stride as u64) as i64))?;
        let (sender, blocks) = sync_channel(3);
        std::thread::Builder::new()
            .name("amp-wav-preview".into())
            .spawn(move || {
                let mut left = self.frames - start;
                let chunk = format.rate / 50;
                let mut bytes = vec![0; chunk as usize * stride];
                while left > 0 {
                    let frames = left.min(chunk);
                    let block = &mut bytes[..frames as usize * stride];
                    let samples: io::Result<Vec<_>> =
                        self.reader.read_exact(block).and_then(|()| {
                            block
                                .chunks_exact(format.width)
                                .map(|v| format.sample(v))
                                .collect()
                        });
                    let failed = samples.is_err();
                    if sender.send(samples).is_err() || failed {
                        break;
                    }
                    left -= frames;
                }
            })?;
        Ok(SourcePreview {
            sample_rate: format.rate as u32,
            channels: format.channels,
            blocks,
        })
    }
}

impl<R: Read + Seek> Wav<R> {
    pub fn open(mut reader: R) -> io::Result<Self> {
        let file_size = reader.seek(SeekFrom::End(0))?;
        reader.rewind()?;
        let mut header = [0; 12];
        reader.read_exact(&mut header)?;
        let riff_end = 8 + u32le(&header[4..]) as u64;
        if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" || riff_end > file_size {
            return Err(invalid("invalid or truncated WAV header"));
        }
        let mut format = None;
        let mut data = None;
        let mut pos = 12;
        while pos + 8 <= riff_end {
            reader.seek(SeekFrom::Start(pos))?;
            reader.read_exact(&mut header[..8])?;
            let size = u32le(&header[4..]) as u64;
            pos += 8;
            if pos + size > riff_end {
                return Err(invalid("truncated WAV chunk"));
            }
            match &header[..4] {
                b"fmt " => {
                    let mut bytes = [0; 40];
                    let len = size.min(40) as usize;
                    reader.read_exact(&mut bytes[..len])?;
                    format = Some(Format::parse(&bytes[..len])?);
                }
                b"data" => data = Some((pos, size)),
                _ => {}
            }
            if let (Some(format), Some((offset, len))) = (format, data) {
                let stride = (format.width * format.channels) as u64;
                let frames = len / stride;
                if len % stride != 0 || frames == 0 || frames > MAX_DURATION * format.rate {
                    return Err(invalid("empty, incomplete or excessively long WAV data"));
                }
                reader.seek(SeekFrom::Start(offset))?;
                return Ok(Self {
                    reader,
                    format,
                    frames,
                    output_rate: MODEL_RATE,
                });
            }
            pos += size + size % 2;
        }
        Err(invalid("WAV needs a format and data chunk"))
    }
}

impl<R: Read> Wav<R> {
    /// The desktop decoder produces interleaved, little-endian floats without
    /// a RIFF header. Reuse exactly the same downmix and polyphase filter.
    pub(super) fn decoded(reader: R, rate: u32, channels: usize, frames: u64) -> Self {
        Self {
            reader,
            format: Format {
                rate: rate.into(),
                channels,
                width: 4,
                float: true,
            },
            frames,
            output_rate: MODEL_RATE,
        }
    }

    pub(super) fn boxed(self) -> Wav<Box<dyn Read + Send>>
    where
        R: Send + 'static,
    {
        Wav {
            reader: Box::new(self.reader),
            format: self.format,
            frames: self.frames,
            output_rate: self.output_rate,
        }
    }

    pub(super) fn source_rate(&self) -> u32 {
        self.format.rate as u32
    }

    pub fn duration_us(&self) -> u64 {
        (self.frames * 1_000_000 + self.format.rate / 2) / self.format.rate
    }

    /// Choose the mono PCM rate requested by a local provider. Preview and
    /// duration always use the source clock. The built-in worker keeps 16 kHz.
    pub fn with_output_rate(mut self, rate: u32) -> io::Result<Self> {
        if !SAMPLE_RATES.contains(&rate) {
            return Err(invalid("Unsupported output sample rate."));
        }
        self.output_rate = rate.into();
        Ok(self)
    }

    pub fn sample_count(&self) -> u64 {
        (self.frames * self.output_rate).div_ceil(self.format.rate)
    }

    /// Stream mono float samples at the selected rate without any full-length
    /// copies. The symmetric kernel is centered at the source timestamp.
    pub fn stream(mut self, mut output: impl Write, cancel: &AtomicBool) -> io::Result<Waveform> {
        let mut waveform = Waveform::default();
        let rate = self.format.rate;
        let stride = self.format.width * self.format.channels;
        // Limit expansion to about 16K output frames per block even for
        // extreme ratios. The last block also includes the filter tail.
        let block_frames = (BLOCK as u64).min(BLOCK as u64 * 4 * rate / self.output_rate);
        let mut buffer = vec![0; block_frames as usize * stride];
        let mut resampler = Resampler::new(rate, self.output_rate);
        let mut consumed = 0u64;
        let mut encoded = Vec::with_capacity(BLOCK * 16);
        while consumed < self.frames {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            let frames = (self.frames - consumed).min(block_frames) as usize;
            let block = &mut buffer[..frames * stride];
            self.reader.read_exact(block)?;
            for bytes in block.chunks_exact(stride) {
                let (sample, [min, max]) = self.format.mono_and_peaks(bytes)?;
                let bin = (consumed * 100 / rate) as usize;
                if bin == waveform.peaks.len() {
                    waveform.peaks.push([min, max]);
                } else {
                    let peak = &mut waveform.peaks[bin];
                    peak[0] = peak[0].min(min);
                    peak[1] = peak[1].max(max);
                }
                resampler.push(sample);
                consumed += 1;
            }
            encoded.clear();
            resampler.encode(consumed == self.frames, &mut encoded);
            output.write_all(&encoded)?;
        }
        output.flush()?;
        Ok(waveform)
    }
}

/// Import and the streaming fallback must produce identical input, even
/// though the decoder and the pipe writer use different block sizes.
pub(super) struct Resampler {
    filter: Filter,
    window: Vec<f32>,
    rate: u64,
    base: u64,
    produced: u64,
}

impl Resampler {
    pub fn new(rate: u64, output_rate: u64) -> Self {
        let filter = Filter::new(rate, output_rate);
        Self {
            window: vec![0.; filter.radius],
            filter,
            rate,
            base: 0,
            produced: 0,
        }
    }

    pub fn push(&mut self, sample: f32) {
        self.window.push(sample);
    }

    pub fn push_interleaved(&mut self, samples: &[f32], channels: usize) {
        let clamp = |v: f32| v.clamp(-1., 1.);
        // Match Format::mono_and_peaks, including the initial addition to
        // positive zero. The common layouts avoid a loop for every frame.
        match channels {
            1 => self.window.extend(samples.iter().map(|&v| 0. + clamp(v))),
            2 => self.window.extend(
                samples
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&[l, r]| (0. + clamp(l) + clamp(r)) * 0.5),
            ),
            _ => self.window.extend(
                samples
                    .chunks_exact(channels)
                    .map(|frame| frame.iter().fold(0., |sum, &v| sum + clamp(v)) / channels as f32),
            ),
        }
    }

    pub fn encode(&mut self, last: bool, encoded: &mut Vec<u8>) {
        let radius = self.filter.radius;
        let consumed = self.base + (self.window.len() - radius) as u64;
        if last {
            self.window.resize(self.window.len() + radius, 0.);
        }
        let output_rate = self.filter.output_rate;
        let count = (consumed * output_rate).div_ceil(self.rate);
        while self.produced < count {
            let time = self.produced * self.rate;
            let center = time / output_rate;
            if !last && center + radius as u64 >= consumed {
                break;
            }
            let index = (center - self.base) as usize;
            let sample = self
                .filter
                .sample(&self.window[index..], time % output_rate);
            encoded.extend_from_slice(&sample.to_le_bytes());
            self.produced += 1;
        }
        if !last {
            let next = self.produced * self.rate / output_rate;
            self.window.drain(..(next - self.base) as usize);
            self.base = next;
        }
    }
}

// Windowed sinc low-pass filter. Reuse polyphase coefficients instead of
// calculating trigonometric functions per sample. Integer source positions
// avoid accumulated drift at rates like 44.1 kHz.
struct Filter {
    output_rate: u64,
    radius: usize,
    phases: Vec<Vec<f32>>,
}
impl Filter {
    fn new(rate: u64, output_rate: u64) -> Self {
        if rate == output_rate {
            return Self {
                output_rate,
                radius: 0,
                phases: vec![vec![1.0]],
            };
        }
        let scale = (output_rate as f64 / rate as f64).min(1.0);
        let radius = (12.0 / scale).ceil() as usize;
        let mut a = rate;
        let mut b = output_rate;
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let count = (output_rate / a).min(1024);
        let phases = (0..count)
            .map(|phase| {
                let mut taps: Vec<_> = (0..=2 * radius)
                    .map(|j| {
                        let x = j as f64 - radius as f64 - phase as f64 / count as f64;
                        if x.abs() >= radius as f64 {
                            return 0.;
                        }
                        let window = 0.5 + 0.5 * (PI * x / radius as f64).cos();
                        let t = PI * x * 0.94 * scale;
                        (window * if t == 0. { 1. } else { t.sin() / t }) as f32
                    })
                    .collect();
                let sum: f32 = taps.iter().sum();
                for x in &mut taps {
                    *x /= sum;
                }
                taps
            })
            .collect();
        Self {
            output_rate,
            radius,
            phases,
        }
    }

    fn sample(&self, samples: &[f32], remainder: u64) -> f32 {
        let taps = &self.phases[(remainder * self.phases.len() as u64 / self.output_rate) as usize];
        taps.iter()
            .zip(&samples[..taps.len()])
            .map(|(k, v)| k * v)
            .sum()
    }
}
