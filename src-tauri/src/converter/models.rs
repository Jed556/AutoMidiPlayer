//! The published catalog, installed files and draft references have distinct
//! lifetimes. Only an installation receipt can authorize removing a weight file.
use super::network::Verified;
use super::{dir, read, regular_file, write, Converter, Result, Store};
use amp_core::transcription::{
    catalog::{Model, RefreshInterval},
    ModelFile,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::Duration,
};

mod icons;
mod official;
pub(super) use icons::{local_icon, Icons};
pub(super) use official::Official;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub(super) struct Revision {
    pub source: String,
    pub model: String,
    pub revision: String,
    pub sha256: String,
}

impl Revision {
    pub fn of(entry: &Model) -> Self {
        Self {
            source: "default".into(),
            model: entry.id.clone(),
            revision: entry.revision.clone(),
            sha256: entry.sha256.clone(),
        }
    }

    pub fn scoped(key: &str, entry: &Model) -> Self {
        let mut rev = Self::of(entry);
        if let Some((source, _)) = super::published::split(key) {
            rev.source = source.to_owned();
            rev.model = key.to_owned();
        }
        rev
    }

    // No revision or filename from a remote catalog is used as a managed path.
    fn filename(&self) -> String {
        let key = serde_json::to_vec(self).expect("revision strings");
        format!("amp-{}.gguf", super::hex(&Sha256::digest(&key)))
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Installed {
    pub model: Model,
    pub managed: bool,
    pub current: bool,
}

impl Installed {
    fn path(&self, root: &Path) -> PathBuf {
        if self.managed {
            root.join(Revision::of(&self.model).filename())
        } else {
            root.join(&self.model.file_name)
        }
    }

    pub fn file(&self, root: &Path) -> Result<ModelFile> {
        let path = self.path(root);
        if !regular_file(&path)? {
            return Err("The installed weights are missing. Download the model again.".into());
        }
        ModelFile::at_path(&self.model, path).map_err(|e| e.to_string())
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Check {
    pub last_attempt: Option<u64>,
    pub last_success: Option<u64>,
    pub error: Option<String>,
}

impl Check {
    pub fn begin(&mut self, now: u64, interval: RefreshInterval) -> bool {
        // A failed manual check or an interrupted request supersedes an earlier
        // success. A clock adjustment into the past must not block future checks.
        let age = self
            .last_success
            .filter(|&at| self.last_attempt == Some(at) && self.error.is_none())
            .and_then(|at| now.checked_sub(at))
            .map(Duration::from_secs);
        if !interval.due(age) {
            return false;
        }
        self.last_attempt = Some(now);
        true
    }
}

#[derive(Serialize)]
struct OfficialSource {
    url: &'static str,
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ModelChoice {
    entry: Model,
    official: OfficialSource,
    installed: Option<Installed>,
    #[serde(flatten)]
    plan: super::packages::Plan,
    in_use: bool,
    local_candidate: bool,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Choice {
    Download(Box<ModelChoice>),
    Local(Box<super::addons::Choice>),
    Published(Box<super::published::Choice>),
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Models {
    version: String,
    default_model: String,
    choices: Vec<Choice>,
    icons: Icons,
    check: Check,
    sources: Vec<super::published::Summary>,
}

impl Models {
    pub fn extend_published(&mut self, catalogs: super::published::Listing) {
        self.sources = catalogs.sources;
        self.icons.extend(catalogs.icons);
        self.choices.extend(
            catalogs
                .choices
                .into_iter()
                .map(|c| Choice::Published(Box::new(c))),
        );
    }

    pub fn extend_local(&mut self, addons: super::addons::Listing) {
        self.icons.extend(addons.icons);
        self.choices.extend(
            addons
                .choices
                .into_iter()
                .map(|c| Choice::Local(Box::new(c))),
        );
    }
}

impl Store {
    pub fn model_dir(&self) -> Result<PathBuf> {
        use amp_core::paths::{DEFAULT_MODELS_DIR, MODELS_DIR, MUSCRIPTOR_MODELS_DIR};
        let root = dir(&self.root, &[MODELS_DIR])?;
        let old = root.join(DEFAULT_MODELS_DIR);
        let new = root.join(MUSCRIPTOR_MODELS_DIR);
        if !new.try_exists().map_err(|e| e.to_string())?
            && old.try_exists().map_err(|e| e.to_string())?
        {
            dir(&root, &[DEFAULT_MODELS_DIR])?;
            // Same-volume rename preserves managed and manually supplied files.
            fs::rename(&old, &new)
                .map_err(|e| format!("Could not move the MuScriptor installation. {e}"))?;
        }
        dir(&root, &[MUSCRIPTOR_MODELS_DIR])
    }

    pub fn installations(&self, key: &str) -> Result<Installations> {
        if let Some((source, _)) = super::published::split(key) {
            return Ok(Installations {
                root: super::published::folder(&self.root, source)?,
                source: source.to_owned(),
            });
        }
        if key.starts_with("published:") {
            return Err("Invalid published model ID.".into());
        }
        Ok(Installations {
            root: if key == "dettato" {
                dir(&self.root, &[amp_core::paths::MODELS_DIR, "dettato"])?
            } else {
                self.model_dir()?
            },
            source: "default".into(),
        })
    }

    fn receipts(&self) -> Result<Vec<Installed>> {
        let mut files = self.installations("medium")?.receipts()?;
        files.extend(self.installations("dettato")?.receipts()?);
        Ok(files)
    }

    pub fn models(&self, used: &HashSet<Revision>) -> Result<Models> {
        let mut icons = Icons::default();
        let catalog = self.combined_catalog(Some(&mut icons))?;
        let files = self.receipts()?;
        let root = self.model_dir()?;
        let dettato = self.installations("dettato")?.root;
        let first = Official::MuScriptor.check(self)?;
        let second = Official::Dettato.check(self)?;
        let choices = catalog
            .models
            .into_iter()
            .map(|entry| {
                let (folder, source, check) = if entry.id == "dettato" {
                    (&dettato, Official::Dettato, &second)
                } else {
                    (&root, Official::MuScriptor, &first)
                };
                let installed = files
                    .iter()
                    .find(|i| i.current && i.model.id == entry.id)
                    .cloned();
                let plan =
                    super::packages::plan(folder, installed.as_ref().map(|i| &i.model), &entry);
                let in_use = installed
                    .as_ref()
                    .is_some_and(|i| used.contains(&Revision::of(&i.model)));
                let local_candidate = local_candidate(folder, &files, &entry);
                Choice::Download(Box::new(ModelChoice {
                    local_candidate,
                    official: OfficialSource {
                        url: source.url(),
                        error: check.error.clone(),
                    },
                    entry,
                    installed,
                    plan,
                    in_use,
                }))
            })
            .collect();
        Ok(Models {
            version: catalog.version,
            default_model: catalog.default_model,
            choices,
            icons,
            check: Check {
                last_attempt: first.last_attempt.max(second.last_attempt),
                last_success: first.last_success.min(second.last_success),
                error: first.error.or(second.error),
            },
            sources: vec![],
        })
    }

    pub fn advertised(&self, id: &str, digest: &str) -> Result<Model> {
        self.catalog()?
            .models
            .into_iter()
            .find(|m| m.id == id && m.sha256 == digest)
            .ok_or_else(|| {
                "The catalog changed. Check the model and its download size again.".into()
            })
    }

    pub fn installed(&self, key: &str, exact: Option<&Revision>) -> Result<Installed> {
        self.installations(key)?
            .installed(super::published::short_id(key), exact)
    }

    pub fn install(&self, verified: Verified) -> Result<()> {
        self.installations(&verified.model.id)?.install(verified)
    }

    pub fn delete(&self, key: &str, digest: &str, used: &HashSet<Revision>) -> Result<()> {
        self.installations(key)?
            .delete(super::published::short_id(key), digest, used)
    }

    pub fn prune(&self, used: &HashSet<Revision>) -> Result<()> {
        self.installations("medium")?.prune(used)?;
        self.installations("dettato")?.prune(used)?;
        // A damaged add-on must not prevent a different source from committing.
        for source in super::published::source_keys(&self.root).unwrap_or_default() {
            if let Ok(files) = self.installations(&format!("{source}:weights")) {
                let _ = files.prune(used);
            }
        }
        Ok(())
    }
}

/// A separate receipt set and directory per catalog. The short model ID
/// remains valid for the worker, even when two authors both name it "medium".
pub(super) struct Installations {
    pub root: PathBuf,
    source: String,
}

impl Installations {
    pub fn revision(&self, model: &Model) -> Revision {
        Revision::scoped(&format!("{}:{}", self.source, model.id), model)
    }

    pub fn receipts(&self) -> Result<Vec<Installed>> {
        let root = self.root.clone();
        let mut list = read::<Vec<Installed>>(&root.join("installed.json"))?.unwrap_or_default();
        let mut current = HashSet::new();
        let mut seen = HashSet::new();
        for item in &mut list {
            if self.source == "default"
                && item.model.engine == "muscriptor.cpp"
                && matches!(item.model.name.as_str(), "Small" | "Medium" | "Large")
            {
                item.model.name.insert_str(0, "MuScriptor ");
            }
            if !item.model.valid()
                || (item.model.packages.is_empty()
                    && !matches!(item.model.engine.as_str(), "muscriptor.cpp" | "dettato.cpp"))
                || !seen.insert(self.revision(&item.model))
                || (item.current && !current.insert(item.model.id.clone()))
            {
                return Err(
                    "Invalid model installation records. The model files were left untouched."
                        .into(),
                );
            }
        }
        list.retain(|record| {
            let path = record.path(&root);
            regular_file(&path).unwrap_or(false)
                && fs::metadata(path).is_ok_and(|m| m.len() == record.model.bytes)
        });
        Ok(list)
    }

    pub(super) fn update_worker(&self, model: &Model, cancel: &AtomicBool) -> Result<bool> {
        let mut files = self.receipts()?;
        let Some(entry) = files
            .iter_mut()
            .find(|i| i.current && i.model.same_weights(model))
        else {
            return Ok(false);
        };
        entry
            .file(&self.root)?
            .verify(cancel)
            .map_err(|e| e.to_string())?;
        let original = entry.model.file_name.clone();
        entry.model = model.clone();
        if !entry.managed {
            entry.model.file_name = original;
        }
        write(&self.root.join("installed.json"), &files)?;
        Ok(true)
    }

    fn installed(&self, id: &str, exact: Option<&Revision>) -> Result<Installed> {
        self.receipts()?
            .into_iter()
            .find(|i| {
                i.model.id == id && exact.map_or(i.current, |rev| rev == &self.revision(&i.model))
            })
            .ok_or_else(|| "This model revision is not installed.".into())
    }

    /// Only called for a staged download whose byte count and hash matched.
    /// Publish the new pointer last so a failed update leaves the old one usable.
    pub fn install(&self, verified: Verified) -> Result<()> {
        let Verified { model, file: temp } = verified;
        let root = self.root.clone();
        let mut list = self.receipts()?;
        let record = Installed {
            model,
            managed: true,
            current: true,
        };
        let path = record.path(&root);
        if regular_file(&path)? {
            // Never overwrite an unrelated file or adopt it as ours.
            if !list
                .iter()
                .any(|i| i.managed && i.model.same_weights(&record.model))
            {
                return Err("The destination is occupied by an unmanaged file.".into());
            }
            record
                .file(&root)?
                .verify(&AtomicBool::new(false))
                .map_err(|e| e.to_string())?;
        } else {
            temp.persist_noclobber(&path).map_err(|e| e.to_string())?;
        }
        let was_known = list
            .iter()
            .any(|i| i.managed && i.model.same_weights(&record.model));
        list.retain(|i| !i.model.same_weights(&record.model));
        for item in &mut list {
            if item.model.id == record.model.id {
                item.current = false;
            }
        }
        list.push(record);
        if let Err(e) = write(&root.join("installed.json"), &list) {
            if !was_known {
                let _ = fs::remove_file(&path);
            }
            return Err(e);
        }
        Ok(())
    }

    fn delete(&self, id: &str, digest: &str, used: &HashSet<Revision>) -> Result<()> {
        let mut list = self.receipts()?;
        let index = list
            .iter()
            .position(|i| i.current && i.model.id == id && i.model.sha256 == digest)
            .ok_or("The selected installation changed. Refresh the list.")?;
        let entry = &list[index];
        if !entry.managed {
            return Err("AMP cannot delete user-provided model files.".into());
        }
        if used.contains(&self.revision(&entry.model)) {
            return Err("A conversion still needs this exact model revision.".into());
        }
        self.unlink(entry)?;
        list.remove(index);
        write(&self.root.clone().join("installed.json"), &list)
    }

    fn unlink(&self, item: &Installed) -> Result<()> {
        let file = item.file(&self.root.clone())?;
        // A file replaced since its install is no longer ours to remove.
        file.verify(&AtomicBool::new(false))
            .map_err(|e| e.to_string())?;
        fs::remove_file(file.path()).map_err(|e| e.to_string())
    }

    fn prune(&self, used: &HashSet<Revision>) -> Result<()> {
        let mut list = self.receipts()?;
        let before = list.len();
        list.retain(|i| {
            i.current
                || used.contains(&self.revision(&i.model))
                || i.managed && self.unlink(i).is_err()
        });
        if list.len() != before {
            write(&self.root.clone().join("installed.json"), &list)?;
        }
        Ok(())
    }
}

// A catalog read is metadata-only. Hashing a multi-gigabyte loose file must
// never hold the store lock or delay showing drafts and the installed list.
fn local_candidate(root: &Path, list: &[Installed], model: &Model) -> bool {
    if list
        .iter()
        .any(|i| (i.current && i.model.id == model.id) || i.model.same_weights(model))
    {
        return false;
    }
    let path = root.join(&model.file_name);
    regular_file(&path).unwrap_or(false)
        && fs::metadata(path).is_ok_and(|meta| meta.len() == model.bytes)
}

impl Converter {
    pub(super) fn verify_local(&self) -> Result<bool> {
        let candidates = {
            let store = self.store()?;
            let files = store.receipts()?;
            let mut candidates = vec![];
            for model in store.catalog()?.models {
                let root = store.installations(&model.id)?.root;
                if local_candidate(&root, &files, &model) {
                    candidates.push((root.join(&model.file_name), model));
                }
            }
            candidates
        };

        let mut changed = false;
        for (path, model) in candidates {
            let file = ModelFile::at_path(&model, path).map_err(|e| e.to_string())?;
            if self
                .0
                .startup
                .verifier
                .verify(&file, &AtomicBool::new(false))
                .is_err()
            {
                continue;
            }
            // A download or a refresh can finish while verification runs.
            let store = self.store()?;
            let library = store.installations(&model.id)?;
            let mut list = library.receipts()?;
            let root = library.root;
            if !local_candidate(&root, &list, &model)
                || !store
                    .catalog()?
                    .models
                    .iter()
                    .any(|entry| entry.same_weights(&model) && entry.file_name == model.file_name)
            {
                continue;
            }
            list.push(Installed {
                model,
                managed: false,
                current: true,
            });
            write(&root.join("installed.json"), &list)?;
            changed = true;
        }
        Ok(changed)
    }
}
