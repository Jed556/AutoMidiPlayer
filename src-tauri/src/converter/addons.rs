//! Local models are first-class sources. The registry contains links and
//! explicit loopback approvals, never a copy of the user's model or audio.
//! Keep it outside Models so unpacking an add-on cannot grant approval.
mod discovery;
pub(super) mod http;
#[cfg(test)]
mod tests;

use super::{
    dir, lock,
    models::{Icons, Revision},
    read, write, Converter, Result,
};
use amp_core::transcription::{
    catalog::{Capabilities, License},
    ModelFile,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
enum Location {
    File(PathBuf),
    Address(String),
}

impl Location {
    fn key(&self) -> String {
        let bytes = serde_json::to_vec(self).expect("UTF-8 model location");
        format!("local:{}", super::hex(&Sha256::digest(bytes)))
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Model {
    id: String,
    name: String,
    revision: String,
    engine: String,
    bytes: u64,
    sha256: String,
    license: Option<License>,
    capabilities: Capabilities,
    instruments: Vec<String>,
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
    endpoint: Option<String>,
    // Keep broken file links unavailable across restarts, even before the
    // first scan completes. Connections must always be established afresh.
    #[serde(default)]
    error: Option<String>,
    #[serde(skip)]
    connected: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Source {
    location: Location,
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    version: String,
    default_model: String,
    models: Vec<Model>,
    approved: Option<String>,
}

#[derive(Default)]
pub(super) struct Listing {
    pub choices: Vec<Choice>,
    pub icons: Icons,
}

impl Source {
    fn model_key(&self, id: &str) -> String {
        format!("{}:{}:{id}", self.location.key(), self.id)
    }

    fn revision(&self, m: &Model) -> Revision {
        Revision {
            source: self.location.key(),
            model: self.model_key(&m.id),
            revision: m.revision.clone(),
            sha256: m.sha256.clone(),
        }
    }

    fn action_required(&self, m: &Model) -> bool {
        m.endpoint.is_some() && m.endpoint != self.approved
    }

    fn available(&self, m: &Model) -> bool {
        m.error.is_none() && (m.path.is_some() || (m.connected && !self.action_required(m)))
    }

    fn unavailable(&mut self, reason: String) {
        for m in &mut self.models {
            m.connected = false;
            m.error = Some(reason.clone());
        }
    }
}

// Expose only the model data needed by the picker. Never put a service
// address into a weight URL or pass it through the Default installer.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    entry: Entry,
    local: Details,
    in_use: bool,
}

#[derive(Serialize)]
struct Entry {
    id: String,
    name: String,
    revision: String,
    sha256: String,
    bytes: u64,
    capabilities: Capabilities,
    license: Option<License>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Details {
    source: String,
    name: String,
    version: String,
    endpoint: Option<String>,
    instruments: Vec<String>,
    requires_approval: bool,
    available: bool,
    error: Option<String>,
    count: usize,
}

pub(super) struct Resolved {
    pub revision: Revision,
    pub name: String,
    pub caps: Capabilities,
    pub runtime: Runtime,
    pub instruments: Vec<String>,
}

pub(super) enum Runtime {
    File(ModelFile),
    Api(Service),
}

pub(super) struct Service {
    pub endpoint: String,
    pub catalog: String,
    pub id: String,
    pub revision: String,
    pub digest: String,
    pub instruments: Vec<String>,
    pub caps: Capabilities,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Index {
    sources: Vec<Source>,
    ignored: HashSet<String>,
}

impl Index {
    fn find(&self, location: &Location) -> Option<&Source> {
        self.sources.iter().find(|s| s.location == *location)
    }

    fn insert(&mut self, source: Source) -> Result<String> {
        let key = source.model_key(&source.default_model);
        self.ignored.remove(&source.location.key());
        if let Some(old) = self
            .sources
            .iter_mut()
            .find(|s| s.location == source.location)
        {
            *old = source;
        } else {
            if self.sources.len() >= 128 {
                return Err("Remove an unused model add-on before adding another.".into());
            }
            self.sources.push(source);
        }
        Ok(key)
    }
}

#[derive(Default)]
pub(super) struct Registry {
    current: Mutex<Option<Index>>,
    changing: Mutex<()>,
}

impl Registry {
    fn with<T>(&self, root: &Path, f: impl FnOnce(&Index) -> Result<T>) -> Result<T> {
        let mut current = lock(&self.current)?;
        if current.is_none() {
            let path = dir(root, &["converter"])?.join("local-models.json");
            *current = Some(read::<Index>(&path)?.unwrap_or_default());
        }
        f(current.as_ref().unwrap())
    }

    pub fn listing(&self, root: &Path, used: &HashSet<Revision>) -> Result<Listing> {
        self.with(root, |index| {
            let mut result = Listing::default();
            for s in &index.sources {
                let source = s.location.key();
                result.icons.add(&source, s.icon.as_deref());
                let in_use = used.iter().any(|v| v.source == source);
                for m in &s.models {
                    result.choices.push(Choice {
                        entry: Entry {
                            id: format!("{source}:{}:{}", s.id, m.id),
                            name: m.name.clone(),
                            revision: m.revision.clone(),
                            sha256: m.sha256.clone(),
                            bytes: m.bytes,
                            capabilities: m.capabilities.clone(),
                            license: m.license.clone(),
                        },
                        local: Details {
                            source: source.clone(),
                            name: s.name.clone(),
                            version: s.version.clone(),
                            endpoint: m.endpoint.clone(),
                            instruments: m.instruments.clone(),
                            requires_approval: s.action_required(m),
                            available: s.available(m),
                            error: m.error.clone(),
                            count: s.models.len(),
                        },
                        in_use,
                    });
                }
            }
            Ok(result)
        })
    }

    pub fn resolve(&self, root: &Path, key: &str, digest: &str) -> Result<Resolved> {
        self.with(root, |index| {
            for source in &index.sources {
                let prefix = format!("{}:{}:", source.location.key(), source.id);
                let Some(id) = key.strip_prefix(&prefix) else {
                    continue;
                };
                let Some(m) = source.models.iter().find(|m| m.id == id) else {
                    continue;
                };
                if !source.available(m) || m.sha256 != digest {
                    return Err(
                        "The local model is unavailable or has changed. Refresh Models and check this version."
                            .into(),
                    );
                }
                let revision = source.revision(m);
                let runtime = match (&m.path, &m.endpoint) {
                    (Some(path), None) => {
                        if !super::regular_file(path)? || m.engine != "muscriptor.cpp" {
                            return Err(
                                "The linked MuScriptor file is missing. Restore it and refresh Models."
                                    .into(),
                            );
                        }
                        Runtime::File(ModelFile::linked(
                            path.clone(),
                            key.into(),
                            m.revision.clone(),
                            m.bytes,
                            digest.into(),
                        ))
                    }
                    (None, Some(endpoint)) if source.approved.as_ref() == Some(endpoint) => {
                        Runtime::Api(Service {
                            endpoint: endpoint.clone(),
                            catalog: source.id.clone(),
                            id: m.id.clone(),
                            revision: m.revision.clone(),
                            digest: m.sha256.clone(),
                            instruments: m.instruments.clone(),
                            caps: m.capabilities.clone(),
                        })
                    }
                    _ => return Err("Approve the local provider before converting.".into()),
                };
                return Ok(Resolved {
                    instruments: m.instruments.clone(),
                    revision,
                    name: m.name.clone(),
                    caps: m.capabilities.clone(),
                    runtime,
                });
            }
            Err("The linked model is missing. Add it again to continue.".into())
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Scan,
    Subscribe {
        address: String,
        model: Option<String>,
    },
    RefreshPublished {
        manual: bool,
        source: Option<String>,
    },
    Add {
        path: PathBuf,
    },
    Connect {
        address: String,
    },
    Approve {
        source: String,
        endpoint: String,
    },
    Remove {
        source: String,
    },
}

#[derive(Default, Serialize)]
pub struct Change {
    pub(super) selected: Option<String>,
    pub(super) warnings: Vec<String>,
}

impl Converter {
    pub(super) fn addon(&self, action: Action) -> Result<Change> {
        match &action {
            Action::Subscribe { address, model } => {
                return self.subscribe(address, model.as_deref())
            }
            Action::RefreshPublished { manual, source } => {
                return self.refresh_published(*manual, source.as_deref())
            }
            Action::Remove { source } if source.starts_with("published:") => {
                return self.unsubscribe(source)
            }
            _ => {}
        }
        let registry = &self.0.addons;
        let _guard = lock(&registry.changing)?;
        let root = self.store()?.root.clone();
        let mut index = registry.with(&root, |i| Ok(i.clone()))?;
        let mut change = Change::default();
        match action {
            Action::Subscribe { .. } | Action::RefreshPublished { .. } => unreachable!(),
            Action::Scan => discovery::scan(&mut index, &root, &mut change.warnings)?,
            Action::Add { path } => {
                let location = discovery::file_location(&path)?;
                let source = discovery::open(&location, index.find(&location))?;
                change.selected = Some(index.insert(source)?);
            }
            Action::Connect { address } => {
                let endpoint = http::address(&address)?;
                let location = Location::Address(endpoint);
                let source = discovery::open(&location, None)?;
                change.selected = Some(index.insert(source)?);
            }
            Action::Approve { source, endpoint } => {
                let item = index
                    .sources
                    .iter_mut()
                    .find(|s| s.location.key() == source)
                    .ok_or("Model add-on no longer exists.")?;
                discovery::approve(item, &endpoint)?;
            }
            Action::Remove { source } => {
                let store = self.store()?;
                if store.used()?.iter().any(|r| r.source == source)
                    || self
                        .progress()?
                        .is_some_and(|p| p.model_id.starts_with(&format!("{source}:")))
                {
                    return Err("A conversion still needs this model add-on.".into());
                }
                let at = index
                    .sources
                    .iter()
                    .position(|s| s.location.key() == source)
                    .ok_or("Model add-on no longer exists.")?;
                if matches!(index.sources.remove(at).location, Location::File(_)) {
                    index.ignored.insert(source);
                }
            }
        }
        let path = dir(&root, &["converter"])?.join("local-models.json");
        write(&path, &index)?;
        *lock(&registry.current)? = Some(index);
        Ok(change)
    }
}
