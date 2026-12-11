//! Bundled presets and locally installed manifests share the catalog API. Only presets are verified.
pub(crate) mod auth;
mod compatibility;
mod custom;
use compatibility::{Versions, Warning as SourceWarning};
use amp_core::audio::{AudioSynth, MidiPreview};
use custom::CustomSource;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tauri::{Manager, ResourceId};

type Endpoints = BTreeMap<String, String>;

#[derive(Clone)]
struct ManifestAccess {
    paths: Endpoints,
    warning: Option<SourceWarning>,
    use_credentials: bool,
}

struct PublishedManifest {
    access: ManifestAccess,
    fetched_at: Instant,
}

impl ManifestAccess {
    async fn fetch_api(&self, source: &Source, url: Url, limit: usize) -> Result<Vec<u8>, String> {
        if self.use_credentials {
            auth::fetch_api(source, url, limit).await
        } else {
            source.fetch(url, limit).await
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    id: String,
    name: String,
    protocol_version: u32,
    #[serde(flatten)]
    versions: Versions,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    unsupported_auth: bool,
    origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    auth: Option<auth::AuthConfig>,
    endpoints: Endpoints,
    media_origins: Vec<String>,
    #[serde(default)]
    shared_midi: bool,
    #[serde(default, skip_deserializing)]
    verified: bool,
    #[serde(skip)]
    custom_manifest: Option<(Url, String)>,
    #[serde(skip)]
    published: Arc<tokio::sync::Mutex<Option<PublishedManifest>>>,
}

fn sources() -> &'static [Source] {
    static DIRECTORY: OnceLock<Vec<Source>> = OnceLock::new();
    DIRECTORY.get_or_init(|| {
        let mut directory: Vec<Source> =
            serde_json::from_str(include_str!("../resources/discovery_sources.json"))
                .expect("bundled Discovery directory");
        for source in &mut directory {
            source.verified = true;
        }
        directory
    })
}
#[tauri::command]
pub fn discovery_directory() -> &'static [Source] {
    sources()
}

pub fn preset_ids() -> Vec<&'static str> {
    sources().iter().map(|s| s.id.as_str()).collect()
}

pub fn seed_default_sources(settings: &amp_core::settings::SettingsStore) -> Result<bool, String> {
    let ids = preset_ids();
    settings.seed_midi_sources(&ids)
}

#[derive(Serialize, Deserialize)]
pub struct Installation {
    id: String,
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    custom: Option<CustomSource>,
}

fn enabled_sources(directory: &[Source], settings: &Value) -> Vec<Source> {
    settings["midiSources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry: Installation = serde_json::from_value(entry.clone()).ok()?;
            if !entry.enabled {
                return None;
            }
            if let Some(custom) = entry.custom {
                let s = custom.descriptor().ok()?;
                return (entry.id == s.id && !directory.iter().any(|preset| preset.id == s.id))
                    .then_some(s);
            }
            directory.iter().find(|s| s.id == entry.id).cloned()
        })
        .collect()
}

#[tauri::command]
pub fn discovery_sources(state: tauri::State<'_, super::AppState>) -> Result<Vec<Source>, String> {
    let mut active = enabled_sources(sources(), &state.settings.get()?);
    for s in &mut active {
        s.endpoints = s.known_endpoints();
    }
    Ok(active)
}

fn source(settings: &amp_core::settings::SettingsStore, id: &str) -> Result<Source, String> {
    enabled_sources(sources(), &settings.get()?)
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| "MIDI source is unavailable or disabled".into())
}

fn installed_or_directory_source_from(
    directory: &[Source],
    settings: &Value,
    id: &str,
) -> Result<Source, String> {
    for entry in settings["midiSources"].as_array().into_iter().flatten() {
        let Ok(entry) = serde_json::from_value::<Installation>(entry.clone()) else {
            continue;
        };
        if entry.id != id {
            continue;
        }
        if let Some(custom) = entry.custom {
            let s = custom.descriptor()?;
            if entry.id == s.id && !directory.iter().any(|preset| preset.id == s.id) {
                return Ok(s);
            }
        } else if let Some(preset) = directory.iter().find(|s| s.id == entry.id).cloned() {
            return Ok(preset);
        }
    }
    directory
        .iter()
        .find(|s| s.id == id)
        .cloned()
        .ok_or_else(|| "MIDI source is unavailable".into())
}

fn installed_or_directory_source(
    settings: &amp_core::settings::SettingsStore,
    id: &str,
) -> Result<Source, String> {
    if let Some(preset) = sources().iter().find(|s| s.id == id) {
        return Ok(preset.clone());
    }
    installed_or_directory_source_from(sources(), &settings.get()?, id)
}

pub(crate) fn normalize_manifest_url(input: &str) -> Result<Url, String> {
    custom::manifest_url(input)
}

#[tauri::command]
pub async fn discovery_check_connection(
    state: tauri::State<'_, super::AppState>,
    manifest_url: String,
    source_id: Option<String>,
    local_only: Option<bool>,
) -> Result<Option<SourceWarning>, String> {
    let url = custom::manifest_url(&manifest_url)?;
    let installed = if let Some(id) = source_id {
        let source = installed_or_directory_source(&state.settings, &id)?;
        if source.manifest_url()? != url {
            return Err("The manifest URL does not match the installed MIDI source.".into());
        }
        Some(source)
    } else {
        sources()
            .iter()
            .find(|s| s.manifest_url().ok().as_ref() == Some(&url))
            .cloned()
    };
    if let Some(source) = installed {
        if local_only == Some(true) {
            let cache = source.published.lock().await;
            return Ok(cache
                .as_ref()
                .map_or_else(|| source.installed_access().warning, |m| m.access.warning));
        }
        return Ok(source.current_manifest(true).await?.warning);
    }
    if local_only == Some(true) {
        return Err("Missing source ID".into());
    }
    let bytes = custom::fetch(url.clone(), 64 * 1024).await?;
    let document = serde_json::from_slice(&bytes).map_err(|_| "Invalid MIDI source manifest")?;
    let manifest = custom::Manifest::parse(&document, &url.origin().ascii_serialization())?;
    let current = CustomSource {
        manifest_url: url.to_string(),
        manifest,
    }
    .descriptor()?;
    Ok(current.installed_access().warning)
}

#[tauri::command]
pub async fn discovery_resolve_source(manifest_url: String) -> Result<Installation, String> {
    let url = custom::manifest_url(&manifest_url)?;
    if let Some(s) = sources()
        .iter()
        .find(|s| url.as_str() == format!("{}/manifest.json", s.origin))
    {
        s.current_manifest(false).await?;
        return Ok(Installation {
            id: s.id.clone(),
            enabled: true,
            custom: None,
        });
    }
    let bytes = custom::fetch(url.clone(), 64 * 1024).await?;
    let document = serde_json::from_slice(&bytes).map_err(|_| "Invalid MIDI source manifest")?;
    let custom = CustomSource {
        manifest_url: url.to_string(),
        manifest: custom::Manifest::parse(&document, &url.origin().ascii_serialization())?,
    };
    let source = custom.descriptor()?;
    *source.published.lock().await = Some(PublishedManifest {
        access: published_manifest(&source, &document)?,
        fetched_at: Instant::now(),
    });
    Ok(Installation {
        id: source.id,
        enabled: true,
        custom: Some(custom),
    })
}

impl Source {
    fn manifest_url(&self) -> Result<Url, String> {
        if let Some((url, _)) = &self.custom_manifest {
            return Ok(url.clone());
        }
        locked_url(
            &self.origin,
            "/manifest.json",
            std::slice::from_ref(&self.origin),
        )
    }

    fn installed_access(&self) -> ManifestAccess {
        let compatibility = self
            .versions
            .check(self.protocol_version.into(), self.unsupported_auth);
        ManifestAccess {
            paths: self.endpoints.clone(),
            warning: compatibility.warning,
            use_credentials: self.auth.is_some() && compatibility.accounts_supported,
        }
    }

    fn known_endpoints(&self) -> Endpoints {
        self.published
            .try_lock()
            .ok()
            .and_then(|cache| cache.as_ref().map(|c| c.access.paths.clone()))
            .unwrap_or_else(|| self.endpoints.clone())
    }

    async fn current_manifest(&self, refresh: bool) -> Result<ManifestAccess, String> {
        if !self.verified && self.custom_manifest.is_none() {
            return Ok(self.installed_access());
        }
        // All callers for one installed source share its fetch, independently of other sources.
        let mut cache = self.published.lock().await;
        if let Some(fresh) = cache
            .as_ref()
            .filter(|c| !refresh && c.fetched_at.elapsed() < Duration::from_secs(300))
        {
            return Ok(fresh.access.clone());
        }
        if !refresh && self.custom_manifest.is_some() && self.auth.is_none() {
            return Ok(self.installed_access());
        }
        let bytes = self.fetch(self.manifest_url()?, 64 * 1024).await?;
        *cache = None;
        let manifest = serde_json::from_slice(&bytes).map_err(|_| "Invalid source manifest")?;
        let access = published_manifest(self, &manifest)?;
        *cache = Some(PublishedManifest {
            access: access.clone(),
            fetched_at: Instant::now(),
        });
        Ok(access)
    }

    async fn fetch(&self, url: Url, limit: usize) -> Result<Vec<u8>, String> {
        if self.verified {
            fetch(url, limit).await
        } else {
            custom::fetch(url, limit).await
        }
    }
}

fn locked_url(base: &str, path: &str, allowed: &[String]) -> Result<Url, String> {
    let url = Url::parse(base)
        .and_then(|u| u.join(path))
        .map_err(|_| "Invalid source URL")?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || !allowed.contains(&url.origin().ascii_serialization())
    {
        return Err("Unapproved source origin".into());
    }
    Ok(url)
}
fn endpoint(s: &Source, paths: &Endpoints, action: &str, id: &str) -> Result<Url, String> {
    let path = paths.get(action).ok_or_else(|| {
        format!("This MIDI source has no usable {action} endpoint on its HTTPS origin.")
    })?;
    locked_url(
        &s.origin,
        &path.replace("{id}", &urlencoding::encode(id)),
        std::slice::from_ref(&s.origin),
    )
}
async fn fetch(url: Url, limit: usize) -> Result<Vec<u8>, String> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(35))
            .build()
            .expect("Discovery HTTP client")
    });
    fetch_with(client, url, limit).await
}
async fn fetch_with(client: &Client, url: Url, limit: usize) -> Result<Vec<u8>, String> {
    let res = client
        .get(url)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if !res.status().is_success() {
        return Err(format!("Source returned HTTP {}", res.status()));
    }
    read_limited(res, limit).await
}
async fn read_limited(mut res: reqwest::Response, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| e.without_url().to_string())? {
        if bytes.len() + chunk.len() > limit {
            return Err("Source response too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
fn published_manifest(s: &Source, manifest: &Value) -> Result<ManifestAccess, String> {
    let expected_id = s.custom_manifest.as_ref().map_or(&s.id, |(_, id)| id);
    if manifest["id"].as_str() != Some(expected_id.as_str()) {
        return Err("The manifest identifies a different MIDI source.".into());
    }
    let protocol = manifest["protocolVersion"].as_u64().unwrap_or(0);
    let declared_auth = manifest.get("auth").filter(|value| !value.is_null());
    let auth_matches = match declared_auth {
        None => s.auth.is_none(),
        Some(value) => {
            serde_json::from_value::<auth::AuthConfig>(value.clone()).is_ok_and(|config| {
                config.validate(&s.origin).is_ok() && Some(&config) == s.auth.as_ref()
            })
        }
    };
    let compatibility =
        Versions::from_manifest(manifest).check(protocol, declared_auth.is_some() && !auth_matches);
    let published_paths = supported_paths(&s.origin, manifest)?;
    let paths = if s.custom_manifest.is_some() {
        // User-installed sources keep the API paths accepted at installation.
        s.endpoints.clone()
    } else {
        published_paths
    };
    Ok(ManifestAccess {
        paths,
        warning: compatibility.warning,
        use_credentials: s.auth.is_some() && auth_matches && compatibility.accounts_supported,
    })
}

fn supported_paths(origin: &str, manifest: &Value) -> Result<Endpoints, String> {
    let published = manifest["endpoints"]
        .as_object()
        .ok_or("Missing MIDI source endpoints")?;
    let allowed = [origin.to_owned()];
    let mut paths = Endpoints::new();
    for action in ["browse", "search", "details", "preview", "download"] {
        let Some(path) = published.get(action).and_then(Value::as_str) else {
            continue;
        };
        if path.trim().is_empty() || path.len() > 2048 {
            continue;
        }
        let sample = path.replace("{id}", "item");
        if locked_url(origin, &sample, &allowed).is_ok_and(|url| url.fragment().is_none()) {
            paths.insert(action.to_owned(), path.to_owned());
        }
    }
    Ok(paths)
}
fn digest(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing destination")?;
    let write = || -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(data)?;
        tmp.persist(path)?;
        Ok(())
    };
    write().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn discovery_catalog(
    state: tauri::State<'_, super::AppState>,
    source_id: String,
    query: String,
    cursor: Option<String>,
    item_id: Option<String>,
    filter_field: Option<String>,
) -> Result<Value, String> {
    let s = source(&state.settings, &source_id)?;
    if query.len() > 800
        || cursor.as_ref().is_some_and(|c| c.len() > 1024)
        || item_id.as_ref().is_some_and(|v| v.len() > 512)
    {
        return Err("Invalid catalog request".into());
    }
    if let Some(field) = filter_field.as_deref() {
        if !matches!(field, "artist" | "arranger" | "uploader") {
            return Err("Invalid catalog filter".into());
        }
    }
    let action = if item_id.is_some() {
        "details"
    } else if query.is_empty() {
        "browse"
    } else {
        "search"
    };
    let catalog_url = |paths: &Endpoints| -> Result<Url, String> {
        let mut url = endpoint(&s, paths, action, item_id.as_deref().unwrap_or(""))?;
        if action != "details" {
            if !query.is_empty() {
                url.query_pairs_mut().append_pair("q", &query);
                if let Some(field) = filter_field.as_deref() {
                    url.query_pairs_mut().append_pair("field", field);
                }
            }
            if let Some(cursor) = cursor.as_deref() {
                url.query_pairs_mut().append_pair("cursor", cursor);
            }
        }
        Ok(url)
    };
    // Authenticated catalogs can contain private metadata and account-specific links.
    if s.auth.is_some() || s.unsupported_auth {
        let access = s.current_manifest(false).await?;
        let url = catalog_url(&access.paths)?;
        let bytes = access.fetch_api(&s, url, 2 * 1024 * 1024).await?;
        let data: Value = serde_json::from_slice(&bytes).map_err(|_| "Invalid catalog JSON")?;
        return Ok(json!({"data":data,"stale":false,"endpoints":access.paths}));
    }
    // Keep existing offline pages usable across route moves. A new action has no bundled URL.
    let cache_key = match catalog_url(&s.endpoints) {
        Ok(original) => digest(original.as_str()),
        Err(_) => digest(&json!([action, item_id, query, cursor, filter_field]).to_string()),
    };
    let path = amp_core::paths::app_data_dir()
        .join("cache/discover")
        .join(&s.id)
        .join("catalog")
        .join(cache_key);
    let cache_path = path.clone();
    let (fresh, cached) = tauri::async_runtime::spawn_blocking(move || {
        let fresh = fs::metadata(&cache_path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(300));
        let cached = fs::read(&cache_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        (fresh, cached)
    })
    .await
    .map_err(|e| e.to_string())?;
    if fresh {
        if let Some(data) = &cached {
            return Ok(json!({"data":data,"stale":false,"endpoints":s.known_endpoints()}));
        }
    }
    let refresh = async {
        let access = s.current_manifest(false).await?;
        let bytes = s
            .fetch(catalog_url(&access.paths)?, 2 * 1024 * 1024)
            .await?;
        tauri::async_runtime::spawn_blocking(move || {
            let data: Value =
                serde_json::from_slice(&bytes).map_err(|_| "Invalid catalog JSON".to_owned())?;
            let _ = write_atomic(&path, &bytes);
            Ok::<_, String>((data, access.paths))
        })
        .await
        .map_err(|e| e.to_string())?
    }
    .await;
    match (refresh, cached) {
        (Ok((data, paths)), _) => Ok(json!({"data":data,"stale":false,"endpoints":paths})),
        (Err(_), Some(data)) => {
            Ok(json!({"data":data,"stale":true,"endpoints":s.known_endpoints()}))
        }
        (Err(error), None) => Err(error),
    }
}

#[tauri::command]
pub async fn discovery_downloads(
    state: tauri::State<'_, super::AppState>,
) -> Result<Vec<(String, String, PathBuf)>, String> {
    state
        .db
        .discovery_downloads(&amp_core::paths::app_data_dir().join("MIDIs"))
        .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CollisionAction {
    Overwrite,
    KeepBoth,
}

#[derive(Deserialize)]
pub struct CollisionChoice {
    path: PathBuf,
    action: CollisionAction,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum DownloadResult {
    Saved {
        path: PathBuf,
        #[serde(rename = "artworkPath", skip_serializing_if = "Option::is_none")]
        artwork_path: Option<PathBuf>,
    },
    Conflict { path: PathBuf, replaceable: bool },
}

fn download_folder(root: &Path, settings: &Value) -> PathBuf {
    if settings["downloadToMidiFolder"].as_bool().unwrap_or(true) {
        if let Some(folder) = settings["midiFolder"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
        {
            return PathBuf::from(folder);
        }
    }
    root.join("MIDIs")
}

fn album_art_folder(root: &Path, settings: &Value) -> PathBuf {
    if settings["downloadToMidiFolder"].as_bool().unwrap_or(true) {
        if let Some(folder) = settings["midiFolder"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
        {
            return PathBuf::from(folder).join("Album Art");
        }
    }
    root.join("Album Art")
}

async fn save_download_artwork(
    root: &Path,
    art_folder: &Path,
    s: &Source,
    midi_path: &Path,
    artwork_url: Option<&str>,
) -> Option<PathBuf> {
    let raw = artwork_url?.trim();
    if raw.is_empty() {
        return None;
    }
    let cached = cache_image(root, s, raw).await.ok()?;
    let stem = midi_path.file_stem()?.to_str()?;
    let ext = cached.extension()?.to_str()?;
    let dest = art_folder.join(format!("{stem}.{ext}"));
    let target = dest.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = fs::read(&cached).map_err(|e| e.to_string())?;
        write_atomic(&target, &bytes)
    })
    .await
    .ok()?
    .ok()?;
    Some(dest)
}

#[tauri::command]
pub async fn discovery_media(
    app: tauri::AppHandle,
    state: tauri::State<'_, super::AppState>,
    source_id: String,
    id: String,
    title: String,
    artwork: Option<String>,
    choice: Option<CollisionChoice>,
) -> Result<DownloadResult, String> {
    let root = amp_core::paths::app_data_dir();
    let settings = state.settings.get().map_err(|e| e.to_string())?;
    let folder = download_folder(&root, &settings);
    let art_folder = album_art_folder(&root, &settings);
    let src = source(&state.settings, &source_id)?;
    let result = download_media(
        &root,
        &folder,
        &state.db,
        &src,
        &id,
        &title,
        choice.as_ref(),
    )
    .await?;
    match result {
        DownloadResult::Saved { path, .. } => {
            let artwork_path =
                save_download_artwork(&root, &art_folder, &src, &path, artwork.as_deref()).await;
            if let Some(ref art) = artwork_path {
                let _ = app.asset_protocol_scope().allow_file(art);
            }
            Ok(DownloadResult::Saved { path, artwork_path })
        }
        other => Ok(other),
    }
}

async fn download_media(
    root: &Path,
    folder: &Path,
    db: &amp_core::LibraryDatabase,
    s: &Source,
    id: &str,
    title: &str,
    choice: Option<&CollisionChoice>,
) -> Result<DownloadResult, String> {
    let cache = media_cache(root, s, id, "download").await?;
    let default_folder = root.join("MIDIs");
    if let Some(path) = db
        .discovery_download(&default_folder, &s.id, id)
        .map_err(|e| e.to_string())?
    {
        return Ok(DownloadResult::Saved {
            path,
            artwork_path: None,
        });
    }
    if !folder.is_absolute() || (folder != default_folder && !folder.is_dir()) {
        return Err("The selected MIDI folder is unavailable".into());
    }
    let target = folder.join(format!("{}.mid", download_stem(title)));
    let action = choice
        .filter(|choice| choice.path == target)
        .map(|choice| &choice.action);
    if let Some(conflict) = download_conflict(&target, action)? {
        return Ok(conflict);
    }
    let bytes = if s.auth.is_none() && s.shared_midi && cache.is_file() {
        let bytes = fs::read(cache).map_err(|e| e.to_string())?;
        amp_core::parse_midi_bytes(&bytes).map_err(|_| "Invalid cached MIDI")?;
        bytes
    } else {
        fetch_midi(s, id, "download").await?
    };
    store_download(db, &default_folder, &target, &s.id, id, &bytes, action)
}

async fn media_cache(root: &Path, s: &Source, id: &str, action: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.len() > 512 {
        return Err("Invalid item ID".into());
    }
    if !s.known_endpoints().contains_key(action)
        && !s.current_manifest(false).await?.paths.contains_key(action)
    {
        return Err("Media unavailable".into());
    }
    Ok(root
        .join("cache/discover")
        .join(&s.id)
        .join("midi")
        .join(format!("{}.mid", digest(id))))
}

async fn preview_media(
    root: &Path,
    db: &amp_core::LibraryDatabase,
    s: &Source,
    id: &str,
) -> Result<PathBuf, String> {
    let cache = media_cache(root, s, id, "preview").await?;
    if cache.is_file() {
        return Ok(cache);
    }
    if s.shared_midi {
        if let Some(saved) = db
            .discovery_download(&root.join("MIDIs"), &s.id, id)
            .map_err(|e| e.to_string())?
        {
            return Ok(saved);
        }
    }
    write_atomic(&cache, &fetch_midi(s, id, "preview").await?)?;
    Ok(cache)
}

async fn fetch_midi(s: &Source, id: &str, action: &str) -> Result<Vec<u8>, String> {
    let access = s.current_manifest(false).await?;
    let url = endpoint(s, &access.paths, action, id)?;
    let data = access.fetch_api(s, url, 64 * 1024).await?;
    let link: Value = serde_json::from_slice(&data).map_err(|_| "Invalid media response")?;
    let link = link["url"].as_str().ok_or("Missing media URL")?;
    let url = if s.verified {
        locked_url(&s.origin, link, &s.media_origins)?
    } else {
        Url::parse(&s.origin)
            .and_then(|origin| origin.join(link))
            .map_err(|_| "Invalid MIDI URL")?
    };
    let bytes = s.fetch(url, 8 * 1024 * 1024).await?;
    if !bytes.starts_with(b"MThd") {
        return Err("Expected a MIDI file".into());
    }
    amp_core::parse_midi_bytes(&bytes).map_err(|_| "Invalid MIDI file")?;
    Ok(bytes)
}

fn download_stem(title: &str) -> String {
    let title = title.trim();
    let title = title
        .rsplit_once('.')
        .filter(|(_, ext)| ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi"))
        .map_or(title, |(stem, _)| stem);
    let mut safe_title: String = title
        .chars()
        .filter(|c| !c.is_control() && !"<>:\"/\\|?*".contains(*c))
        .take(70)
        .collect();
    // Leave space for a collision suffix on filesystems with a 255-byte name limit.
    while safe_title.len() > 220 {
        safe_title.pop();
    }
    let safe_title = safe_title.trim().trim_end_matches([' ', '.']);
    let stem = safe_title
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem.starts_with("COM")
        || stem.starts_with("LPT");
    if safe_title.is_empty() {
        "Untitled".into()
    } else if reserved {
        format!("_{safe_title}")
    } else {
        safe_title.to_owned()
    }
}

fn download_conflict(
    path: &Path,
    action: Option<&CollisionAction>,
) -> Result<Option<DownloadResult>, String> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let replaceable = meta.is_file() && !meta.file_type().is_symlink();
    if matches!(action, Some(CollisionAction::KeepBoth))
        || (replaceable && matches!(action, Some(CollisionAction::Overwrite)))
    {
        return Ok(None);
    }
    Ok(Some(DownloadResult::Conflict {
        path: path.to_owned(),
        replaceable,
    }))
}

fn store_download(
    db: &amp_core::LibraryDatabase,
    default_folder: &Path,
    target: &Path,
    source: &str,
    id: &str,
    bytes: &[u8],
    action: Option<&CollisionAction>,
) -> Result<DownloadResult, String> {
    static SAVE: Mutex<()> = Mutex::new(());
    let _save = SAVE.lock().map_err(|e| e.to_string())?;
    if let Some(path) = db
        .discovery_download(default_folder, source, id)
        .map_err(|e| e.to_string())?
    {
        return Ok(DownloadResult::Saved {
            path,
            artwork_path: None,
        });
    }
    if let Some(conflict) = download_conflict(target, action)? {
        return Ok(conflict);
    }
    let folder = target.parent().ok_or("Missing MIDI folder")?;
    if folder == default_folder {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    let stem = target
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Missing MIDI title")?;
    let mut path = target.to_owned();
    let mut suffix = 2;
    loop {
        if matches!(action, Some(CollisionAction::KeepBoth))
            && download_conflict(&path, None)?.is_some()
        {
            path = folder.join(format!("{stem} ({suffix}).mid"));
            suffix += 1;
            continue;
        }
        let key = path
            .strip_prefix(default_folder)
            .ok()
            .filter(|p| p.components().count() == 1)
            .unwrap_or(&path);
        let mut tmp = tempfile::NamedTempFile::new_in(folder).map_err(|e| e.to_string())?;
        tmp.write_all(bytes).map_err(|e| e.to_string())?;
        let mut race = false;
        let result =
            db.publish_discovery_download(&key.to_string_lossy(), source, id, || {
                match if matches!(action, Some(CollisionAction::Overwrite)) {
                    tmp.persist(&path)
                } else {
                    tmp.persist_noclobber(&path)
                } {
                    Ok(_) => Ok(()),
                    Err(e) => {
                        race = e.error.kind() == std::io::ErrorKind::AlreadyExists;
                        Err(e.error)
                    }
                }
            });
        if race {
            if matches!(action, Some(CollisionAction::KeepBoth)) {
                path = folder.join(format!("{stem} ({suffix}).mid"));
                suffix += 1;
                continue;
            }
            if let Some(conflict) = download_conflict(target, None)? {
                return Ok(conflict);
            }
        }
        result?;
        return Ok(DownloadResult::Saved {
            path,
            artwork_path: None,
        });
    }
}

struct PreviewSession {
    renderer: Mutex<MidiPreview>,
    playback: AudioSynth,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewHandle {
    session: ResourceId,
    sample_rate: u32,
    duration: f64,
}

impl tauri::Resource for PreviewSession {}

#[tauri::command]
pub async fn discovery_preview(
    state: tauri::State<'_, super::AppState>,
    webview: tauri::Webview,
    source_id: String,
    id: String,
) -> Result<PreviewHandle, String> {
    let s = source(&state.settings, &source_id)?;
    let bytes = if s.auth.is_some() {
        if id.is_empty() || id.len() > 512 { return Err("Invalid item ID".into()); }
        fetch_midi(&s, &id, "preview").await?
    } else {
        let path = preview_media(&amp_core::paths::app_data_dir(), &state.db, &s, &id).await?;
        tauri::async_runtime::spawn_blocking(move || fs::read(path)).await
            .map_err(|e| e.to_string())?.map_err(|e| e.to_string())?
    };
    let playback = state
        .audio_synth
        .lock()
        .unwrap()
        .clone()
        .ok_or("Audio synthesizer unavailable")?;
    let (preview, duration) = tauri::async_runtime::spawn_blocking(move || {
        let renderer = playback.open_midi_preview(&bytes)?;
        let duration = renderer.duration_seconds();
        Ok::<_, String>((
            PreviewSession {
                renderer: Mutex::new(renderer),
                playback,
            },
            duration,
        ))
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(PreviewHandle {
        session: webview.resources_table().add(preview),
        sample_rate: MidiPreview::SAMPLE_RATE,
        duration,
    })
}

#[tauri::command]
pub async fn discovery_preview_seek(
    webview: tauri::Webview,
    session: ResourceId,
    position: f64,
) -> Result<(), String> {
    if !position.is_finite() {
        return Err("Invalid preview position".into());
    }
    let preview = webview
        .resources_table()
        .get::<PreviewSession>(session)
        .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        preview
            .renderer
            .lock()
            .map_err(|_| "Preview is unavailable".to_string())?
            .seek(position);
        Ok::<_, String>(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn discovery_preview_read(
    webview: tauri::Webview,
    session: ResourceId,
) -> Result<tauri::ipc::Response, String> {
    let preview = webview
        .resources_table()
        .get::<PreviewSession>(session)
        .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut renderer = preview
            .renderer
            .lock()
            .map_err(|_| "Preview is unavailable".to_string())?;
        let (volume, normalize) = preview.playback.preview_levels()?;
        let samples = renderer.read(volume, normalize);
        let pcm: Vec<u8> = samples.into_iter().flat_map(f32::to_le_bytes).collect();
        Ok(tauri::ipc::Response::new(pcm))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.starts_with(b"\x00\x00\x01\x00") {
        Some("ico")
    } else {
        None
    }
}

fn find_cached_image(dir: &Path, hash: &str) -> Option<PathBuf> {
    ["png", "jpg", "webp", "gif", "ico"]
        .into_iter()
        .map(|ext| dir.join(format!("{hash}.{ext}")))
        .find(|path| path.is_file())
}

fn resolve_image_url(s: &Source, raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("Invalid image URL".into());
    }
    if s.verified {
        let mut allowed = Vec::with_capacity(1 + s.media_origins.len());
        allowed.push(s.origin.clone());
        allowed.extend(s.media_origins.iter().cloned());
        locked_url(&s.origin, trimmed, &allowed)
    } else {
        let url = Url::parse(&s.origin)
            .and_then(|origin| origin.join(trimmed))
            .map_err(|_| "Invalid image URL")?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err("Invalid image URL".into());
        }
        Ok(url)
    }
}

async fn cache_image(root: &Path, s: &Source, raw: &str) -> Result<PathBuf, String> {
    let target = resolve_image_url(s, raw)?;
    let dir = root.join("cache/discover").join(&s.id).join("images");
    let hash = digest(target.as_str());
    let cache_dir = dir.clone();
    let cache_hash = hash.clone();
    if let Some(cached) =
        tauri::async_runtime::spawn_blocking(move || find_cached_image(&cache_dir, &cache_hash))
            .await
            .map_err(|e| e.to_string())?
    {
        return Ok(cached);
    }
    let bytes = s.fetch(target, 2 * 1024 * 1024).await?;
    let ext = image_extension(&bytes).ok_or("Unsupported image format")?;
    let dest = dir.join(format!("{hash}.{ext}"));
    let write_dest = dest.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = write_atomic(&write_dest, &bytes) {
            if !write_dest.is_file() {
                return Err(err);
            }
        }
        Ok::<_, String>(())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(dest)
}

#[tauri::command]
pub async fn discovery_image(
    app: tauri::AppHandle,
    state: tauri::State<'_, super::AppState>,
    source_id: String,
    url: String,
) -> Result<String, String> {
    let s = installed_or_directory_source(&state.settings, &source_id)?;
    let path = cache_image(&amp_core::paths::app_data_dir(), &s, &url).await?;
    let _ = app.asset_protocol_scope().allow_file(&path);
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn discovery_preview_close(webview: tauri::Webview, session: ResourceId) -> Result<(), String> {
    webview
        .resources_table()
        .take::<PreviewSession>(session)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_preview(path: &Path, font: &Path) -> MidiPreview {
        let bank = amp_core::SoundFont::new(&mut fs::File::open(font).unwrap()).unwrap();
        MidiPreview::new(
            &fs::read(path).unwrap(),
            vec![std::sync::Arc::new(bank)],
            true,
        )
        .unwrap()
    }
    fn fixture_source() -> Source {
        serde_json::from_value(json!({
            "id": "fixture", "name": "Fixture MIDI", "protocolVersion": 1,
            "origin": "https://source.example", "mediaOrigins": ["https://media.example"],
            "sharedMidi": true, "endpoints": {"browse": "/browse", "preview": "/preview?id={id}", "download": "/download?id={id}"}
        })).unwrap()
    }

    #[test]
    fn preset_ids_require_an_enabled_installation_and_a_directory_entry() {
        let directory = [fixture_source()];
        assert!(enabled_sources(&directory, &json!({})).is_empty());
        let settings = |enabled| json!({"midiSources":[{"id":"fixture","enabled":enabled},{"id":"unreviewed","enabled":true}]});
        assert!(enabled_sources(&directory, &settings(false)).is_empty());
        assert_eq!(
            enabled_sources(&directory, &settings(true))[0].id,
            "fixture"
        );
        assert!(enabled_sources(&[], &settings(true)).is_empty());
    }

    #[test]
    fn custom_installations_keep_their_identity_and_trust_after_reload() {
        let mut preset = fixture_source();
        preset.verified = true;
        let directory = [preset];
        let snapshot = |url: &str| {
            json!({
                "manifestUrl": url,
                "manifest": { "protocolVersion": 1, "id": "fixture", "name": "Independent catalog",
                    "endpoints": { "browse": "/api/browse" }, "verified": true }
            })
        };
        let snapshot_a = snapshot("https://a.example/manifest.json");
        let snapshot_b = snapshot("https://b.example/manifest.json");
        let custom_id = |value: &Value| {
            serde_json::from_value::<CustomSource>(value.clone())
                .unwrap()
                .descriptor()
                .unwrap()
                .id
        };
        let a = custom_id(&snapshot_a);
        let b = custom_id(&snapshot_b);
        assert_ne!(a, b);
        let settings = json!({"midiSources":[
            {"id": a, "enabled":true, "custom": snapshot_a, "verified":true},
            {"id":"fixture", "enabled":true},
            {"id": b, "enabled":false, "custom":snapshot_b},
            {"id":"fixture", "enabled":true, "custom":snapshot_a}
        ]});
        let active = enabled_sources(&directory, &settings);
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].id, a);
        assert!(!active[0].verified);
        assert!(active[1].verified);
        assert_eq!(
            endpoint(&active[0], &active[0].endpoints, "browse", "").unwrap().as_str(),
            "https://a.example/api/browse"
        );
    }

    #[test]
    fn custom_manifest_and_endpoint_validation() {
        assert_eq!(
            custom::manifest_url("https://host.example")
                .unwrap()
                .as_str(),
            "https://host.example/manifest.json"
        );
        for url in [
            "http://host.example",
            "https://user@host.example",
            "https://127.0.0.1/m",
            "https://[::1]/m",
        ] {
            assert!(custom::manifest_url(url).is_err());
        }
        for (version, browse) in [(1, "//other.example/browse"), (1, "")] {
            let custom: CustomSource = serde_json::from_value(json!({"manifestUrl":"https://host.example/addon.json",
                "manifest":{"protocolVersion":version,"id":"source","name":"Source","endpoints":{"browse":browse}}})).unwrap();
            assert!(custom.descriptor().is_err());
        }
    }

    #[test]
    fn reviewed_origins_only() {
        let s = &fixture_source();
        for path in [
            "//other.test/file",
            "http://media.example/file",
            "https://user@media.example/file",
        ] {
            assert!(locked_url(&s.origin, path, &s.media_origins).is_err());
        }
        assert_eq!(
            endpoint(s, &s.endpoints, "preview", "a #1.mid").unwrap().query(),
            Some("id=a%20%231.mid")
        );
    }
    #[test]
    fn official_sources_follow_same_origin_routes_and_ignore_unrelated_additions() {
        let s = &fixture_source();
        let mut manifest = serde_json::to_value(s).unwrap();
        manifest["endpoints"]["health"] = json!("/api/health");
        manifest["endpoints"]["preview"] = json!("https://source.example:443/v2/play/{id}");
        manifest["endpoints"]["search"] = json!("/new-search");
        manifest["icon"] = json!("/updated-icon.png");
        let paths = published_manifest(s, &manifest).unwrap().paths;
        assert_eq!(
            endpoint(s, &paths, "preview", "Song #4").unwrap().as_str(),
            "https://source.example/v2/play/Song%20%234"
        );
        assert!(paths.contains_key("search"));
        assert!(!paths.contains_key("health"));

        for invalid in [
            "http://source.example/preview",
            "//elsewhere.example/preview",
            "https://source.example:8443/preview",
            "https://user@source.example/preview",
            "/browse#fragment",
        ] {
            manifest["endpoints"]["preview"] = json!(invalid);
            let paths = published_manifest(s, &manifest).unwrap().paths;
            assert!(endpoint(s, &paths, "preview", "test").is_err());
            assert!(endpoint(s, &paths, "browse", "").is_ok());
        }
        manifest["id"] = json!("different");
        assert!(published_manifest(s, &manifest).is_err());
    }

    #[test]
    fn compatibility_warnings_keep_public_routes_and_protect_credentials() {
        let mut s = fixture_source();
        s.auth =
            serde_json::from_value(json!({"cookieName":"__Host-app","status":"/account"})).unwrap();
        let mut manifest = json!({
            "id":s.id, "protocolVersion":1, "templateVersion":"0.3.2", "auth":s.auth,
            "endpoints":{"browse":"/v2/browse","preview":"/play/{id}","health":"/api/health"}
        });
        let access = published_manifest(&s, &manifest).unwrap();
        assert_eq!(access.warning, None);
        assert!(access.use_credentials);

        for (template, protocol, min, warning, credentials) in [
            (json!("0.3.99"), 1, Value::Null, None, true),
            (json!("0.4.0"), 1, Value::Null, None, true),
            (
                Value::Null,
                1,
                Value::Null,
                Some(SourceWarning::OutdatedAddon),
                true,
            ),
            (
                json!("0.2.9"),
                1,
                Value::Null,
                Some(SourceWarning::OutdatedAddon),
                true,
            ),
            (
                json!("0.3.2"),
                0,
                Value::Null,
                Some(SourceWarning::OutdatedAddon),
                false,
            ),
            (
                json!("0.3.2"),
                2,
                Value::Null,
                Some(SourceWarning::OutdatedApp),
                false,
            ),
            (
                json!("0.3.2"),
                1,
                json!("invalid"),
                Some(SourceWarning::OutdatedAddon),
                false,
            ),
            (
                Value::Null,
                1,
                json!("999.0.0"),
                Some(SourceWarning::OutdatedApp),
                false,
            ),
        ] {
            manifest["templateVersion"] = template;
            manifest["protocolVersion"] = json!(protocol);
            manifest["minAppVersion"] = min;
            let access = published_manifest(&s, &manifest).unwrap();
            assert_eq!(access.warning, warning);
            assert_eq!(access.use_credentials, credentials);
            assert_eq!(
                endpoint(&s, &access.paths, "preview", "1").unwrap().path(),
                "/play/1"
            );
        }
        manifest["minAppVersion"] = Value::Null;
        manifest["templateVersion"] = json!("0.3.2");
        manifest["auth"]["status"] = json!("/new-account");
        let changed = published_manifest(&s, &manifest).unwrap();
        assert_eq!(changed.warning, Some(SourceWarning::OutdatedApp));
        assert!(!changed.use_credentials);
        assert!(changed.paths.contains_key("browse"));
    }

    #[test]
    fn custom_sources_can_use_public_paths_with_a_future_account_format() {
        let document = json!({
            "id":"addon","name":"Future Catalog","protocolVersion":2,"templateVersion":"0.3.2",
            "endpoints":{"browse":"/browse","preview":"/preview/{id}","newFeature":{"format":2}},
            "auth":{"method":"future"}
        });
        let manifest = custom::Manifest::parse(&document, "https://source.example").unwrap();
        let install = CustomSource {
            manifest_url: "https://source.example/manifest.json".into(),
            manifest,
        };
        let restored: CustomSource =
            serde_json::from_value(serde_json::to_value(install).unwrap()).unwrap();
        let source = restored.descriptor().unwrap();
        let access = source.installed_access();
        assert_eq!(access.warning, Some(SourceWarning::OutdatedApp));
        assert!(!access.use_credentials && source.auth.is_none());
        assert!(endpoint(&source, &access.paths, "preview", "song").is_ok());
    }

    #[test]
    fn installed_custom_accounts_honor_the_latest_version_and_sign_in_contract() {
        let origin = "https://independent.example";
        let mut document = json!({
            "id": "independent", "name": "Independent", "protocolVersion": 1,
            "templateVersion": "0.3.2",
            "auth": {"cookieName": "__Host-app", "status": "/account"},
            "endpoints": {"browse": "/browse", "preview": "/preview/{id}"}
        });
        let install = CustomSource {
            manifest_url: format!("{origin}/catalog/manifest.json"),
            manifest: custom::Manifest::parse(&document, origin).unwrap(),
        };
        let source = install.descriptor().unwrap();
        assert_eq!(
            source.manifest_url().unwrap().as_str(),
            install.manifest_url
        );
        document["auth"]["authorize"] = Value::Null;
        assert!(
            published_manifest(&source, &document)
                .unwrap()
                .use_credentials
        );

        document["minAppVersion"] = json!("999.0.0");
        document["endpoints"]["preview"] = json!("/new/{id}");
        let access = published_manifest(&source, &document).unwrap();
        assert_eq!(access.warning, Some(SourceWarning::OutdatedApp));
        assert!(!access.use_credentials);
        assert_eq!(access.paths["preview"], "/preview/{id}");
        tauri::async_runtime::block_on(async {
            *source.published.lock().await = Some(PublishedManifest {
                access,
                fetched_at: Instant::now(),
            });
            let reopened = install
                .descriptor()
                .unwrap()
                .current_manifest(false)
                .await
                .unwrap();
            assert!(!reopened.use_credentials);
            assert_eq!(reopened.warning, Some(SourceWarning::OutdatedApp));
        });

        document["minAppVersion"] = Value::Null;
        document["auth"]["status"] = json!("/another-account");
        assert!(
            !published_manifest(&source, &document)
                .unwrap()
                .use_credentials
        );
        document["id"] = json!("another-source");
        assert!(published_manifest(&source, &document).is_err());
    }

    #[test]
    fn image_validation_caching_and_source_lookup() {
        assert_eq!(image_extension(b"\x89PNG\r\n\x1a\nxxxx"), Some("png"));
        assert_eq!(image_extension(b"\xff\xd8\xff\xe0"), Some("jpg"));
        assert_eq!(image_extension(b"RIFF\x00\x00\x00\x00WEBP"), Some("webp"));
        assert_eq!(image_extension(b"GIF89a"), Some("gif"));
        assert_eq!(image_extension(b"\x00\x00\x01\x00"), Some("ico"));
        assert_eq!(image_extension(b"<svg></svg>"), None);

        let mut verified = fixture_source();
        verified.verified = true;
        assert_eq!(
            resolve_image_url(&verified, "/icon.webp").unwrap().as_str(),
            "https://source.example/icon.webp"
        );
        assert_eq!(
            resolve_image_url(&verified, "https://media.example/art.png")
                .unwrap()
                .as_str(),
            "https://media.example/art.png"
        );
        assert!(resolve_image_url(&verified, "https://unapproved.example/a.png").is_err());
        assert!(resolve_image_url(&verified, "http://source.example/a.png").is_err());

        let custom: CustomSource = serde_json::from_value(json!({
            "manifestUrl": "https://host.example/manifest.json",
            "manifest": {
                "protocolVersion": 1, "id": "src", "name": "Src", "icon": "/icon.png",
                "endpoints": { "browse": "/api/browse" }
            }
        }))
        .unwrap();
        let custom_src = custom.descriptor().unwrap();
        assert_eq!(custom_src.icon.as_deref(), Some("/icon.png"));

        let bad_icon: CustomSource = serde_json::from_value(json!({
            "manifestUrl": "https://host.example/manifest.json",
            "manifest": {
                "protocolVersion": 1, "id": "src", "name": "Src", "icon": "http://host.example/icon.png",
                "endpoints": { "browse": "/api/browse" }
            }
        }))
        .unwrap();
        assert!(bad_icon.descriptor().is_err());

        let settings = json!({
            "midiSources": [
                { "id": "fixture", "enabled": false },
                { "id": custom_src.id, "enabled": false, "custom": serde_json::to_value(&custom).unwrap() }
            ]
        });
        assert_eq!(
            installed_or_directory_source_from(&[verified.clone()], &settings, "fixture")
                .unwrap()
                .id,
            "fixture"
        );
        assert_eq!(
            installed_or_directory_source_from(&[verified.clone()], &settings, &custom_src.id)
                .unwrap()
                .icon
                .as_deref(),
            Some("/icon.png")
        );

        let temp = tempfile::tempdir().unwrap();
        let target = resolve_image_url(&verified, "/icon.webp").unwrap();
        let cached_path = temp
            .path()
            .join("cache/discover/fixture/images")
            .join(format!("{}.webp", digest(target.as_str())));
        write_atomic(&cached_path, b"RIFF\x00\x00\x00\x00WEBP").unwrap();
        let hit = tauri::async_runtime::block_on(cache_image(temp.path(), &verified, "/icon.webp"))
            .unwrap();
        assert_eq!(hit, cached_path);
    }

    #[test]
    fn cached_midi_supports_offline_preview_and_flat_download() {
        let temp = tempfile::tempdir().unwrap();
        let s = &fixture_source();
        let id = "middle-c";
        let cache = temp
            .path()
            .join("cache/discover/fixture/midi")
            .join(format!("{}.mid", digest(id)));
        let bytes=b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0c\x00\x90\x3c\x50\x60\x80\x3c\x00\x00\xff\x2f\x00";
        write_atomic(&cache, bytes).unwrap();
        let db = amp_core::LibraryDatabase::new(Some(temp.path().join("library.db"))).unwrap();
        let preview =
            tauri::async_runtime::block_on(preview_media(temp.path(), &db, s, id)).unwrap();
        assert_eq!(Path::new(&preview), cache);
        let font =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/soundfonts/GeneralUser GS.sf2");
        let pcm = open_preview(&cache, &font).read(1.0, true);
        assert!(pcm.iter().any(|v| *v != 0.0));
        let DownloadResult::Saved { path, .. } = tauri::async_runtime::block_on(download_media(
            temp.path(),
            &temp.path().join("MIDIs"),
            &db,
            s,
            id,
            "Middle C",
            None,
        ))
        .unwrap() else {
            panic!("unexpected collision")
        };
        fs::remove_file(&cache).unwrap();
        assert_eq!(
            tauri::async_runtime::block_on(preview_media(temp.path(), &db, s, id)).unwrap(),
            path
        );
        assert!(!cache.exists());
        assert_eq!(Path::new(&path), temp.path().join("MIDIs/Middle C.mid"));
        let imported = amp_core::import_files(&db, &[PathBuf::from(path)], None).unwrap();
        assert_eq!(imported[0].title.as_deref(), Some("Middle C"));
    }

    #[test]
    fn flat_download_index_survives_reset_and_handles_collisions() {
        let temp = tempfile::tempdir().unwrap();
        let db_file = temp.path().join("library.db");
        let folder = temp.path().join("MIDIs");
        let db = amp_core::LibraryDatabase::new(Some(db_file.clone())).unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("Prelude.mid"), b"existing file").unwrap();
        let target = folder.join("Prelude.mid");
        let save = |source, action| {
            store_download(
                &db,
                &folder,
                &target,
                source,
                "1",
                source.as_bytes(),
                action,
            )
            .unwrap()
        };
        assert!(matches!(save("a", None), DownloadResult::Conflict { .. }));
        assert!(db.discovery_downloads(&folder).unwrap().is_empty());
        assert_eq!(fs::read(&target).unwrap(), b"existing file");
        let DownloadResult::Saved { path: copy, .. } = save("a", Some(&CollisionAction::KeepBoth))
        else {
            panic!()
        };
        assert_eq!(copy, folder.join("Prelude (2).mid"));
        assert!(matches!(
            save("b", Some(&CollisionAction::Overwrite)),
            DownloadResult::Saved { .. }
        ));
        assert!(matches!(
            save("c", Some(&CollisionAction::Overwrite)),
            DownloadResult::Saved { .. }
        ));
        assert!(db.discovery_download(&folder, "b", "1").unwrap().is_none());
        assert_eq!(fs::read(&target).unwrap(), b"c");
        let other = temp.path().join("Selected folder");
        fs::create_dir(&other).unwrap();
        let selected = serde_json::json!({"midiFolder":other});
        assert_eq!(download_folder(temp.path(), &selected), other);
        assert_eq!(
            download_folder(
                temp.path(),
                &serde_json::json!({"midiFolder":other,"downloadToMidiFolder":false})
            ),
            folder
        );
        assert_eq!(download_folder(temp.path(), &Value::Null), folder);
        let external = other.join("Prelude.mid");
        store_download(&db, &folder, &external, "external", "1", b"external", None).unwrap();
        db.clear_data().unwrap();
        drop(db);
        let db = amp_core::LibraryDatabase::new(Some(db_file)).unwrap();
        assert_eq!(
            db.discovery_download(&folder, "external", "1").unwrap(),
            Some(external)
        );
        assert_eq!(db.discovery_downloads(&folder).unwrap().len(), 3);
        fs::remove_file(copy).unwrap();
        assert!(db.discovery_download(&folder, "a", "1").unwrap().is_none());
    }

    #[test]
    fn full_preview_renders_the_note_after_twenty_seconds() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("late-note.mid");
        // 4224 ticks at 96 ticks/beat and 120 BPM: the only note starts at 22 s.
        let bytes=b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0d\xa1\x00\x90\x3c\x50\x60\x80\x3c\x00\x00\xff\x2f\x00";
        fs::write(&path, bytes).unwrap();
        let font =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/soundfonts/GeneralUser GS.sf2");
        let mut preview = open_preview(&path, &font);
        let mut frames = 0;
        let mut late_audio = false;
        loop {
            let chunk = preview.read(1.0, true);
            if chunk.is_empty() {
                break;
            }
            assert!(chunk.len() <= MidiPreview::CHUNK_FRAMES * 2);
            if frames >= 22 * MidiPreview::SAMPLE_RATE as usize {
                late_audio |= chunk.iter().any(|v| *v != 0.0);
            }
            frames += chunk.len() / 2;
        }
        assert!(late_audio);
        assert_eq!(frames, 23 * MidiPreview::SAMPLE_RATE as usize);

        let mut seeked = open_preview(&path, &font);
        assert_eq!(seeked.duration_seconds(), 23.0);
        seeked.seek(21.9);
        let mut remaining = 0;
        let mut audible = false;
        loop {
            let chunk = seeked.read(1.0, true);
            if chunk.is_empty() {
                break;
            }
            audible |= chunk.iter().any(|v| *v != 0.0);
            remaining += chunk.len() / 2;
        }
        assert!(audible);
        assert_eq!(remaining, 23 * MidiPreview::SAMPLE_RATE as usize - (21.9 * MidiPreview::SAMPLE_RATE as f64) as usize);
    }

    #[test]
    fn album_art_folder_and_song_metadata_persist_cover_art() {
        let temp = tempfile::tempdir().unwrap();
        let default_art = temp.path().join("Album Art");
        let midi_folder = temp.path().join("Selected MIDIs");
        fs::create_dir_all(&midi_folder).unwrap();

        assert_eq!(album_art_folder(temp.path(), &Value::Null), default_art);
        assert_eq!(
            album_art_folder(
                temp.path(),
                &serde_json::json!({"midiFolder": midi_folder})
            ),
            midi_folder.join("Album Art")
        );
        assert_eq!(
            album_art_folder(
                temp.path(),
                &serde_json::json!({"midiFolder": midi_folder, "downloadToMidiFolder": false})
            ),
            default_art
        );

        let mut verified = fixture_source();
        verified.verified = true;
        let art_url = "/cover.png";
        let target = resolve_image_url(&verified, art_url).unwrap();
        let cached_path = temp
            .path()
            .join("cache/discover/fixture/images")
            .join(format!("{}.png", digest(target.as_str())));
        let png_bytes = b"\x89PNG\r\n\x1a\nfake-png-data";
        write_atomic(&cached_path, png_bytes).unwrap();

        let midi_path = midi_folder.join("Middle C (2).mid");
        let saved_art = tauri::async_runtime::block_on(save_download_artwork(
            temp.path(),
            &midi_folder.join("Album Art"),
            &verified,
            &midi_path,
            Some(art_url),
        ))
        .expect("cached artwork should be copied into Album Art folder");
        assert_eq!(
            saved_art,
            midi_folder.join("Album Art").join("Middle C (2).png")
        );
        assert_eq!(fs::read(&saved_art).unwrap(), png_bytes);

        let db = amp_core::LibraryDatabase::new(Some(temp.path().join("library.db"))).unwrap();
        let valid_midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0c\x00\x90\x3c\x50\x60\x80\x3c\x00\x00\xff\x2f\x00";
        fs::write(&midi_path, valid_midi).unwrap();
        let imported = amp_core::import_files(&db, &[midi_path.clone()], None).unwrap();
        let song_id = imported[0].id.clone();

        db.update_song_metadata(
            &song_id,
            &amp_core::SongMetadataUpdate {
                title: Some("Middle C".into()),
                artist: Some("Bach".into()),
                album: None,
                album_id: None,
                bpm: None,
                image_path: Some(saved_art.to_string_lossy().into_owned()),
            },
        )
        .unwrap();

        let stored = db.get_song_by_id(&song_id).unwrap().unwrap();
        assert_eq!(stored.title.as_deref(), Some("Middle C"));
        assert_eq!(stored.artist.as_deref(), Some("Bach"));
        assert_eq!(
            stored.image_path.as_deref(),
            Some(saved_art.to_string_lossy().as_ref())
        );

        // Updating without image_path preserves existing cover art.
        db.update_song_metadata(
            &song_id,
            &amp_core::SongMetadataUpdate {
                title: Some("Middle C Edited".into()),
                artist: None,
                album: None,
                album_id: None,
                bpm: None,
                image_path: None,
            },
        )
        .unwrap();
        let after_edit = db.get_song_by_id(&song_id).unwrap().unwrap();
        assert_eq!(after_edit.title.as_deref(), Some("Middle C Edited"));
        assert_eq!(
            after_edit.image_path.as_deref(),
            Some(saved_art.to_string_lossy().as_ref())
        );
    }

    #[test]
    #[ignore = "requires a reviewed test source in AMP_TEST_DISCOVERY_SOURCE and contacts its API"]
    fn hosted_source_preview_and_import() {
        let temp = tempfile::tempdir().unwrap();
        let mut preset: Source =
            serde_json::from_str(&std::env::var("AMP_TEST_DISCOVERY_SOURCE").unwrap()).unwrap();
        preset.verified = true;
        let s = &preset;
        let db = amp_core::LibraryDatabase::new(Some(temp.path().join("library.db"))).unwrap();
        tauri::async_runtime::block_on(async {
            let paths = s.current_manifest(false).await.unwrap().paths;
            let bytes = fetch(endpoint(s, &paths, "browse", "").unwrap(), 2 * 1024 * 1024)
                .await
                .unwrap();
            let page: Value = serde_json::from_slice(&bytes).unwrap();
            let item = page["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["canPreview"] == true && v["canDownload"] == true)
                .unwrap();
            let id = item["id"].as_str().unwrap();
            let title = item["title"].as_str().unwrap();
            let preview = preview_media(temp.path(), &db, s, id).await.unwrap();
            let font = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("resources/soundfonts/GeneralUser GS.sf2");
            let mut renderer = open_preview(&preview, &font);
            // Live songs can begin with silence. Check for audible PCM in the first minute.
            let chunks =
                (MidiPreview::SAMPLE_RATE as usize * 60).div_ceil(MidiPreview::CHUNK_FRAMES);
            let audible = (0..chunks)
                .map(|_| renderer.read(1.0, true))
                .take_while(|pcm| !pcm.is_empty())
                .any(|pcm| {
                    assert!(pcm.len() <= MidiPreview::CHUNK_FRAMES * 2);
                    pcm.iter().any(|sample| *sample != 0.0)
                });
            assert!(audible, "expected audible preview samples for {title}");
            let DownloadResult::Saved { path: dest, .. } = download_media(
                temp.path(),
                &temp.path().join("MIDIs"),
                &db,
                s,
                id,
                title,
                None,
            )
            .await
            .unwrap() else {
                panic!()
            };
            assert!(Path::new(&dest).parent().unwrap() == temp.path().join("MIDIs"));
            let songs = amp_core::import_files(&db, &[PathBuf::from(&dest)], None).unwrap();
            assert_eq!(songs.len(), 1);
            assert_eq!(songs[0].path, dest.to_string_lossy());
        });
    }

    #[test]
    fn bundled_presets_seed_into_fresh_settings() {
        let ids = preset_ids();
        assert!(!ids.is_empty());
        let mut settings = json!({ "midiSources": [] });
        assert!(amp_core::settings::seed_midi_sources_in_value(&mut settings, &ids));
        let seeded = settings["midiSources"].as_array().unwrap();
        assert_eq!(seeded.len(), ids.len());
        assert_eq!(seeded[0]["id"], ids[0]);
        assert_eq!(seeded[0]["enabled"], true);
    }
}
