mod config_manager;
#[cfg(any(not(windows), test))]
mod desktop_open;
mod media_controls;
#[cfg(windows)]
mod taskbar;
#[cfg(windows)]
mod file_drop;
#[cfg(windows)]
mod windows_shell;
mod midi_input;
#[cfg(target_os = "linux")]
mod hotkeys_wayland;
#[cfg(any(target_os = "linux", test))]
mod hotkey_format;
mod playback_start;
mod tray;
mod system_info;
mod eyedropper;
mod process_monitor;
mod updates;
const PORTABLE_BUILD: bool = cfg!(all(windows, feature = "portable"));
mod discovery;
mod deep_link;
mod storage;
mod converter;
mod profile;
#[cfg(windows)]
mod webview_data;
mod webview_cache;
mod log_privacy;
pub mod logging;
pub mod telemetry;
use config_manager::{ConfigManager, ConfigSnapshot};
use amp_core::input::defaults_sync::{DefaultConfigAction, DefaultConfigChoice, DefaultConfigUpdates};
use process_monitor::{
    focus_window_by_pid, GameProcessTarget, GameStatusPayload,
    ProcessMonitor,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::str::FromStr;

use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use amp_core::{
    parse_midi_file, KeyboardLayout, NoteKeyMapping, ParsedMidi, PlaybackEngine,
    PlaybackStatus, PlayerEvent, TransposeMode, AudioDevice, AudioSynth, SynthMode, OverlapBehavior,
    LibraryDatabase, SongRecord, AlbumRecord, PlaylistRecord, SongSettingsUpdate, SongMetadataUpdate,
    SongDefaults, DirectoryWatcher, ScanSummary, scan_folder, import_files,
    LoadedGameBundle, KeyboardLayoutJson,
    KeyChangeMarker, detect_key_changes,
};
use amp_core::library::models::{SongDetailsUpdate, SongSettingsContext, SongSettingsScope};
use amp_core::settings::{SettingsStore, defaults};
use amp_core::library::issues::{LibraryFileIssue, FileIssueAction, resolve_file_issue};

#[derive(serde::Deserialize, serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyBindingPayload {
    pub action: String,
    pub label: Option<String>,
    pub key: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    #[serde(default)]
    pub meta: bool,
}

pub fn format_shortcut_string(binding: &HotkeyBindingPayload) -> Option<String> {
    let raw_key = binding.key.trim();
    if raw_key.is_empty() {
        return None;
    }

    let lower = raw_key.to_lowercase();
    let normalized_key = match lower.as_str() {
        "space" => "space",
        "up" | "arrowup" => "up",
        "down" | "arrowdown" => "down",
        "left" | "arrowleft" => "left",
        "right" | "arrowright" => "right",
        "escape" | "esc" => "escape",
        "enter" | "return" => "enter",
        "tab" => "tab",
        "backspace" => "backspace",
        "delete" | "del" => "delete",
        "insert" | "ins" => "insert",
        "home" => "home",
        "end" => "end",
        "pageup" | "pgup" => "pageup",
        "pagedown" | "pgdn" => "pagedown",
        k => k,
    };

    let mut parts = Vec::new();
    if binding.ctrl {
        parts.push("ctrl");
    }
    if binding.alt {
        parts.push("alt");
    }
    if binding.shift {
        parts.push("shift");
    }
    if binding.meta {
        parts.push("super");
    }
    parts.push(normalized_key);

    Some(parts.join("+"))
}

pub fn default_hotkey_bindings() -> Vec<HotkeyBindingPayload> {
    defaults::value("/hotkeys")
}

pub fn apply_hotkeys_config(
    app: &AppHandle,
    engine: &Arc<PlaybackEngine>,
    enabled: bool,
    bindings: &[HotkeyBindingPayload],
) -> Result<(), String> {
    #[cfg(windows)]
    return apply_windows_hotkeys_config(app, engine, enabled, bindings);
    #[cfg(not(windows))]
    {
    let generation = HOTKEY_CONFIG_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    apply_hotkeys_config_version(app, engine, enabled, bindings, generation)
    }
}

#[cfg(windows)]
fn apply_windows_hotkeys_config(
    app: &AppHandle, engine: &Arc<PlaybackEngine>, enabled: bool, bindings: &[HotkeyBindingPayload],
) -> Result<(), String> {
    let global_shortcut = app.global_shortcut();
    let _ = global_shortcut.unregister_all();
    if !enabled { return Ok(()); }
    for binding in bindings {
        let Some(shortcut_str) = format_shortcut_string(binding) else { continue; };
        let shortcut = match shortcut_str.parse::<Shortcut>() {
            Ok(shortcut) => shortcut,
            Err(error) => {
                eprintln!("[Hotkeys] Failed to parse shortcut '{}': {}", shortcut_str, error);
                continue;
            }
        };
        let action = binding.action.clone();
        let app_handle = app.clone();
        let engine_handle = Arc::clone(engine);
        if let Err(error) = global_shortcut.on_shortcut(shortcut, move |_app, _sc, event| {
            if event.state() == ShortcutState::Pressed {
                dispatch_hotkey(&app_handle, &engine_handle, &action);
            }
        }) {
            eprintln!("[Hotkeys] Failed to register shortcut '{}' for action '{}': {}", shortcut_str, binding.action, error);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
static HOTKEY_CONFIG_GENERATION: AtomicU64 = AtomicU64::new(0);
#[cfg(not(windows))]
static NATIVE_HOTKEY_CONFIG_LOCK: Mutex<()> = Mutex::new(());

#[cfg(not(windows))]
fn apply_hotkeys_config_version(
    app: &AppHandle,
    engine: &Arc<PlaybackEngine>,
    enabled: bool,
    bindings: &[HotkeyBindingPayload],
    generation: u64,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if midi_input::is_wayland() {
        return app.try_state::<hotkeys_wayland::Service>()
            .ok_or("The Wayland global shortcut service is unavailable.")?
            .apply(enabled, bindings, generation);
    }
    let _configuration = NATIVE_HOTKEY_CONFIG_LOCK.lock().map_err(|_| "The global shortcut service is unavailable.")?;
    if generation < HOTKEY_CONFIG_GENERATION.load(Ordering::Acquire) { return Ok(()); }
    if !enabled {
        if app.try_state::<tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>>().is_none() {
            return Ok(());
        }
        app.global_shortcut().unregister_all().map_err(|error| format!("Unable to unregister hotkeys: {error}"))?;
        return Ok(());
    }
    if app.try_state::<tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>>().is_none() {
        return Err("The desktop global hotkey service is unavailable.".into());
    }
    // Validate the entire configuration before removing working bindings.
    let mut shortcuts = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for binding in bindings {
        let Some(shortcut_str) = format_shortcut_string(binding) else {
            continue;
        };
        let shortcut = shortcut_str.parse::<Shortcut>()
            .map_err(|error| format!("Invalid hotkey '{shortcut_str}' for '{}': {error}", binding.action))?;
        if !seen.insert(shortcut.id()) {
            return Err(format!("Hotkey '{shortcut_str}' is assigned more than once."));
        }
        shortcuts.push((binding, shortcut_str, shortcut));
    }
    let global_shortcut = app.global_shortcut();
    global_shortcut.unregister_all().map_err(|error| format!("Unable to unregister hotkeys: {error}"))?;
    for (binding, shortcut_str, shortcut) in shortcuts {

        let action = binding.action.clone();
        let app_handle = app.clone();
        let engine_handle = Arc::clone(engine);

        let res = global_shortcut.on_shortcut(shortcut, move |_app, _sc, event| {
            if event.state() == ShortcutState::Pressed {
                dispatch_hotkey(&app_handle, &engine_handle, &action);
            }
        });

        if let Err(e) = res {
            // A partially installed configuration would leave the settings UI
            // claiming that unavailable actions work.
            let _ = global_shortcut.unregister_all();
            return Err(format!("Unable to register hotkey '{shortcut_str}' for '{}': {e}", binding.action));
        }
    }

    Ok(())
}

fn dispatch_hotkey(app: &AppHandle, engine: &PlaybackEngine, action: &str) {
    let event = match action {
        "PlayPause" => "playback:toggle_play",
        "Next" => "playback:next",
        "Previous" => "playback:prev",
        "SpeedUp" => "playback:speed_up",
        "SpeedDown" => "playback:speed_down",
        "Panic" => {
            #[cfg(not(windows))]
            if let Some(state) = app.try_state::<AppState>() { cancel_pending_playback(&state); }
            engine.panic();
            let _ = app.emit("playback:panic", ());
            let _ = app.emit("playback:state_changed", "Stopped");
            return;
        }
        _ => return,
    };
    let _ = app.emit(event, ());
}

#[tauri::command]
fn get_hotkey_bindings(app: AppHandle) -> serde_json::Value {
    #[cfg(target_os = "linux")]
    if let Some(service) = app.try_state::<hotkeys_wayland::Service>() {
        return serde_json::to_value(service.bindings()).unwrap_or_else(|_| serde_json::json!([]));
    }
    let _ = app;
    serde_json::json!([])
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RollNotePayload {
    pub id: String,
    pub note_number: u8,
    pub pitch: u8,
    pub start_ms: f64,
    pub start_time: f64,
    pub start_beat: f64,
    pub length_ms: f64,
    pub duration: f64,
    pub track_index: usize,
    pub velocity: u8,
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TrackPayload {
    pub id: usize,
    pub index: usize,
    pub name: String,
    pub instrument_name: String,
    pub program_id: Option<u8>,
    pub channel: u8,
    pub note_count: usize,
    pub is_muted: bool,
    pub is_active: bool,
    pub min_pitch: Option<u8>,
    pub max_pitch: Option<u8>,
    pub avg_pitch: Option<u8>,
    pub start_ms: f64,
    pub duration_ms: f64,
    pub black_key_ratio: f64,
    pub frequent_notes_ratio: f64,
    pub average_duration_ms: f64,
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MidiFilePayload {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub duration_seconds: f64,
    pub bpm: f64,
    pub tempo: f64,
    pub file_path: String,
    pub tracks: Vec<TrackPayload>,
    pub notes: Vec<RollNotePayload>,
}

pub struct AppState {
    pub play_request_epoch: Arc<AtomicU64>,
    pub midi_input: Arc<midi_input::MidiInputService>,
    pub engine: Arc<PlaybackEngine>,
    pub current_song: Arc<Mutex<Option<ParsedMidi>>>,
    pub audio_synth: Arc<Mutex<Option<AudioSynth>>>,
    pub audio_initialization_error: Option<String>,
    pub db: Arc<LibraryDatabase>,
    pub settings: Arc<SettingsStore>,
    pub watcher: Arc<Mutex<Option<DirectoryWatcher>>>,
    pub watcher_epoch: Arc<AtomicU64>,
    pub library_updates: Arc<Mutex<()>>,
    pub process_monitor: Arc<Mutex<ProcessMonitor>>,
    pub config_manager: Arc<Mutex<ConfigManager>>,
    pub config_watcher: Mutex<Option<DirectoryWatcher>>,
    pub soundfont_watchers: Mutex<Vec<DirectoryWatcher>>,
    artwork_watchers: Arc<Mutex<Vec<DirectoryWatcher>>>,
    discovery_index: Arc<Mutex<discovery::matching::Index>>,
    pub config_sources: Arc<Mutex<Vec<PathBuf>>>,
    pub song_defaults: Arc<RwLock<SongDefaults>>,
    pub playback_telemetry: Arc<Mutex<telemetry::PlaybackTelemetryTracker>>,
}

// Window commands
#[tauri::command]
fn minimize_window(window: tauri::Window) -> Result<(), String> {
    tray::minimize(&window).map_err(|error| error.to_string())
}

#[tauri::command]
fn maximize_window(window: tauri::Window) -> bool {
    if window.is_maximized().unwrap_or(false) {
        let _ = window.unmaximize();
        false
    } else {
        let _ = window.maximize();
        true
    }
}

#[tauri::command]
fn close_window(window: tauri::Window) {
    let _ = window.close();
}

#[tauri::command]
fn is_maximized(window: tauri::Window) -> bool {
    window.is_maximized().unwrap_or(false)
}

#[tauri::command]
fn set_window_title(window: tauri::Window, title: String) {
    let _ = window.set_title(&title);
}

#[tauri::command]
fn set_window_background(
    window: tauri::WebviewWindow,
    color: tauri::window::Color,
) -> Result<(), String> {
    // Cover both the native client area and the WebView2 surface between paints.
    window
        .set_background_color(Some(color))
        .map_err(|error| error.to_string())
}

// Playback commands
#[tauri::command]
fn load_midi_file(
    path: String,
    state: State<AppState>,
    app: AppHandle,
) -> Result<MidiFilePayload, String> {
    let payload = read_midi_payload(path, &state, Some(&app))?;
    let _ = app.emit("playback:song_loaded", &payload);
    Ok(payload)
}

#[tauri::command]
fn read_midi_file(path: String, state: State<AppState>) -> Result<MidiFilePayload, String> {
    read_midi_payload(path, &state, None)
}

fn read_midi_payload(
    path: String,
    state: &AppState,
    playback_app: Option<&AppHandle>,
) -> Result<MidiFilePayload, String> {
    let load_for_playback = playback_app.is_some();
    let path_buf = PathBuf::from(&path);
    if !path_buf.exists() {
        return Err(format!("File does not exist: {}", path));
    }

    let parsed = parse_midi_file(&path_buf).map_err(|e| format!("Failed to parse MIDI: {}", e))?;

    // Reading Studio notes must leave the playback engine and current song alone.
    if load_for_playback {
        cancel_pending_playback(state);
        state.engine.load_song(parsed.clone());
        let _ = state.engine.flush();
        *state.current_song.lock().unwrap() = Some(parsed.clone());
    }

    let gp_artist = parsed
        .guitar_pro
        .as_ref()
        .and_then(|gp| gp.artist.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "Unknown Artist".to_string());
    let gp_album = parsed
        .guitar_pro
        .as_ref()
        .and_then(|gp| gp.album.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_default();

    // Resolve song ID, metadata, and disabled tracks from SQLite database
    let (db_id, title, artist, album, disabled_tracks_str) = match state.db.get_song_by_path(&path) {
        Ok(Some(record)) => (
            record.id,
            record.title.unwrap_or_else(|| parsed.title.clone()),
            record.artist.unwrap_or_else(|| gp_artist.clone()),
            record.album.unwrap_or_else(|| gp_album.clone()),
            record.disabled_tracks,
        ),
        _ => {
            if let Some(app) = playback_app {
                // Auto-import only when loading for playback.
                let def = state.song_defaults.read().unwrap().clone();
                if import_files(&state.db, std::slice::from_ref(&path_buf), Some(&def)).is_ok_and(|songs| !songs.is_empty()) {
                    let _ = app.emit("library:updated", ());
                }
            }
            match state.db.get_song_by_path(&path) {
                Ok(Some(r)) => (
                    r.id,
                    r.title.unwrap_or_else(|| parsed.title.clone()),
                    r.artist.unwrap_or_else(|| gp_artist.clone()),
                    r.album.unwrap_or_else(|| gp_album.clone()),
                    r.disabled_tracks,
                ),
                _ => (
                    format!("{:x}", md5_hash(&path)),
                    parsed.title.clone(),
                    gp_artist,
                    gp_album,
                    None,
                ),
            }
        }
    };

    if load_for_playback {
        let metric_event = state
            .playback_telemetry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_song_loaded(db_id.clone(), &title, &artist);
        if let Some(ev) = metric_event {
            telemetry::track_playback_started(&ev);
        }
    }

    let disabled_indices: std::collections::HashSet<usize> = disabled_tracks_str
        .as_deref()
        .unwrap_or("")
        .split(',')
        .filter_map(|s| s.trim().parse::<usize>().ok())
        .collect();

    let duration_ms = parsed.duration_us / 1000;
    let duration_seconds = (parsed.duration_us as f64) / 1_000_000.0;
    let bpm = parsed.bpm;

    let tracks = parsed
        .tracks
        .iter()
        .map(|t| {
            let is_muted = disabled_indices.contains(&t.index);
            if load_for_playback && is_muted {
                state.engine.set_track_muted(t.index, true);
            }
            TrackPayload {
                id: t.index,
                index: t.index,
                name: t.name.clone(),
                instrument_name: t.instrument_name.clone(),
                program_id: t.program_id,
                channel: t.channel,
                note_count: t.note_count,
                is_muted,
                is_active: t.note_count > 0,
                min_pitch: t.min_pitch,
                max_pitch: t.max_pitch,
                avg_pitch: t.avg_pitch,
                start_ms: t.start_ms,
                duration_ms: t.duration_ms,
                black_key_ratio: t.black_key_ratio,
                frequent_notes_ratio: t.frequent_notes_ratio,
                average_duration_ms: t.average_duration_ms,
            }
        })
        .collect::<Vec<_>>();

    let mut notes = Vec::new();
    let mut note_id_counter = 0usize;

    let note_durations = amp_core::note_durations(&parsed.events);
    for (i, ev) in parsed.events.iter().enumerate() {
        if ev.is_note_on {
            let start_ms = (ev.time_us as f64) / 1000.0;
            let length_ms = (note_durations[i].unwrap_or(200_000) as f64 / 1000.0).max(20.0);

            notes.push(RollNotePayload {
                id: format!("n_{}", note_id_counter),
                note_number: ev.note,
                pitch: ev.note,
                start_ms,
                start_time: start_ms / 1000.0,
                start_beat: parsed.tempo_map.us_to_tick(ev.time_us) as f64
                    / parsed.ppqn.max(1) as f64,
                length_ms,
                duration: length_ms / 1000.0,
                track_index: ev.track_index,
                velocity: ev.velocity,
            });
            note_id_counter += 1;
        }
    }

    let payload = MidiFilePayload {
        id: db_id,
        title,
        artist,
        album,
        duration_ms,
        duration_seconds,
        bpm,
        tempo: bpm,
        file_path: path.clone(),
        tracks,
        notes,
    };

    Ok(payload)
}

async fn start_engine_playback(engine: &PlaybackEngine) -> Result<bool, String> {
    let result = engine.request_play();
    tauri::async_runtime::spawn_blocking(move || {
        result.recv().map_err(|_| "The playback engine stopped.".to_string())?.map(|()| true)
    }).await.map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
async fn play_song(state: State<'_, AppState>) -> Result<bool, String> {
    start_engine_playback(&state.engine).await
}

#[cfg(not(windows))]
#[tauri::command]
async fn play_song(state: State<'_, AppState>) -> Result<bool, String> {
    let epoch = Arc::clone(&state.play_request_epoch);
    let request = epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    state.engine.flush()?;
    if epoch.load(Ordering::Acquire) != request { return Err("Playback request cancelled.".into()); }
    if !state.engine.midi_snapshot().listen_mode {
        state.midi_input.prepare_game_output().await?;
        #[cfg(target_os = "linux")]
        if midi_input::is_wayland() {
            let input = Arc::clone(&state.midi_input);
            let epoch = Arc::clone(&epoch);
            tauri::async_runtime::spawn_blocking(move || {
                playback_start::wait_for_handoff(
                    || input.is_app_focused(),
                    || epoch.load(Ordering::Acquire) != request,
                    std::time::Duration::from_secs(30),
                )
            }).await.map_err(|error| error.to_string())??;
        }
    }
    if epoch.load(Ordering::Acquire) != request {
        return Err("Playback request cancelled.".into());
    }
    start_engine_playback(&state.engine).await
}

fn cancel_pending_playback(state: &AppState) {
    #[cfg(not(windows))]
    {
    state.play_request_epoch.fetch_add(1, Ordering::AcqRel);
    state.midi_input.cancel_prepare_output();
    }
    #[cfg(windows)]
    let _ = state;
}

#[tauri::command]
fn pause_song(state: State<AppState>) -> Result<bool, String> {
    cancel_pending_playback(&state);
    state.engine.pause();
    Ok(true)
}

#[tauri::command]
fn stop_song(state: State<AppState>) -> Result<bool, String> {
    cancel_pending_playback(&state);
    state.engine.stop();
    Ok(true)
}

#[tauri::command]
fn seek_song(ms: u64, seek_id: u64, state: State<AppState>) -> Result<bool, String> {
    state.engine.seek(ms * 1000, seek_id);
    Ok(true)
}

#[tauri::command]
fn set_playback_speed(speed: f64, state: State<AppState>) -> Result<bool, String> {
    state.engine.set_speed(speed);
    Ok(true)
}

#[tauri::command]
fn set_key_offset(offset: i8, state: State<AppState>) -> Result<bool, String> {
    state.engine.set_key_offset(offset);
    Ok(true)
}

#[tauri::command]
fn set_transpose_mode(mode: String, state: State<AppState>) -> Result<bool, String> {
    let tm = TransposeMode::from_str(&mode).unwrap_or_default();
    state.engine.set_transpose_mode(tm);
    Ok(true)
}

#[tauri::command]
fn set_track_muted(track_index: usize, muted: bool, state: State<AppState>) -> Result<bool, String> {
    state.engine.set_track_muted(track_index, muted);
    Ok(true)
}

#[tauri::command]
fn set_ui_fps(fps: u32, state: State<AppState>) -> Result<bool, String> {
    state.engine.set_fps(fps);
    Ok(true)
}

#[tauri::command]
fn set_hold_delay(ms: u64, state: State<AppState>) -> Result<bool, String> {
    state.engine.set_hold_delay_ms(ms);
    Ok(true)
}

#[tauri::command]
fn set_note_timing(hold_notes: bool, tap_threshold_ms: u64, state: State<AppState>) -> Result<bool, String> {
    if tap_threshold_ms > 10_000 { return Err("Tap threshold must be between 0 and 10000 ms".into()); }
    state.engine.set_note_timing(hold_notes, tap_threshold_ms);
    Ok(true)
}

#[tauri::command]
fn set_note_processing(
    merge_notes: bool,
    merge_tolerance_ms: u64,
    chord_detection_milliseconds: u64,
    state: State<AppState>,
) -> Result<bool, String> {
    if !(1..=1000).contains(&merge_tolerance_ms) {
        return Err("Merge tolerance must be between 1 and 1000 ms".into());
    }
    if chord_detection_milliseconds > 1000 {
        return Err("Chord detection tolerance must be between 0 and 1000 ms".into());
    }
    state.engine.set_note_processing(amp_core::player::NoteProcessingSettings {
        merge_notes, merge_tolerance_ms, chord_detection_milliseconds,
    });
    Ok(true)
}

#[tauri::command]
fn panic_stop(state: State<AppState>) -> Result<bool, String> {
    cancel_pending_playback(&state);
    state.engine.panic();
    Ok(true)
}

#[cfg(windows)]
#[tauri::command]
fn update_global_hotkeys(
    enabled: bool, bindings: Vec<HotkeyBindingPayload>, app: AppHandle, state: State<AppState>,
) -> Result<bool, String> {
    apply_hotkeys_config(&app, &state.engine, enabled, &bindings)?;
    Ok(true)
}

#[cfg(not(windows))]
#[tauri::command]
async fn update_global_hotkeys(
    enabled: bool,
    bindings: Vec<HotkeyBindingPayload>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let generation = HOTKEY_CONFIG_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let engine = Arc::clone(&state.engine);
    tauri::async_runtime::spawn_blocking(move || apply_hotkeys_config_version(&app, &engine, enabled, &bindings, generation))
        .await.map_err(|error| error.to_string())??;
    Ok(true)
}

// Phase 10: Key Change Modulation & Detection commands
#[tauri::command]
fn set_key_markers(markers: Vec<KeyChangeMarker>, state: State<AppState>) -> Result<bool, String> {
    state.engine.set_key_markers(markers);
    Ok(true)
}

#[tauri::command]
fn set_key_markers_enabled(enabled: bool, state: State<AppState>) -> Result<bool, String> {
    state.engine.set_key_markers_enabled(enabled);
    Ok(true)
}

#[tauri::command]
fn detect_key_signatures(file_path: String, state: State<AppState>) -> Result<Vec<KeyChangeMarker>, String> {
    if !file_path.is_empty() {
        let path = std::path::Path::new(&file_path);
        if path.exists() {
            if let Ok(parsed) = parse_midi_file(path) {
                return Ok(detect_key_changes(&parsed));
            }
        }
    }
    let current_opt = state.current_song.lock().unwrap();
    if let Some(ref song) = *current_opt {
        Ok(detect_key_changes(song))
    } else {
        Ok(Vec::new())
    }
}

// Phase 4: Audio Synthesizer & Listen Mode commands
#[tauri::command]
fn set_listen_mode(enabled: bool, state: State<AppState>) -> Result<bool, String> {
    // Permission can be revoked between renderer preflight and this command.
    #[cfg(target_os = "macos")]
    let denied = !enabled && !amp_core::input::simulator::accessibility_granted();
    #[cfg(target_os = "macos")]
    let enabled = enabled || denied;
    cancel_pending_playback(&state);
    #[cfg(not(windows))]
    if !enabled {
        state
            .playback_telemetry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_paused();
        state.engine.pause();
    }
    state.engine.set_listen_mode(enabled);
    #[cfg(not(windows))]
    state.engine.flush()?;
    let metric_event = state
        .playback_telemetry
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .set_listen_mode(enabled);
    if let Some(ev) = metric_event {
        telemetry::track_playback_started(&ev);
    }
    #[cfg(target_os = "macos")]
    if denied { return Ok(false); }
    Ok(true)
}

#[tauri::command]
fn set_master_volume(volume: f32, state: State<AppState>) -> Result<bool, String> {
    state.engine.set_master_volume(volume);
    Ok(true)
}

#[tauri::command]
fn set_track_volume(track_index: usize, volume: f32, state: State<AppState>) -> Result<bool, String> {
    state.engine.set_track_volume(track_index, volume);
    Ok(true)
}

#[tauri::command]
fn set_synth_mode(mode: String, state: State<AppState>) -> Result<bool, String> {
    let sm = match mode.to_lowercase().as_str() {
        "raw" => SynthMode::Raw,
        _ => SynthMode::Adapted,
    };
    state.engine.set_synth_mode(sm);
    Ok(true)
}

async fn activate_soundfont_paths(paths: Vec<PathBuf>, state: State<'_, AppState>) -> Result<bool, String> {
    let synth = state.audio_synth.lock().unwrap().as_ref().cloned()
        .ok_or("Audio synthesizer is not initialized")?;
    // The blocking wait is off the UI executor; the loader owns IO and preparation.
    tauri::async_runtime::spawn_blocking(move || synth.load_soundfont_paths(paths))
        .await.map_err(|e| e.to_string())??;
    Ok(true)
}

#[tauri::command]
async fn load_custom_soundfont(path: String, state: State<'_, AppState>) -> Result<bool, String> {
    activate_soundfont_paths(vec![PathBuf::from(path)], state).await
}

#[tauri::command]
fn list_preset_soundfonts(app: AppHandle) -> Vec<String> {
    ["default", "legacy"].into_iter()
        .filter(|name| find_preset_soundfont(&app, name).is_some())
        .map(str::to_owned)
        .collect()
}

#[tauri::command]
fn list_soundfonts(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(amp_core::settings::soundfonts::paths(&state.settings)?.into_iter()
        .filter(|path| Path::new(path).is_file()).collect())
}

#[tauri::command]
fn add_soundfont(path: String, state: State<'_, AppState>, app: AppHandle) -> Result<String, String> {
    let path = amp_core::settings::soundfonts::add(&state.settings, Path::new(&path))?;
    *state.soundfont_watchers.lock().unwrap() = watch_soundfonts(&app, &state.settings);
    Ok(path)
}

#[tauri::command]
async fn configure_soundfont_stack(names: Vec<String>, state: State<'_, AppState>, app: AppHandle) -> Result<bool, String> {
    if names.len() > 32 { return Err("Choose at most 32 SoundFonts".into()); }
    let mut paths = Vec::with_capacity(names.len());
    for name in names {
        let path = if matches!(name.as_str(), "default" | "legacy") {
            let Some(path) = find_preset_soundfont(&app, &name) else { continue; };
            path
        } else {
            if !Path::new(&name).is_absolute()
                || !amp_core::settings::soundfonts::paths(&state.settings)?.contains(&name) {
                return Err("Unknown custom SoundFont path".into());
            }
            PathBuf::from(&name)
        };
        if path.is_file() { paths.push(path); }
    }
    // Missing files must not prevent startup or discard the remaining usable fonts.
    // An empty installation can still run key playback and accept a custom font later.
    if paths.is_empty() {
        if let Some(synth) = state.audio_synth.lock().unwrap().as_ref() {
            synth.clear_soundfonts();
        }
        return Ok(true);
    }
    activate_soundfont_paths(paths, state).await
}

#[tauri::command]
async fn load_soundfont(name: String, state: State<'_, AppState>, app: AppHandle) -> Result<bool, String> {
    configure_soundfont_stack(vec![name], state, app).await
}

#[tauri::command]
fn delete_soundfont(name: String, state: State<'_, AppState>, app: AppHandle) -> Result<bool, String> {
    amp_core::settings::soundfonts::remove(&state.settings, &name)?;
    *state.soundfont_watchers.lock().unwrap() = watch_soundfonts(&app, &state.settings);
    Ok(true)
}

#[tauri::command]
async fn load_preset_soundfont(name: String, state: State<'_, AppState>, app: AppHandle) -> Result<bool, String> {
    if !matches!(name.as_str(), "default" | "legacy") { return Err("Unknown preset SoundFont".into()); }
    configure_soundfont_stack(vec![name], state, app).await
}

#[tauri::command]
async fn reset_soundfont(state: State<'_, AppState>, app: AppHandle) -> Result<bool, String> {
    load_preset_soundfont("default".to_string(), state, app).await
}

fn find_preset_soundfont(app: &AppHandle, name: &str) -> Option<PathBuf> {
    let filename = match name {
        "legacy" => "Roland GM.sf2",
        _ => "GeneralUser GS.sf2",
    };
    let rel_resource = format!("resources/soundfonts/{}", filename);
    if let Ok(path) = app.path().resolve(&rel_resource, tauri::path::BaseDirectory::Resource) {
        if path.is_file() {
            return Some(path);
        }
    }
    let candidates = [
        PathBuf::from(&rel_resource),
        PathBuf::from(format!("src-tauri/{}", rel_resource)),
        PathBuf::from(format!("../src-tauri/{}", rel_resource)),
    ];
    candidates.into_iter().find(|path| path.is_file())
}

fn watch_soundfonts(app: &AppHandle, settings: &SettingsStore) -> Vec<DirectoryWatcher> {
    let mut roots = vec![
        PathBuf::from("resources/soundfonts"),
        PathBuf::from("src-tauri/resources/soundfonts"),
        PathBuf::from("../src-tauri/resources/soundfonts"),
    ];
    if let Ok(root) = app.path().resolve("resources/soundfonts", tauri::path::BaseDirectory::Resource) {
        roots.push(root);
    }
    let mut watched = std::collections::HashSet::new();
    let mut watchers: Vec<_> = roots.into_iter().filter_map(|root| {
        // Only watch existing resource parents, never a whole checkout for a nonexistent dev candidate.
        let parent = root.parent()?.canonicalize().ok()?;
        let root = parent.join(root.file_name()?);
        if !watched.insert(root.clone()) { return None; }
        let handle = app.clone();
        match DirectoryWatcher::watch_soundfonts(&root, move || {
            let _ = handle.emit("soundfonts:changed", ());
        }) {
            Ok(watcher) => Some(watcher),
            Err(error) => { log::warn!("SoundFont watcher failed: {error}"); None }
        }
    }).collect();
    for path in amp_core::settings::soundfonts::paths(settings).unwrap_or_default() {
        let handle = app.clone();
        match DirectoryWatcher::watch_soundfont_file(Path::new(&path), move || {
            let _ = handle.emit("soundfonts:changed", ());
        }) {
            Ok(watcher) => watchers.push(watcher),
            Err(error) => log::warn!("Custom SoundFont watcher failed: {error}"),
        }
    }
    watchers
}

fn md5_hash(input: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    input.hash(&mut hasher);
    hasher.finish()
}

fn watch_song_covers(app: &AppHandle, songs: &[SongRecord]) {
    let folders: std::collections::HashSet<_> = songs.iter()
        .filter_map(|song| song.image_path.as_deref())
        .map(Path::new).filter(|p| p.is_absolute())
        .filter_map(Path::parent).collect();
    let state = app.state::<AppState>();
    let mut watchers = state.artwork_watchers.lock().unwrap();
    watchers.retain(|watcher| folders.contains(watcher.path()));
    for folder in folders {
        if watchers.iter().any(|watcher| watcher.path() == folder) || !folder.is_dir() { continue; }
        let handle = app.clone();
        match DirectoryWatcher::watch_artwork(folder, move || {
            let _ = handle.emit("library:updated", ());
        }) {
            Ok(watcher) => watchers.push(watcher),
            Err(error) => log::warn!("Album art watcher failed: {error}"),
        }
    }
}

fn allow_song_cover_art(app: &AppHandle, songs: &[SongRecord]) {
    let scope = app.asset_protocol_scope();
    for song in songs {
        if let Some(ref image_path) = song.image_path {
            let path = Path::new(image_path);
            if path.is_absolute() && !song.image_missing {
                let _ = scope.allow_file(path);
            }
        }
    }
}

// Library & Persistence commands
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LibrarySnapshot {
    songs: Vec<SongRecord>,
    file_issues: Vec<LibraryFileIssue>,
}

#[tauri::command]
async fn get_library_songs(context: Option<SongSettingsContext>, state: State<'_, AppState>, app: AppHandle) -> Result<Vec<SongRecord>, String> {
    Ok(get_library_snapshot(context, state, app).await?.songs)
}

#[tauri::command]
async fn get_library_snapshot(context: Option<SongSettingsContext>, state: State<'_, AppState>, app: AppHandle) -> Result<LibrarySnapshot, String> {
    let db = Arc::clone(&state.db);
    let index = Arc::clone(&state.discovery_index);
    let preferences = Arc::clone(&state.settings);
    let updates = Arc::clone(&state.library_updates);
    tauri::async_runtime::spawn_blocking(move || {
        let _update = updates.lock().unwrap();
        let mut songs = db.get_all_songs().map_err(|e| e.to_string())?;
        if let Err(error) = index.lock().unwrap().sync(&amp_core::paths::app_data_dir(), &preferences.get()?, &db, &mut songs) {
            log::warn!("Discover matching failed: {error}");
        }
        watch_song_covers(&app, &songs);
        let (songs, file_issues) = db.available_songs_with_issues(songs)?;
        let resolved = db.resolve_song_settings(songs, context.as_ref()).map_err(|e| e.to_string())?;
        allow_song_cover_art(&app, &resolved);
        Ok(LibrarySnapshot { songs: resolved, file_issues })
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_song_settings(id: String, context: Option<SongSettingsContext>, state: State<AppState>, app: AppHandle) -> Result<Option<SongRecord>, String> {
    let songs = state.db.get_song_by_id(&id).map_err(|e| e.to_string())?.into_iter().collect();
    let resolved = state.db.resolve_song_settings(songs, context.as_ref()).map_err(|e| e.to_string())?;
    allow_song_cover_art(&app, &resolved);
    Ok(resolved.into_iter().next())
}

#[tauri::command]
fn update_song_defaults(
    defaults: SongDefaults,
    apply_to_existing: Option<OnboardingSongDefaultsApplication>,
    state: State<AppState>,
) -> Result<bool, String> {
    if let Some(application) = apply_to_existing {
        state.db.apply_onboarding_song_defaults(&defaults, application.song_settings, application.note_settings)
            .map_err(|error| format!("Unable to apply onboarding song defaults: {error}"))?;
    }
    *state.song_defaults.write().unwrap() = defaults;
    Ok(true)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingSongDefaultsApplication {
    pub song_settings: bool,
    pub note_settings: bool,
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LegacyDataStatus {
    pub detected: bool,
    pub db_path: Option<String>,
    pub song_count: usize,
    pub playlist_count: usize,
    pub has_user_config: bool,
    pub midi_folder: Option<String>,
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LegacyMigrationResult {
    pub success: bool,
    pub song_count: usize,
    pub playlist_count: usize,
    pub error: Option<String>,
}

#[tauri::command]
fn check_legacy_data() -> Result<LegacyDataStatus, String> {
    let db_path = amp_core::paths::find_legacy_db_path();
    let config_path = amp_core::paths::find_legacy_config_path();

    let mut song_count = 0;
    let mut playlist_count = 0;
    if let Some(ref path) = db_path {
        if let Ok((sc, pc)) = amp_core::LibraryDatabase::inspect_db_counts(path) {
            song_count = sc;
            playlist_count = pc;
        }
    }

    let mut midi_folder = None;
    let has_user_config = config_path.is_some();
    if let Some(ref path) = config_path {
        if let Ok(raw) = amp_core::settings::legacy::read(path) {
            midi_folder = raw.get("MidiFolder").cloned().filter(|f| !f.trim().is_empty());
        }
    }

    let detected = db_path.is_some() || has_user_config || song_count > 0;

    Ok(LegacyDataStatus {
        detected,
        db_path: db_path.map(|p| p.to_string_lossy().into_owned()),
        song_count,
        playlist_count,
        has_user_config,
        midi_folder,
    })
}

#[tauri::command]
async fn migrate_legacy_data(state: State<'_, AppState>, import_data: bool, remove_legacy: bool) -> Result<LegacyMigrationResult, String> {
    // This command applies the user's onboarding choice. Completion markers
    // suppress automatic imports, but must not block an explicit migration.
    let legacy_db = import_data.then(amp_core::paths::find_legacy_db_path).flatten();
    let legacy_config = import_data.then(amp_core::paths::find_legacy_config_path).flatten();

    let result = amp_core::legacy_migration::run_step(remove_legacy, || {
        import_legacy_data(&state, legacy_db.as_deref(), legacy_config.as_deref())
    })?;
    if legacy_db.is_some() {
        if let Err(error) = state.db.finish_legacy_database_import() {
            log::warn!("Keeping the previous library recovery copy: {error}");
        }
    }
    Ok(result)
}

fn import_legacy_data(
    state: &AppState, legacy_db: Option<&Path>, legacy_config: Option<&Path>,
) -> Result<LegacyMigrationResult, String> {
    // Reject malformed input before replacing an existing library.
    let raw = legacy_config.map(amp_core::settings::legacy::read).transpose()?;
    let mut migrated_songs = 0;
    let mut migrated_playlists = 0;

    if let Some(db_path) = legacy_db {
        (migrated_songs, migrated_playlists) = amp_core::LibraryDatabase::inspect_db_counts(db_path)
            .map_err(|e| format!("Cannot read the legacy library: {e}"))?;

        state.db.replace_with_legacy_database(db_path)
            .map_err(|e| format!("Database migration failed: {e}"))?;

        let cm = state.config_manager.lock().map_err(|e| e.to_string())?;
        if cm.issues.is_empty() {
            let contexts = cm.games.iter().flat_map(|game| game.instruments.iter().map(|instrument| SongSettingsContext {
                game_id: game.config.id.clone(),
                instrument_id: instrument.id.clone(),
            })).collect::<Vec<_>>();
            state.db.migrate_legacy_song_settings(&contexts, || {}).map_err(|e| e.to_string())?;
        }
    }

    if let Some(raw) = raw {
        let cm = state.config_manager.lock().map_err(|e| e.to_string())?;
        let legacy_settings = amp_core::settings::legacy::map(&raw, &cm.games, &cm.layouts, &state.db)?;
        state.settings.update(&legacy_settings)?;
        if let Some(queue_ids) = raw.get("QueueSongIds") {
            state.db.import_legacy_queue(queue_ids).map_err(|e| e.to_string())?;
        }
    }

    Ok(LegacyMigrationResult {
        success: true,
        song_count: migrated_songs,
        playlist_count: migrated_playlists,
        error: None,
    })
}

#[tauri::command]
fn get_app_settings(app: AppHandle) -> Result<serde_json::Value, String> {
    if let Some(state) = app.try_state::<AppState>() {
        return state.settings.get().map_err(|e| e.to_string());
    }
    read_launch_settings()
}

// Onboarding needs preferences, but must not open the library, migrate songs,
// create an audio device, or start background services just to show setup.
fn read_launch_settings() -> Result<serde_json::Value, String> {
    let preset_ids = discovery::preset_ids();
    SettingsStore::read_for_launch_with_midi_sources(&SettingsStore::default_path(), &preset_ids)
}

#[tauri::command]
fn get_data_directory() -> String {
    amp_core::paths::app_data_dir().to_string_lossy().into_owned()
}

#[tauri::command]
async fn get_storage_usage(state: State<'_, AppState>) -> Result<storage::StorageUsage, String> {
    let settings = state.settings.get().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = storage::maintain(&settings) {
            log::warn!("Storage maintenance failed: {error}");
        }
        storage::usage()
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn clear_discover_cache() -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(storage::clear_cache).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn update_app_settings(
    mut settings: serde_json::Value,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    if !settings.is_object() {
        return Err("Application settings must be a JSON object".to_string());
    }
    // Native device/SoundFont commands own these values; UI snapshots can be stale.
    settings.as_object_mut().unwrap().remove("customSoundFontPaths");
    settings.as_object_mut().unwrap().remove("midiInputPortId");
    let overlap_behavior = settings.get("overlapBehavior").map(|value|
        serde_json::from_value::<OverlapBehavior>(value.clone())
            .map_err(|e| format!("Invalid overlap behavior: {e}"))
    ).transpose()?;
    let repress_gap_ms = settings.get("repressGapMs").map(|value|
        value.as_u64().filter(|ms| *ms <= 1000)
            .ok_or_else(|| "Re-press gap must be a whole number between 0 and 1000 ms".to_string())
    ).transpose()?;
    let preferences = Arc::clone(&state.settings);
    let engine = Arc::clone(&state.engine);
    let process_monitor = Arc::clone(&state.process_monitor);
    // File writes and process-monitor locks must not block the window's event
    // loop when settings are changed repeatedly.
    tauri::async_runtime::spawn_blocking(move || {
        let matching_enabled = settings.get("fetchSongDetailsFromSources").and_then(|v| v.as_bool()) == Some(true)
            && preferences.get()?["fetchSongDetailsFromSources"].as_bool() == Some(false);
        if let Some(sources) = settings.get("midiSources") {
            let changed = &preferences.get()?["midiSources"] != sources;
            discovery::auth::change_sources(&preferences, sources, || preferences.update(&settings))?;
            if changed {
                discovery::cloudflare::close_disconnected(&app, sources);
                let _ = app.emit("library:updated", ());
            }
        } else {
            preferences.update(&settings)?;
        }
        if matching_enabled { let _ = app.emit("library:updated", ()); }
        if settings.get("midiTranscription").is_some() {
            if let Some(service) = app.try_state::<converter::Converter>() {
                service.configure(&preferences.get().map_err(|e| e.to_string())?);
            }
        }
        if settings.get("debugModeEnabled").is_some() || settings.get("logPlayedNotes").is_some() {
            engine.set_note_logging(played_note_logging_enabled(&preferences.get().map_err(|e| e.to_string())?));
        }
        if settings.get("onboardingCompleted").is_some() || settings.pointer("/ui/locale").is_some() {
            tray::refresh(&app, &preferences.get().map_err(|e| e.to_string())?);
        }
        if let Some(behavior) = overlap_behavior {
            engine.set_overlap_behavior(behavior);
        }
        if let Some(ms) = repress_gap_ms {
            engine.set_repress_gap_ms(ms);
        }
        if let Some(ms) = settings.get("keyPressDelayMs").and_then(serde_json::Value::as_u64) {
            engine.set_hold_delay_ms(ms.min(1000));
        }
        if let Some(enabled) = settings.get("gamePreviewFollowNoteTiming").and_then(serde_json::Value::as_bool) {
            engine.set_game_preview_follow_note_timing(enabled);
        }
        if let Some(enabled) = settings.get("volumeNormalization").and_then(serde_json::Value::as_bool) {
            engine.set_volume_normalization(enabled);
        }
        if let Some(enabled) = settings.get("ui").and_then(|ui| ui.get("pedalsEnabled")).and_then(serde_json::Value::as_bool) {
            engine.set_pedals_enabled(enabled);
        }
        if settings.get("gameLocations").is_some() {
            let settings = preferences.get().map_err(|e| e.to_string())?;
            process_monitor.lock().map_err(|e| e.to_string())?.set_locations(&settings);
        }
        Ok(true)
    }).await.map_err(|e| e.to_string())?
}

fn played_note_logging_enabled(settings: &serde_json::Value) -> bool {
    settings.get("debugModeEnabled").and_then(serde_json::Value::as_bool).unwrap_or(false)
        && settings.get("logPlayedNotes").and_then(serde_json::Value::as_bool).unwrap_or(false)
}

#[tauri::command]
async fn reset_app_settings(state: State<'_, AppState>, app: AppHandle) -> Result<bool, String> {
    state.midi_input.reset();
    discovery::cloudflare::close_sessions(&app);
    let preferences = Arc::clone(&state.settings);
    tauri::async_runtime::spawn_blocking(move ||
        discovery::auth::change_sources(&preferences, &serde_json::Value::Null, || preferences.reset())
    ).await.map_err(|e| e.to_string())??;
    discovery::seed_default_sources(&state.settings)?;
    if let Some(service) = app.try_state::<converter::Converter>() {
        service.configure(defaults::document());
    }
    tray::refresh(&app, defaults::document());
    *state.song_defaults.write().map_err(|e| e.to_string())? = SongDefaults::default();
    state.engine.set_hold_delay_ms(defaults::value("/keyPressDelayMs"));
    state.engine.set_note_logging(played_note_logging_enabled(defaults::document()));
    state.engine.set_game_preview_follow_note_timing(defaults::value("/gamePreviewFollowNoteTiming"));
    state.engine.set_volume_normalization(defaults::value("/volumeNormalization"));
    state.engine.set_overlap_behavior(OverlapBehavior::default());
    state.engine.set_repress_gap_ms(defaults::value("/repressGapMs"));
    state.engine.set_pedals_enabled(defaults::value("/ui/pedalsEnabled"));
    state.process_monitor.lock().map_err(|e| e.to_string())?.set_locations(defaults::document());
    Ok(true)
}

#[tauri::command]
async fn clear_app_data(app: AppHandle, state: State<'_, AppState>, webview: tauri::Webview) -> Result<(), String> {
    // Let the running browser clear its own cache before changing the profile.
    discovery::cloudflare::close_sessions(&app);
    webview_cache::clear_webview_cache(webview).await
        .map_err(|error| format!("Unable to clear WebView cache: {error}"))?;
    let midi_input = Arc::clone(&state.midi_input);
    tauri::async_runtime::spawn_blocking(move || midi_input.reset()).await.map_err(|e| e.to_string())?;
    // Reuse the process and audio device. File and database work runs off the UI
    // thread so the loading screen and window controls remain responsive.
    let engine = Arc::clone(&state.engine);
    let db = Arc::clone(&state.db);
    let settings = Arc::clone(&state.settings);
    let watcher = Arc::clone(&state.watcher);
    let artwork_watchers = Arc::clone(&state.artwork_watchers);
    let watcher_epoch = Arc::clone(&state.watcher_epoch);
    let updates = Arc::clone(&state.library_updates);
    let configs = Arc::clone(&state.config_manager);
    let monitor = Arc::clone(&state.process_monitor);
    let song = Arc::clone(&state.current_song);
    let song_defaults = Arc::clone(&state.song_defaults);
    app.global_shortcut().unregister_all().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        engine.stop();
        engine.set_config_available(false);
        telemetry::suspend_for_setup();
        // Cancel scans already waiting on the library lock as well as new events.
        watcher_epoch.fetch_add(1, Ordering::SeqCst);
        *watcher.lock().map_err(|e| e.to_string())? = None;
        let _update = updates.lock().map_err(|e| e.to_string())?;
        artwork_watchers.lock().map_err(|e| e.to_string())?.clear();
        storage::clear_data_files()?;
        configs.lock().map_err(|e| e.to_string())?.reset()?;
        // Refresh process targets without broadcasting events to stale stores.
        let targets = configs.lock().map_err(|e| e.to_string())?.games
            .iter().map(GameProcessTarget::from).collect();
        let mut pm = monitor.lock().map_err(|e| e.to_string())?;
        pm.set_targets(targets);
        pm.set_locations(defaults::document());
        drop(pm);
        db.clear_data().map_err(|e| e.to_string())?;
        *song.lock().map_err(|e| e.to_string())? = None;
        *song_defaults.write().map_err(|e| e.to_string())? = SongDefaults::default();
        discovery::auth::change_sources(&settings, &serde_json::Value::Null, || settings.clear_data())?;
        if let Some(service) = app.try_state::<converter::Converter>() {
            service.configure(defaults::document());
        }
        discovery::seed_default_sources(&settings)?;
        tray::refresh(&app, defaults::document());
        engine.set_hold_delay_ms(defaults::value("/keyPressDelayMs"));
        engine.set_note_logging(played_note_logging_enabled(defaults::document()));
        engine.set_game_preview_follow_note_timing(defaults::value("/gamePreviewFollowNoteTiming"));
        engine.set_volume_normalization(defaults::value("/volumeNormalization"));
        engine.set_overlap_behavior(OverlapBehavior::default());
        engine.set_repress_gap_ms(defaults::value("/repressGapMs"));
        engine.set_pedals_enabled(defaults::value("/ui/pedalsEnabled"));
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn scan_library_folder(
    folder_path: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<ScanSummary, String> {
    let db = Arc::clone(&state.db);
    let updates = Arc::clone(&state.library_updates);
    let defaults = Arc::clone(&state.song_defaults);
    // File I/O and parsing can take seconds. Keep the window thread available
    // for the splash, its controls and the rest of the WebView.
    tauri::async_runtime::spawn_blocking(move || {
        let _update = updates.lock().unwrap();
        let defaults = defaults.read().unwrap().clone();
        let summary = scan_folder(&db, Path::new(&folder_path), Some(&defaults))?;
        let _ = app.emit("library:updated", ());
        let _ = app.emit("queue:updated", ());
        let _ = app.emit("library:scanned", &summary);
        Ok(summary)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn import_midi_files(
    paths: Vec<String>,
    state: State<AppState>,
    app: AppHandle,
) -> Result<Vec<SongRecord>, String> {
    let _update = state.library_updates.lock().unwrap();
    let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let defaults = state.song_defaults.read().unwrap().clone();
    let imported = import_files(&state.db, &path_bufs, Some(&defaults))?;
    allow_song_cover_art(&app, &imported);
    let _ = app.emit("library:updated", ());
    Ok(imported)
}

#[tauri::command]
fn save_song_settings(
    id: String,
    settings: SongSettingsUpdate,
    scope: SongSettingsScope,
    state: State<AppState>,
) -> Result<bool, String> {
    scope.validate()?;
    if !matches!(scope, SongSettingsScope::Instrument { .. }) {
        return Err("Studio settings must be saved for a game instrument".into());
    }
    state.db.update_song_settings_scoped(&id, &settings, &scope).map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command]
fn save_song_metadata(
    id: String,
    mut metadata: SongMetadataUpdate,
    state: State<AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    // Only a completed Discover download can register source details through this command.
    if !state.settings.get()?["fetchSongDetailsFromSources"].as_bool().unwrap_or(true) { return Ok(true); }
    let song = state.db.get_song_by_id(&id).map_err(|e| e.to_string())?.ok_or("Song not found")?;
    let origin = state.db.discovery_downloads(&amp_core::paths::app_data_dir().join("MIDIs"))
        .map_err(|e| e.to_string())?.into_iter().find(|(_, _, path)| path == Path::new(&song.path))
        .ok_or("The download is no longer registered")?;
    if let Some(path) = metadata.image_path.as_deref().map(Path::new) {
        if !app.asset_protocol_scope().is_allowed(path) || !path.is_file() { return Err("Cover is unavailable".into()); }
    }
    // The library has already resolved its ranked cache. This response may fill gaps
    // (for example, from a signed-in download) without displacing a higher priority match.
    if let Some(editor) = &song.provenance {
        use amp_core::library::provenance::Editor;
        if editor.title == Editor::Source { metadata.title = None; }
        if editor.artist == Editor::Source { metadata.artist = None; }
        if editor.album == Editor::Source { metadata.album = None; }
        if editor.cover == Editor::Source { metadata.image_path = None; }
    }
    state.db.apply_source_details(&id, song.file_hash.as_deref().ok_or("Missing MIDI hash")?,
        &metadata, Some(&origin.0)).map_err(|e| e.to_string())?;
    let _ = app.emit("library:updated", ());
    Ok(true)
}

#[tauri::command]
async fn save_song_details(
    id: String,
    mut details: SongDetailsUpdate,
    scope: SongSettingsScope,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    scope.validate()?;
    let base_key = details.base_key.unwrap_or(0);
    if details.title.as_deref().is_some_and(|title| title.trim().is_empty())
        || !(-27..=27).contains(&base_key)
        || !(-27..=27).contains(&(base_key + details.key))
        || !(0..=3).contains(&details.transpose)
        || !details.speed.is_finite() || !(0.1..=4.0).contains(&details.speed)
        || !(1..=1000).contains(&details.merge_milliseconds)
        || details.bpm.is_some_and(|bpm| !bpm.is_finite() || bpm <= 0.0 || bpm > 999.0)
    {
        return Err("Invalid song details".to_string());
    }
    if details.remove_cover && details.image_path.is_some() {
        return Err("A cover cannot be removed and replaced together.".into());
    }
    let settings = state.settings.get().map_err(|e| e.to_string())?;
    if let Some(source) = details.image_path.take() {
        let assets = app.asset_protocol_scope();
        let settings = settings.clone();
        let cover = tauri::async_runtime::spawn_blocking(move || {
            let path = Path::new(&source);
            if !assets.is_allowed(path) || !path.is_file() {
                return Err("The selected cover is unavailable. Choose an image again.".to_string());
            }
            discovery::save_local_artwork(&amp_core::paths::app_data_dir(), &settings, path)
        }).await.map_err(|e| e.to_string())??;
        details.image_path = Some(cover.to_string_lossy().into_owned());
    }
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        db.update_song_details_with_cleanup(&id, &details, None, &scope,
            |song| discovery::recycle_cover(&amp_core::paths::app_data_dir(), &settings, song))
            .map_err(|e| e.to_string())
    }).await.map_err(|e| e.to_string())??;
    let _ = app.emit("library:updated", ());
    Ok(true)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SongFileAnalysis {
    native_bpm: f64,
    detected_base_key: Option<i8>,
    file_date: String,
}

#[tauri::command]
fn analyze_song_file(path: String) -> Result<SongFileAnalysis, String> {
    // Analysis never loads the playback engine or changes the currently playing song.
    let path = PathBuf::from(path);
    let metadata = amp_core::extract_metadata(&path)?;
    Ok(SongFileAnalysis {
        native_bpm: metadata.native_bpm,
        detected_base_key: metadata.detected_key_offset,
        file_date: metadata.modified.to_rfc3339(),
    })
}

#[tauri::command]
fn reveal_song_file(path: String) -> Result<bool, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        let path = path.replace('/', "\\");
        if !std::path::Path::new(&path).is_file() {
            return Err(format!("File no longer exists: {}", path));
        }
        // Explorer parses /select itself. Command::arg would escape these
        // embedded quotes, preventing paths with spaces from being selected.
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    std::process::Command::new("open").arg("-R").arg(&path).spawn().map_err(|e| e.to_string())?;
    #[cfg(all(not(windows), not(target_os = "macos")))]
    std::process::Command::new("xdg-open").arg(PathBuf::from(path).parent().ok_or("File has no parent directory")?).spawn().map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command]
fn delete_song(
    id: String,
    state: State<AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    let _update = state.library_updates.lock().unwrap();
    state.db.exclude_songs(&[id])?;
    let _ = app.emit("library:updated", ());
    let _ = app.emit("queue:updated", ());
    Ok(true)
}

#[tauri::command]
fn exclude_library_songs(ids: Vec<String>, state: State<AppState>, app: AppHandle) -> Result<bool, String> {
    let _update = state.library_updates.lock().unwrap();
    state.db.exclude_songs(&ids)?;
    let _ = app.emit("library:updated", ());
    let _ = app.emit("queue:updated", ());
    Ok(true)
}

#[tauri::command]
async fn get_library_file_issues(state: State<'_, AppState>) -> Result<Vec<LibraryFileIssue>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || db.get_file_issues())
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn resolve_library_file_issue(path: String, action: FileIssueAction, state: State<AppState>, app: AppHandle) -> Result<bool, String> {
    let _update = state.library_updates.lock().unwrap();
    let defaults = state.song_defaults.read().unwrap().clone();
    let result = resolve_file_issue(&state.db, &path, action, Some(&defaults));
    let _ = app.emit("library:updated", ());
    let _ = app.emit("queue:updated", ());
    result.map(|()| true)
}

#[tauri::command]
async fn get_playlists(state: State<'_, AppState>) -> Result<Vec<PlaylistRecord>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let mut playlists = db.get_playlists().map_err(|e| e.to_string())?;
        for playlist in &mut playlists {
            let songs = db.get_playlist_songs(&playlist.id).map_err(|e| e.to_string())?;
            playlist.song_count = db.available_songs(songs)?.len();
        }
        Ok(playlists)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn create_playlist(
    title: String,
    subtitle: Option<String>,
    icon: Option<String>,
    gradient: Option<String>,
    banner_color: Option<String>,
    state: State<AppState>,
    app: AppHandle,
) -> Result<PlaylistRecord, String> {
    let pl = state.db.create_playlist_with_details(
        &title,
        subtitle.as_deref(),
        icon.as_deref(),
        gradient.as_deref(),
        banner_color.as_deref(),
    ).map_err(|e| e.to_string())?;
    let _ = app.emit("library:updated", ());
    Ok(pl)
}

#[tauri::command]
#[expect(clippy::too_many_arguments, reason = "The renderer passes each playlist field as a separate IPC argument")]
fn update_playlist(
    id: String,
    title: String,
    subtitle: Option<String>,
    icon: Option<String>,
    gradient: Option<String>,
    banner_color: Option<String>,
    state: State<AppState>,
    app: AppHandle,
) -> Result<PlaylistRecord, String> {
    let pl = state.db.update_playlist(
        &id,
        &title,
        subtitle.as_deref(),
        icon.as_deref(),
        gradient.as_deref(),
        banner_color.as_deref(),
    ).map_err(|e| e.to_string())?;
    let _ = app.emit("library:updated", ());
    Ok(pl)
}

#[tauri::command]
fn delete_playlist(
    id: String,
    state: State<AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    state.db.delete_playlist(&id).map_err(|e| e.to_string())?;
    let _ = app.emit("library:updated", ());
    Ok(true)
}

#[tauri::command]
fn add_to_playlist(
    playlist_id: String,
    song_id: String,
    state: State<AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    state.db.add_to_playlist(&playlist_id, &song_id).map_err(|e| e.to_string())?;
    let _ = app.emit("library:updated", ());
    Ok(true)
}

#[tauri::command]
fn remove_from_playlist(
    playlist_id: String,
    song_id: String,
    state: State<AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    state.db.remove_from_playlist(&playlist_id, &song_id).map_err(|e| e.to_string())?;
    let _ = app.emit("library:updated", ());
    Ok(true)
}

#[tauri::command]
async fn get_playlist_songs(
    playlist_id: String,
    context: Option<SongSettingsContext>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<Vec<SongRecord>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let songs = db.get_playlist_songs(&playlist_id).map_err(|e| e.to_string())?;
        let songs = db.available_songs(songs)?;
        let resolved = db.resolve_song_settings(songs, context.as_ref()).map_err(|e| e.to_string())?;
        allow_song_cover_art(&app, &resolved);
        Ok(resolved)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reorder_library(song_ids: Vec<String>, state: State<'_, AppState>) -> Result<bool, String> {
    let db = Arc::clone(&state.db);
    let updates = Arc::clone(&state.library_updates);
    tauri::async_runtime::spawn_blocking(move || {
        let _update = updates.lock().map_err(|e| e.to_string())?;
        let visible = db.available_songs(db.get_all_songs().map_err(|e| e.to_string())?)?;
        let selected: std::collections::HashSet<_> = song_ids.iter().collect();
        if visible.len() != song_ids.len() || visible.iter().any(|song| !selected.contains(&song.id)) {
            return Err("The library changed. Refresh before reordering songs.".to_string());
        }
        db.reorder_library(&song_ids).map_err(|e| e.to_string())
    }).await.map_err(|e| e.to_string())??;
    Ok(true)
}

#[tauri::command]
fn reorder_playlist(playlist_id: String, song_ids: Vec<String>, state: State<AppState>, app: AppHandle) -> Result<bool, String> {
    state.db.reorder_playlist(&playlist_id, &song_ids).map_err(|e| e.to_string())?;
    let _ = app.emit("library:updated", ());
    Ok(true)
}

#[tauri::command]
fn get_albums(state: State<AppState>) -> Result<Vec<AlbumRecord>, String> {
    state.db.get_albums().map_err(|e| e.to_string())
}

#[tauri::command]
fn watch_library_folder(
    folder_path: Option<String>,
    state: State<AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    // Drop the previous watcher when disabled, cleared, or switched to another folder.
    let mut active_watcher = state.watcher.lock().unwrap();
    let epoch = state.watcher_epoch.fetch_add(1, Ordering::SeqCst) + 1;
    *active_watcher = None;
    let Some(folder_path) = folder_path.filter(|path| !path.trim().is_empty()) else {
        return Ok(true);
    };
    let folder = PathBuf::from(&folder_path);
    let db_clone = Arc::clone(&state.db);
    let app_clone = app.clone();
    let folder_clone = folder.clone();
    let defaults_clone = Arc::clone(&state.song_defaults);
    let updates = Arc::clone(&state.library_updates);
    let watcher_epoch = Arc::clone(&state.watcher_epoch);

    let watcher = DirectoryWatcher::watch(&folder, move || {
        let _update = updates.lock().unwrap();
        if watcher_epoch.load(Ordering::SeqCst) != epoch { return; }
        log::info!("Folder change detected in {}, re-scanning...", folder_clone.display());
        let def = defaults_clone.read().unwrap().clone();
        match scan_folder(&db_clone, &folder_clone, Some(&def)) {
            Ok(summary) => {
                log::info!("Folder auto-scan complete: {:?}", summary);
                let _ = app_clone.emit("library:updated", ());
                let _ = app_clone.emit("queue:updated", ());
                let _ = app_clone.emit("library:scanned", &summary);
            }
            Err(error) => log::warn!("Folder auto-scan failed: {}", error),
        }
    })?;

    *active_watcher = Some(watcher);
    Ok(true)
}

// Queue commands
#[tauri::command]
fn get_queue_songs(context: Option<SongSettingsContext>, state: State<AppState>, app: AppHandle) -> Result<Vec<SongRecord>, String> {
    let songs = state.db.get_queue_songs().map_err(|e| e.to_string())?;
    let songs = state.db.available_songs(songs)?;
    let resolved = state.db.resolve_song_settings(songs, context.as_ref()).map_err(|e| e.to_string())?;
    allow_song_cover_art(&app, &resolved);
    Ok(resolved)
}

#[tauri::command]
fn set_queue(
    song_ids: Vec<String>,
    shuffled_song_ids: Vec<String>,
    shuffle_only: Option<bool>,
    state: State<AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    if shuffle_only.unwrap_or(false) {
        state.db.set_shuffle_order(&shuffled_song_ids)
    } else {
        state.db.set_queue_with_shuffle(&song_ids, &shuffled_song_ids)
    }.map_err(|e| e.to_string())?;
    let _ = app.emit("queue:updated", ());
    Ok(true)
}

#[tauri::command]
fn add_to_queue(
    song_ids: Vec<String>,
    state: State<AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    state.db.add_to_queue(&song_ids).map_err(|e| e.to_string())?;
    let _ = app.emit("queue:updated", ());
    Ok(true)
}

#[tauri::command]
fn remove_from_queue(
    song_ids: Vec<String>,
    state: State<AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    state.db.remove_from_queue(&song_ids).map_err(|e| e.to_string())?;
    let _ = app.emit("queue:updated", ());
    Ok(true)
}

#[tauri::command]
fn clear_queue(state: State<AppState>, app: AppHandle) -> Result<bool, String> {
    state.db.clear_queue().map_err(|e| e.to_string())?;
    let _ = app.emit("queue:updated", ());
    Ok(true)
}

#[tauri::command]
fn reorder_queue(
    song_ids: Vec<String>,
    state: State<AppState>,
    app: AppHandle,
) -> Result<bool, String> {
    state.db.reorder_queue(&song_ids).map_err(|e| e.to_string())?;
    let _ = app.emit("queue:updated", ());
    Ok(true)
}

// Phase 8: Game Process & Instrument Mapping commands
#[tauri::command]
async fn get_game_statuses(state: State<'_, AppState>) -> Result<Vec<GameStatusPayload>, String> {
    let monitor = Arc::clone(&state.process_monitor);
    tauri::async_runtime::spawn_blocking(move || {
        let mut pm = monitor.lock().map_err(|e| e.to_string())?;
        Ok(pm.check_statuses())
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn set_game_targets(targets: Vec<GameProcessTarget>, state: State<AppState>) -> Result<bool, String> {
    let mut pm = state.process_monitor.lock().map_err(|e| e.to_string())?;
    pm.set_targets(targets);
    Ok(true)
}

#[tauri::command]
fn focus_game(pid: u32) -> Result<bool, String> {
    Ok(focus_window_by_pid(pid))
}

#[tauri::command]
async fn get_chord_wheel_state(state: State<'_, AppState>) -> Result<amp_core::input::chord_wheel::ChordWheelState, String> {
    let engine = Arc::clone(&state.engine);
    tauri::async_runtime::spawn_blocking(move || engine.chord_wheel_state()).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_chord_wheel_page(page: usize, send: bool, state: State<'_, AppState>) -> Result<bool, String> {
    let engine = Arc::clone(&state.engine);
    let monitor = Arc::clone(&state.process_monitor);
    let configs = Arc::clone(&state.config_manager);
    let sources = Arc::clone(&state.config_sources);
    tauri::async_runtime::spawn_blocking(move || {
        if engine.get_status() == PlaybackStatus::Playing { return Err("Pause playback before changing the page manually.".into()); }
        if send {
            let selected_sources = sources.lock().map_err(|e| e.to_string())?.clone();
            let game_id = configs.lock().map_err(|e| e.to_string())?.games.iter()
                .find(|game| game.instruments.iter().any(|instrument| instrument.file_path.as_ref()
                    .is_some_and(|path| selected_sources.iter().any(|source| source == Path::new(path)))))
                .map(|game| game.config.id.clone()).ok_or("The selected instrument's game is unavailable.")?;
            let target = monitor.lock().map_err(|e| e.to_string())?.check_statuses().into_iter()
                .find(|game| game.id == game_id && game.is_running).and_then(|game| game.pid)
                .ok_or("Start the selected game and open its chord wheel first.")?;
            if !focus_window_by_pid(target) { return Err("Could not focus the selected game window.".into()); }
        }
        engine.set_chord_wheel_page(page, send)?;
        Ok(true)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_key_page_state(state: State<'_, AppState>) -> Result<amp_core::KeyPageState, String> {
    let engine = Arc::clone(&state.engine);
    tauri::async_runtime::spawn_blocking(move || engine.key_page_state()).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_key_page(page: usize, send: bool, state: State<'_, AppState>) -> Result<bool, String> {
    let engine = Arc::clone(&state.engine);
    let monitor = Arc::clone(&state.process_monitor);
    let configs = Arc::clone(&state.config_manager);
    let sources = Arc::clone(&state.config_sources);
    tauri::async_runtime::spawn_blocking(move || {
        if engine.get_status() == PlaybackStatus::Playing { return Err("Pause playback before changing the page manually.".into()); }
        if send {
            let selected_sources = sources.lock().map_err(|e| e.to_string())?.clone();
            let game_id = configs.lock().map_err(|e| e.to_string())?.games.iter()
                .find(|game| game.instruments.iter().any(|instrument| instrument.file_path.as_ref()
                    .is_some_and(|path| selected_sources.iter().any(|source| source == Path::new(path)))))
                .map(|game| game.config.id.clone()).ok_or("The selected instrument's game is unavailable.")?;
            let target = monitor.lock().map_err(|e| e.to_string())?.check_statuses().into_iter()
                .find(|game| game.id == game_id && game.is_running).and_then(|game| game.pid)
                .ok_or("Start the selected game and open its instrument first.")?;
            if !focus_window_by_pid(target) { return Err("Could not focus the selected game window.".into()); }
        }
        engine.set_key_page(page, send)?;
        Ok(true)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_guitar_mode(state: State<'_, AppState>) -> Result<Option<&'static str>, String> {
    let engine = Arc::clone(&state.engine);
    tauri::async_runtime::spawn_blocking(move || engine.guitar_mode().map(|mode|
        mode.map(|fret| if fret { "frets" } else { "chords" })
    )).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn sync_guitar_mode(mode: String, state: State<'_, AppState>) -> Result<(), String> {
    if !matches!(mode.as_str(), "chords" | "frets") { return Err("Unknown guitar mode.".into()); }
    let engine = Arc::clone(&state.engine);
    tauri::async_runtime::spawn_blocking(move || engine.sync_guitar_mode(mode == "frets")).await.map_err(|e| e.to_string())?
}

/// Explicit guitar sub-mode changes use the instrument's fret-layout binding.
/// Startup and ordinary config reloads never send this toggle to the game.
#[tauri::command]
async fn set_guitar_mode(mode: String, state: State<'_, AppState>) -> Result<bool, String> {
    if !matches!(mode.as_str(), "chords" | "frets") { return Err("Unknown guitar mode.".into()); }
    #[cfg(not(windows))]
    { let _ = state; return Err("Guitar game output is currently supported on Windows only.".into()); }
    #[cfg(windows)]
    {
        let engine = Arc::clone(&state.engine);
        let monitor = Arc::clone(&state.process_monitor);
        let configs = Arc::clone(&state.config_manager);
        let sources = Arc::clone(&state.config_sources);
        tauri::async_runtime::spawn_blocking(move || {
            if engine.get_status() == PlaybackStatus::Playing { return Err("Pause playback before changing guitar mode.".into()); }
            let selected_sources = sources.lock().map_err(|e| e.to_string())?.clone();
            let fret = mode == "frets";
            let current_mode = engine.guitar_mode()?.ok_or("Sync the current game mode in Instrument View before changing modes.")?;
            if current_mode == fret { return Ok(true); }
            let (game_id, binding) = {
                let manager = configs.lock().map_err(|e| e.to_string())?;
                let (game, instrument) = manager.games.iter().flat_map(|game| game.instruments.iter().map(move |instrument| (game, instrument)))
                    .find(|(_, instrument)| instrument.file_path.as_ref().is_some_and(|path| selected_sources.iter().any(|source| source == Path::new(path))))
                    .ok_or("The selected guitar is unavailable.")?;
                let matching_layouts: Vec<_> = manager.layouts.values()
                    .filter(|layout| layout.file_path.as_ref().is_some_and(|path| selected_sources.iter().any(|source| source == Path::new(path))))
                    .collect();
                let current = selected_sources.iter().find_map(|source| manager.layouts.values().find(|layout|
                    layout.file_path.as_ref().is_some_and(|path| source == Path::new(path))));
                let fret_layout = matching_layouts.iter().copied().find_map(|layout| layout.fretboard.as_ref()).or_else(|| {
                    instrument.fret_layouts.iter().filter_map(|id| manager.layouts.get(&id.to_lowercase()))
                        .min_by_key(|layout| (
                            !current.is_some_and(|wheel| layout.fretboard.as_ref().is_some_and(|f| f.wheel_layout.eq_ignore_ascii_case(&wheel.id))),
                            !layout.file_path.as_ref().is_some_and(|p| selected_sources.contains(&PathBuf::from(p))),
                        ))
                        .and_then(|layout| layout.fretboard.as_ref())
                })
                    .ok_or("The guitar has no fret mode binding.")?;
                let wheel_mode_key = manager.layouts.get(&fret_layout.wheel_layout.to_lowercase())
                    .and_then(|layout| layout.chord_wheel.as_ref())
                    .and_then(|wheel| wheel.mode_key.as_deref())
                    .or_else(|| matching_layouts.iter().find_map(|layout| layout.chord_wheel.as_ref().and_then(|wheel| wheel.mode_key.as_deref())));
                let mode_key = fret_layout.mode_key.as_deref().or(wheel_mode_key)
                    .ok_or("The guitar has no mode switch binding.")?;
                let binding = amp_core::parse_key_stroke(mode_key).ok_or("Invalid guitar mode binding.")?;
                (game.config.id.clone(), binding)
            };
            let pid = monitor.lock().map_err(|e| e.to_string())?.check_statuses().into_iter()
                .find(|game| game.id == game_id && game.is_running).and_then(|game| game.pid)
                .ok_or("Start the selected game and open its guitar controls first.")?;
            if !focus_window_by_pid(pid) { return Err("Could not focus the selected game window.".into()); }
            engine.switch_guitar_mode(fret, binding)?;
            Ok(true)
        }).await.map_err(|e| e.to_string())?
    }
}

#[tauri::command]
async fn sync_guitar_timbre(timbre: String, state: State<'_, AppState>) -> Result<(), String> {
    let timbre = match timbre.as_str() {
        "clean" => amp_core::GuitarTimbre::Clean,
        "distortion" => amp_core::GuitarTimbre::Distortion,
        _ => return Err("Unknown guitar timbre.".into()),
    };
    let engine = Arc::clone(&state.engine);
    tauri::async_runtime::spawn_blocking(move || engine.sync_guitar_timbre(timbre)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_guitar_timbre_mode(mode: String, state: State<'_, AppState>) -> Result<bool, String> {
    let parsed_mode = match mode.as_str() {
        "auto" => amp_core::GuitarTimbreMode::Auto,
        "clean" => amp_core::GuitarTimbreMode::Clean,
        "distortion" => amp_core::GuitarTimbreMode::Distortion,
        _ => return Err("Unknown guitar timbre mode.".into()),
    };
    let engine = Arc::clone(&state.engine);
    #[cfg(not(windows))]
    {
        tauri::async_runtime::spawn_blocking(move || {
            engine.set_guitar_timbre_mode(parsed_mode)?;
            match parsed_mode {
                amp_core::GuitarTimbreMode::Clean => { let _ = engine.sync_guitar_timbre(amp_core::GuitarTimbre::Clean); }
                amp_core::GuitarTimbreMode::Distortion => { let _ = engine.sync_guitar_timbre(amp_core::GuitarTimbre::Distortion); }
                amp_core::GuitarTimbreMode::Auto => {}
            }
            Ok::<_, String>(())
        }).await.map_err(|e| e.to_string())??;
        return Ok(true);
    }
    #[cfg(windows)]
    {
        let monitor = Arc::clone(&state.process_monitor);
        let configs = Arc::clone(&state.config_manager);
        let sources = Arc::clone(&state.config_sources);
        tauri::async_runtime::spawn_blocking(move || {
            if engine.get_status() == PlaybackStatus::Playing { return Err("Pause playback before changing guitar timbre.".into()); }
            let target = match parsed_mode {
                amp_core::GuitarTimbreMode::Auto => None,
                amp_core::GuitarTimbreMode::Clean => Some(amp_core::GuitarTimbre::Clean),
                amp_core::GuitarTimbreMode::Distortion => Some(amp_core::GuitarTimbre::Distortion),
            };
            let mut switched_in_game = false;
            if let Some(target) = target {
                let selected_sources = sources.lock().map_err(|e| e.to_string())?.clone();
                let resolved = {
                    let manager = configs.lock().map_err(|e| e.to_string())?;
                    manager.games.iter()
                        .flat_map(|game| game.instruments.iter().map(move |instrument| (game, instrument)))
                        .find(|(_, instrument)| instrument.file_path.as_ref().is_some_and(|path| selected_sources.iter().any(|source| source == Path::new(path))))
                        .and_then(|(game, _)| {
                            let matching_layouts: Vec<_> = manager.layouts.values()
                                .filter(|layout| layout.file_path.as_ref().is_some_and(|path| selected_sources.iter().any(|source| source == Path::new(path))))
                                .collect();
                            let fret_timbre = matching_layouts.iter()
                                .find_map(|layout| layout.fretboard.as_ref().and_then(|f| f.timbre_key.as_deref()));
                            let wheel_timbre = matching_layouts.iter().find_map(|layout| {
                                layout.chord_wheel.as_ref()
                                    .or_else(|| layout.fretboard.as_ref()
                                        .and_then(|f| manager.layouts.get(&f.wheel_layout.to_lowercase()))
                                        .and_then(|w| w.chord_wheel.as_ref()))
                                    .and_then(|w| w.timbre_key.as_deref())
                            });
                            let key_str = fret_timbre.or(wheel_timbre)?;
                            let binding = amp_core::parse_key_stroke(key_str)?;
                            Some((game.config.id.clone(), binding))
                        })
                };
                if let Some((game_id, binding)) = resolved {
                    if let Some(pid) = monitor.lock().map_err(|e| e.to_string())?.check_statuses().into_iter()
                        .find(|game| game.id == game_id && game.is_running).and_then(|game| game.pid)
                    {
                        let current_timbre = engine.guitar_timbre()?.ok_or("Sync the current game timbre in Instrument View before changing timbre.")?;
                        if current_timbre != target {
                            if !focus_window_by_pid(pid) { return Err("Could not focus the selected game window.".into()); }
                            engine.switch_guitar_timbre(target, binding)?;
                            switched_in_game = true;
                        }
                    }
                }
            }
            engine.set_guitar_timbre_mode(parsed_mode)?;
            if let Some(target) = target.filter(|_| !switched_in_game) {
                let _ = engine.sync_guitar_timbre(target);
            }
            Ok(true)
        }).await.map_err(|e| e.to_string())?
    }
}

#[tauri::command]
fn tap_note_preview(pitch: u8, is_listen_mode: bool, state: State<AppState>) -> Result<bool, String> {
    state.engine.tap_note(pitch, is_listen_mode);
    Ok(true)
}

#[tauri::command]
fn set_game_instrument_mapping(
    layout: String,
    key_pairs: Vec<(u8, String)>,
    config_paths: Option<Vec<String>>,
    mixed: Option<bool>,
    state: State<AppState>,
) -> Result<bool, String> {
    let paths: Vec<PathBuf> = config_paths.unwrap_or_default().into_iter().map(PathBuf::from).collect();
    let mut sources = state.config_sources.lock().map_err(|e| e.to_string())?;
    let missing = paths.iter().any(|path| !path.is_file());
    *sources = paths;
    // An IPC mapping queued before deletion must not re-enable its old keys afterward.
    if missing {
        drop(sources);
        state.engine.set_config_available(false);
        state.engine.set_mapping(NoteKeyMapping::from_pairs(KeyboardLayout::Diatonic21, &[]));
        state
            .playback_telemetry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_target(None, None);
        return Ok(false);
    }
    let layout_lower = layout.to_lowercase();
    let cm = state.config_manager.lock().map_err(|e| e.to_string())?;

    let mapping = if layout.is_empty() {
        NoteKeyMapping::from_pairs(KeyboardLayout::Diatonic21, &[])
    } else if !key_pairs.is_empty() {
        let kb_layout = match layout_lower.as_str() {
            "diatonic15" | "sky" => KeyboardLayout::Diatonic15,
            "drum8" | "drums" | "drum" => KeyboardLayout::Drum8,
            "chromatic36" | "chromatic" => KeyboardLayout::Chromatic36,
            _ => KeyboardLayout::Diatonic21,
        };
        NoteKeyMapping::from_key_pairs(kb_layout, &key_pairs)
    } else if let Some(layout_cfg) = cm.layouts.get(&layout_lower) {
        let diatonic = [
            72, 74, 76, 77, 79, 81, 83,
            60, 62, 64, 65, 67, 69, 71,
            48, 50, 52, 53, 55, 57, 59
        ];
        let pairs: Vec<(u8, String)> = layout_cfg
            .keys
            .iter()
            .enumerate()
            .filter_map(|(idx, s)| {
                if idx < diatonic.len() {
                    Some((diatonic[idx], s.clone()))
                } else {
                    None
                }
            })
            .collect();
        NoteKeyMapping::from_key_pairs(KeyboardLayout::Diatonic21, &pairs)
    } else {
        let kb_layout = match layout_lower.as_str() {
            "diatonic15" | "sky" => KeyboardLayout::Diatonic15,
            "drum8" | "drums" | "drum" => KeyboardLayout::Drum8,
            "chromatic36" | "chromatic" => KeyboardLayout::Chromatic36,
            _ => KeyboardLayout::Diatonic21,
        };
        NoteKeyMapping::new(kb_layout)
    };

    let mapping = if let Some(layout_cfg) = cm.layouts.get(&layout_lower) {
        let mapping = mapping.with_pedal_bindings(layout_cfg);
        // The renderer already supplies the selected instrument's config path.
        // Resolve pads from that instrument, never another instrument sharing its layout.
        if let Some((game, instrument)) = cm.games.iter().flat_map(|game| game.instruments.iter().map(move |instrument| (game, instrument)))
            .find(|(_, instrument)| instrument.file_path.as_ref()
                .is_some_and(|path| sources.iter().any(|source| source == Path::new(path)))) {
            let mut processes = game.config.process_names.clone();
            processes.extend(state.process_monitor.lock().map_err(|e| e.to_string())?.process_names_for_game(&game.config.id));
            processes.sort();
            processes.dedup();
            let mixed = mixed.unwrap_or(false);
            let unavailable = |reason: &str| {
                state.engine.set_config_available(false);
                state.engine.set_mapping(NoteKeyMapping::from_pairs(KeyboardLayout::Diatonic21, &[]));
                reason.to_owned()
            };
            let sources = &mut *sources;
            let track_layout = |sources: &mut Vec<PathBuf>, layout: &amp_core::KeyboardLayoutJson| -> Result<(), String> {
                if let Some(path) = &layout.file_path {
                    let path = Path::new(path);
                    if !path.is_file() { return Err(unavailable("A referenced guitar layout file is unavailable.")); }
                    if !sources.iter().any(|p| p == path) { sources.push(path.to_owned()); }
                }
                Ok(())
            };
            let mapping = if instrument.supports_fret_layout(&layout_cfg.id) {
                let fretboard = layout_cfg.fretboard.as_ref()
                    .ok_or_else(|| unavailable("The selected fret layout has no fretboard bindings."))?;
                let wheel_layout = cm.layouts.get(&fretboard.wheel_layout.to_lowercase())
                    .ok_or_else(|| unavailable("The fret layout's referenced wheel layout is unavailable."))?;
                let wheel = wheel_layout.chord_wheel.as_ref()
                    .ok_or_else(|| unavailable("The referenced layout has no wheel controls."))?;
                track_layout(sources, wheel_layout)?;
                if mixed { mapping.with_guitar_chords(instrument, wheel_layout, layout_cfg, true) }
                else { mapping.with_frets(instrument, layout_cfg, wheel) }
            } else if mixed {
                return Err(unavailable("Mixed mode requires a fret layout linked to a supported chord wheel."));
            } else if instrument.pluck_strings && instrument.supports_chord_layout(&layout_cfg.id) && layout_cfg.chord_wheel.is_some() {
                // Prefer the user's selected matching fret layout when several share a wheel.
                let fret_layout = instrument.fret_layouts.iter().filter_map(|id| cm.layouts.get(&id.to_lowercase()))
                    .filter(|candidate| candidate.fretboard.as_ref().is_some_and(|f| f.wheel_layout.eq_ignore_ascii_case(&layout_cfg.id)))
                    .min_by_key(|candidate| !candidate.file_path.as_ref().is_some_and(|path| sources.contains(&PathBuf::from(path))));
                if let Some(fret_layout) = fret_layout {
                    track_layout(sources, fret_layout)?;
                    mapping.with_guitar_chords(instrument, layout_cfg, fret_layout, false)
                } else { mapping.with_chord_pads(instrument, layout_cfg) }
            } else if !instrument.pages.is_empty() && layout_cfg.key_pages.is_some() {
                mapping.with_key_pages(instrument, layout_cfg)
            } else { mapping.with_chord_pads(instrument, layout_cfg) };
            mapping.with_game_target(&game.config).with_game_process_names(&processes)
        } else { mapping }
    } else {
        mapping
    };

    // Stop while the old mapping is still installed so its held keys are released.
    let available = !layout.is_empty() && mapping.has_playable_bindings()
        && (!mixed.unwrap_or(false) || mapping.is_mixed());
    let telemetry_target = if !available {
        None
    } else if let Some((game, instrument)) = cm
        .games
        .iter()
        .flat_map(|game| game.instruments.iter().map(move |instrument| (game, instrument)))
        .find(|(_, instrument)| {
            instrument
                .file_path
                .as_ref()
                .is_some_and(|path| sources.iter().any(|source| source == Path::new(path)))
        })
    {
        Some(config_manager::sanitize_telemetry_target(
            &game.config.id,
            Some(&instrument.id),
        ))
    } else {
        cm.games
            .iter()
            .find(|game| {
                game.config_path
                    .as_ref()
                    .is_some_and(|path| sources.iter().any(|source| source == Path::new(path)))
            })
            .map(|game| config_manager::sanitize_telemetry_target(&game.config.id, None))
    };
    drop(cm);
    drop(sources);

    if !available { state.engine.set_config_available(false); }
    state.engine.set_mapping(mapping);
    if available { state.engine.set_config_available(true); }

    let (safe_game, safe_instrument) = match telemetry_target {
        Some((game, instrument)) => (Some(game), Some(instrument)),
        None => (None, None),
    };
    let metric_event = state
        .playback_telemetry
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .set_target(safe_game, safe_instrument);
    if let Some(ev) = metric_event {
        telemetry::track_playback_started(&ev);
    }
    Ok(available)
}

#[tauri::command]
fn get_games(state: State<AppState>) -> Result<Vec<LoadedGameBundle>, String> {
    let cm = state.config_manager.lock().map_err(|e| e.to_string())?;
    Ok(cm.games.clone())
}

#[tauri::command]
fn get_keyboard_layouts(
    state: State<AppState>,
) -> Result<std::collections::HashMap<String, KeyboardLayoutJson>, String> {
    let cm = state.config_manager.lock().map_err(|e| e.to_string())?;
    Ok(cm.layouts.clone())
}

#[tauri::command]
fn get_game_configs(state: State<AppState>) -> Result<ConfigSnapshot, String> {
    Ok(state.config_manager.lock().map_err(|e| e.to_string())?.snapshot())
}

#[tauri::command]
async fn get_default_config_updates(app: AppHandle) -> Result<DefaultConfigUpdates, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let report = config_manager::check_startup_defaults()?;
        if !report.added_files.is_empty() {
            if let Some(state) = app.try_state::<AppState>() { reload_configs(&app, &state.config_manager, &state.process_monitor)?; }
        }
        Ok(report)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn resolve_default_config_updates(
    choices: Vec<DefaultConfigChoice>, duplicate_choices: Vec<DefaultConfigChoice>, app: AppHandle,
) -> Result<DefaultConfigUpdates, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(state) = app.try_state::<AppState>() {
            if choices.iter().chain(&duplicate_choices).any(|choice| choice.action == DefaultConfigAction::Replace) { state.engine.stop(); }
        }
        let result = config_manager::resolve_startup_defaults(&choices, &duplicate_choices);
        // Refresh even after a partial I/O failure so the mapping matches files already saved.
        if let Some(state) = app.try_state::<AppState>() { reload_configs(&app, &state.config_manager, &state.process_monitor)?; }
        result
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_layout_pedal_defaults(layout_id: String, state: State<AppState>) -> Result<serde_json::Value, String> {
    state.config_manager.lock().map_err(|e| e.to_string())?.layout_pedal_defaults(&layout_id)
}

#[tauri::command]
async fn save_layout_pedal_bindings(
    layout_id: String,
    bindings: Option<serde_json::Map<String, serde_json::Value>>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let manager = Arc::clone(&state.config_manager);
    tauri::async_runtime::spawn_blocking(move || {
        manager.lock().map_err(|e| e.to_string())?.save_layout_pedals(&layout_id, bindings.as_ref())?;
        let _ = app.emit("configs:changed", ());
        Ok(true)
    }).await.map_err(|e| e.to_string())?
}

fn reload_configs(
    app: &AppHandle,
    config_manager: &Mutex<ConfigManager>,
    process_monitor: &Mutex<ProcessMonitor>,
) -> Result<ConfigSnapshot, String> {
    let mut cm = config_manager.lock().map_err(|e| e.to_string())?;
    cm.reload();

    let targets = cm.games.iter().map(GameProcessTarget::from).collect();

    if let Ok(mut pm) = process_monitor.lock() {
        pm.set_targets(targets);
    }

    let snapshot = cm.snapshot();
    drop(cm);
    let _ = app.emit("configs:changed", ());
    Ok(snapshot)
}

#[tauri::command]
fn reload_game_configs(app: AppHandle, state: State<AppState>) -> Result<ConfigSnapshot, String> {
    stop_for_deleted_config(&state.engine, &state.config_sources);
    reload_configs(&app, &state.config_manager, &state.process_monitor)
}

#[tauri::command]
fn reset_game_configs(app: AppHandle, state: State<AppState>) -> Result<ConfigSnapshot, String> {
    state.engine.stop();
    state.config_manager.lock().map_err(|e| e.to_string())?.reset()?;
    reload_configs(&app, &state.config_manager, &state.process_monitor)
}

fn stop_for_deleted_config(engine: &PlaybackEngine, sources: &Mutex<Vec<PathBuf>>) -> bool {
    let Ok(paths) = sources.lock() else { return false; };
    let missing = paths.iter().any(|path| !path.is_file());
    if missing {
        engine.set_config_available(false);
        engine.set_mapping(NoteKeyMapping::from_pairs(KeyboardLayout::Diatonic21, &[]));
    }
    missing
}

#[tauri::command]
fn open_games_folder(state: State<AppState>) -> Result<(), String> {
    let cm = state.config_manager.lock().map_err(|e| e.to_string())?;
    cm.open_games_folder()
}

#[tauri::command]
fn open_layouts_folder(state: State<AppState>) -> Result<(), String> {
    let cm = state.config_manager.lock().map_err(|e| e.to_string())?;
    cm.open_layouts_folder()
}

#[tauri::command]
fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url]).spawn()
            .map_err(|error| format!("Failed to open URL: {error}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    desktop_open::open_url(&url)
}

#[tauri::command]
fn open_folder_in_explorer(path: Option<String>) -> Result<(), String> {
    let target = path
        .map(std::path::PathBuf::from)
        .unwrap_or_else(config_manager::get_appdata_dir);

    #[cfg(windows)]
    {
        let _ = std::fs::create_dir_all(&target);
        std::process::Command::new("explorer").arg(target.as_os_str()).spawn()
            .map_err(|error| format!("Failed to open explorer: {error}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::fs::create_dir_all(&target).map_err(|error| format!("Failed to create folder: {error}"))?;
        desktop_open::open_path(&target)
    }
}

#[tauri::command]
async fn fetch_github_releases(user_agent: Option<String>) -> Result<String, String> {
    let ua = user_agent.unwrap_or_else(|| format!("AutoMidiPlayer/{}", env!("CARGO_PKG_VERSION")));
    // Async networking keeps the Tauri UI thread responsive and launches no child process.
    let client = reqwest::Client::builder()
        .user_agent(ua)
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Could not initialize update request: {}", e))?;
    client
        .get("https://api.github.com/repos/Jed556/AutoMidiPlayer/releases")
        .header(reqwest::header::ACCEPT, "application/vnd.github.v3+json")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("GitHub update request failed: {}", e))?
        .text()
        .await
        .map_err(|e| format!("Could not read GitHub releases: {}", e))
}

// =========================================================================
// Logging & Diagnostics Commands
// =========================================================================

#[tauri::command]
fn log_step(step: String, details: Option<String>) {
    logging::log_step(&step, details.as_deref(), Some("renderer"), None, None);
}

#[tauri::command]
fn log_page_visit(page_name: String, source: Option<String>) {
    logging::log_page_visit(&page_name, source.as_deref(), Some("renderer"), None, None);
}

#[tauri::command]
fn log_message(
    level: String,
    message: String,
    channel: Option<String>,
    caller: Option<String>,
    file: Option<String>,
    line: Option<u32>,
) {
    let caller_ref = caller.as_deref().or(Some("renderer"));
    if level.eq_ignore_ascii_case("error") {
        logging::log_error(&message, caller_ref, file.as_deref(), line);
    } else if let Some(ch) = channel {
        let channel_enum = logging::LogChannel::from_name(&ch);
        logging::write_log_line(channel_enum, &message, caller_ref, file.as_deref(), line);
    } else {
        logging::log(&message, caller_ref, file.as_deref(), line);
    }
}

#[tauri::command]
fn clear_app_logs() -> Result<(), String> {
    logging::clear_logs();
    Ok(())
}

#[tauri::command]
fn open_logs_folder() -> Result<(), String> {
    logging::open_logs_folder()
}

#[tauri::command]
fn read_log_tail(channel: Option<String>, max_lines: Option<usize>) -> Result<String, String> {
    let channel_enum = channel
        .as_deref()
        .map(logging::LogChannel::from_name)
        .unwrap_or(logging::LogChannel::App);
    let log_path = logging::get_logs_dir().join(channel_enum.file_name());
    Ok(logging::read_log_tail(&log_path, max_lines.unwrap_or(100)))
}

#[tauri::command]
fn set_crash_log_verbosity(verbosity: u8) -> Result<(), String> {
    logging::set_verbosity(verbosity);
    Ok(())
}

#[tauri::command]
fn set_debug_mode(enabled: bool) -> Result<(), String> {
    logging::set_debug_mode(enabled);
    Ok(())
}

// =========================================================================
// Telemetry & Sentry Commands
// =========================================================================

#[tauri::command]
fn set_telemetry_enabled(enabled: bool) -> Result<(), String> {
    telemetry::set_telemetry_enabled(enabled);
    Ok(())
}

#[tauri::command]
async fn send_sentry_test() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(telemetry::send_test_message)
        .await
        .map_err(|error| format!("Sentry test task failed: {error}"))?
}

#[tauri::command]
fn capture_telemetry_exception(
    error_type: String,
    message: String,
    stack_trace: Option<String>,
) -> Result<(), String> {
    telemetry::capture_error(&error_type, &message, stack_trace.as_deref());
    Ok(())
}

#[tauri::command]
fn capture_telemetry_message(message: String, level: Option<String>) -> Result<(), String> {
    let lvl = match level.as_deref().unwrap_or("info").to_lowercase().as_str() {
        "warning" | "warn" => sentry::Level::Warning,
        "error" => sentry::Level::Error,
        "fatal" => sentry::Level::Fatal,
        "debug" => sentry::Level::Debug,
        _ => sentry::Level::Info,
    };
    telemetry::capture_message(&message, lvl);
    Ok(())
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StartupStatus {
    stage: String,
    ready: bool,
    error: Option<String>,
    update_resume: Option<updates::UpdateResume>,
    configuration_review_required: Option<bool>,
}

type StartupState = Arc<Mutex<StartupStatus>>;
type RuntimeGate = Arc<(Mutex<bool>, Condvar)>;

struct LaunchChecks {
    completed: bool,
    review_required: bool,
}

fn check_launch() -> Result<LaunchChecks, String> {
    let settings = read_launch_settings()?;
    let completed = settings.get("onboardingCompleted")
        .and_then(serde_json::Value::as_bool).unwrap_or(false);
    let review_required = config_manager::check_startup_defaults()
        .map(|report| report.needs_review()).unwrap_or(true);
    Ok(LaunchChecks { completed, review_required })
}

#[tauri::command]
fn start_runtime(app: AppHandle, gate: State<RuntimeGate>) -> Result<(), String> {
    let (lock, wake) = gate.inner().as_ref();
    let mut started = lock.lock().map_err(|e| e.to_string())?;
    if !*started {
        let state = app.state::<StartupState>();
        let mut status = state.lock().map_err(|e| e.to_string())?;
        status.ready = false;
        status.stage = "Initializing application\u{2026}".into();
        status.configuration_review_required = Some(false);
        *started = true;
        wake.notify_one();
    }
    Ok(())
}

#[tauri::command]
fn get_startup_status(state: State<StartupState>) -> Result<StartupStatus, String> {
    state.lock().map(|status| status.clone()).map_err(|error| error.to_string())
}

fn set_startup_stage(app: &AppHandle, stage: &str) {
    if let Ok(mut status) = app.state::<StartupState>().lock() {
        status.stage = stage.to_owned();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    updates::prepare_portable_startup();

    let context = tauri::generate_context!();
    #[cfg(windows)]
    let context = {
        let mut context = context;
        webview_data::prepare(context.config_mut())
            .expect("Failed to relocate WebView2 data; close other Auto MIDI Player instances and retry");
        context
    };

    let (checks_tx, checks_rx) = std::sync::mpsc::sync_channel(1);
    let main_maximized = AtomicBool::new(false);
    let app = tauri::Builder::default()
        .manage(deep_link::DeepLinkState::default())
        .manage(eyedropper::Picker::default())
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // The first plugin runs before startup services or a second webview.
            if let Err(error) = tray::show(app) {
                log::warn!("Unable to restore the existing application window: {error}");
            }
            deep_link::handle_args(app, &args);
        }))
        .setup(move |app| {
            // Local logging is available even before setup; diagnostics wait.
            let _ = logging::init_logger(logging::ALL_STEPS_VERBOSITY, cfg!(debug_assertions));
            logging::log_startup(
                "Auto MIDI Player",
                env!("CARGO_PKG_VERSION"),
                Some("run"),
                Some(file!()),
                Some(line!()),
            );

            #[cfg(target_os = "macos")]
            {
                amp_core::input::initialize_keyboard_layout();
                amp_core::input::simulator::use_in_app_accessibility_dialog();
            }

            // Register dialog plugin
            app.handle().plugin(tauri_plugin_dialog::init())?;

            // The native shortcut manager requires X11 on Linux. Its failure
            // must not prevent audio or portal-based playback from starting.
            #[cfg(windows)]
            app.handle().plugin(tauri_plugin_global_shortcut::Builder::new().build())?;
            #[cfg(not(windows))]
            if !midi_input::is_wayland() {
                if let Err(error) = app.handle().plugin(tauri_plugin_global_shortcut::Builder::new().build()) {
                    log::warn!("Unable to initialize global shortcuts: {error}");
                }
            }
            #[cfg(target_os = "linux")]
            if midi_input::is_wayland() {
                if let Err(error) = hotkeys_wayland::install(app.handle()) {
                    log::warn!("Unable to initialize Wayland global shortcuts: {error}");
                }
            }
            app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
            app.manage(updates::UpdateState::default());

            // Allow cached Discovery images via the Tauri asset protocol (also needed in portable mode).
            let discover_cache = amp_core::paths::app_data_dir().join("cache/discover");
            let _ = std::fs::create_dir_all(&discover_cache);
            let _ = app.asset_protocol_scope().allow_directory(&discover_cache, true);

            // Native thumbnail controls are optional when the shell supports them.
            #[cfg(windows)]
            if let Err(error) = taskbar::install(app.handle()) {
                log::warn!("Unable to initialize taskbar controls: {error}");
            }

            #[cfg(windows)]
            if let Err(error) = file_drop::install(app.handle()) {
                log::warn!("Unable to initialize Windows file drop handler: {error}");
            }

            // Tray failure must leave normal minimize/close behavior available.
            if let Err(error) = tray::install(app.handle()) {
                log::warn!("Unable to initialize system tray: {error}");
            }

            deep_link::register_current_executable_in_background();
            let startup_args: Vec<String> = std::env::args().collect();
            deep_link::handle_args(app.handle(), &startup_args);

            // Return from setup immediately so the webview can display the splash.
            // App commands are gated by get_startup_status until AppState is managed.
            let startup = Arc::new(Mutex::new(StartupStatus {
                stage: "Initializing application\u{2026}".into(),
                ready: false,
                error: None,
                update_resume: updates::load_resume(env!("CARGO_PKG_VERSION")),
                configuration_review_required: None,
            }));
            app.manage(startup.clone());
            let runtime_gate: RuntimeGate = Arc::new((Mutex::new(false), Condvar::new()));
            app.manage(runtime_gate.clone());
            let app = app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // Only this worker waits. The window can paint while the checks finish.
                    let LaunchChecks { completed, review_required } = checks_rx.recv()
                        .map_err(|_| "The launch checks stopped unexpectedly.")??;
                    startup.lock().unwrap().configuration_review_required = Some(review_required);
                    let (lock, wake) = &*runtime_gate;
                    let mut started = lock.lock().unwrap();
                    let deferred = !completed || review_required;
                    if deferred {
                        {
                            let mut status = startup.lock().unwrap();
                            status.ready = true; // Preferences and window commands are available.
                            status.stage = if review_required { "Waiting for configuration review\u{2026}" }
                                else { "Waiting for setup\u{2026}" }.into();
                        }
                        while !*started {
                            started = wake.wait(started).unwrap();
                        }
                    } else {
                        *started = true;
                    }
                    drop(started);
                    telemetry::register_panic_hook();

                    // Initialize Audio Device and load default SoundFont
                    set_startup_stage(&app, "Initializing audio\u{2026}");
                    let default_sf_path = find_preset_soundfont(&app, "default");

                    let (synth_tx, synth_rx) = std::sync::mpsc::channel();
                    std::thread::Builder::new()
                        .name("audio-device-thread".into())
                        .spawn(move || {
                            let device = AudioDevice::with_default_soundfont(default_sf_path);
                            if let Ok(dev) = device {
                                let synth = dev.synth();
                                let _ = synth_tx.send((Some(synth), None));
                                loop {
                                    std::thread::sleep(std::time::Duration::from_secs(3600));
                                }
                            } else {
                                let _ = synth_tx.send((None, device.err().map(|error| error.to_string())));
                            }
                        })
                        .ok();

                    let (audio_synth, audio_initialization_error) = synth_rx.recv().unwrap_or_else(|error| (None, Some(error.to_string())));

                    set_startup_stage(&app, "Initializing player\u{2026}");
                    let playback_telemetry = Arc::new(Mutex::new(
                        telemetry::PlaybackTelemetryTracker::new(defaults::value("/ui/playback/isListenMode")),
                    ));
                    let playback_telemetry_cb = Arc::clone(&playback_telemetry);
                    // Initialize amp-core playback engine
                    let app_handle = app.clone();
                    let engine = Arc::new(PlaybackEngine::new(
                        None,
                        NoteKeyMapping::new(KeyboardLayout::Diatonic21),
                        true, // Key simulation enabled
                        audio_synth.clone(),
                        move |event| match event {
                            #[cfg(target_os = "macos")]
                            PlayerEvent::AccessibilityRequired => {
                                let _ = app_handle.emit("playback:accessibility_required", ());
                            }
                            PlayerEvent::TimeUpdate { time_us, seek_id } => {
                                let _ = app_handle.emit("playback:time", serde_json::json!({
                                    "timeMs": time_us as f64 / 1000.0,
                                    "seekId": seek_id
                                }));
                            }
                            PlayerEvent::PedalsChanged(state) => {
                                let _ = app_handle.emit("playback:pedals", state);
                            }
                            PlayerEvent::Arrangement(state) => {
                                let _ = app_handle.emit("playback:arrangement", state);
                            }
                            PlayerEvent::ChordWheelChanged(state) => {
                                let _ = app_handle.emit("playback:chord_wheel", state);
                            }
                            PlayerEvent::KeyPageChanged(state) => {
                                let _ = app_handle.emit("playback:key_page", state);
                            }
                            PlayerEvent::ActiveNotes(notes) => {
                                let _ = app_handle.emit("playback:notes", notes);
                            }
                            PlayerEvent::ActiveTrackNotes(notes) => {
                                let _ = app_handle.emit("playback:track_notes", notes);
                            }
                            PlayerEvent::StateChanged(status) => {
                                if let Some(service) = app_handle.try_state::<converter::Converter>() {
                                    let playing = status == PlaybackStatus::Playing && app_handle.try_state::<AppState>()
                                        .is_some_and(|s| !s.engine.midi_snapshot().listen_mode);
                                    service.observe_song(playing);
                                }
                                match status {
                                    PlaybackStatus::Playing => {
                                        let metric_event = playback_telemetry_cb
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .on_playing();
                                        if let Some(ev) = metric_event {
                                            telemetry::track_playback_started(&ev);
                                        }
                                    }
                                    PlaybackStatus::Paused => {
                                        playback_telemetry_cb
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .on_paused();
                                    }
                                    PlaybackStatus::Stopped => {
                                        playback_telemetry_cb
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .on_stopped();
                                    }
                                }
                                let status_str = match status {
                                    PlaybackStatus::Playing => "Playing",
                                    PlaybackStatus::Paused => "Paused",
                                    PlaybackStatus::Stopped => "Stopped",
                                };
                                let _ = app_handle.emit("playback:state_changed", status_str);
                            }
                            PlayerEvent::Finished => {
                                playback_telemetry_cb
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .on_finished();
                                let _ = app_handle.emit("playback:finished", ());
                            }
                            _ => {}
                        },
                    ));

                    // Register default global hotkeys matching the original WPF app (Ctrl+Alt bindings):
                    let default_bindings = default_hotkey_bindings();
                    // Wayland authorization waits for the renderer to apply
                    // saved bindings after startup; no permission prompt here.
                    if !midi_input::is_wayland() {
                        let _ = apply_hotkeys_config(&app, &engine, completed && defaults::value("/hotkeysEnabled"), &default_bindings);
                    }

                    set_startup_stage(&app, "Loading library database\u{2026}");
                    // Initialize SQLite library database at %LocalAppData%\Jed556\AutoMIDIPlayer\AutoMidiPlayer.db
                    let db = Arc::new(LibraryDatabase::new_with_migration_callback(None, || {
                        set_startup_stage(&app, "Migrating library database\u{2026}");
                    }).expect("Failed to initialize library database"));
                    set_startup_stage(&app, "Loading game configurations\u{2026}");
                    let config_manager = Arc::new(Mutex::new(ConfigManager::prepare_for_startup(
                        config_manager::get_appdata_dir(), deferred,
                    )));
                    let process_monitor = Arc::new(Mutex::new(ProcessMonitor::new(Vec::new())));

                    // Watch before reading the layouts so we catch edits during
                    // startup without an unconditional second scan.
                    let config_root = config_manager.lock().unwrap().watch_root().to_path_buf();
                    let config_sources = Arc::new(Mutex::new(Vec::new()));
                    let config_watcher = {
                        let cm = Arc::clone(&config_manager);
                        let pm = Arc::clone(&process_monitor);
                        let handle = app.clone();
                        let removal_cm = Arc::clone(&config_manager);
                        let removal_pm = Arc::clone(&process_monitor);
                        let removal_app = app.clone();
                        let removal_engine = Arc::clone(&engine);
                        let removal_sources = Arc::clone(&config_sources);
                        let change_engine = Arc::clone(&engine);
                        let change_sources = Arc::clone(&config_sources);
                        DirectoryWatcher::watch_configs_with_removals(&config_root, move || {
                            if stop_for_deleted_config(&removal_engine, &removal_sources) {
                                if let Err(error) = reload_configs(&removal_app, &removal_cm, &removal_pm) {
                                    log::warn!("Config deletion reload failed: {error}");
                                }
                            }
                        }, move || {
                            stop_for_deleted_config(&change_engine, &change_sources);
                            if let Err(error) = reload_configs(&handle, &cm, &pm) {
                                log::warn!("Config reload failed: {error}");
                            }
                        })
                    };
                    config_manager.lock().unwrap().reload();
                    set_startup_stage(&app, "Migrating application preferences\u{2026}");
                    let preferences = {
                        let cm = config_manager.lock().unwrap();
                        Arc::new(profile::open(&amp_core::paths::app_data_dir(), &db, &cm.games, &cm.layouts)?)
                    };
                    discovery::seed_default_sources(&preferences)
                        .expect("Failed to seed default MIDI sources");
                    let settings = preferences.get().expect("Failed to read settings.json");
                    engine.set_note_logging(played_note_logging_enabled(&settings));
                    // First-run setup must not send diagnostics or opt-out refresh pings.
                    if settings.get("onboardingCompleted").and_then(serde_json::Value::as_bool).unwrap_or_else(|| defaults::value("/onboardingCompleted")) {
                        telemetry::init(settings.get("telemetryOptIn")
                            .and_then(serde_json::Value::as_bool).unwrap_or_else(|| defaults::value("/telemetryOptIn")));
                    }
                    engine.set_hold_delay_ms(settings.get("keyPressDelayMs")
                        .and_then(serde_json::Value::as_u64).unwrap_or_else(|| defaults::value("/keyPressDelayMs")).min(1000));
                    engine.set_game_preview_follow_note_timing(settings.get("gamePreviewFollowNoteTiming")
                        .and_then(serde_json::Value::as_bool).unwrap_or_else(|| defaults::value("/gamePreviewFollowNoteTiming")));
                    engine.set_volume_normalization(settings.get("volumeNormalization")
                        .and_then(serde_json::Value::as_bool).unwrap_or_else(|| defaults::value("/volumeNormalization")));
                    engine.set_overlap_behavior(settings.get("overlapBehavior")
                        .and_then(|value| serde_json::from_value(value.clone()).ok()).unwrap_or_default());
                    engine.set_repress_gap_ms(settings.get("repressGapMs")
                        .and_then(serde_json::Value::as_u64).unwrap_or_else(|| defaults::value("/repressGapMs")));
                    engine.set_pedals_enabled(settings.get("ui")
                        .and_then(|ui| ui.get("pedalsEnabled"))
                        .and_then(serde_json::Value::as_bool).unwrap_or_else(|| defaults::value("/ui/pedalsEnabled")));

                    // Legacy song controls become independent profiles for all existing
                    // instruments. Do not finalize an incomplete config scan; retry on launch.
                    {
                        let cm = config_manager.lock().unwrap();
                        if cm.issues.is_empty() {
                            let contexts = cm.games.iter().flat_map(|game| game.instruments.iter().map(|instrument| SongSettingsContext {
                                game_id: game.config.id.clone(), instrument_id: instrument.id.clone(),
                            })).collect::<Vec<_>>();
                            let count = db.migrate_legacy_song_settings(&contexts, || {
                                set_startup_stage(&app, "Migrating instrument song settings\u{2026}");
                            }).expect("Failed to migrate instrument song settings");
                            log::info!("Migrated {count} instrument song settings");
                        } else {
                            log::warn!("Instrument song settings migration deferred until game configurations load successfully");
                        }
                    }

                    set_startup_stage(&app, "Initializing game monitor\u{2026}");
                    {
                        // Match reload_configs' lock order so a late startup
                        // assignment cannot overwrite a newer watcher update.
                        let cm = config_manager.lock().unwrap();
                        let mut pm = process_monitor.lock().unwrap();
                        pm.set_targets(cm.games.iter().map(GameProcessTarget::from).collect());
                        pm.set_locations(&settings);
                    }
                    let pm_clone = Arc::clone(&process_monitor);
                    let app_pm = app.clone();

                    std::thread::Builder::new()
                        .name("process-monitor-thread".into())
                        .spawn(move || {
                            let mut previous = None;
                            loop {
                                let statuses = {
                                    if let Ok(mut pm) = pm_clone.lock() {
                                        pm.check_statuses()
                                    } else {
                                        Vec::new()
                                    }
                                };
                                if previous.as_ref() != Some(&statuses) {
                                    let _ = app_pm.emit("games:status_updated", &statuses);
                                    previous = Some(statuses);
                                }
                                std::thread::sleep(std::time::Duration::from_millis(1000));
                            }
                        })
                        .ok();

                    let config_watcher = match config_watcher {
                        Ok(watcher) => Some(watcher),
                        Err(error) => {
                            log::warn!("Config watcher failed: {error}");
                            config_manager.lock().unwrap().issues.push(amp_core::input::config_scan::ConfigIssue {
                                path: config_root.to_string_lossy().into_owned(),
                                message: format!("Live config updates unavailable: {error}"),
                            });
                            None
                        }
                    };

                    // Maintenance runs independently of the Settings view and reads current policy.
                    let storage_settings = Arc::clone(&preferences);
                    std::thread::Builder::new().name("storage-maintenance".into()).spawn(move || loop {
                        match storage_settings.get().map_err(|e| e.to_string())
                            .and_then(|settings| storage::maintain(&settings)) {
                            Ok(()) => {},
                            Err(error) => log::warn!("Storage maintenance failed: {error}"),
                        }
                        std::thread::sleep(std::time::Duration::from_secs(60));
                    }).ok();

                    // Manage AppState in Tauri
                    let converter = converter::Converter::new(amp_core::paths::app_data_dir());
                    converter.configure(&settings);
                    app.manage(converter);
                    let midi_input = Arc::new(midi_input::MidiInputService::new(app.clone(), Arc::clone(&engine),
                        Arc::clone(&preferences), Arc::clone(&process_monitor)));
                    app.manage(AppState {
                        play_request_epoch: Arc::new(AtomicU64::new(0)),
                        midi_input,
                        engine,
                        current_song: Arc::new(Mutex::new(None)),
                        audio_synth: Arc::new(Mutex::new(audio_synth)),
                        audio_initialization_error,
                        db,
                        settings: Arc::clone(&preferences),
                        watcher: Arc::new(Mutex::new(None)),
                        watcher_epoch: Arc::new(AtomicU64::new(0)),
                        library_updates: Arc::new(Mutex::new(())),
                        process_monitor,
                        config_manager,
                        config_watcher: Mutex::new(config_watcher),
                        soundfont_watchers: Mutex::new(watch_soundfonts(&app, &preferences)),
                        artwork_watchers: Arc::new(Mutex::new(Vec::new())),
                        discovery_index: Arc::new(Mutex::new(discovery::matching::Index::default())),
                        config_sources,
                        song_defaults: Arc::new(RwLock::new(SongDefaults::default())),
                        playback_telemetry,
                    });
                    tray::refresh(&app, &settings);
                    Ok::<(), String>(())
                }));
                if let Ok(mut status) = startup.lock() {
                    match result {
                        Ok(Ok(())) => {
                            status.ready = true;
                            status.stage = "Loading interface\u{2026}".into();
                        }
                        Ok(Err(error)) => {
                            status.error = Some(format!("Could not load app data. {error}"));
                        }
                        Err(_) => {
                            status.error = Some("Unable to initialize the application. Please restart.".into());
                        }
                    }
                }
            });

            Ok(())
        })
        .on_window_event(move |window, event| {
            // A drag can deliver hundreds of sizes. Only a maximize or restore
            // changes the title bar, so keep ordinary resizes out of frontend IPC.
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Resized(_)) {
                if let Ok(maximized) = window.is_maximized() {
                    if main_maximized.swap(maximized, Ordering::Relaxed) != maximized {
                        let _ = window.emit("window:maximized", maximized);
                    }
                }
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                eyedropper::window_destroyed(window);
            }
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                discovery::cloudflare::close_sessions(window.app_handle());
            }
            if let Some(state) = window.app_handle().try_state::<AppState>() {
                match event {
                    tauri::WindowEvent::Focused(focused) => {
                        state.midi_input.window_focus(window.label(), *focused);
                        if *focused {
                            state.engine.midi_gate(false);
                            if state.midi_input.has_keyboard_session() && !state.engine.midi_snapshot().listen_mode {
                                state.engine.pause();
                            }
                        }
                    }
                    tauri::WindowEvent::Destroyed => state.midi_input.window_focus(window.label(), false),
                    _ => {}
                }
            }
            if window.label() == "main" && matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                let _ = window.emit("converter:dismiss", ());
            }
            tray::on_window_event(window, event);
        })
        .invoke_handler(tauri::generate_handler![
            #[cfg(target_os = "macos")]
            desktop_open::macos_accessibility_granted,
            #[cfg(target_os = "macos")]
            desktop_open::open_macos_accessibility_settings,
            #[cfg(target_os = "macos")]
            desktop_open::macos_screen_recording_granted,
            #[cfg(target_os = "macos")]
            desktop_open::request_macos_screen_recording,
            #[cfg(target_os = "macos")]
            desktop_open::open_macos_screen_recording_settings,
            system_info::get_system_snapshot,
            eyedropper::pick_screen_color,
            eyedropper::eyedropper_prepare,
            #[cfg(any(windows, target_os = "linux"))]
            eyedropper::eyedropper_pixel,
            eyedropper::eyedropper_dismissing,
            eyedropper::eyedropper_frame,
            eyedropper::eyedropper_ready,
            eyedropper::eyedropper_enter,
            eyedropper::eyedropper_finish,
            media_controls::sync_media_controls,
            midi_input::get_midi_input_state,
            midi_input::refresh_midi_inputs,
            midi_input::select_midi_input,
            midi_input::start_midi_input,
            midi_input::stop_midi_input,
            get_startup_status,
            start_runtime,
            updates::prepare_update,
            updates::download_update,
            updates::install_update,
            updates::complete_update,
            minimize_window,
            maximize_window,
            close_window,
            tray::complete_window_close,
            is_maximized,
            set_window_background,
            set_window_title,
            load_midi_file,
            read_midi_file,
            play_song,
            pause_song,
            stop_song,
            seek_song,
            set_playback_speed,
            set_key_offset,
            set_transpose_mode,
            set_track_muted,
            set_ui_fps,
            set_hold_delay,
            set_note_timing,
            set_note_processing,
            panic_stop,
            update_global_hotkeys,
            get_hotkey_bindings,
            // Phase 10 key modulation & detection commands
            set_key_markers,
            set_key_markers_enabled,
            detect_key_signatures,
            // Phase 4 audio commands
            set_listen_mode,
            set_master_volume,
            set_track_volume,
            set_synth_mode,
            list_soundfonts,
            list_preset_soundfonts,
            add_soundfont,
            load_soundfont,
            delete_soundfont,
            load_custom_soundfont,
            load_preset_soundfont,
            configure_soundfont_stack,
            reset_soundfont,
            // Phase 5 library commands
            get_library_songs,
            get_library_snapshot,
            get_song_settings,
            scan_library_folder,
            discovery::discovery_sources,
            discovery::discovery_directory,
            discovery::discovery_resolve_source,
            discovery::discovery_check_connection,
            discovery::health::discovery_health,
            discovery::auth::discovery_account,
            discovery::auth::discovery_browser_sign_in,
            discovery::auth::discovery_save_cookie,
            discovery::auth::discovery_cancel_sign_in,
            discovery::auth::discovery_forget_account,
            discovery::discovery_catalog,
            discovery::discovery_media,
            discovery::discovery_image,
            discovery::discovery_downloads,
            discovery::discovery_tracks,
            discovery::discovery_preview,
            discovery::discovery_preview_read,
            discovery::discovery_preview_seek,
            discovery::discovery_preview_close,
            deep_link::take_pending_deep_links,
            import_midi_files,
            update_song_defaults,
            get_app_settings,
            check_legacy_data,
            migrate_legacy_data,
            get_data_directory,
            converter::converter_snapshot,
            converter::converter_addon,
            converter::converter_local_models,
            converter::converter_verify_local,
            converter::converter_refresh,
            converter::converter_import,
            converter::converter_waveform,
            converter::converter_result,
            converter::converter_review,
            converter::converter_combine,
            converter::converter_rename_version,
            converter::converter_remove_version,
            converter::save::converter_save,
            converter::converter_discard,
            converter::converter_hardware,
            converter::converter_visibility,
            converter::converter_prepare,
            converter::converter_upload_offer,
            converter::converter_remote,
            converter::converter_execute,
            converter::converter_progress,
            converter::stream::converter_notes,
            converter::converter_control,
            converter::converter_hold,
            converter::converter_locate,
            converter::converter_cancel,
            converter::converter_preview,
            converter::converter_midi_peaks,
            converter::converter_release_score,
            converter::open_models_folder,
            get_storage_usage,
            clear_discover_cache,
            webview_cache::clear_webview_cache,
            update_app_settings,
            reset_app_settings,
            clear_app_data,
            save_song_settings,
            save_song_metadata,
            save_song_details,
            analyze_song_file,
            reveal_song_file,
            delete_song,
            exclude_library_songs,
            get_library_file_issues,
            resolve_library_file_issue,
            get_playlists,
            create_playlist,
            update_playlist,
            delete_playlist,
            add_to_playlist,
            remove_from_playlist,
            get_playlist_songs,
            reorder_library,
            reorder_playlist,
            get_albums,
            watch_library_folder,
            // Phase 6 queue commands
            get_queue_songs,
            set_queue,
            add_to_queue,
            remove_from_queue,
            clear_queue,
            reorder_queue,
            // Phase 8 game commands
            get_game_statuses,
            set_game_targets,
            focus_game,
            get_chord_wheel_state,
            get_key_page_state,
            get_guitar_mode,
            sync_guitar_mode,
            set_chord_wheel_page,
            set_key_page,
            set_guitar_mode,
            sync_guitar_timbre,
            set_guitar_timbre_mode,
            tap_note_preview,
            set_game_instrument_mapping,
            // Phase 9 modular config commands
            get_games,
            get_game_configs,
            get_default_config_updates,
            resolve_default_config_updates,
            get_keyboard_layouts,
            get_layout_pedal_defaults,
            save_layout_pedal_bindings,
            reload_game_configs,
            reset_game_configs,
            open_games_folder,
            open_layouts_folder,
            // App utility & update commands
            get_app_version,
            open_url,
            open_folder_in_explorer,
            fetch_github_releases,
            // Logging & diagnostics commands
            log_step,
            log_page_visit,
            log_message,
            clear_app_logs,
            open_logs_folder,
            read_log_tail,
            set_crash_log_verbosity,
            set_debug_mode,
            // Telemetry & sentry commands
            set_telemetry_enabled,
            send_sentry_test,
            capture_telemetry_exception,
            capture_telemetry_message,
        ])
        .build(context)
        .expect("error while building tauri application");

    // build() has acquired the single-instance lock. Start the file checks now
    // so they overlap WebView creation, before setup starts the gated runtime.
    tauri::async_runtime::spawn_blocking(move || {
        let _ = checks_tx.send(check_launch());
    });
    app.run(|app, event| {
        #[cfg(target_os = "macos")]
        if matches!(event, tauri::RunEvent::Reopen { .. }) {
            if let Err(error) = tray::show(app) {
                log::warn!("Unable to restore the application from the Dock: {error}");
            }
        }
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = &event {
            if let Err(error) = tray::show(app) {
                log::warn!("Unable to restore the application for a deep link: {error}");
            }
            deep_link::enqueue_urls(app, urls.iter().map(|u| u.as_str()));
        }
        if matches!(event, tauri::RunEvent::Exit) {
            if let Some(converter) = app.try_state::<converter::Converter>() {
                if let Err(error) = converter.save_elapsed_on_exit() {
                    log::warn!("Cannot save transcription time on exit: {error}");
                }
            }
            #[cfg(target_os = "linux")]
            hotkeys_wayland::shutdown(app);
            if let Some(state) = app.try_state::<AppState>() {
                cancel_pending_playback(&state);
                state.midi_input.shutdown();
                state.engine.panic();
                let _ = state.engine.flush();
            }
            media_controls::shutdown();
        }
    });
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
