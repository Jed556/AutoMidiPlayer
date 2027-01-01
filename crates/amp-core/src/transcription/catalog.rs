//! Catalogs describe weights and signed platform packages, never commands.
//! The caller owns I/O and persistence, so an offline job never refreshes a catalog.
use super::TranscriptionError;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs::File,
    io::Read,
    path::Path,
    time::Duration,
};

pub mod local;

pub const MUSCRIPTOR_CATALOG_URL: &str =
    "https://github.com/Jed556/amp-model-muscriptor/releases/latest/download/manifest.json";
pub const DETTATO_CATALOG_URL: &str =
    "https://github.com/Jed556/amp-model-dettato/releases/latest/download/manifest.json";
pub const DEFAULT_CATALOG_URL: &str = MUSCRIPTOR_CATALOG_URL;
pub const MAX_BYTES: u64 = 1024 * 1024;
pub const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Model catalogs are checked on page entry. There is no background timer.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RefreshInterval {
    #[default]
    EveryOpen,
    #[serde(rename = "10min")]
    TenMinutes,
    Hourly,
    Daily,
    Weekly,
    Manual,
}

impl RefreshInterval {
    pub fn from_setting(value: &serde_json::Value) -> Option<Self> {
        value.as_str()?;
        Self::deserialize(value).ok()
    }

    pub fn due(self, since_success: Option<Duration>) -> bool {
        let interval = match self {
            Self::EveryOpen => return true,
            Self::TenMinutes => Duration::from_secs(10 * 60),
            Self::Hourly => Duration::from_secs(60 * 60),
            Self::Daily => DAY,
            Self::Weekly => DAY * 7,
            Self::Manual => return false,
        };
        since_success.is_none_or(|age| age >= interval)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Catalog {
    pub schema_version: u32,
    pub protocol_version: u32,
    pub template_version: String,
    pub version: String,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub default_model: String,
    pub models: Vec<Model>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub engine: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub packages: BTreeMap<String, WorkerPackage>,
    #[serde(default, skip_serializing_if = "Instruments::is_unspecified")]
    pub instruments: Instruments,
    pub revision: String,
    pub file_name: String,
    pub download_url: String,
    pub bytes: u64,
    pub sha256: String,
    pub license: License,
    pub capabilities: Capabilities,
}

/// Native models may defer to the engine's runtime list. Preserve the
/// distinction between that choice and a catalog predating this field.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Instruments {
    #[default]
    #[serde(skip)]
    Unspecified,
    All,
    #[serde(untagged)]
    Names(Vec<String>),
}

impl<'de> Deserialize<'de> for Instruments {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Selection {
            Mode(String),
            Names(Vec<String>),
        }
        match Selection::deserialize(deserializer)? {
            Selection::Mode(s) if s == "all" => Ok(Self::All),
            Selection::Mode(_) => Err(serde::de::Error::custom("expected all or instrument names")),
            Selection::Names(names) => Ok(Self::Names(names)),
        }
    }
}

impl Instruments {
    pub fn is_unspecified(&self) -> bool {
        matches!(self, Self::Unspecified)
    }

    pub fn is_all(&self) -> bool {
        matches!(self, Self::All)
    }

    pub fn names(&self) -> &[String] {
        match self {
            Self::Names(names) => names,
            _ => &[],
        }
    }

    pub fn into_names(self) -> Vec<String> {
        match self {
            Self::Names(names) => names,
            _ => vec![],
        }
    }

    fn valid_native(&self, targeting: bool) -> bool {
        match self {
            Self::Unspecified => true,
            Self::All => targeting,
            Self::Names(names) => targeting && !names.is_empty() && valid_targets(names),
        }
    }
}

/// Worker sessions encode the count and each ASCII target length in one byte.
pub fn valid_targets(names: &[String]) -> bool {
    names.len() <= u8::MAX as usize
        && names.iter().all(|name| {
            (1..=64).contains(&name.len())
                && name.bytes().all(|b| b == b'_' || b.is_ascii_lowercase())
        })
        && names.iter().collect::<HashSet<_>>().len() == names.len()
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerPackage {
    pub download_url: String,
    pub bytes: u64,
    pub sha256: String,
    pub worker_bytes: u64,
    pub worker_sha256: String,
    pub signature: String,
}

pub const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;

fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn valid_packages(packages: &BTreeMap<String, WorkerPackage>) -> bool {
    packages.len() <= 32
        && packages.iter().all(|(target, p)| {
            !target.is_empty()
                && target.len() <= 80
                && target
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                && https(&p.download_url)
                && (1..=MAX_PACKAGE_BYTES).contains(&p.bytes)
                && (1..=MAX_PACKAGE_BYTES).contains(&p.worker_bytes)
                && digest(&p.sha256)
                && digest(&p.worker_sha256)
                && p.signature.len() == 88
                && p.signature.is_ascii()
        })
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct License {
    pub id: String,
    pub url: String,
    pub attribution: String,
    pub notice_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Capabilities {
    pub progressive: bool,
    pub pause: bool,
    pub resume: bool,
    pub cancel: bool,
    pub instrument_targeting: bool,
}

/// Catalog and model IDs, including those requested in a model link.
pub fn valid_id(s: &str) -> bool {
    s.len() <= 63
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn valid_version(s: &str) -> bool {
    s.split('.').count() == 3
        && s.split('.').all(|n| {
            !n.is_empty()
                && (n == "0" || !n.starts_with('0'))
                && n.bytes().all(|c| c.is_ascii_digit())
        })
}

/// A single portable file name, safe to resolve beside a linked manifest.
pub fn valid_file_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let reserved = matches!(stem.as_str(), "aux" | "nul" | "con" | "prn")
        || matches!(
            stem.as_bytes(),
            [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
        );
    !reserved
        && !name.eq_ignore_ascii_case("manifest.json")
        && !name.ends_with('.')
        && name.len() <= 160
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
}

// Metadata check only. A downloader must additionally validate each redirect.
fn https(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    !host.is_empty()
        && !host.contains('@')
        && url.len() <= 2048
        && !url.contains(['#', '\\'])
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn text(s: &str, limit: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= limit
}

impl License {
    pub fn valid(&self) -> bool {
        text(&self.id, 200)
            && text(&self.attribution, 2048)
            && https(&self.url)
            && https(&self.notice_url)
    }
}

impl Model {
    pub fn sample_rate(&self) -> Option<u32> {
        local::sample_rate(self.input.as_deref().unwrap_or(local::PCM))
    }

    /// Catalog descriptions and release URLs can change without replacing a model.
    pub fn same_weights(&self, other: &Self) -> bool {
        self.id == other.id
            && self.engine == other.engine
            && self.revision == other.revision
            && self.bytes == other.bytes
            && self.sha256 == other.sha256
    }

    pub fn valid(&self) -> bool {
        valid_id(&self.id)
            && valid_file_name(&self.file_name)
            && (self.engine != "muscriptor.cpp"
                || (self.file_name.ends_with(".gguf") && self.sample_rate() == Some(16_000)))
            && (self.engine != "dettato.cpp"
                || (self.file_name.ends_with(".gguf")
                    && self.sample_rate() == Some(44_100)
                    && !self.capabilities.pause
                    && !self.capabilities.resume
                    && !self.capabilities.progressive))
            && self.sample_rate().is_some()
            && self
                .instruments
                .valid_native(self.capabilities.instrument_targeting)
            && valid_packages(&self.packages)
            && !self.engine.chars().any(char::is_control)
            && [&self.name, &self.engine, &self.revision]
                .iter()
                .all(|s| text(s, 200))
            && self.license.valid()
            && https(&self.download_url)
            && (1..=9_007_199_254_740_991).contains(&self.bytes)
            && digest(&self.sha256)
    }
}

impl Catalog {
    pub fn open(path: &Path) -> Result<Self, TranscriptionError> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        Self::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, TranscriptionError> {
        use TranscriptionError::Manifest;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Manifest("catalog exceeds 1 MiB".into()));
        }
        let catalog: Self = serde_json::from_slice(bytes).map_err(|e| Manifest(e.to_string()))?;
        if catalog.schema_version != 1
            || catalog.protocol_version != 1
            || !valid_version(&catalog.version)
            || !valid_version(&catalog.template_version)
            || !valid_id(&catalog.id)
            || !text(&catalog.name, 200)
            || !(1..=128).contains(&catalog.models.len())
        {
            return Err(Manifest(
                "expected a v1 catalog with a stable version".into(),
            ));
        }
        let mut ids = HashSet::new();
        let mut files = HashSet::new();
        for model in &catalog.models {
            if !model.valid()
                || !ids.insert(model.id.as_str())
                || !files.insert(model.file_name.to_ascii_lowercase())
            {
                return Err(Manifest(format!(
                    "invalid or duplicate entry for {}",
                    model.id
                )));
            }
        }
        if !ids.contains(catalog.default_model.as_str()) {
            return Err(Manifest("unknown default model".into()));
        }
        Ok(catalog)
    }

    /// Check the stable release asset using the default schedule. Pass no age
    /// when the most recent attempt failed or was interrupted.
    /// Return a validated candidate so failures cannot overwrite the active copy.
    pub fn check_default(
        since_success: Option<Duration>,
        manual: bool,
        fetch: impl FnOnce(&str) -> std::io::Result<Vec<u8>>,
    ) -> Result<Option<Self>, TranscriptionError> {
        if !manual && !RefreshInterval::default().due(since_success) {
            return Ok(None);
        }
        let candidate = Self::parse(&fetch(DEFAULT_CATALOG_URL)?)?;
        if !matches!(candidate.id.as_str(), "muscriptor" | "default") {
            return Err(TranscriptionError::Manifest(
                "unexpected Default catalog identity".into(),
            ));
        }
        Ok(Some(candidate))
    }
}
