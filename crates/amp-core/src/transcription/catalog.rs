//! The local release manifest is data. It never chooses the helper executable.
//! The caller owns I/O and persistence, so an offline job never refreshes a catalog.
use super::TranscriptionError;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs::File, io::Read, path::Path, time::Duration};

pub mod local;

pub const DEFAULT_CATALOG_URL: &str =
    "https://github.com/Jed556/amp-model-default/releases/latest/download/manifest.json";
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
    pub default_model: String,
    pub models: Vec<Model>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub revision: String,
    pub file_name: String,
    pub download_url: String,
    pub bytes: u64,
    pub sha256: String,
    pub license: License,
    pub capabilities: Capabilities,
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

fn valid_id(s: &str) -> bool {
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

fn valid_file_name(name: &str) -> bool {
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
            && (self.engine != "muscriptor.cpp" || self.file_name.ends_with(".gguf"))
            && [&self.name, &self.engine, &self.revision]
                .iter()
                .all(|s| text(s, 200))
            && self.license.valid()
            && https(&self.download_url)
            && (1..=9_007_199_254_740_991).contains(&self.bytes)
            && self.sha256.len() == 64
            && self
                .sha256
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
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
        if candidate.id != "default" {
            return Err(TranscriptionError::Manifest(
                "unexpected Default catalog identity".into(),
            ));
        }
        Ok(Some(candidate))
    }
}
