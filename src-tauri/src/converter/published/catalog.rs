//! Published catalogs reuse the v1 schema. A catalog is validated in full
//! before it replaces a previous revision, including currently unselected entries.
use super::*;
use amp_core::transcription::catalog::{local::Manifest, Capabilities, License, Model};
use serde_json::json;

pub(in crate::converter) struct Catalog {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub version: String,
    pub default_model: String,
    pub entries: Vec<Entry>,
}

pub(in crate::converter) enum Entry {
    Weights(Box<Model>),
    Remote(Box<Service>),
}

#[derive(Clone)]
pub(in crate::converter) struct Service {
    pub catalog: String,
    pub provider: String,
    pub endpoint: String,
    pub id: String,
    pub name: String,
    pub revision: String,
    pub digest: String,
    pub capabilities: Capabilities,
    pub instruments: Vec<String>,
    pub privacy: Option<String>,
    pub retention: Option<String>,
    pub license: License,
}

impl Catalog {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let manifest = Manifest::parse(bytes)?;
        let mut entries = Vec::new();
        for m in manifest.models {
            if let Some(address) = m.endpoint {
                let endpoint = urls::endpoint(&address)?;
                // The upload offer binds the exact destination, displayed terms,
                // settings and model identity, independently of release tags.
                let payload = serde_json::to_vec(&(
                    "amp-hosted/1",
                    &manifest.id,
                    &manifest.name,
                    &m.id,
                    &m.name,
                    &m.engine,
                    &m.revision,
                    &endpoint,
                    &m.input,
                    &m.capabilities,
                    m.instruments.names(),
                    &m.privacy,
                    &m.retention,
                    &m.license,
                ))
                .map_err(|e| e.to_string())?;
                entries.push(Entry::Remote(Box::new(Service {
                    catalog: manifest.id.clone(),
                    provider: manifest.name.clone(),
                    endpoint,
                    id: m.id,
                    name: m.name,
                    revision: m.revision,
                    digest: hex(&Sha256::digest(payload)),
                    capabilities: m.capabilities,
                    instruments: m.instruments.into_names(),
                    privacy: m.privacy,
                    retention: m.retention,
                    license: m.license,
                })));
            } else {
                let download_url = m
                    .download_url
                    .ok_or("Published add-ons cannot refer to files on this computer.")?;
                urls::weight(&download_url)?;
                for package in m.packages.values() {
                    urls::weight(&package.download_url)?;
                }
                let model = Model {
                    id: m.id,
                    name: m.name,
                    engine: m.engine,
                    input: m.input,
                    packages: m.packages,
                    instruments: m.instruments,
                    revision: m.revision,
                    file_name: m.file_name.ok_or("Missing download file name.")?,
                    download_url,
                    bytes: m.bytes.ok_or("Missing model byte count.")?,
                    sha256: m.sha256.ok_or("Missing SHA-256.")?,
                    license: m.license,
                    capabilities: m.capabilities,
                };
                if !model.valid() {
                    return Err("The published model information is incomplete.".into());
                }
                entries.push(Entry::Weights(Box::new(model)));
            }
        }
        Ok(Self {
            id: manifest.id,
            name: manifest.name,
            icon: manifest.icon,
            version: manifest.version,
            default_model: manifest.default_model,
            entries,
        })
    }

    pub fn lookup(self, key: &str) -> Result<Entry> {
        self.entries
            .into_iter()
            .find(|e| e.id() == short_id(key))
            .ok_or_else(|| "The selected model is missing from this catalog.".into())
    }
}

impl Entry {
    pub(super) fn id(&self) -> &str {
        match self {
            Self::Weights(m) => &m.id,
            Self::Remote(m) => &m.id,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::converter) struct Choice {
    entry: serde_json::Value,
    installed: Option<super::super::models::Installed>,
    #[serde(flatten)]
    plan: super::super::packages::Plan,
    in_use: bool,
    published: Details,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Details {
    source: String,
    name: String,
    version: String,
    endpoint: Option<String>,
    instruments: Vec<String>,
    privacy: Option<String>,
    retention: Option<String>,
    error: Option<String>,
}

impl Listing {
    pub(super) fn extend(
        &mut self,
        store: &Store,
        source: &str,
        record: &Record,
        used: &HashSet<Revision>,
        offline: &std::collections::HashMap<String, String>,
    ) -> Result<()> {
        let mut summary = Summary {
            source: source.into(),
            url: record.url.clone(),
            name: record.url.clone(),
            default_model: None,
            error: record.check.error.clone(),
            count: 0,
            in_use: used.iter().any(|r| r.source == source),
        };
        if let Some(mut catalog) = record.catalog()? {
            self.icons.add(source, catalog.icon.as_deref());
            summary.name = catalog.name.clone();
            summary.default_model = Some(catalog.default_model);
            let library = store.installations(&format!("{source}:weights"))?;
            let files = library.receipts().unwrap_or_else(|e| {
                summary.error = Some(e);
                vec![]
            });
            // A publisher can retire an entry. Keep installed weights visible
            // for offline playback and explicit deletion.
            for installed in files.iter().filter(|i| i.current) {
                if !catalog.entries.iter().any(|e| e.id() == installed.model.id) {
                    catalog
                        .entries
                        .push(Entry::Weights(Box::new(installed.model.clone())));
                }
            }
            summary.count = catalog.entries.len();
            for entry in catalog.entries {
                let id = format!("{source}:{}", entry.id());
                let mut details = Details {
                    source: source.into(),
                    name: catalog.name.clone(),
                    version: catalog.version.clone(),
                    endpoint: None,
                    instruments: vec![],
                    privacy: None,
                    retention: None,
                    error: None,
                };
                let (entry, installed, plan, in_use) = match entry {
                    Entry::Weights(mut model) => {
                        let mut installed = files
                            .iter()
                            .find(|f| f.current && f.model.id == model.id)
                            .cloned();
                        let plan = super::super::packages::plan(
                            &library.root,
                            installed.as_ref().map(|f| &f.model),
                            &model,
                        );
                        let used = installed
                            .as_ref()
                            .is_some_and(|f| used.contains(&library.revision(&f.model)));
                        model.id = id.clone();
                        if let Some(item) = &mut installed {
                            item.model.id = id;
                        }
                        (json!(model), installed, plan, used)
                    }
                    Entry::Remote(service) => {
                        details.error = offline.get(&service.digest).cloned();
                        details.endpoint = Some(service.endpoint);
                        details.instruments = service.instruments;
                        details.privacy = service.privacy;
                        details.retention = service.retention;
                        let used = used.iter().any(|r| r.model == id);
                        (
                            json!({"id":id, "name":service.name, "bytes":0, "revision":service.revision,
                            "sha256":service.digest,"capabilities":service.capabilities,
                            "license":service.license}),
                            None,
                            Default::default(),
                            used,
                        )
                    }
                };
                self.choices.push(Choice {
                    entry,
                    installed,
                    plan,
                    in_use,
                    published: details,
                });
            }
        }
        self.sources.push(summary);
        Ok(())
    }
}
