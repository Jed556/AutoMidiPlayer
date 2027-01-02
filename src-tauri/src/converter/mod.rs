//! Native owner of linked recordings, catalog refreshes and the single model
//! operation. Nothing here depends on the lifetime of the Converter view.
mod addons;
mod devices;
mod drafts;
mod jobs;
mod models;
mod network;
mod packages;
mod protection;
mod published;
mod recovery;
pub(super) mod save;
mod startup;
pub(super) mod stream;
#[cfg(test)]
mod tests;

use amp_core::{
    audio::{ReviewScore, ReviewSynth},
    transcription::{
        audio::AudioInfo, catalog::RefreshInterval, AudioPreview, PreviewMix, Transcription,
    },
    AudioSynth,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::State;

type Result<T> = std::result::Result<T, String>;

/// Resolve built-in destinations from the offline catalogs. A third-party
/// link is only an address to show for review, never a subscription.
pub(super) fn model_link(
    address: &str,
    model: Option<String>,
) -> Option<crate::deep_link::DeepLink> {
    use crate::deep_link::DeepLink;
    use models::Official;
    let url = network::urls::manifest(address).ok()?;
    for source in [Official::MuScriptor, Official::Dettato] {
        if source.url().eq_ignore_ascii_case(&url) {
            let catalog = amp_core::transcription::catalog::Catalog::parse(source.seed()).ok()?;
            let id = model.unwrap_or(catalog.default_model);
            return catalog
                .models
                .iter()
                .any(|m| m.id == id)
                .then_some(DeepLink::SelectModel { model: id });
        }
    }
    Some(DeepLink::AddModel { url, model })
}

fn lock<T>(value: &Mutex<T>) -> Result<MutexGuard<'_, T>> {
    value
        .lock()
        .map_err(|_| "Converter service is unavailable.".to_owned())
}

fn dir(root: &Path, components: &[&str]) -> Result<PathBuf> {
    let mut path = root.to_path_buf();
    for part in std::iter::once(&"").chain(components) {
        if !part.is_empty() {
            path.push(part);
        }
        let metadata = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                // Draft restore and model discovery can both be opening this
                // profile for the first time. Validate whatever won the race.
                match fs::create_dir(&path) {
                    Ok(()) => continue,
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                        fs::symlink_metadata(&path).map_err(|e| e.to_string())?
                    }
                    Err(e) => return Err(e.to_string()),
                }
            }
            Err(e) => return Err(e.to_string()),
        };
        if crate::storage::is_link(&metadata) || !metadata.is_dir() {
            return Err("AMP cannot manage models or drafts inside a linked directory.".into());
        }
    }
    Ok(path)
}

fn regular_file(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !crate::storage::is_link(&meta) => Ok(true),
        Ok(_) => Err("Expected a regular AMP file. Linked files are not supported here.".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    if !regular_file(path)? {
        return Ok(None);
    }
    let reader = std::io::BufReader::new(fs::File::open(path).map_err(|e| e.to_string())?);
    serde_json::from_reader(reader)
        .map(Some)
        .map_err(|e| format!("Cannot read {}. {e}", path.display()))
}

fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    regular_file(path)?;
    amp_core::settings::write_json_atomic(path, value)
}

async fn background<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

struct Store {
    root: PathBuf,
    #[cfg(debug_assertions)]
    local_catalogs: Option<PathBuf>,
    catalog_refresh: RefreshInterval,
}

impl Store {
    fn refresh_interval(&self, manual: bool) -> RefreshInterval {
        if manual {
            RefreshInterval::EveryOpen
        } else {
            self.catalog_refresh
        }
    }
}

/// The active version comes first, then the expanded sidebar groups in fader order.
/// Original-only playback has no versions.
#[derive(Clone, PartialEq, Eq)]
struct ReviewSource {
    draft_id: String,
    versions: Vec<String>,
}

impl ReviewSource {
    fn includes(&self, draft_id: &str, version_id: Option<&str>) -> bool {
        self.draft_id == draft_id
            && version_id.is_none_or(|id| self.versions.iter().any(|v| v == id))
    }
}

struct Preview {
    source: ReviewSource,
    player: AudioPreview,
}

struct Schedule {
    source: ReviewSource,
    score: Arc<ReviewScore>,
}

struct Shared {
    startup: startup::Startup,
    addons: addons::Registry,
    published: published::Registry,
    offer: Mutex<Option<jobs::remote::Permit>>,
    store: Mutex<Store>,
    refreshing: AtomicBool,
    operation: Mutex<Option<jobs::Active>>,
    signals: Mutex<protection::Signals>,
    held: AtomicBool,
    preview: Mutex<Option<Preview>>,
    schedule: Mutex<Option<Schedule>>,
    pending_save: Mutex<Option<save::Pending>>,
}

#[derive(Clone)]
pub struct Converter(Arc<Shared>);

impl Converter {
    pub fn new(root: PathBuf) -> Self {
        Self(Arc::new(Shared {
            startup: startup::Startup::default(),
            addons: addons::Registry::default(),
            published: published::Registry::default(),
            offer: Mutex::new(None),
            store: Mutex::new(Store {
                root,
                #[cfg(debug_assertions)]
                local_catalogs: (!cfg!(test)).then(packages::staged),
                catalog_refresh: RefreshInterval::default(),
            }),
            refreshing: AtomicBool::new(false),
            operation: Mutex::new(None),
            signals: Mutex::new(protection::Signals::default()),
            held: AtomicBool::new(false),
            preview: Mutex::new(None),
            schedule: Mutex::new(None),
            pending_save: Mutex::new(None),
        }))
    }

    pub fn configure(&self, settings: &serde_json::Value) {
        self.0.startup.configure(settings);
        if let Ok(mut store) = self.store() {
            store.catalog_refresh = RefreshInterval::from_setting(
                &settings["midiTranscription"]["catalogRefreshInterval"],
            )
            .unwrap_or_default();
        }
        if let Ok(mut s) = self.0.signals.lock() {
            s.preferences = protection::Preferences::read(settings);
        }
    }

    pub fn input_held(&self) -> bool {
        self.0.held.load(Ordering::Acquire)
    }

    pub fn observe_focus(&self, game: bool, background: Option<bool>) {
        if let Ok(mut s) = self.0.signals.lock() {
            s.focus(game, background);
        }
    }

    pub fn observe_song(&self, active: bool) {
        if let Ok(mut s) = self.0.signals.lock() {
            s.song(active);
        }
    }

    pub fn observe_input(&self, held: bool, taps: u64) {
        if let Ok(mut s) = self.0.signals.lock() {
            s.live(held, taps);
        }
    }

    fn store(&self) -> Result<MutexGuard<'_, Store>> {
        lock(&self.0.store)
    }

    async fn refresh<F, Fut>(&self, now: u64, manual: bool, fetch: F) -> Result<bool>
    where
        F: Fn(models::Official) -> Fut,
        Fut: std::future::Future<Output = Result<Vec<u8>>>,
    {
        struct Guard<'a>(&'a AtomicBool);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        if self.0.refreshing.swap(true, Ordering::AcqRel) {
            return Ok(false);
        }
        let _guard = Guard(&self.0.refreshing);
        let fetch = &fetch;
        let check = |source: models::Official| async move {
            let c = self.clone();
            if !background(move || {
                let store = c.store()?;
                source.begin_check(&store, now, manual)
            })
            .await?
            {
                return Ok(false);
            }
            let bytes = fetch(source).await;
            let c = self.clone();
            background(move || {
                let store = c.store()?;
                source.finish_check(&store, bytes)
            })
            .await
            .map_err(|e| format!("{}: {e}", source.id()))?;
            Ok::<bool, String>(true)
        };
        // Run both to completion even when the other publisher is offline.
        let (ms, de) = tokio::join!(
            check(models::Official::MuScriptor),
            check(models::Official::Dettato)
        );
        Ok(ms? | de?)
    }

    fn import(&self, paths: Vec<PathBuf>) -> drafts::Import {
        let mut output = drafts::Import::default();
        let mut seen = HashSet::new();
        let single = paths.len() == 1;
        for path in paths {
            if !seen.insert(path.clone()) {
                continue;
            }
            // The UI opens the first successfully imported draft. A batch
            // must not keep a model-ready copy of every recording.
            let result = if output.ids.is_empty() && self.can_prepare() {
                AudioInfo::inspect_for_conversion(&path)
            } else {
                AudioInfo::inspect(&path).map(|info| (info, None))
            }
            .map_err(|e| e.to_string())
            .and_then(|(info, pcm)| {
                let (key, created) = self.store()?.import(&path, &info)?;
                self.remember_audio(&key, pcm);
                // The scan just hashed and validated this recording. A batch
                // or reopened draft still needs the normal link check on selection.
                if single && created {
                    output.waveform = Some(Waveform::new(info, None));
                }
                Ok(key)
            });
            match result {
                Ok(key) => {
                    if !output.ids.contains(&key) {
                        output.ids.push(key);
                    }
                }
                Err(e) => output.errors.push(format!(
                    "{} — {e}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
        // One summary per import, without recording names or source paths.
        if !output.ids.is_empty() {
            log::info!(target: "transcription", "Audio loaded (files: {})", output.ids.len());
        }
        if !output.errors.is_empty() {
            log::warn!(target: "transcription", "Audio import failed (files: {})", output.errors.len());
        }
        output
    }
}

#[derive(Serialize)]
pub struct Snapshot {
    warning: Option<String>,
    drafts: Vec<drafts::Draft>,
    models: models::Models,
    operation: Option<jobs::Progress>,
}

impl Converter {
    fn snapshot(&self) -> Result<Snapshot> {
        let store = self.store()?;
        let (mut drafts, mut warning) = store.scan_drafts()?;
        let operation = self.progress()?;
        for version in drafts.iter_mut().flat_map(|d| &mut d.versions) {
            if version.status == drafts::Status::Pending
                && operation.as_ref().and_then(|p| p.version_id.as_ref()) != Some(&version.id)
            {
                version.status = if version.remote.is_some() {
                    drafts::Status::Unknown
                } else {
                    drafts::Status::Interrupted
                };
            }
        }
        // Treat model discovery independently. A damaged installation must
        // never hide a saved score or prevent offline playback and export.
        let used = drafts::references(&drafts);
        let mut models = store.models(&used).unwrap_or_else(|error| {
            warning.get_or_insert(error);
            models::Models::default()
        });
        match self.0.addons.listing(&store.root, &used) {
            Ok(listing) => models.extend_local(listing),
            Err(e) => {
                warning.get_or_insert(e);
            }
        }
        match self.0.published.listing(&store, &used) {
            Ok(listing) => models.extend_published(listing),
            Err(e) => {
                warning.get_or_insert(e);
            }
        }
        Ok(Snapshot {
            drafts,
            models,
            warning,
            operation,
        })
    }
}

#[tauri::command]
pub async fn converter_snapshot(service: State<'_, Converter>) -> Result<Snapshot> {
    let c = service.inner().clone();
    background(move || c.snapshot()).await
}

/// Read cached notices without scanning, starting a worker or connecting to a provider.
#[tauri::command]
pub async fn converter_local_models(service: State<'_, Converter>) -> Result<serde_json::Value> {
    let c = service.inner().clone();
    background(move || {
        let store = c.store()?;
        let used = HashSet::new();
        let local = c.0.addons.listing(&store.root, &used).unwrap_or_default();
        let published = c.0.published.listing(&store, &used).unwrap_or_default();
        let mut notices: Vec<_> = local
            .choices
            .iter()
            .map(|item| serde_json::json!(item))
            .collect();
        notices.extend(published.choices.iter().map(|item| serde_json::json!(item)));
        Ok(serde_json::Value::Array(notices))
    })
    .await
}

#[tauri::command]
pub async fn converter_addon(
    service: State<'_, Converter>,
    action: addons::Action,
) -> Result<addons::Change> {
    let c = service.inner().clone();
    background(move || c.addon(action)).await
}

#[tauri::command]
pub async fn converter_verify_local(service: State<'_, Converter>) -> Result<bool> {
    let c = service.inner().clone();
    background(move || c.verify_local()).await
}

#[tauri::command]
pub async fn converter_refresh(service: State<'_, Converter>, manual: bool) -> Result<bool> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    service.refresh(now, manual, network::catalog).await
}

#[tauri::command]
pub async fn converter_import(
    service: State<'_, Converter>,
    paths: Vec<PathBuf>,
) -> Result<drafts::Import> {
    let c = service.inner().clone();
    background(move || Ok(c.import(paths))).await
}

#[tauri::command]
pub async fn converter_locate(
    service: State<'_, Converter>,
    draft_id: String,
    path: PathBuf,
) -> Result<bool> {
    let c = service.inner().clone();
    background(move || {
        let (info, pcm) = if c.can_prepare() {
            AudioInfo::inspect_for_conversion(&path)
        } else {
            AudioInfo::inspect(&path).map(|info| (info, None))
        }
        .map_err(|e| e.to_string())?;
        let store = c.store()?;
        if c.progress()?
            .is_some_and(|p| p.draft_id.as_ref() == Some(&draft_id))
        {
            return Err("Pause and release this conversion before changing its recording.".into());
        }
        let changed = store.locate(&draft_id, &path, info)?;
        drop(store);
        if changed {
            c.0.startup.forget_audio(&draft_id);
            c.remember_audio(&draft_id, pcm);
        }
        Ok(changed)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waveform {
    peaks: Vec<[f32; 2]>,
    peak_bin_us: u64,
    link_error: Option<String>,
}

impl Waveform {
    fn new(info: AudioInfo, link_error: Option<String>) -> Self {
        Self {
            peaks: info.peaks,
            peak_bin_us: info.peak_bin_us,
            link_error,
        }
    }
}

#[tauri::command]
pub async fn converter_waveform(
    service: State<'_, Converter>,
    draft_id: String,
) -> Result<Waveform> {
    let c = service.inner().clone();
    background(move || {
        let (info, path) = {
            let store = c.store()?;
            (store.info(&draft_id)?, store.draft(&draft_id)?.path)
        };
        let link_error = info.verify_source(&path).err().map(|e| e.to_string());
        Ok(Waveform::new(info, link_error))
    })
    .await
}

#[tauri::command]
pub async fn converter_result(
    service: State<'_, Converter>,
    draft_id: String,
    version_id: String,
) -> Result<Transcription> {
    let c = service.inner().clone();
    background(move || c.store()?.preview_result(&draft_id, &version_id)).await
}

#[tauri::command]
pub async fn converter_review(
    service: State<'_, Converter>,
    draft_id: String,
    version_id: String,
    controls: Vec<drafts::Controls>,
) -> Result<()> {
    let c = service.inner().clone();
    background(move || c.store()?.review(&draft_id, &version_id, controls)).await
}

#[tauri::command]
pub async fn converter_combine(
    service: State<'_, Converter>,
    draft_id: String,
    part_ids: Vec<String>,
) -> Result<String> {
    let c = service.inner().clone();
    background(move || c.store()?.combine(&draft_id, &part_ids)).await
}

#[tauri::command]
pub async fn converter_rename_version(
    service: State<'_, Converter>,
    draft_id: String,
    version_id: String,
    name: String,
) -> Result<()> {
    let c = service.inner().clone();
    background(move || c.store()?.rename_version(&draft_id, &version_id, &name)).await
}

#[tauri::command]
pub async fn converter_remove_version(
    service: State<'_, Converter>,
    draft_id: String,
    version_id: String,
) -> Result<()> {
    let c = service.inner().clone();
    background(move || {
        let store = c.store()?;
        if c.progress()?
            .is_some_and(|p| p.version_id.as_ref() == Some(&version_id))
        {
            return Err("Stop this conversion before removing it.".into());
        }
        store.remove_version(&draft_id, &version_id)?;
        c.clear_review(&draft_id, Some(&version_id))?;
        store.prune_unused()
    })
    .await
}

#[tauri::command]
pub async fn converter_discard(service: State<'_, Converter>, draft_id: String) -> Result<()> {
    let c = service.inner().clone();
    background(move || {
        let store = c.store()?;
        if c.progress()?
            .is_some_and(|p| p.draft_id.as_ref() == Some(&draft_id))
        {
            return Err("Stop this conversion before discarding its draft.".into());
        }
        c.clear_review(&draft_id, None)?;
        store.discard(&draft_id)?;
        c.0.startup.forget_audio(&draft_id);
        store.prune_unused()
    })
    .await
}

#[tauri::command]
pub fn converter_visibility(service: State<'_, Converter>, visible: bool) {
    service.0.startup.visibility(visible);
}

#[tauri::command]
pub async fn converter_hardware(
    service: State<'_, Converter>,
    model_id: Option<String>,
    sha256: Option<String>,
) -> Result<devices::Hardware> {
    let c = service.inner().clone();
    background(move || match (model_id, sha256) {
        (Some(key), Some(digest)) => c.engine_hardware(&key, &digest),
        (None, None) => Ok(c.0.startup.hardware.detect()),
        _ => Err("Select a model revision first.".into()),
    })
    .await
}

#[tauri::command]
pub async fn converter_prepare(
    service: State<'_, Converter>,
    selection: Option<startup::Selection>,
    opening: Option<startup::Opening>,
) -> Result<()> {
    service.prepare(selection, opening).await
}

#[tauri::command]
pub async fn converter_upload_offer(
    service: State<'_, Converter>,
    request: jobs::Request,
) -> Result<jobs::remote::Offer> {
    let c = service.inner().clone();
    background(move || c.upload_offer(&request)).await
}

#[tauri::command]
pub async fn converter_remote(
    service: State<'_, Converter>,
    action: jobs::remote::Action,
) -> Result<()> {
    let c = service.inner().clone();
    background(move || c.remote_action(action)).await
}

#[tauri::command]
pub async fn converter_execute(
    service: State<'_, Converter>,
    state: State<'_, crate::AppState>,
    request: jobs::Request,
) -> Result<()> {
    let preferences = state.settings.get().map_err(|e| e.to_string())?;
    service.configure(&preferences);
    service
        .execute(request, devices::Processing::from_settings(&preferences))
        .await
}

#[tauri::command]
pub fn converter_progress(service: State<'_, Converter>) -> Result<Option<jobs::Progress>> {
    service.progress()
}

#[tauri::command]
pub async fn converter_control(
    service: State<'_, Converter>,
    state: State<'_, crate::AppState>,
    attempt: String,
    action: jobs::Command,
) -> Result<()> {
    let preferences = state.settings.get().map_err(|e| e.to_string())?;
    let processing = devices::Processing::from_settings(&preferences);
    let c = service.inner().clone();
    background(move || c.control(&attempt, action, processing)).await
}

#[tauri::command]
pub async fn converter_hold(
    app: tauri::AppHandle,
    service: State<'_, Converter>,
    state: State<'_, crate::AppState>,
    held: bool,
    present: bool,
) -> Result<()> {
    use tauri::Manager;
    if held {
        service.0.held.store(true, Ordering::Release);
        state.engine.midi_block(true);
        let engine = Arc::clone(&state.engine);
        background(move || engine.flush()).await?;
    } else {
        state.engine.midi_block(false);
        service.0.held.store(false, Ordering::Release);
    }
    if present {
        let shown = crate::tray::show(&app);
        if let Some(window) = app.get_webview_window("main") {
            if shown.is_err() || !window.is_focused().unwrap_or(false) {
                let _ = window.request_user_attention(Some(tauri::UserAttentionType::Critical));
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn converter_cancel(service: State<'_, Converter>, attempt: String) -> Result<()> {
    service.cancel(&attempt)
}

#[derive(Deserialize)]
#[serde(
    rename_all = "camelCase",
    tag = "action",
    rename_all_fields = "camelCase"
)]
pub enum PreviewAction {
    Play {
        start_us: u64,
        volume: f32,
        speed: Option<f32>,
        version_id: Option<String>,
        #[serde(default)]
        extra_version_ids: Vec<String>,
        #[serde(default)]
        mix: PreviewMix,
        #[serde(default)]
        midi_only: bool,
    },
    Mix {
        mix: PreviewMix,
    },
    Volume {
        volume: f32,
    },
    Speed {
        speed: f32,
    },
    Position,
    Stop,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cursor {
    playing: bool,
    position_us: u64,
}

impl Converter {
    fn clear_review(&self, draft_id: &str, version_id: Option<&str>) -> Result<()> {
        let mut schedule = lock(&self.0.schedule)?;
        if schedule
            .as_ref()
            .is_some_and(|s| s.source.includes(draft_id, version_id))
        {
            *schedule = None;
        }
        drop(schedule);
        let mut preview = lock(&self.0.preview)?;
        if preview
            .as_ref()
            .is_some_and(|p| p.source.includes(draft_id, version_id))
        {
            *preview = None;
        }
        Ok(())
    }

    fn score(&self, store: &Store, source: &ReviewSource) -> Result<Arc<ReviewScore>> {
        if let [id] = source.versions.as_slice() {
            if let Some(score) = self.live_score(&source.draft_id, id)? {
                return Ok(score);
            }
        }
        let mut slot = lock(&self.0.schedule)?;
        if let Some(hit) = slot.as_ref().filter(|s| &s.source == source) {
            return Ok(hit.score.clone());
        }
        let result = match source.versions.as_slice() {
            [] => return Err("Choose a version to preview.".into()),
            [id] => store.preview_result(&source.draft_id, id)?,
            ids => store.comparison_result(&source.draft_id, ids)?,
        };
        let score = Arc::new(ReviewScore::new(&result)?);
        *slot = Some(Schedule {
            source: source.clone(),
            score: score.clone(),
        });
        Ok(score)
    }

    fn preview(
        &self,
        draft_id: String,
        action: PreviewAction,
        playback: Option<AudioSynth>,
    ) -> Result<Cursor> {
        if let PreviewAction::Play {
            start_us,
            volume,
            speed,
            version_id,
            extra_version_ids,
            mix,
            midi_only,
        } = action
        {
            if version_id.is_none() && !extra_version_ids.is_empty() {
                return Err("Choose a version before comparing tracks.".into());
            }
            let store = self.store()?;
            let draft = store.draft(&draft_id)?;
            // A completed version can play independently of both the linked
            // recording and the cached original waveform/decoder seek index.
            let info = (!midi_only).then(|| store.info(&draft_id)).transpose()?;
            let source = ReviewSource {
                draft_id,
                versions: version_id.into_iter().chain(extra_version_ids).collect(),
            };
            let score = (!source.versions.is_empty())
                .then(|| self.score(&store, &source))
                .transpose()?;
            let mut slot = lock(&self.0.preview)?;
            drop(store);
            *slot = None;
            let start = start_us.min(draft.duration_us);
            let synth = score
                .map(|s| {
                    playback
                        .ok_or("Audio synthesizer unavailable")?
                        .open_review(s, start)
                })
                .transpose()?;
            let player = AudioPreview::start_mixed(
                info.as_ref().map(|info| (draft.path.as_path(), info)),
                draft.duration_us,
                start,
                volume,
                synth,
                mix,
                speed.unwrap_or(1.),
            )?;
            *slot = Some(Preview { source, player });
            return Ok(Cursor {
                playing: true,
                position_us: start,
            });
        }
        let mut slot = lock(&self.0.preview)?;
        let Some(preview) = slot.as_ref().filter(|p| p.source.draft_id == draft_id) else {
            return Ok(Cursor {
                playing: false,
                position_us: 0,
            });
        };
        let position_us = preview.player.position_us();
        if let PreviewAction::Volume { volume } = action {
            preview.player.set_volume(volume);
        }
        if let PreviewAction::Speed { speed } = action {
            preview.player.set_speed(speed)?;
        }
        if let PreviewAction::Mix { mix } = action {
            preview.player.set_mix(mix)?;
            return Ok(Cursor {
                playing: !preview.player.finished(),
                position_us,
            });
        }
        let playing = !matches!(action, PreviewAction::Stop) && !preview.player.finished();
        if !playing {
            let error = preview.player.error();
            *slot = None;
            if let Some(error) = error {
                return Err(error);
            }
        }
        Ok(Cursor {
            playing,
            position_us,
        })
    }
}

#[tauri::command]
pub async fn converter_preview(
    service: State<'_, Converter>,
    state: State<'_, crate::AppState>,
    draft_id: String,
    request: PreviewAction,
) -> Result<Cursor> {
    let c = service.inner().clone();
    let synth = if matches!(
        request,
        PreviewAction::Play {
            version_id: Some(_),
            ..
        }
    ) {
        lock(&state.audio_synth)?.clone()
    } else {
        None
    };
    background(move || c.preview(draft_id, request, synth)).await
}

#[tauri::command]
pub async fn converter_midi_peaks(
    service: State<'_, Converter>,
    state: State<'_, crate::AppState>,
    draft_id: String,
    version_id: String,
    tile: u32,
    levels: Vec<f32>,
    unseen_gain: Option<f32>,
    extra_version_ids: Option<Vec<String>>,
) -> Result<Vec<[f32; 2]>> {
    let c = service.inner().clone();
    let synth = lock(&state.audio_synth)?
        .clone()
        .ok_or("Audio synthesizer unavailable")?;
    background(move || {
        let score = {
            let store = c.store()?;
            let source = ReviewSource {
                draft_id,
                versions: std::iter::once(version_id)
                    .chain(extra_version_ids.unwrap_or_default())
                    .collect(),
            };
            c.score(&store, &source)?
        };
        let start = u64::from(tile) * ReviewSynth::TILE_BINS as u64 * ReviewSynth::BIN_US;
        synth
            .open_review(score, start)?
            .waveform_mix(&levels, unseen_gain)
    })
    .await
}

#[tauri::command]
pub async fn converter_release_score(
    service: State<'_, Converter>,
    version_id: String,
) -> Result<()> {
    let c = service.inner().clone();
    background(move || {
        let mut slot = lock(&c.0.schedule)?;
        if slot
            .as_ref()
            .is_some_and(|s| s.source.versions.contains(&version_id))
        {
            *slot = None;
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn open_models_folder(service: State<'_, Converter>) -> Result<()> {
    let c = service.inner().clone();
    background(move || {
        let path = dir(&c.store()?.root, &[amp_core::paths::MODELS_DIR])?;
        crate::open_folder_in_explorer(Some(path.to_string_lossy().into_owned()))
    })
    .await
}
