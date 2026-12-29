use amp_core::{
    KeyboardLayoutJson, LoadedGameBundle,
};
use amp_core::input::config_scan::{scan_games_checked, scan_layouts_checked, ConfigIssue};
use amp_core::input::defaults_sync::{self, BundledDefault, DefaultConfigChoice, DefaultConfigUpdates};
use include_dir::{include_dir, Dir};
use log::{info, warn};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

static DEFAULTS_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/resources/defaults");
static DEFAULT_SYNC_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Available before AppState, audio, database, and playback initialization.
pub fn check_startup_defaults() -> Result<DefaultConfigUpdates, String> {
    let _guard = DEFAULT_SYNC_LOCK.lock().map_err(|e| e.to_string())?;
    defaults_sync::sync_defaults(&get_appdata_dir(), &bundled_default_files(&DEFAULTS_DIR))
}

pub fn resolve_startup_defaults(choices: &[DefaultConfigChoice], duplicates: &[DefaultConfigChoice]) -> Result<DefaultConfigUpdates, String> {
    let _guard = DEFAULT_SYNC_LOCK.lock().map_err(|e| e.to_string())?;
    defaults_sync::resolve_default_updates(&get_appdata_dir(), &bundled_default_files(&DEFAULTS_DIR), choices, duplicates)
}

pub struct ConfigManager {
    base_dir: PathBuf,
    games_dir: PathBuf,
    layouts_dir: PathBuf,
    pub games: Vec<LoadedGameBundle>,
    pub layouts: HashMap<String, KeyboardLayoutJson>,
    pub issues: Vec<ConfigIssue>,
    loaded: bool,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigSnapshot {
    pub games: Vec<LoadedGameBundle>,
    pub layouts: HashMap<String, KeyboardLayoutJson>,
    pub issues: Vec<ConfigIssue>,
}

impl ConfigManager {
    /// The startup gate has already synchronized bundled files. A user can
    /// change them while onboarding or reviewing updates, so recheck after a wait.
    /// The caller registers the file watcher before the initial reload.
    pub fn prepare_for_startup(base_dir: PathBuf, recheck_defaults: bool) -> Self {
        let games_dir = base_dir.join("Games");
        let layouts_dir = base_dir.join("KeyboardLayouts");

        let mgr = Self {
            base_dir,
            games_dir,
            layouts_dir,
            games: Vec::new(),
            layouts: HashMap::new(),
            issues: Vec::new(),
            loaded: false,
        };

        if recheck_defaults {
            mgr.extract_defaults_if_missing();
        }
        mgr
    }

    /// Install missing defaults; existing JSON revisions remain pending until reviewed.
    pub fn extract_defaults_if_missing(&self) {
        if let Err(error) = self.default_config_updates() {
            warn!("[ConfigManager] Unable to synchronize bundled defaults: {error}");
        }
    }

    pub fn default_config_updates(&self) -> Result<DefaultConfigUpdates, String> {
        let _guard = DEFAULT_SYNC_LOCK.lock().map_err(|e| e.to_string())?;
        defaults_sync::sync_defaults(&self.base_dir, &bundled_default_files(&DEFAULTS_DIR))
    }

    /// Reloads all keyboard layouts and game definitions from disk
    pub fn reload(&mut self) {
        info!("[ConfigManager] Reloading configs from \"{}\"", self.base_dir.display());
        let (layouts, mut issues) = scan_layouts_checked(&self.layouts_dir);
        let (games, game_issues) = scan_games_checked(&self.games_dir);
        issues.extend(game_issues);
        for issue in &issues {
            warn!("[ConfigManager] {}: {}", issue.path, issue.message);
        }
        // Commit games and layouts together; a partial save must not destroy a working mapping.
        // At startup there is no previous snapshot, so load the valid entries and report the rest.
        if issues.is_empty() || !self.loaded {
            self.layouts = layouts;
            self.games = games;
            self.loaded = true;
        } else {
            // Malformed edits retain their last valid data, but a deleted file is unavailable.
            self.games.retain(|game| game.config_path.as_ref().is_none_or(|path| Path::new(path).is_file()));
            for game in &mut self.games {
                game.instruments.retain(|inst| inst.file_path.as_ref().is_none_or(|path| Path::new(path).is_file()));
            }
            self.layouts.retain(|_, layout| layout.file_path.as_ref().is_none_or(|path| Path::new(path).is_file()));
        }
        self.issues = issues;
        info!(
            "[ConfigManager] Loaded {} games and {} keyboard layouts",
            self.games.len(),
            self.layouts.len()
        );
    }

    /// Stage defaults before recycling existing game, instrument, and layout files.
    pub fn reset(&mut self) -> Result<(), String> {
        self.reset_with(|paths| trash::delete_all(paths).map_err(|e| e.to_string()))
    }

    fn reset_with(&mut self, recycle: impl FnOnce(&[PathBuf]) -> Result<(), String>) -> Result<(), String> {
        let staging = self.base_dir.join(format!(
            ".config-reset-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_nanos(),
            TEMP_SEQ.fetch_add(1, Ordering::Relaxed),
        ));
        let result: Result<(), String> = (|| {
            extract_defaults_checked(&DEFAULTS_DIR, &staging)?;
            let paths: Vec<_> = [&self.games_dir, &self.layouts_dir].into_iter()
                .filter(|path| path.exists()).cloned().collect();
            recycle(&paths).map_err(|e| format!("Unable to recycle configurations: {e}"))?;
            for name in ["Games", "KeyboardLayouts"] {
                fs::rename(staging.join(name), self.base_dir.join(name))
                    .map_err(|e| format!("Unable to restore {name}: {e}"))?;
            }
            // A deliberate reset accepts the currently bundled revisions.
            defaults_sync::reset_default_history(&self.base_dir)?;
            self.default_config_updates()?;
            self.loaded = false;
            self.reload();
            Ok(())
        })();
        if result.is_ok() {
            let _ = fs::remove_dir_all(&staging);
        }
        result.map_err(|error| format!("{error}. Staged defaults: {}", staging.display()))
    }

    pub fn snapshot(&self) -> ConfigSnapshot {
        ConfigSnapshot { games: self.games.clone(), layouts: self.layouts.clone(), issues: self.issues.clone() }
    }

    pub fn watch_root(&self) -> &Path { &self.base_dir }

    /// Resolve only a registered app-data layout; callers cannot supply a file path.
    fn layout_path(&self, layout_id: &str) -> Result<PathBuf, String> {
        let layout = self.layouts.get(&layout_id.to_lowercase()).ok_or("Keyboard layout not found")?;
        let path = Path::new(layout.file_path.as_deref().ok_or("Keyboard layout has no file")?)
            .canonicalize().map_err(|e| format!("Cannot open keyboard layout: {e}"))?;
        let root = self.layouts_dir.canonicalize().map_err(|e| e.to_string())?;
        let base = self.base_dir.canonicalize().map_err(|e| e.to_string())?;
        if !root.starts_with(&base) || path.parent() != Some(root.as_path()) {
            return Err("Only keyboard layouts inside app data can be edited".into());
        }
        Ok(path)
    }

    /// Bundled files are read-only references for resetting the three pedal fields.
    pub fn layout_pedal_defaults(&self, layout_id: &str) -> Result<serde_json::Value, String> {
        let layout = self.layouts.get(&layout_id.to_lowercase()).ok_or("Keyboard layout not found")?;
        let default = DEFAULTS_DIR.get_dir("KeyboardLayouts").into_iter().flat_map(|dir| dir.files())
            .filter_map(|file| serde_json::from_slice::<serde_json::Value>(file.contents()).ok())
            .find(|value| value.get("id").and_then(|id| id.as_str())
                .is_some_and(|id| id.eq_ignore_ascii_case(&layout.id)))
            .unwrap_or(serde_json::Value::Null);
        Ok(["sustainKey", "sostenutoKey", "unaCordaKey"].into_iter()
            .map(|field| (field.to_string(), default.get(field).cloned().unwrap_or(serde_json::Value::Null)))
            .collect::<serde_json::Map<_, _>>().into())
    }

    pub fn save_layout_pedals(
        &mut self,
        layout_id: &str,
        bindings: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> Result<(), String> {
        let path = self.layout_path(layout_id)?;
        let defaults = self.layout_pedal_defaults(layout_id)?;
        let bindings = bindings.unwrap_or_else(|| defaults.as_object().unwrap());
        for (field, value) in bindings {
            if !["sustainKey", "sostenutoKey", "unaCordaKey"].contains(&field.as_str())
                || (!value.is_null() && value.as_str().and_then(amp_core::parse_key_stroke).is_none())
            {
                return Err(format!("Invalid pedal binding: {field}"));
            }
        }
        // Patch the latest file, preserving key matrices, custom metadata and other edits.
        let _sync_guard = DEFAULT_SYNC_LOCK.lock().map_err(|e| e.to_string())?;
        let before = fs::read(&path).map_err(|e| e.to_string())?;
        let mut document: serde_json::Value = serde_json::from_slice(&before)
            .map_err(|e| format!("Cannot read keyboard layout: {e}"))?;
        let original: KeyboardLayoutJson = serde_json::from_value(document.clone()).map_err(|e| e.to_string())?;
        let registered = &self.layouts[&layout_id.to_lowercase()];
        if !original.id.is_empty() && !original.id.eq_ignore_ascii_case(&registered.id) {
            return Err("Keyboard layout changed on disk; reload configurations before editing".into());
        }
        for (field, value) in bindings { document[field] = value.clone(); }
        let mut updated: KeyboardLayoutJson = serde_json::from_value(document.clone()).map_err(|e| e.to_string())?;
        if updated.id.is_empty() { updated.id = registered.id.clone(); }
        updated.file_path = registered.file_path.clone();
        let temporary = self.layouts_dir.join(format!(
            ".pedal-bindings-{}-{}-{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_nanos(),
            TEMP_SEQ.fetch_add(1, Ordering::Relaxed),
        ));
        let result = (|| {
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temporary).map_err(|e| e.to_string())?;
            serde_json::to_writer_pretty(&mut file, &document).map_err(|e| e.to_string())?;
            file.write_all(b"\n").and_then(|_| file.sync_all()).map_err(|e| e.to_string())?;
            drop(file);
            fs::rename(&temporary, &path).map_err(|e| format!("Cannot save keyboard layout: {e}"))
        })();
        if result.is_err() { let _ = fs::remove_file(&temporary); }
        result?;
        if let Some(file) = DEFAULTS_DIR.get_dir("KeyboardLayouts").into_iter().flat_map(|dir| dir.files())
            .find(|file| serde_json::from_slice::<serde_json::Value>(file.contents()).ok()
                .and_then(|doc| doc.get("id").and_then(|id| id.as_str()).map(|id| id.eq_ignore_ascii_case(&updated.id))).unwrap_or(false)) {
            if let Err(error) = defaults_sync::record_reviewed_edit(&self.base_dir, file.path(), &before,
                &serde_json::to_vec(&document).map_err(|e| e.to_string())?) {
                warn!("[ConfigManager] Unable to record reviewed pedal edit: {error}");
            }
        }
        // Keep ID and filename aliases current even if another config has an unrelated error.
        for layout in self.layouts.values_mut().filter(|layout| layout.id.eq_ignore_ascii_case(&updated.id)) {
            *layout = updated.clone();
        }
        Ok(())
    }

    /// Returns a list of process names across all loaded games
    pub fn all_process_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for bundle in &self.games {
            for proc in &bundle.config.process_names {
                if !names.contains(proc) {
                    names.push(proc.clone());
                }
            }
        }
        names
    }

    /// Opens the Games directory in Windows File Explorer
    pub fn open_games_folder(&self) -> Result<(), String> {
        open_folder_in_explorer(&self.games_dir)
    }

    /// Opens the KeyboardLayouts directory in Windows File Explorer
    pub fn open_layouts_folder(&self) -> Result<(), String> {
        open_folder_in_explorer(&self.layouts_dir)
    }
}

pub fn get_appdata_dir() -> PathBuf {
    amp_core::paths::app_data_dir()
}

fn extract_defaults_checked(dir: &Dir, root: &Path) -> Result<(), String> {
    for file in dir.files() {
        let path = root.join(file.path());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, file.contents()).map_err(|e| e.to_string())?;
    }
    for child in dir.dirs() {
        extract_defaults_checked(child, root)?;
    }
    Ok(())
}

fn bundled_default_files<'a>(dir: &'a Dir<'a>) -> Vec<BundledDefault<'a>> {
    dir.files().map(|file| BundledDefault { path: file.path(), contents: file.contents() })
        .chain(dir.dirs().flat_map(bundled_default_files)).collect()
}

fn open_folder_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = fs::create_dir_all(path);
        std::process::Command::new("explorer").arg(path.as_os_str()).spawn()
            .map_err(|error| format!("Failed to open explorer: {error}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::create_dir_all(path).map_err(|error| format!("Failed to create folder: {error}"))?;
        crate::desktop_open::open_path(path)
    }
}

#[derive(serde::Deserialize)]
struct CatalogInstrument {
    id: String,
    name: String,
}

type InstrumentCatalog = HashMap<String, CatalogInstrument>;
type BundledTelemetryCatalog = HashMap<String, (String, InstrumentCatalog)>;

fn collect_bundled_instruments(dir: &include_dir::Dir<'_>, instruments: &mut InstrumentCatalog) {
    for file in dir.files() {
        if file.path().extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        if let Ok(instrument) = serde_json::from_slice::<CatalogInstrument>(file.contents()) {
            instruments.insert(instrument.id.trim().to_lowercase(), instrument);
        }
    }
    for sub in dir.dirs() {
        collect_bundled_instruments(sub, instruments);
    }
}

fn bundled_telemetry_catalog() -> &'static BundledTelemetryCatalog {
    static CATALOG: OnceLock<BundledTelemetryCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut catalog = HashMap::new();
        let Some(games_dir) = DEFAULTS_DIR.get_dir("Games") else {
            return catalog;
        };
        for game_dir in games_dir.dirs() {
            let game_json_path = game_dir.path().join("game.json");
            let Some(game_file) = game_dir.get_file(&game_json_path) else {
                continue;
            };
            let Some(game_id) = serde_json::from_slice::<serde_json::Value>(game_file.contents())
                .ok()
                .and_then(|v| v.get("id").and_then(|id| id.as_str()).map(str::trim).map(str::to_string))
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            let mut instruments = HashMap::new();
            let instruments_path = game_dir.path().join("Instruments");
            if let Some(instruments_dir) = game_dir.get_dir(&instruments_path) {
                collect_bundled_instruments(instruments_dir, &mut instruments);
            }
            catalog.insert(game_id.to_lowercase(), (game_id, instruments));
        }
        catalog
    })
}

pub fn telemetry_instrument_name(game: &str, id: &str) -> &'static str {
    bundled_telemetry_catalog()
        .get(&game.to_lowercase())
        .and_then(|(_, instruments)| instruments.get(&id.to_lowercase()))
        .map(|instrument| instrument.name.as_str())
        .unwrap_or(if id == "custom" { "custom" } else { "unknown" })
}

/// Maps bundled game/instrument IDs to canonical names while bucketing user-created entries as `"custom"`.
pub fn sanitize_telemetry_target(game_id: &str, instrument_id: Option<&str>) -> (String, String) {
    let normalized_game = game_id.trim().to_lowercase();
    let Some((canonical_game, instruments)) = bundled_telemetry_catalog().get(&normalized_game) else {
        return ("custom".to_string(), "custom".to_string());
    };
    let sanitized_instrument = match instrument_id.map(str::trim).filter(|id| !id.is_empty()) {
        Some(inst) => instruments
            .get(&inst.to_lowercase())
            .map(|instrument| instrument.id.clone())
            .unwrap_or_else(|| "custom".to_string()),
        None => "unknown".to_string(),
    };
    (canonical_game.clone(), sanitized_instrument)
}

#[cfg(test)]
#[path = "config_manager_tests.rs"]
mod tests;
