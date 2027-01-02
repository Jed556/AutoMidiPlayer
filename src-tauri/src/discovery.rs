//! Bundled presets and locally installed manifests share the catalog API. Only presets are verified.
pub(crate) mod auth;
mod bitmidi;
pub(crate) mod cloudflare;
mod compatibility;
mod custom;
pub(crate) use custom::{check_url as check_public_url, PublicDns};
pub(crate) mod health;
pub(crate) mod matching;
mod musescore;
mod upstream;
use compatibility::{Versions, Warning as SourceWarning};
use amp_core::audio::{AudioSynth, MidiPreview};
use custom::CustomSource;
use health::EndpointKind;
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
use tauri::{Emitter, Manager, ResourceId};

type Endpoints = BTreeMap<String, String>;

#[derive(Clone)]
struct ManifestAccess {
    paths: Endpoints,
    warning: Option<SourceWarning>,
    use_credentials: bool,
    cloudflare: bool,
}

struct PublishedManifest {
    access: ManifestAccess,
    fetched_at: Instant,
}

impl ManifestAccess {
    async fn fetch_api(&self, source: &Source, url: Url, limit: usize) -> Result<Vec<u8>, String> {
        if self.use_credentials {
            auth::fetch_api(source, url, limit).await
        } else if self.cloudflare && source.challenge_origin() == Some(&source.origin) {
            cloudflare::get(source, url, limit, true).await?.success()
        } else {
            source.fetch_endpoint(url, limit, EndpointKind::Api).await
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
    #[serde(default, skip_serializing)]
    opt_in_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cloudflare: Option<cloudflare::Config>,
    #[serde(skip)]
    browser: cloudflare::Browser,
    #[serde(default, skip_deserializing)]
    verified: bool,
    #[serde(skip)]
    custom_manifest: Option<(Url, String)>,
    #[serde(skip)]
    published: Arc<tokio::sync::Mutex<Option<PublishedManifest>>>,
    #[serde(skip)]
    errors: Arc<Mutex<health::ServerErrors>>,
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
    // Some sources can require interactive verification on the user's device.
    sources()
        .iter()
        .filter(|s| !s.opt_in_only)
        .map(|s| s.id.as_str())
        .collect()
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
) -> Result<health::ConnectionCheck, String> {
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
            return Ok(match cache.as_ref() {
                Some(manifest) => source.connection_check(&manifest.access),
                None => source.connection_check(&source.installed_access()),
            });
        }
        return Ok(source.connection_check(&source.current_manifest(true).await?));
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
    Ok(current.connection_check(&current.installed_access()))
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
            cloudflare: self.challenge_origin().is_some(),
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
        let bytes = self
            .fetch_endpoint(self.manifest_url()?, 64 * 1024, EndpointKind::Manifest)
            .await?;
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

    async fn fetch_endpoint(
        &self,
        url: Url,
        limit: usize,
        kind: EndpointKind,
    ) -> Result<Vec<u8>, String> {
        let client = if self.verified {
            public_client()
        } else {
            custom::client_for(&url)?
        };
        let response = request(client, url).await?;
        self.record_status(response.status(), kind);
        read_success(response, limit).await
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
fn public_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(35))
            .build()
            .expect("Discovery HTTP client")
    })
}
async fn fetch(url: Url, limit: usize) -> Result<Vec<u8>, String> {
    fetch_with(public_client(), url, limit).await
}
async fn fetch_with(client: &Client, url: Url, limit: usize) -> Result<Vec<u8>, String> {
    read_success(request(client, url).await?, limit).await
}
async fn request(client: &Client, url: Url) -> Result<reqwest::Response, String> {
    client
        .get(url)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())
}
async fn read_success(res: reqwest::Response, limit: usize) -> Result<Vec<u8>, String> {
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
        // Keep installed catalog and account paths pinned. Health is public and
        // may have been omitted by versions that did not retain this endpoint.
        let mut paths = s.endpoints.clone();
        if let Some(path) = published_paths.get("health") {
            paths.insert("health".into(), path.clone());
        }
        paths
    } else {
        published_paths
    };
    Ok(ManifestAccess {
        paths,
        warning: compatibility.warning,
        use_credentials: s.auth.is_some() && auth_matches && compatibility.accounts_supported,
        cloudflare: declared_auth.is_none() && s.challenge_origin().is_some_and(|origin| {
            manifest["cloudflare"]["origin"].as_str() == Some(origin)
        }),
    })
}

fn supported_paths(origin: &str, manifest: &Value) -> Result<Endpoints, String> {
    let published = manifest["endpoints"]
        .as_object()
        .ok_or("Missing MIDI source endpoints")?;
    let allowed = [origin.to_owned()];
    let mut paths = Endpoints::new();
    for action in ["browse", "search", "details", "preview", "download", "health"] {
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
fn digest(data: impl AsRef<[u8]>) -> String {
    Sha256::digest(data)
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
    app: tauri::AppHandle,
    state: tauri::State<'_, super::AppState>,
    source_id: String,
    query: String,
    cursor: Option<String>,
    item_id: Option<String>,
    filter_field: Option<String>,
) -> Result<Value, String> {
    let mut s = source(&state.settings, &source_id)?;
    s.browser.app = Some(app.clone());
    let mut response = fetch_catalog(&s, query, cursor, item_id, filter_field).await?;
    if s.auth.is_none() && !s.unsupported_auth {
        let index = Arc::clone(&state.discovery_index);
        response = tauri::async_runtime::spawn_blocking(move || {
            let matched = index.lock().unwrap().annotate(&s, &mut response["data"]);
            if matched { let _ = app.emit("library:updated", ()); }
            response
        }).await.map_err(|e| e.to_string())?;
    }
    Ok(response)
}

async fn fetch_catalog(s: &Source, query: String, cursor: Option<String>,
    item_id: Option<String>, filter_field: Option<String>) -> Result<Value, String> {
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
        let mut url = endpoint(s, paths, action, item_id.as_deref().unwrap_or(""))?;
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
        let bytes = access.fetch_api(s, url, 2 * 1024 * 1024).await?;
        let data: Value = serde_json::from_slice(&bytes).map_err(|_| "Invalid catalog JSON")?;
        return Ok(json!({"data":data,"stale":false,"endpoints":access.paths}));
    }
    // Keep existing offline pages usable across route moves. A new action has no bundled URL.
    let cache_key = match catalog_url(&s.endpoints) {
        Ok(original) => digest(original.as_str()),
        Err(_) => digest(json!([action, item_id, query, cursor, filter_field]).to_string()),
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
        let url = catalog_url(&access.paths)?;
        let bytes = match upstream::route(s, &access, url, 2 * 1024 * 1024).await? {
            upstream::Route::Hosted(bytes) => bytes,
            upstream::Route::VerifyOnDevice(provider) => {
                provider.catalog(s, &query, cursor.as_deref(), item_id.as_deref(), filter_field.as_deref()).await?
            }
        };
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
        #[serde(rename = "fileHash")]
        file_hash: String,
        #[serde(rename = "artworkPath", skip_serializing_if = "Option::is_none")]
        artwork_path: Option<PathBuf>,
    },
    Conflict { path: PathBuf, replaceable: bool },
}

pub(super) fn download_folder(root: &Path, settings: &Value) -> PathBuf {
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

pub(super) fn save_local_artwork(root: &Path, settings: &Value, source: &Path) -> Result<PathBuf, String> {
    let bytes = fs::read(source).map_err(|e| format!("Unable to read the selected cover: {e}"))?;
    let ext = image_extension(&bytes).ok_or("Unsupported cover image format")?;
    // Different songs can have the same title, and changing a cover needs a fresh asset URL.
    let dest = album_art_folder(root, settings).join(format!("cover-{}.{ext}", digest(&bytes)));
    if !dest.is_file() {
        write_atomic(&dest, &bytes).map_err(|e| format!("Unable to save the selected cover: {e}"))?;
    }
    Ok(dest)
}

/// Only the database registration supplies the path. Never recycle an original picker file.
pub(super) fn recycle_cover(root: &Path, settings: &Value, song: &amp_core::SongRecord) -> std::io::Result<()> {
    let Some(path) = song.image_path.as_deref().map(Path::new) else { return Ok(()); };
    if !path.is_absolute() || !path.try_exists()? { return Ok(()); }
    let Some(folder) = path.parent() else { return Ok(()); };
    let library_folder = Path::new(&song.path).parent().map(|dir| dir.join("Album Art"));
    if folder != album_art_folder(root, settings) && folder != root.join("Album Art")
        && library_folder.as_deref() != Some(folder) { return Ok(()); }
    let info = fs::symlink_metadata(path)?;
    if !info.is_file() || super::storage::is_link(&info) || super::storage::is_link(&fs::symlink_metadata(folder)?) {
        return Ok(());
    }
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { return Ok(()); };
    let content_copy = stem.strip_prefix("cover-").is_some_and(|hash| hash.len() == 64
        && amp_core::compute_file_hash(path).is_ok_and(|digest| digest == hash));
    let download_copy = song.provenance.as_ref().is_some_and(|p| p.downloaded_from.is_some())
        && path.file_stem() == Path::new(&song.path).file_stem();
    if !content_copy && !download_copy { return Ok(()); }
    let mut header = [0; 12];
    let count = std::io::Read::read(&mut fs::File::open(path)?, &mut header)?;
    if image_extension(&header[..count]) != path.extension().and_then(|s| s.to_str()) { return Ok(()); }
    trash::delete(path).map_err(|e| std::io::Error::other(format!("Could not recycle cover: {e}")))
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
    let mut src = source(&state.settings, &source_id)?;
    src.browser.app = Some(app.clone());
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
        DownloadResult::Saved { path, file_hash, .. } => {
            let artwork_path = if settings["fetchSongDetailsFromSources"].as_bool().unwrap_or(true) {
                save_download_artwork(&root, &art_folder, &src, &path, artwork.as_deref()).await
            } else { None };
            if let Some(ref art) = artwork_path {
                let _ = app.asset_protocol_scope().allow_file(art);
            }
            state.discovery_index.lock().unwrap().remember(&src.id, &id, &file_hash);
            Ok(DownloadResult::Saved { path, artwork_path, file_hash })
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
            file_hash: amp_core::compute_file_hash(&path).map_err(|e| e.to_string())?,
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
        fetch_midi(s, id, "download").await?.bytes
    };
    store_download(db, &default_folder, &target, &s.id, id, &bytes, action)
}

fn media_cache_path(root: &Path, s: &Source, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.len() > 512 {
        return Err("Invalid item ID".into());
    }
    Ok(root
        .join("cache/discover")
        .join(&s.id)
        .join("midi")
        .join(format!("{}.mid", digest(id))))
}

async fn media_cache(root: &Path, s: &Source, id: &str, action: &str) -> Result<PathBuf, String> {
    let path = media_cache_path(root, s, id)?;
    if !s.known_endpoints().contains_key(action)
        && !s.current_manifest(false).await?.paths.contains_key(action)
    {
        return Err("Media unavailable".into());
    }
    Ok(path)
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
    write_atomic(&cache, &fetch_midi(s, id, "preview").await?.bytes)?;
    Ok(cache)
}

const MIDI_BYTE_LIMIT: usize = 8 * 1024 * 1024;

struct FetchedMidi {
    bytes: Vec<u8>,
    tracks: Vec<amp_core::TrackInfo>,
}

fn midi_tracks(bytes: &[u8]) -> Result<Vec<amp_core::TrackInfo>, String> {
    if !bytes.starts_with(b"MThd") {
        return Err("Expected a MIDI file".into());
    }
    amp_core::parse_midi_bytes(bytes)
        .map(|midi| midi.tracks)
        .map_err(|_| "Invalid MIDI file".into())
}

async fn fetch_midi(s: &Source, id: &str, action: &str) -> Result<FetchedMidi, String> {
    let access = s.current_manifest(false).await?;
    let url = endpoint(s, &access.paths, action, id)?;
    let url = match upstream::route(s, &access, url, 64 * 1024).await? {
        upstream::Route::Hosted(bytes) => media_url(s, bytes)?,
        upstream::Route::VerifyOnDevice(provider) => provider.media_url(s, id).await?,
    };
    let bytes = if access.cloudflare && s.challenge_origin() == Some(url.origin().ascii_serialization().as_str()) {
        cloudflare::get(s, url, MIDI_BYTE_LIMIT, false).await?.success()?
    } else {
        s.fetch(url, MIDI_BYTE_LIMIT).await?
    };
    tauri::async_runtime::spawn_blocking(move || {
        let tracks = midi_tracks(&bytes)?;
        Ok(FetchedMidi { bytes, tracks })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn media_url(s: &Source, data: Vec<u8>) -> Result<Url, String> {
    let link: Value = serde_json::from_slice(&data).map_err(|_| "Invalid media response")?;
    let link = link["url"].as_str().ok_or("Missing media URL")?;
    if s.verified {
        let url = locked_url(&s.origin, link, &s.media_origins)?;
        if s.id == "musescore" && !musescore::is_midi(&url) {
            return Err("Invalid MuseScore MIDI URL".into());
        }
        Ok(url)
    } else {
        Url::parse(&s.origin)
            .and_then(|origin| origin.join(link))
            .map_err(|_| "Invalid MIDI URL".into())
    }
}

pub(super) fn download_stem(title: &str) -> String {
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
            file_hash: amp_core::compute_file_hash(&path).map_err(|e| e.to_string())?,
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
            file_hash: digest(bytes),
            path,
            artwork_path: None,
        });
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryTrack {
    index: usize,
    name: String,
    instrument_name: String,
    channel: u8,
    program_id: Option<u8>,
    note_count: usize,
}

fn local_midi_tracks(path: &Path) -> Option<Vec<amp_core::TrackInfo>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || super::storage::is_link(&meta) || meta.len() > MIDI_BYTE_LIMIT as u64 {
        return None;
    }
    midi_tracks(&fs::read(path).ok()?).ok()
}

async fn discovery_item_tracks(
    root: &Path,
    db: &amp_core::LibraryDatabase,
    s: &Source,
    id: &str,
    can_preview: bool,
) -> Result<Option<Vec<DiscoveryTrack>>, String> {
    // A saved copy can differ from a preview, and remains available offline.
    let cache = media_cache_path(root, s, id)?;
    let saved = db.discovery_download(&root.join("MIDIs"), &s.id, id).map_err(|e| e.to_string())?;
    let public_cache = (s.auth.is_none() && !s.unsupported_auth).then_some(cache);
    let cached = public_cache.clone();
    let local = tauri::async_runtime::spawn_blocking(move || {
        saved.as_deref().and_then(local_midi_tracks)
            .or_else(|| cached.as_deref().and_then(local_midi_tracks))
    })
    .await
    .map_err(|e| e.to_string())?;
    let tracks = if let Some(tracks) = local {
        tracks
    } else {
        if !can_preview || s.unsupported_auth || !s.known_endpoints().contains_key("preview") {
            return Ok(None);
        }
        let midi = fetch_midi(s, id, "preview").await?;
        if let Some(path) = public_cache {
            write_atomic(&path, &midi.bytes)?;
        }
        midi.tracks
    };
    Ok(Some(tracks.into_iter().filter(|t| t.note_count > 0).map(|t| DiscoveryTrack {
        index: t.index,
        name: t.name,
        instrument_name: t.instrument_name,
        channel: t.channel,
        program_id: t.program_id,
        note_count: t.note_count,
    }).collect()))
}

#[tauri::command]
pub async fn discovery_tracks(
    app: tauri::AppHandle,
    state: tauri::State<'_, super::AppState>,
    source_id: String,
    id: String,
    can_preview: bool,
) -> Result<Option<Vec<DiscoveryTrack>>, String> {
    let mut s = source(&state.settings, &source_id)?;
    s.browser.app = Some(app);
    discovery_item_tracks(&amp_core::paths::app_data_dir(), &state.db, &s, &id, can_preview).await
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
    track_count: usize,
    file_hash: String,
}

impl tauri::Resource for PreviewSession {}

#[tauri::command]
pub async fn discovery_preview(
    state: tauri::State<'_, super::AppState>,
    webview: tauri::Webview,
    source_id: String,
    id: String,
) -> Result<PreviewHandle, String> {
    let mut s = source(&state.settings, &source_id)?;
    s.browser.app = Some(webview.app_handle().clone());
    let bytes = if s.auth.is_some() {
        if id.is_empty() || id.len() > 512 { return Err("Invalid item ID".into()); }
        fetch_midi(&s, &id, "preview").await?.bytes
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
    let (preview, duration, track_count, file_hash) = tauri::async_runtime::spawn_blocking(move || {
        let renderer = playback.open_midi_preview(&bytes)?;
        let duration = renderer.duration_seconds();
        let track_count = renderer.track_count();
        Ok::<_, String>((
            PreviewSession {
                renderer: Mutex::new(renderer),
                playback,
            },
            duration,
            track_count,
            digest(&bytes),
        ))
    })
    .await
    .map_err(|e| e.to_string())??;
    if s.auth.is_none() && !s.unsupported_auth {
        state.discovery_index.lock().unwrap().remember(&s.id, &id, &file_hash);
        let _ = webview.app_handle().emit("library:updated", ());
    }
    Ok(PreviewHandle {
        session: webview.resources_table().add(preview),
        sample_rate: MidiPreview::SAMPLE_RATE,
        duration,
        track_count,
        file_hash,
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
    if state.discovery_index.lock().unwrap().art_ready(&source_id, &url) {
        let _ = app.emit("library:updated", ());
    }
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
#[path = "discovery_tests.rs"]
mod tests;
