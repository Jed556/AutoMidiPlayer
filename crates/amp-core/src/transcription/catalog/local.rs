//! A local add-on may describe sibling files and/or a loopback service.
//! Never turn a local catalog into a download request. Network policy and
//! approval of the exact service address belong to the desktop client.
use super::super::wav::SAMPLE_RATES;
use super::{
    https, text, valid_file_name, valid_id, valid_version, Capabilities, License, MAX_BYTES,
};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

pub const PCM: &str = "pcm-f32le-16000-mono";
pub const MAX_WEIGHTS: u64 = 16 * 1024 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub protocol_version: u32,
    pub template_version: String,
    pub version: String,
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub default_model: String,
    pub models: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub revision: String,
    pub license: License,
    pub capabilities: Capabilities,
    #[serde(default)]
    pub instruments: super::Instruments,
    pub input: Option<String>,
    #[serde(default)]
    pub packages: BTreeMap<String, super::WorkerPackage>,
    pub endpoint: Option<String>,
    pub privacy: Option<String>,
    pub retention: Option<String>,
    pub local_path: Option<String>,
    pub file_name: Option<String>,
    pub download_url: Option<String>,
    pub bytes: Option<u64>,
    pub sha256: Option<String>,
}

impl Entry {
    /// Each local provider requests one exact mono PCM rate. Keep a single
    /// spelling for each format because the input is part of its identity.
    pub fn sample_rate(&self) -> Option<u32> {
        sample_rate(self.input.as_deref()?)
    }
}

pub(super) fn sample_rate(input: &str) -> Option<u32> {
    let digits = input.strip_prefix("pcm-f32le-")?.strip_suffix("-mono")?;
    let rate = digits.parse::<u32>().ok()?;
    (SAMPLE_RATES.contains(&rate) && digits == rate.to_string()).then_some(rate)
}

fn label(s: &str) -> bool {
    text(s, 200) && !s.chars().any(char::is_control)
}

impl Manifest {
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        if data.len() as u64 > MAX_BYTES {
            return Err("Model manifest exceeds 1 MiB.".into());
        }
        let doc: Self =
            serde_json::from_slice(data).map_err(|e| format!("Invalid model manifest. {e}"))?;
        if doc.schema_version != 1
            || doc.protocol_version != 1
            || !valid_version(&doc.version)
            || !valid_version(&doc.template_version)
            || !valid_id(&doc.id)
            || !label(&doc.name)
            || !(1..=128).contains(&doc.models.len())
        {
            return Err("Expected a version 1 AMP model manifest and provider protocol.".into());
        }
        let mut ids = HashSet::new();
        let mut files = HashSet::new();
        for entry in &doc.models {
            if !valid_id(&entry.id)
                || !ids.insert(&entry.id)
                || !label(&entry.name)
                || !label(&entry.engine)
                || !label(&entry.revision)
                || !entry.license.valid()
            {
                return Err("Check the model IDs, names, revisions and license links.".into());
            }
            if let Some(endpoint) = &entry.endpoint {
                if entry.sample_rate().is_none()
                    || !entry.packages.is_empty()
                    || (entry.input.as_deref() != Some(PCM) && !endpoint.starts_with("http://"))
                    || [&entry.privacy, &entry.retention]
                        .into_iter()
                        .flatten()
                        .any(|term| !text(term, 2048) || term.chars().any(char::is_control))
                    || endpoint.len() > 2048
                    || endpoint.trim().is_empty()
                    || entry.local_path.is_some()
                    || entry.file_name.is_some()
                    || entry.download_url.is_some()
                    || entry.sha256.is_some()
                    || entry.bytes.is_some()
                {
                    return Err(format!(
                        "{} needs a service endpoint and mono float PCM. Hosted services require {PCM}.",
                        entry.name
                    ));
                }
                let names = entry.instruments.names();
                if entry.instruments.is_all()
                    || entry.capabilities.instrument_targeting == names.is_empty()
                    || names.len() > 256
                    || !names.iter().all(|n| label(n))
                    || names.iter().collect::<HashSet<_>>().len() != names.len()
                {
                    return Err(
                        "Declare unique instrument names only when targeting is supported.".into(),
                    );
                }
                continue;
            }
            let file = match (&entry.local_path, &entry.file_name, &entry.download_url) {
                (Some(name), None, None) => name,
                (None, Some(name), Some(url)) if https(url) => name,
                _ => return Err("Expected a localPath, a downloadable file or an endpoint.".into()),
            };
            if !file.ends_with(".gguf")
                || (entry.engine != "muscriptor.cpp"
                    && entry.packages.is_empty()
                    && entry.engine != "dettato.cpp")
            {
                return Err(format!(
                    "{} needs a compatible engine. Link a MuScriptor GGUF or add a local API.",
                    entry.name
                ));
            }
            if !valid_file_name(file)
                || !files.insert(file.to_ascii_lowercase())
                || (entry.input.is_some() && entry.sample_rate().is_none())
                || (entry.engine == "muscriptor.cpp"
                    && entry.input.as_deref().is_some_and(|s| s != PCM))
                || (entry.engine == "dettato.cpp"
                    && (entry.sample_rate() != Some(44_100)
                        || entry.capabilities.pause
                        || entry.capabilities.resume
                        || entry.capabilities.progressive))
                || !super::valid_packages(&entry.packages)
                || (entry.local_path.is_some()
                    && (!entry.packages.is_empty() || entry.engine != "muscriptor.cpp"))
                || entry.retention.is_some()
                || entry.privacy.is_some()
                || !entry
                    .instruments
                    .valid_native(entry.capabilities.instrument_targeting)
                || !matches!(entry.bytes, Some(1..=MAX_WEIGHTS))
                || !entry.sha256.as_ref().is_some_and(|d| {
                    d.len() == 64
                        && d.bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                })
            {
                return Err(
                    "Expected a unique sibling GGUF file, its byte count and lowercase SHA-256."
                        .into(),
                );
            }
        }
        if !ids.contains(&doc.default_model) {
            return Err("The default model is missing from the manifest.".into());
        }
        Ok(doc)
    }
}
