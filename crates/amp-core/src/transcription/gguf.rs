//! Inspect loose files before they enter the picker. A .gguf suffix alone
//! says nothing about compatibility. This is the bounded v1 MuScriptor
//! checkpoint layout read by the pinned worker, not a general GGUF loader.
use super::catalog::{local::MAX_WEIGHTS, License};
use std::{collections::HashMap, fs::File, io::Read, path::Path};

const INVALID: &str = "Invalid or truncated MuScriptor GGUF checkpoint.";
const INCOMPATIBLE: &str =
    "Incompatible model. AMP needs a MuScriptor v1 GGUF or a local API for this engine.";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug)]
pub struct Metadata {
    pub name: Option<String>,
    pub license: Option<License>,
}

pub fn inspect(path: &Path) -> Result<Metadata> {
    let file = File::open(path).map_err(|_| "Cannot open this model file.")?;
    let size = file.metadata().map_err(|_| INVALID)?.len();
    if !(24..=MAX_WEIGHTS).contains(&size) {
        return Err(INVALID);
    }
    let mut header = Vec::new();
    file.take(1024 * 1024)
        .read_to_end(&mut header)
        .map_err(|_| INVALID)?;
    parse(&header, size)
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (bytes, tail) = self.0.split_at_checked(n).ok_or(INVALID)?;
        self.0 = tail;
        Ok(bytes)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn string(&mut self) -> Result<&'a str> {
        let length = usize::try_from(self.u64()?).map_err(|_| INVALID)?;
        std::str::from_utf8(self.take(length)?).map_err(|_| INVALID)
    }

    fn value(&mut self, kind: u32, array: bool) -> Result<Value<'a>> {
        match kind {
            4..=6 => return Ok(Value::Number(kind, self.u32()?)),
            8 => return self.string().map(Value::String),
            9 if !array => {
                let item = self.u32()?;
                let count = self.u64()?;
                if count > 65536 {
                    return Err(INVALID);
                }
                for _ in 0..count {
                    self.value(item, true)?;
                }
            }
            0 | 1 | 7 => {
                self.take(1)?;
            }
            2 | 3 => {
                self.take(2)?;
            }
            10..=12 => {
                self.take(8)?;
            }
            _ => return Err(INVALID),
        }
        Ok(Value::Other)
    }
}

enum Value<'a> {
    String(&'a str),
    Number(u32, u32),
    Other,
}

fn parse(header: &[u8], size: u64) -> Result<Metadata> {
    let mut r = Reader(header);
    if r.take(4)? != b"GGUF" || r.u32()? != 3 {
        return Err(INCOMPATIBLE);
    }
    let tensors = r.u64()?;
    let pairs = r.u64()?;
    if tensors > 2048 || pairs > 4096 {
        return Err(INVALID);
    }
    let mut meta = HashMap::new();
    for _ in 0..pairs {
        let key = r.string()?;
        let kind = r.u32()?;
        if meta.insert(key, r.value(kind, false)?).is_some() {
            return Err(INVALID);
        }
    }
    let label = |name: &str| match meta.get(name) {
        Some(Value::String(s)) if !s.trim().is_empty() && !s.chars().any(char::is_control) => {
            Some(*s)
        }
        _ => None,
    };
    let number = |key: &str| match meta.get(format!("muscriptor.{key}").as_str()) {
        Some(Value::Number(5, n)) if (1..=65536).contains(n) => Ok(u64::from(*n)),
        _ => Err(INCOMPATIBLE),
    };
    if label("general.architecture") != Some("muscriptor")
        || number("format_version")? != 1
        || number("audio.sample_rate")? != 16000
        || number("audio.frame_rate")? != 100
        || number("audio.hop_length")? != 160
        || number("vocab_size")? != 1395
        || number("initial_token_id")? != 1395
        || number("logit_mask_start")? != 1393
    {
        return Err(INCOMPATIBLE);
    }
    for key in [
        "attention.layer_norm_epsilon",
        "position_embedding.max_period",
        "audio.log_eps",
    ] {
        let Some(Value::Number(6, bits)) = meta.get(format!("muscriptor.{key}").as_str()) else {
            return Err(INCOMPATIBLE);
        };
        let x = f32::from_bits(*bits);
        if !x.is_finite() || x <= 0. {
            return Err(INVALID);
        }
    }
    let dim = number("embedding_length")?;
    let blocks = number("block_count")?;
    let ffn = number("feed_forward_length")?;
    let fft = number("audio.n_fft")?;
    let mels = number("audio.n_mels")?;
    if dim != number("attention.head_count")? * number("attention.head_dim")?
        || tensors != 10 + 8 * blocks
        || !fft.is_power_of_two()
    {
        return Err(INCOMPATIBLE);
    }

    let mut shapes = HashMap::new();
    let mut ranges = Vec::new();
    for _ in 0..tensors {
        let name = r.string()?;
        let axes = r.u32()?;
        if !(1..=2).contains(&axes) {
            return Err(INVALID);
        }
        let mut shape = [1; 2];
        for axis in &mut shape[..axes as usize] {
            *axis = r.u64()?;
        }
        let width = match r.u32()? {
            0 => 4,
            1 => 2,
            _ => return Err(INCOMPATIBLE),
        };
        let offset = r.u64()?;
        let end = shape[0]
            .checked_mul(shape[1])
            .and_then(|n| n.checked_mul(width))
            .and_then(|bytes| offset.checked_add(bytes))
            .ok_or(INVALID)?;
        if shapes.insert(name, shape).is_some() {
            return Err(INVALID);
        }
        ranges.push((offset, end));
    }
    let align = match meta.get("general.alignment") {
        None => 32,
        Some(Value::Number(4, n)) if n.is_power_of_two() && *n <= 4096 => u64::from(*n),
        _ => return Err(INVALID),
    };
    let base = ((header.len() - r.0.len()) as u64).next_multiple_of(align);
    ranges.sort_unstable();
    let mut previous = 0;
    for (start, end) in ranges {
        if start < previous || start % align != 0 || end > size.saturating_sub(base) {
            return Err(INVALID);
        }
        previous = end;
    }
    for (name, shape) in [
        ("cond.dataset_name.weight", [dim, 5]),
        ("cond.instrument_group.weight", [dim, 1001]),
        ("cond.mel_fb.weight", [fft / 2 + 1, mels]),
        ("cond.stft_window", [fft, 1]),
        ("cond.proj.bias", [dim, 1]),
        ("cond.proj.weight", [mels, dim]),
        ("token_embd.weight", [dim, 1396]),
        ("output.weight", [dim, 1395]),
        ("output_norm.bias", [dim, 1]),
        ("output_norm.weight", [dim, 1]),
    ] {
        if shapes.get(name) != Some(&shape) {
            return Err(INCOMPATIBLE);
        }
    }
    for layer in 0..blocks {
        for (name, shape) in [
            ("ffn_up.weight", [dim, ffn]),
            ("ffn_down.weight", [ffn, dim]),
            ("attn_norm.bias", [dim, 1]),
            ("attn_norm.weight", [dim, 1]),
            ("ffn_norm.bias", [dim, 1]),
            ("ffn_norm.weight", [dim, 1]),
            ("attn_qkv.weight", [dim, 3 * dim]),
            ("attn_out.weight", [dim, dim]),
        ] {
            if shapes.get(format!("blk.{layer}.{name}").as_str()) != Some(&shape) {
                return Err(INCOMPATIBLE);
            }
        }
    }
    let license = label("general.license")
        .zip(label("general.license.link"))
        .map(|(id, url)| License {
            id: id.to_owned(),
            url: url.to_owned(),
            notice_url: url.to_owned(),
            attribution: label("general.author")
                .unwrap_or("GGUF metadata")
                .to_owned(),
        })
        .filter(License::valid);
    Ok(Metadata {
        name: label("general.name")
            .filter(|n| n.chars().count() <= 200)
            .map(String::from),
        license,
    })
}
