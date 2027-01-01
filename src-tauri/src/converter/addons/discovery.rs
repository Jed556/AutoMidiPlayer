use super::*;
use crate::converter::{hex, regular_file};
use amp_core::transcription::{
    catalog::{
        local::{Entry, Manifest},
        MAX_BYTES,
    },
    gguf,
};
use std::{
    fs::{self, File},
    io::Read,
};

fn extension(path: &Path, expected: &str) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case(expected))
}

pub(super) fn file_location(path: &Path) -> Result<Location> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if crate::storage::is_link(&meta) {
        return Err("Select the actual model file or folder, not a shortcut.".into());
    }
    let file = if meta.is_dir() {
        path.join("manifest.json")
    } else {
        path.to_owned()
    };
    if !regular_file(&file)? {
        return Err(
            "This folder needs a manifest.json. A standalone GGUF can also be linked directly."
                .into(),
        );
    }
    if !extension(&file, "gguf") && !extension(&file, "json") {
        return Err(
            "Choose a MuScriptor GGUF, a model manifest or a folder containing manifest.json."
                .into(),
        );
    }
    let path = fs::canonicalize(file).map_err(|e| e.to_string())?;
    if path.to_str().is_none() {
        return Err("Model paths must be valid Unicode.".into());
    }
    Ok(Location::File(path))
}

struct FileInfo {
    meta: gguf::Metadata,
    bytes: u64,
    digest: String,
    modified: Option<SystemTime>,
}

// Hash once when linking or after a file change. The worker independently
// verifies the full bytes before use, even if an mtime was preserved.
fn inspect(path: &Path, prior: Option<&Model>) -> Result<FileInfo> {
    if !regular_file(path)? {
        return Err("Model weights are missing. Restore the file beside its manifest.".into());
    }
    let metadata = fs::metadata(path).map_err(|e| e.to_string())?;
    let bytes = metadata.len();
    let modified = metadata.modified().ok();
    let meta = gguf::inspect(path)?;
    let digest = if let Some(model) = prior.filter(|m| {
        m.path.as_deref() == Some(path)
            && m.bytes == bytes
            && modified.is_some()
            && m.modified == modified
    }) {
        model.sha256.clone()
    } else {
        let mut hasher = Sha256::new();
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let count = file.read(&mut buf).map_err(|e| e.to_string())?;
            if count == 0 {
                break;
            }
            hasher.update(&buf[..count]);
        }
        hex(&hasher.finalize())
    };
    Ok(FileInfo {
        meta,
        bytes,
        modified,
        digest,
    })
}

fn standalone(path: &Path, prior: Option<&Source>) -> Result<Source> {
    let file = inspect(path, prior.and_then(|s| s.models.first()))?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = file
        .meta
        .name
        .unwrap_or_else(|| stem.chars().take(200).collect());
    let model = Model {
        id: "weights".into(),
        name,
        revision: file.digest.clone(),
        engine: "muscriptor.cpp".into(),
        bytes: file.bytes,
        sha256: file.digest,
        modified: file.modified,
        license: file.meta.license,
        capabilities: Capabilities {
            progressive: true,
            pause: true,
            resume: true,
            cancel: true,
            instrument_targeting: true,
        },
        path: Some(path.into()),
        instruments: vec![],
        endpoint: None,
        connected: false,
        error: None,
    };
    Ok(Source {
        location: Location::File(path.into()),
        id: "gguf".into(),
        icon: None,
        name: stem.chars().take(200).collect(),
        version: String::new(),
        default_model: model.id.clone(),
        models: vec![model],
        approved: None,
    })
}

fn service_digest(entry: &Entry, endpoint: &str) -> Result<String> {
    let identity = serde_json::to_vec(&(
        "amp-provider/1",
        endpoint,
        &entry.id,
        &entry.revision,
        &entry.engine,
        &entry.input,
        &entry.capabilities,
        entry.instruments.names(),
    ))
    .map_err(|e| e.to_string())?;
    Ok(hex(&Sha256::digest(identity)))
}

fn service(entry: Entry, endpoint: String) -> Result<Model> {
    let sha256 = service_digest(&entry, &endpoint)?;
    Ok(Model {
        id: entry.id,
        name: entry.name,
        revision: entry.revision,
        engine: entry.engine,
        bytes: 0,
        sha256,
        license: Some(entry.license),
        capabilities: entry.capabilities,
        instruments: entry.instruments.into_names(),
        endpoint: Some(endpoint),
        path: None,
        modified: None,
        connected: false,
        error: None,
    })
}

fn from_manifest(location: &Location, doc: Manifest, prior: Option<&Source>) -> Result<Source> {
    let mut endpoint = None;
    let mut models = Vec::new();
    for entry in doc.models {
        if let Some(raw) = &entry.endpoint {
            let base = http::address(raw)?;
            if endpoint.as_ref().is_some_and(|e| *e != base) {
                return Err("Each local add-on can describe only one service address.".into());
            }
            endpoint = Some(base.clone());
            models.push(service(entry, base)?);
            continue;
        }
        let Location::File(manifest) = location else {
            return Err("A service cannot request a file from your computer.".into());
        };
        let file = entry
            .local_path
            .or(entry.file_name)
            .ok_or("Missing model file name.")?;
        let path = manifest.with_file_name(file);
        let bytes = entry.bytes.ok_or("Missing model byte count.")?;
        let sha256 = entry.sha256.ok_or("Missing model SHA-256.")?;
        let old = prior.and_then(|s| s.models.iter().find(|m| m.id == entry.id));
        let inspected = inspect(&path, old).and_then(|f| {
            if bytes != f.bytes || f.digest != sha256 {
                Err("Model size or SHA-256 differs from the manifest.".into())
            } else {
                Ok(f.modified)
            }
        });
        models.push(Model {
            id: entry.id,
            name: entry.name,
            revision: entry.revision,
            engine: entry.engine,
            bytes,
            sha256,
            license: Some(entry.license),
            capabilities: entry.capabilities,
            instruments: entry.instruments.into_names(),
            path: Some(path),
            endpoint: None,
            connected: false,
            modified: inspected.as_ref().ok().copied().flatten(),
            error: inspected.err(),
        });
    }
    if models.iter().all(|m| m.error.is_some()) {
        return Err(models[0].error.clone().unwrap());
    }
    let approved = match location {
        Location::Address(addr) => Some(addr.clone()),
        Location::File(_) => prior
            .filter(|s| s.id == doc.id && s.approved == endpoint)
            .and_then(|s| s.approved.clone()),
    };
    let icon = match (location, doc.icon) {
        (Location::File(path), Some(name)) if !name.starts_with("data:") => {
            crate::converter::models::local_icon(path, &name)
        }
        (_, icon) => icon,
    };
    Ok(Source {
        location: location.clone(),
        icon,
        id: doc.id,
        name: doc.name,
        version: doc.version,
        default_model: doc.default_model,
        approved,
        models,
    })
}

fn remote_description(base: &str, api: &http::Api) -> Result<Source> {
    let mut source = from_manifest(&Location::Address(base.into()), api.manifest()?, None)?;
    for m in &mut source.models {
        m.connected = true;
    }
    Ok(source)
}

impl Service {
    /// Check the service identity again before transmitting any samples.
    pub(in crate::converter) fn connect(&self) -> Result<(http::Api, Entry)> {
        let api = http::Api::new(&self.endpoint)?;
        let description = api.manifest()?;
        let changed = "The local provider changed. Refresh Models before converting.";
        let entry = description
            .models
            .into_iter()
            .find(|m| m.id == self.id)
            .ok_or(changed)?;
        if description.id != self.catalog || service_digest(&entry, &self.endpoint)? != self.digest
        {
            return Err(changed.into());
        }
        Ok((api, entry))
    }
}

pub(super) fn approve(item: &mut Source, endpoint: &str) -> Result<()> {
    if !item
        .models
        .iter()
        .any(|m| m.endpoint.as_deref() == Some(endpoint))
    {
        return Err("The local address changed. Review it before connecting.".into());
    }
    let description = remote_description(endpoint, &http::Api::new(endpoint)?)?;
    if item.id != description.id
        || item
            .models
            .iter()
            .filter(|m| m.endpoint.is_some())
            .any(|m| {
                !description
                    .models
                    .iter()
                    .any(|d| m.id == d.id && m.sha256 == d.sha256)
            })
    {
        return Err(
            "The running provider does not match this manifest's ID, revision, input or capabilities."
                .into(),
        );
    }
    item.approved = Some(endpoint.into());
    for m in item.models.iter_mut().filter(|m| m.endpoint.is_some()) {
        m.connected = true;
        m.error = None;
    }
    Ok(())
}

pub(super) fn open(location: &Location, prior: Option<&Source>) -> Result<Source> {
    match location {
        Location::Address(base) => {
            let source = remote_description(base, &http::Api::new(base)?)?;
            if prior.is_some_and(|s| s.id != source.id || s.approved.as_ref() != Some(base)) {
                return Err("A different provider answered at this address. Add the address again to approve it.".into());
            }
            Ok(source)
        }
        Location::File(path) if extension(path, "gguf") => standalone(path, prior),
        Location::File(path) => {
            if !regular_file(path)? {
                return Err("The linked manifest is missing.".into());
            }
            let mut bytes = Vec::new();
            File::open(path)
                .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
                .map_err(|e| e.to_string())?;
            let mut source = from_manifest(location, Manifest::parse(&bytes)?, prior)?;
            if let Some(endpoint) = source.approved.clone() {
                if let Err(e) = approve(&mut source, &endpoint) {
                    for model in source.models.iter_mut().filter(|m| m.endpoint.is_some()) {
                        model.error = Some(e.clone());
                    }
                }
            }
            Ok(source)
        }
    }
}

fn candidates(root: &Path) -> Result<Vec<PathBuf>> {
    let dir = dir(root, &[amp_core::paths::MODELS_DIR])?;
    let mut paths = vec![];
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if crate::storage::is_link(&meta)
            || [
                amp_core::paths::DEFAULT_MODELS_DIR,
                amp_core::paths::MUSCRIPTOR_MODELS_DIR,
                "dettato",
            ]
            .iter()
            .any(|reserved| entry.file_name().eq_ignore_ascii_case(reserved))
        {
            continue;
        }
        if meta.is_file() && (extension(&path, "json") || extension(&path, "gguf")) {
            paths.push(path);
        } else if meta.is_dir() {
            let manifest = path.join("manifest.json");
            if regular_file(&manifest).unwrap_or(false) {
                paths.push(manifest);
            } else if let Ok(files) = fs::read_dir(path) {
                paths.extend(
                    files
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| extension(p, "gguf"))
                        .take(128),
                );
            }
        }
        if paths.len() >= 256 {
            break;
        }
    }
    paths.sort_by_key(|path| (extension(path, "gguf"), path.to_owned()));
    Ok(paths)
}

pub(super) fn scan(index: &mut Index, root: &Path, warnings: &mut Vec<String>) -> Result<()> {
    // A stale link remains visible and selectable for inspection/removal.
    // One broken service must never hide another provider or offline file.
    for prior in &mut index.sources {
        match open(&prior.location, Some(prior)) {
            Ok(next) if next.id == prior.id => *prior = next,
            Ok(_) => prior.unavailable(
                "The linked catalog ID changed. Add the file again to approve it.".into(),
            ),
            Err(e) => prior.unavailable(e),
        }
    }
    for path in candidates(root)? {
        let Ok(location) = file_location(&path) else {
            continue;
        };
        if index.find(&location).is_some() || index.ignored.contains(&location.key()) {
            continue;
        }
        if let Location::File(p) = &location {
            if index
                .sources
                .iter()
                .flat_map(|s| &s.models)
                .any(|m| m.path.as_ref() == Some(p))
            {
                continue;
            }
        }
        if let Err(reason) = open(&location, None).and_then(|s| index.insert(s)) {
            if warnings.len() < 5 {
                warnings.push(format!(
                    "{} — {reason}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
        }
    }
    Ok(())
}
