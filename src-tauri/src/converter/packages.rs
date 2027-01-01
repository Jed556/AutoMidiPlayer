//! Only signed worker bytes can run from writable model folders. A catalog
//! supplies an archive and a digest, never a command or an executable path.
use super::{background, devices::Hardware, dir, hex, network, regular_file, Converter, Result};
use amp_core::transcription::catalog::{local::PCM, Model, WorkerPackage};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature::{UnparsedPublicKey, ED25519};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const TARGET: &str = env!("AMP_WORKER_TARGET");
const KEYS: &str = match option_env!("AMP_MODEL_PUBLIC_KEYS") {
    Some(keys) => keys,
    None => "",
};
const WORKER: &str = if cfg!(windows) {
    "worker.exe"
} else {
    "worker"
};

#[cfg(debug_assertions)]
pub(super) fn staged() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/transcription/local-packages")
}

pub(super) struct VerifiedWorker {
    pub path: PathBuf,
    // Windows denies writes and deletion while the checked image is in use.
    _image: File,
}

fn authorize<'a>(model: &'a Model, keys: &str) -> Result<&'a WorkerPackage> {
    if !model.valid() {
        return Err("Invalid model package metadata.".into());
    }
    let p = model
        .packages
        .get(TARGET)
        .ok_or("No worker for this operating system. Refresh Models.")?;
    let message = [
        "AMP-WORKER-1",
        TARGET,
        &model.engine,
        model.input.as_deref().unwrap_or(PCM),
        &p.worker_sha256,
    ]
    .join("\n");
    let sig = STANDARD
        .decode(&p.signature)
        .map_err(|_| "Invalid worker signature.")?;
    if !keys
        .split(',')
        .filter_map(|s| STANDARD.decode(s.trim()).ok())
        .any(|key| {
            UnparsedPublicKey::new(&ED25519, key)
                .verify(message.as_bytes(), &sig)
                .is_ok()
        })
    {
        return Err("This build does not trust the worker signature. Update AMP or contact the add-on publisher.".into());
    }
    Ok(p)
}

fn checked_image(path: &Path, p: &WorkerPackage) -> Result<VerifiedWorker> {
    if !regular_file(path)? {
        return Err("Missing worker. Download the engine package first.".into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ
    }
    let mut image = options.open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    if image.metadata().map_err(|e| e.to_string())?.len() != p.worker_bytes {
        return Err("Unexpected installed worker size.".into());
    }
    let mut buf = vec![0; 256 * 1024];
    loop {
        let n = image.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    if hex(&hash.finalize()) != p.worker_sha256 {
        return Err(
            "Installed worker failed verification. Remove the damaged worker and try again.".into(),
        );
    }
    Ok(VerifiedWorker {
        path: path.to_owned(),
        _image: image,
    })
}

fn installed(root: &Path, package: &WorkerPackage) -> Result<Option<VerifiedWorker>> {
    let runtime = dir(root, &["workers"])?;
    if !runtime
        .join(&package.worker_sha256)
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let folder = dir(&runtime, &[&package.worker_sha256])?;
    let path = folder.join(WORKER);
    if !regular_file(&path)? {
        return Ok(None);
    }
    checked_image(&path, package).map(Some)
}

fn extract(root: &Path, bytes: &[u8], p: &WorkerPackage, cancel: &AtomicBool) -> Result<()> {
    if bytes.len() as u64 != p.bytes || hex(&Sha256::digest(bytes)) != p.sha256 {
        return Err("Engine ZIP size or SHA-256 mismatch.".into());
    }
    let workers = dir(root, &["workers"])?;
    let temp = tempfile::tempdir_in(&workers).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    if !(1..=2).contains(&archive.len()) {
        return Err("Unexpected engine ZIP contents.".into());
    }
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let (name, limit) = match entry.name().map_err(|e| e.to_string())?.as_ref() {
            WORKER => (WORKER, p.worker_bytes),
            "NOTICE.txt" => ("NOTICE.txt", 1024 * 1024),
            _ => return Err("Unexpected file in engine ZIP.".into()),
        };
        if entry.is_symlink()
            || entry.is_dir()
            || entry.size() == 0
            || entry.size() > limit
            || entry.name_raw() != name.as_bytes()
            || entry
                .unix_mode()
                .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
        {
            return Err("Invalid file in engine ZIP.".into());
        }
        let size = entry.size();
        let mut file = File::create_new(temp.path().join(name)).map_err(|e| e.to_string())?;
        if io::copy(&mut entry.take(size + 1), &mut file).map_err(|e| e.to_string())? != size {
            return Err("Wrong extracted worker size.".into());
        }
        file.flush().map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if name == WORKER {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
    }
    checked_image(&temp.path().join(WORKER), p)?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Download cancelled.".into());
    }
    let target = workers.join(&p.worker_sha256);
    if !target.try_exists().map_err(|e| e.to_string())? {
        return fs::rename(temp.path(), target).map_err(|e| e.to_string());
    }
    // A partial installation may still contain its license. Restore the
    // verified files without replacing anything already in the directory.
    let folder = dir(&workers, &[&p.worker_sha256])?;
    for name in ["NOTICE.txt", WORKER] {
        let path = temp.path().join(name);
        let dest = folder.join(name);
        if path.is_file() && !regular_file(&dest)? {
            tempfile::TempPath::try_from_path(path)
                .map_err(|e| e.to_string())?
                .persist_noclobber(dest)
                .map_err(|e| e.to_string())?;
        }
    }
    checked_image(&folder.join(WORKER), p).map(|_| ())
}

pub(super) async fn ensure(
    root: &Path,
    model: &Model,
    custom: bool,
    cancel: &AtomicBool,
    report: impl Fn(f32),
) -> Result<()> {
    if model.packages.is_empty() && model.engine == "muscriptor.cpp" {
        return Ok(());
    }
    let package = authorize(model, KEYS)?.clone();
    let root = root.to_owned();
    let cached = {
        let root = root.clone();
        let p = package.clone();
        background(move || installed(&root, &p).map(|v| v.is_some())).await?
    };
    if cached {
        return Ok(());
    }
    #[cfg(debug_assertions)]
    if !custom {
        let file = staged().join(format!("{}.zip", package.sha256));
        if regular_file(&file)? {
            let bytes = fs::read(file).map_err(|e| e.to_string())?;
            return extract(&root, &bytes, &package, cancel);
        }
    }
    let mut response =
        network::cancellable(cancel, network::get(&package.download_url, false, custom)).await?;
    if response
        .content_length()
        .is_some_and(|len| len != package.bytes)
    {
        return Err("Unexpected engine ZIP size.".into());
    }
    let mut bytes = Vec::new();
    while let Some(data) = network::cancellable(cancel, async {
        response
            .chunk()
            .await
            .map_err(|e| e.without_url().to_string())
    })
    .await?
    {
        if (bytes.len() + data.len()) as u64 > package.bytes {
            return Err("Engine ZIP exceeds its advertised size.".into());
        }
        bytes.extend_from_slice(&data);
        report(bytes.len() as f32 / package.bytes as f32);
    }
    extract(&root, &bytes, &package, cancel)
}

/// The ZIP is shared by all sizes of one engine. Weight-only installs
/// and worker-only repairs should advertise what actually needs downloading.
#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Plan {
    pub update: bool,
    pub download_bytes: u64,
    pub needs_worker: bool,
}

fn present(root: &Path, package: &WorkerPackage) -> bool {
    root.join("workers")
        .join(&package.worker_sha256)
        .join(WORKER)
        .symlink_metadata()
        .is_ok_and(|m| {
            m.is_file() && m.len() == package.worker_bytes && !crate::storage::is_link(&m)
        })
}

pub(super) fn plan(root: &Path, installed: Option<&Model>, current: &Model) -> Plan {
    let reuse = installed.is_some_and(|m| m.same_weights(current));
    let package = current.packages.get(TARGET);
    let archive = package.filter(|p| !present(root, p)).map_or(0, |p| p.bytes);
    let needs_worker = reuse
        && package.is_some()
        && installed.is_some_and(|m| {
            (m.engine != "muscriptor.cpp" || !m.packages.is_empty())
                && m.packages.get(TARGET).is_none_or(|p| !present(root, p))
        });
    let update = installed.is_some_and(|previous| {
        !reuse
            || package.is_some_and(|next| {
                archive != 0
                    || previous.packages.get(TARGET).is_none_or(|old| {
                        old.worker_sha256 != next.worker_sha256 || old.signature != next.signature
                    })
                    || previous.sample_rate() != current.sample_rate()
                    || previous.instruments != current.instruments
                    || previous.capabilities != current.capabilities
            })
    });
    Plan {
        update,
        needs_worker,
        download_bytes: archive + if reuse { 0 } else { current.bytes },
    }
}

impl Converter {
    pub(super) fn engine_hardware(&self, key: &str, digest: &str) -> Result<Hardware> {
        let cache = &self.0.startup.hardware;
        let bundled = || {
            let hw = cache.detect();
            if let Some(message) = hw.warning {
                return Err(message);
            }
            Ok(hw)
        };
        if key.starts_with("local:") {
            let root = self.store()?.root.clone();
            let item = self.0.addons.resolve(&root, key, digest)?;
            return bundled()?.for_model(
                "muscriptor.cpp",
                item.caps.instrument_targeting,
                &item.instruments,
            );
        }
        let library = self.store()?.installations(key)?;
        let id = super::published::short_id(key);
        let model = library
            .receipts()?
            .into_iter()
            .find(|r| r.model.id == id && r.model.sha256 == digest)
            .ok_or("The selected model is not installed.")?
            .model;
        let hw = if model.packages.is_empty() && model.engine == "muscriptor.cpp" {
            bundled()?
        } else {
            let package = authorize(&model, KEYS)?;
            let worker =
                installed(&library.root, package)?.ok_or("Download the model engine first.")?;
            cache.for_package(worker)?
        };
        hw.for_model(
            &model.engine,
            model.capabilities.instrument_targeting,
            model.instruments.names(),
        )
    }
}

#[cfg(test)]
mod tests;
