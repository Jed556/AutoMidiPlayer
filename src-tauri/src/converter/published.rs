//! The approval list lives outside Models. Catalog metadata alone can never
//! grant an upload, install an executable or select a different provider.
mod catalog;
#[cfg(test)]
mod tests;
use super::{
    addons::{http::Api, Change},
    dir, hex, lock,
    models::{Check, Icons, Revision},
    network::{self, urls},
    read, regular_file, write, Converter, Result, Store,
};
use amp_core::transcription::catalog::{Capabilities, RefreshInterval};
use catalog::Catalog;
pub(super) use catalog::{Choice, Entry, Service};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

fn key(url: &str) -> String {
    format!("published:{}", hex(&Sha256::digest(url.as_bytes())))
}

fn digest(source: &str) -> Option<&str> {
    source.strip_prefix("published:").filter(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

pub(super) fn split(key: &str) -> Option<(&str, &str)> {
    let (source, id) = key.rsplit_once(':')?;
    digest(source)?;
    (!id.is_empty()).then_some((source, id))
}

pub(super) fn short_id(key: &str) -> &str {
    split(key).map_or(key, |(_, id)| id)
}

pub(super) fn folder(root: &Path, source: &str) -> Result<PathBuf> {
    dir(
        root,
        &[
            amp_core::paths::MODELS_DIR,
            "Published",
            digest(source).ok_or("Invalid source.")?,
        ],
    )
}

fn registry(root: &Path) -> Result<PathBuf> {
    dir(root, &["converter", "model-sources"])
}

pub(super) fn source_keys(root: &Path) -> Result<Vec<String>> {
    let mut keys = vec![];
    for entry in fs::read_dir(registry(root)?)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let path = entry.path();
        if path.extension().is_some_and(|s| s == "json") && regular_file(&path).unwrap_or(false) {
            let source = format!(
                "published:{}",
                path.file_stem().unwrap_or_default().to_string_lossy()
            );
            if digest(&source).is_some() {
                keys.push(source);
            }
        }
    }
    keys.sort();
    Ok(keys)
}

pub(super) fn approved(root: &Path, source: &str) -> Result<bool> {
    Ok(Record::read(root, source)?.document.is_some())
}

fn record_path(root: &Path, source: &str) -> Result<PathBuf> {
    Ok(registry(root)?.join(format!("{}.json", digest(source).ok_or("Invalid source.")?)))
}

#[derive(Serialize, Deserialize)]
struct Record {
    url: String,
    check: Check,
    // Store the exact last good document with its check time in one atomic write.
    document: Option<String>,
    // A retired on-device model may still be installed. Never repurpose its
    // ID as a service (or vice versa), even after a gap between releases.
    #[serde(default)]
    hosted: BTreeMap<String, bool>,
}

impl Record {
    fn read(root: &Path, source: &str) -> Result<Self> {
        let record =
            read::<Self>(&record_path(root, source)?)?.ok_or("This model source was removed.")?;
        if key(&record.url) != source || urls::manifest(&record.url)? != record.url {
            return Err("The saved model source does not match its approved address.".into());
        }
        Ok(record)
    }

    fn catalog(&self) -> Result<Option<Catalog>> {
        self.document
            .as_ref()
            .map(|s| Catalog::parse(s.as_bytes()))
            .transpose()
    }

    fn check(
        &mut self,
        now: u64,
        interval: RefreshInterval,
        fetch: impl FnOnce(&str) -> Result<Vec<u8>>,
    ) -> bool {
        if !self.check.begin(now, interval) {
            return false;
        }
        let result = fetch(&self.url).and_then(|bytes| {
            let next = Catalog::parse(&bytes)?;
            if let Some(old) = self.catalog()? {
                if old.id != next.id {
                    return Err(
                        "The catalog ID changed. The previous catalog is still available.".into(),
                    );
                }
                for entry in old.entries {
                    self.hosted
                        .insert(entry.id().into(), matches!(entry, Entry::Remote(_)));
                }
            }
            let locations = next
                .entries
                .iter()
                .map(|entry| (entry.id().to_string(), matches!(entry, Entry::Remote(_))))
                .collect::<Vec<_>>();
            if locations
                .iter()
                .any(|(id, hosted)| self.hosted.get(id).is_some_and(|was| was != hosted))
            {
                return Err(
                    "A model changed execution location. The publisher must use a new model ID."
                        .into(),
                );
            }
            let text = String::from_utf8(bytes).map_err(|_| "Invalid catalog text.")?;
            self.hosted.extend(locations);
            Ok(text)
        });
        match result {
            Ok(doc) => {
                self.document = Some(doc);
                self.check.last_success = Some(now);
                self.check.error = None;
            }
            Err(error) => self.check.error = Some(error),
        }
        true
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Summary {
    source: String,
    name: String,
    url: String,
    default_model: Option<String>,
    count: usize,
    error: Option<String>,
    in_use: bool,
}

#[derive(Default)]
pub(super) struct Listing {
    pub icons: Icons,
    pub sources: Vec<Summary>,
    pub choices: Vec<Choice>,
}

#[derive(Default)]
pub(super) struct Registry {
    changing: Mutex<()>,
    offline: Mutex<HashMap<String, String>>,
}

impl Registry {
    pub fn listing(&self, store: &Store, used: &HashSet<Revision>) -> Result<Listing> {
        let mut listing = Listing::default();
        let offline = lock(&self.offline)?.clone();
        for source in source_keys(&store.root)? {
            let result = Record::read(&store.root, &source)
                .and_then(|r| listing.extend(store, &source, &r, used, &offline));
            if let Err(error) = result {
                listing.sources.push(Summary {
                    source: source.clone(),
                    name: "Unavailable catalog".into(),
                    url: String::new(),
                    default_model: None,
                    error: Some(error),
                    count: 0,
                    in_use: used.iter().any(|r| r.source == source),
                });
            }
        }
        Ok(listing)
    }
}

impl Store {
    pub fn published_entry(&self, key: &str) -> Result<Entry> {
        let (source, _) = split(key).ok_or("Invalid published model ID.")?;
        Record::read(&self.root, source)?
            .catalog()?
            .ok_or("Refresh this model catalog.")?
            .lookup(key)
    }

    pub fn hosted(&self, key: &str, sha: &str) -> Result<Box<Service>> {
        match self.published_entry(key)? {
            Entry::Remote(service) if service.digest == sha => Ok(service),
            _ => Err("The provider, model or terms changed. Check the destination again.".into()),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Health {
    protocol_version: u32,
    catalog_id: String,
    model_id: String,
    revision: String,
    capabilities: Capabilities,
}

impl Service {
    pub fn connect(&self) -> Result<Api> {
        let api = Api::hosted(&self.endpoint)?;
        let status: Health = api.query(&format!("models/{}", self.id), 6)?;
        if status.protocol_version != 1
            || status.catalog_id != self.catalog
            || status.model_id != self.id
            || status.revision != self.revision
            || status.capabilities != self.capabilities
        {
            return Err("The hosted provider changed. Refresh the model catalog.".into());
        }
        Ok(api)
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// Metadata requests run outside the converter operation slot. Bound the
// number of simultaneous requests even for a catalog with many models.
fn checks<T: Sync, R: Send>(items: &[T], run: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if items.len() < 2 {
        return items.iter().map(run).collect();
    }
    std::thread::scope(|scope| {
        let run = &run;
        let workers = (0..items.len().min(4))
            .map(|i| {
                scope.spawn(move || items.iter().skip(i).step_by(4).map(run).collect::<Vec<_>>())
            })
            .collect::<Vec<_>>();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("catalog check failed"))
            .collect()
    })
}

impl Converter {
    pub(super) fn subscribe(&self, address: &str, model: Option<&str>) -> Result<Change> {
        if model.is_some_and(|id| !amp_core::transcription::catalog::valid_id(id)) {
            return Err("Invalid model ID.".into());
        }
        let url = urls::manifest(address)?;
        let source = key(&url);
        let _guard = lock(&self.0.published.changing)?;
        let root = self.store()?.root.clone();
        let mut record = if regular_file(&record_path(&root, &source)?)? {
            Record::read(&root, &source)?
        } else {
            if source_keys(&root)?.len() >= 64 {
                return Err("Remove an unused published source before adding another.".into());
            }
            Record {
                url,
                check: Check::default(),
                document: None,
                hosted: BTreeMap::new(),
            }
        };
        let services = Self::check_source(
            &root,
            &source,
            &mut record,
            RefreshInterval::EveryOpen,
            model,
        )?;
        self.probe_services(&services)?;
        let selected = record
            .catalog()?
            .map(|c| format!("{source}:{}", model.unwrap_or(&c.default_model)));
        Ok(Change {
            selected,
            warnings: record.check.error.into_iter().collect(),
        })
    }

    fn check_source(
        root: &Path,
        source: &str,
        record: &mut Record,
        interval: RefreshInterval,
        requested: Option<&str>,
    ) -> Result<Vec<Service>> {
        let checked = record.check(now(), interval, |url| {
            tauri::async_runtime::block_on(network::read_catalog(url, true))
        });
        let catalog = record.catalog()?;
        // A stale or misleading link must not subscribe to a different model
        // or contact a provider before its requested ID has been checked.
        if let Some(id) = requested {
            let current = catalog.as_ref().ok_or_else(|| {
                record
                    .check
                    .error
                    .clone()
                    .unwrap_or_else(|| "The model catalog is unavailable.".into())
            })?;
            if !current.entries.iter().any(|entry| entry.id() == id) {
                return Err("The requested model is missing from this catalog.".into());
            }
        }
        if checked {
            write(&record_path(root, source)?, record)?;
        }
        Ok(catalog
            .into_iter()
            .flat_map(|c| c.entries)
            .filter_map(|entry| match entry {
                Entry::Remote(service) => Some(*service),
                Entry::Weights(_) => None,
            })
            .collect())
    }

    fn probe_services(&self, services: &[Service]) -> Result<()> {
        // Cached catalogs still get a fresh connection check on every visit.
        let results = checks(services, |service| {
            (service.digest.clone(), service.connect().err())
        });
        let mut offline = lock(&self.0.published.offline)?;
        for (digest, error) in results {
            if let Some(error) = error {
                offline.insert(digest, error);
            } else {
                offline.remove(&digest);
            }
        }
        Ok(())
    }

    pub(super) fn refresh_published(&self, manual: bool, only: Option<&str>) -> Result<Change> {
        let _guard = lock(&self.0.published.changing)?;
        let (root, interval) = {
            let store = self.store()?;
            (store.root.clone(), store.refresh_interval(manual))
        };
        let mut change = Change::default();
        let sources = match only {
            Some(source) => vec![source.into()],
            None => source_keys(&root)?,
        };
        let results = checks(&sources, |source| -> Result<_> {
            let mut record = Record::read(&root, source)?;
            let services = Self::check_source(&root, source, &mut record, interval, None)?;
            Ok((
                services,
                record.check.error.map(|e| format!("{} — {e}", record.url)),
            ))
        });
        let mut providers = Vec::new();
        for result in results {
            match result {
                Ok((services, warning)) => {
                    change.warnings.extend(warning);
                    providers.extend(services);
                }
                Err(e) => change.warnings.push(e),
            }
        }
        self.probe_services(&providers)?;
        Ok(change)
    }

    pub(super) fn unsubscribe(&self, source: &str) -> Result<Change> {
        let _guard = lock(&self.0.published.changing)?;
        let store = self.store()?;
        if store.used()?.iter().any(|r| r.source == source)
            || self
                .progress()?
                .is_some_and(|p| p.model_id.starts_with(&format!("{source}:")))
        {
            return Err("A conversion still needs this model add-on.".into());
        }
        let path = record_path(&store.root, source)?;
        if regular_file(&path)? {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        Ok(Change::default())
    }
}
