use crate::logging::{self, LogChannel};
use amp_core::settings::write_json_atomic;
use chrono::{DateTime, Utc};
use sentry::protocol::{Event, Log, LogAttribute, LogLevel, Map};
use sentry::{BeforeCallback, ClientInitGuard, ClientOptions, Hub, Level, Scope, User};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

pub const SENTRY_DSN: &str =
    "https://b023bd031b673f35306771bae355120d@o4511550890967040.ingest.us.sentry.io/4511550899355648";

const SENTRY_TEST_COOLDOWN_SECS: u64 = 600; // 10 minutes
pub const OPT_OUT_REFRESH_INTERVAL_DAYS: i64 = 30; // 30 days (1 month)

const CONFIG: &str = "telemetry.json";
const UPGRADE: &str = ".amp-telemetry-upgrade.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PersistentTelemetryConfig {
    #[serde(alias = "last_opted_out_date")]
    pub last_opted_out_date: Option<DateTime<Utc>>,
    #[serde(alias = "has_shown_first_launch")]
    pub has_shown_first_launch: bool,
    #[serde(alias = "anonymous_id", default, skip_serializing_if = "Option::is_none")]
    pub anonymous_id: Option<String>,
    // Keep opt-out counts independent of opted-in diagnostics and playback.
    #[serde(alias = "opt_out_id", default, skip_serializing_if = "Option::is_none")]
    pub opt_out_id: Option<sentry::types::Uuid>,
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for PersistentTelemetryConfig {
    fn default() -> Self {
        Self {
            last_opted_out_date: None,
            has_shown_first_launch: true,
            anonymous_id: None,
            opt_out_id: None,
            extra: Default::default(),
        }
    }
}

pub fn get_telemetry_config_path() -> PathBuf {
    logging::get_appdata_dir().join(CONFIG)
}

fn read_document(path: &Path) -> Result<Option<serde_json::Value>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
        Ok(meta) if !meta.is_file() => return Err(format!("Expected a file at {}", path.display())),
        Ok(_) => {}
    }
    let bytes = fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map(Some)
        .map_err(|e| format!("Cannot parse {}: {e}", path.display()))
}

fn converted_config(original: &serde_json::Value) -> Result<serde_json::Value, String> {
    let config: PersistentTelemetryConfig = serde_json::from_value(original.clone())
        .map_err(|e| format!("Invalid {CONFIG}: {e}"))?;
    serde_json::to_value(config).map_err(|e| e.to_string())
}

/// Run before initializing the client or checking whether an opt-out report is due.
/// Existing IDs may go months without triggering a normal save.
pub(crate) fn migrate_config(root: &Path) -> Result<(), String> {
    let path = root.join(CONFIG);
    let recovery = root.join(UPGRADE);
    let current = read_document(&path)?;
    let pending = read_document(&recovery)?;
    let Some(original) = pending.as_ref().or(current.as_ref()) else { return Ok(()) };
    let expected = converted_config(original)?;
    if pending.is_none() && original == &expected {
        return Ok(());
    }
    if current.as_ref().is_some_and(|current| current != original && current != &expected) {
        return Err(format!("{CONFIG} changed during an interrupted upgrade. Both versions were kept."));
    }
    if pending.is_none() {
        write_json_atomic(&recovery, original)?;
        if read_document(&recovery)?.as_ref() != Some(original) {
            return Err(format!("Failed to verify the {CONFIG} recovery copy"));
        }
    }
    if current.as_ref() != Some(&expected) {
        write_json_atomic(&path, &expected)?;
    }
    if read_document(&path)? != Some(expected) {
        return Err(format!("Failed to verify {CONFIG}"));
    }
    Ok(())
}

pub(crate) fn finish_config_migration(root: &Path) -> Result<(), String> {
    let recovery = root.join(UPGRADE);
    if let Some(original) = read_document(&recovery)? {
        if read_document(&root.join(CONFIG))? != Some(converted_config(&original)?) {
            return Err(format!("Cannot discard the unverified {CONFIG} recovery copy"));
        }
        fs::remove_file(recovery).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn load_telemetry_config() -> PersistentTelemetryConfig {
    let path = get_telemetry_config_path();
    if let Ok(contents) = fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<PersistentTelemetryConfig>(&contents) {
            return cfg;
        }
    }
    PersistentTelemetryConfig::default()
}

pub fn save_telemetry_config(cfg: &PersistentTelemetryConfig) {
    if let Err(error) = write_json_atomic(&get_telemetry_config_path(), cfg) {
        log::warn!("Could not save {CONFIG}: {error}");
    }
}

fn ensure_anonymous_id_with(
    load_config: impl FnOnce() -> PersistentTelemetryConfig,
    save_config: impl FnOnce(&PersistentTelemetryConfig),
) -> String {
    let mut config = load_config();
    if let Some(existing) = config
        .anonymous_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        return existing.to_string();
    }

    let generated = sentry::types::random_uuid().to_string();
    config.anonymous_id = Some(generated.clone());
    save_config(&config);
    generated
}

fn get_or_create_anonymous_id() -> String {
    ensure_anonymous_id_with(load_telemetry_config, save_telemetry_config)
}

/// Own the hub explicitly: startup and IPC commands run on different threads.
/// A thread-local hub can be empty, or still reference a client closed by opt-out.
struct TelemetryClient {
    hub: Arc<Hub>,
    guard: ClientInitGuard,
    anonymous_user_id: Option<String>,
}

impl TelemetryClient {
    fn new(options: ClientOptions, anonymous_user_id: Option<String>) -> Self {
        // Populate the scope before `sentry::init` so auto-started Release Health sessions capture `distinct_id`.
        let mut scope = Scope::default();
        if let Some(user_id) = anonymous_user_id.clone() {
            scope.set_user(Some(User {
                id: Some(user_id),
                ..Default::default()
            }));
        }
        let hub = Arc::new(Hub::new(None, Arc::new(scope)));
        let guard = Hub::run(hub.clone(), || sentry::init(options));
        Self {
            hub,
            guard,
            anonymous_user_id,
        }
    }

    fn capture_message(&self, message: &str, level: Level) -> sentry::types::Uuid {
        // Give each operation its own scope while sharing the live client/session.
        Hub::new_from_top(&self.hub).capture_message(&crate::log_privacy::redact_paths(message), level)
    }

    fn capture_log(&self, log: Log) {
        Hub::new_from_top(&self.hub).capture_log(log);
    }

    fn track_app_started(&self) {
        self.capture_log(build_info_log(
            "App started",
            "app.started",
            vec![
                ("opted", "in".into()),
                ("distribution", logging::get_distribution_type().into()),
            ],
        ));
    }

    fn track_playback_started(&self, event: &PlaybackMetricEvent) {
        let mut attrs: Vec<(&str, LogAttribute)> = vec![
            ("game", event.game.clone().into()),
            ("instrument", event.instrument.clone().into()),
            ("instrument.id", event.instrument.clone().into()),
            ("instrument.name", crate::config_manager::telemetry_instrument_name(
                &event.game, &event.instrument,
            ).into()),
            ("mode", event.mode.into()),
            ("opted", "in".into()),
            ("distribution", logging::get_distribution_type().into()),
        ];
        for (key, value) in [("song.name", &event.song_name), ("song.artist", &event.song_artist)] {
            if let Some(value) = value {
                attrs.push((key, value.clone().into()));
            }
        }
        if let Some(user_id) = &self.anonymous_user_id {
            if let Some(song_key) = event.song_key.as_deref().filter(|s| !s.is_empty()) {
                attrs.push(("song.id", salted_song_id(user_id, song_key).into()));
            }
        }
        self.capture_log(build_info_log(
            "Playback started",
            "playback.started",
            attrs,
        ));
    }
}

fn build_info_log(body: &str, event_name: &str, extra_attrs: Vec<(&str, LogAttribute)>) -> Log {
    let mut attributes = Map::new();
    attributes.insert("event.name".to_string(), event_name.into());
    for (key, value) in extra_attrs {
        attributes.insert(key.to_string(), value);
    }
    Log {
        level: LogLevel::Info,
        body: body.to_owned(),
        trace_id: None,
        timestamp: SystemTime::now(),
        severity_number: None,
        attributes,
    }
}

fn opted_in_before_send_log() -> BeforeCallback<Log> {
    Arc::new(|mut log: Log| {
        log.attributes.remove("server.address");
        log.attributes
            .entry("os.name".to_string())
            .or_insert_with(|| std::env::consts::OS.into());
        log.attributes
            .entry("os.arch".to_string())
            .or_insert_with(|| std::env::consts::ARCH.into());
        Some(log)
    })
}

// Reject path-like and multiline library labels before logging.
fn playback_label(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.contains('\\') || value.starts_with('/')
        || value.contains(":/") || value.chars().any(char::is_control)
    {
        return None;
    }
    Some(value.chars().take(200).collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackMetricEvent {
    pub game: String,
    pub instrument: String,
    pub mode: &'static str,
    pub song_key: Option<String>,
    pub song_name: Option<String>,
    pub song_artist: Option<String>,
}

#[derive(Default)]
pub struct PlaybackTelemetryTracker {
    active_game: Option<String>,
    active_instrument: Option<String>,
    listen_mode: bool,
    current_song_key: Option<String>,
    song_name: Option<String>,
    song_artist: Option<String>,
    is_playing: bool,
    recorded_in_run: std::collections::HashSet<(String, String, &'static str)>,
}

impl PlaybackTelemetryTracker {
    pub fn new(initial_listen_mode: bool) -> Self {
        Self {
            listen_mode: initial_listen_mode,
            ..Default::default()
        }
    }

    pub fn set_target(
        &mut self,
        game: Option<String>,
        instrument: Option<String>,
    ) -> Option<PlaybackMetricEvent> {
        self.active_game = game;
        self.active_instrument = instrument;
        if self.is_playing {
            self.maybe_record()
        } else {
            None
        }
    }

    pub fn set_listen_mode(&mut self, enabled: bool) -> Option<PlaybackMetricEvent> {
        self.listen_mode = enabled;
        if self.is_playing {
            self.maybe_record()
        } else {
            None
        }
    }

    pub fn on_song_loaded(
        &mut self,
        song_key: String,
        title: &str,
        artist: &str,
    ) -> Option<PlaybackMetricEvent> {
        self.song_name = playback_label(title);
        self.song_artist = playback_label(artist);
        self.current_song_key = Some(song_key);
        self.recorded_in_run.clear();
        if self.is_playing {
            self.maybe_record()
        } else {
            None
        }
    }

    pub fn on_playing(&mut self) -> Option<PlaybackMetricEvent> {
        self.is_playing = true;
        self.maybe_record()
    }

    pub fn on_paused(&mut self) {
        self.is_playing = false;
    }

    pub fn on_stopped(&mut self) {
        self.is_playing = false;
        self.recorded_in_run.clear();
    }

    pub fn on_finished(&mut self) {
        self.is_playing = false;
        self.recorded_in_run.clear();
    }

    fn maybe_record(&mut self) -> Option<PlaybackMetricEvent> {
        let game = self
            .active_game
            .clone()
            .unwrap_or_else(|| "unknown".to_string());
        let instrument = self
            .active_instrument
            .clone()
            .unwrap_or_else(|| "unknown".to_string());
        let mode = if self.listen_mode { "listen" } else { "game" };
        if self
            .recorded_in_run
            .insert((game.clone(), instrument.clone(), mode))
        {
            Some(PlaybackMetricEvent {
                game,
                instrument,
                mode,
                song_key: self.current_song_key.clone(),
                song_name: self.song_name.clone(),
                song_artist: self.song_artist.clone(),
            })
        } else {
            None
        }
    }
}

fn salted_song_id(user_id: &str, song_key: &str) -> String {
    const OFFSET: u128 = 0x6c62272e07bb014262b821756295c58d;
    const PRIME: u128 = 0x0000000001000000000000000000013b;
    let mut hash = OFFSET;
    for &byte in user_id
        .as_bytes()
        .iter()
        .chain(std::iter::once(&0u8))
        .chain(song_key.as_bytes().iter())
    {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:032x}")
}

impl Drop for TelemetryClient {
    fn drop(&mut self) {
        self.hub.end_session();
        // The guard subsequently flushes and closes this client's transport.
    }
}

struct TelemetryState {
    client: Option<TelemetryClient>,
    last_test_sent_at: Option<Instant>,
}

static STATE: Mutex<TelemetryState> = Mutex::new(TelemetryState {
    client: None,
    last_test_sent_at: None,
});
static MONITOR_STARTED: AtomicBool = AtomicBool::new(false);

fn get_app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn get_release_tag() -> String {
    format!("auto-midi-player@{}", get_app_version())
}

fn get_environment() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "production"
    }
}

/// Checks whether an opt-out refresh is due (every 30 days)
pub fn is_opt_out_refresh_due(last_date: Option<DateTime<Utc>>) -> bool {
    match last_date {
        Some(date) => Utc::now().signed_duration_since(date).num_days() >= OPT_OUT_REFRESH_INTERVAL_DAYS,
        None => true,
    }
}

fn report_opt_out_if_due() -> bool {
    report_opt_out_with(false, load_telemetry_config, save_telemetry_config, report_opt_out)
}

fn report_opt_out_with(
    force: bool,
    load_config: impl FnOnce() -> PersistentTelemetryConfig,
    save_config: impl FnOnce(&PersistentTelemetryConfig),
    send_opt_out: impl FnOnce(sentry::types::Uuid),
) -> bool {
    let mut config = load_config();
    if !force && !is_opt_out_refresh_due(config.last_opted_out_date) {
        return false;
    }

    let id = *config.opt_out_id.get_or_insert_with(sentry::types::random_uuid);
    send_opt_out(id);
    config.last_opted_out_date = Some(Utc::now());
    save_config(&config);
    true
}

fn ensure_monthly_monitor_started() {
    if MONITOR_STARTED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    // Spawn background monitor to refresh opt-out status every 24 hours if the app runs continuously
    if std::thread::Builder::new()
        .name("telemetry-monthly-monitor".into())
        .spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(24 * 3600)); // check once a day
                let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
                let enabled = state.client.is_some();
                drop(state);

                if !enabled && report_opt_out_if_due() {
                    logging::log_step(
                        "TELEMETRY",
                        Some("Refreshed monthly opt-out status from background scheduler"),
                        None,
                        None,
                        None,
                    );
                }
            }
        })
        .is_err()
    {
        MONITOR_STARTED.store(false, Ordering::Release);
    }
}

/// Initializes the telemetry service with the user's opt-in preference.
/// If opted in: starts Sentry and records the `app.started` structured log.
/// If opted out: checks persisted 30-day refresh timer. If >= 30 days have elapsed
/// since the last report, sends a pseudonymous `telemetry.opted_out` log to refresh active counts.
pub fn init(telemetry_opt_in: bool) {
    if telemetry_opt_in {
        start_sentry();
        track_app_started();
    } else if report_opt_out_if_due() {
        logging::log_step(
            "TELEMETRY",
            Some("Refreshed monthly opt-out status (30-day interval)"),
            None,
            None,
            None,
        );
    } else {
        logging::log_step(
            "TELEMETRY",
            Some("Opt-out status is within active 30-day window; no refresh needed"),
            None,
            None,
            None,
        );
    }

    ensure_monthly_monitor_started();
}

fn disable_telemetry_with(
    state: &Mutex<TelemetryState>,
    load_config: impl FnOnce() -> PersistentTelemetryConfig,
    save_config: impl FnOnce(&PersistentTelemetryConfig),
    send_opt_out: impl FnOnce(sentry::types::Uuid),
) -> bool {
    let client = state.lock().unwrap_or_else(|e| e.into_inner()).client.take();
    let was_enabled = client.is_some();
    drop(client);

    report_opt_out_with(was_enabled, load_config, save_config, send_opt_out)
}

/// Enables or disables Sentry telemetry tracking dynamically.
/// When disabling, reports the pseudonymous opt-out event and records the timestamp.
pub fn set_telemetry_enabled(enabled: bool) {
    if enabled {
        let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if state.client.is_none() {
            drop(state);
            start_sentry();
            ensure_monthly_monitor_started();
            logging::log_step("TELEMETRY", Some("opted in"), None, None, None);
        }
    } else {
        if disable_telemetry_with(
            &STATE,
            load_telemetry_config,
            save_telemetry_config,
            report_opt_out,
        ) {
            logging::log_step("TELEMETRY", Some("opted out"), None, None, None);
        }
        ensure_monthly_monitor_started();
    }
}

/// Return to first-run setup without sending an opt-out refresh ping.
pub fn suspend_for_setup() {
    let client = STATE.lock().unwrap_or_else(|e| e.into_inner()).client.take();
    drop(client);
}

/// Starts Sentry SDK with full session stability tracking and diagnostic extras
fn start_sentry() {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if state.client.is_some() {
        return;
    }

    let release_str: Cow<'static, str> = Cow::Owned(get_release_tag());
    let environment_str: Cow<'static, str> = Cow::Borrowed(get_environment());

    let mut options = ClientOptions::default();
    options.dsn = SENTRY_DSN.parse().ok();
    options.release = Some(release_str);
    options.environment = Some(environment_str);
    options.auto_session_tracking = true;
    options.debug = cfg!(debug_assertions);
    options.send_default_pii = false;
    options.before_send = Some(Arc::new(|mut event: Event<'static>| {
        if event.level == Level::Error
            || event.level == Level::Fatal
            || !event.exception.is_empty()
        {
            let primary_log = logging::get_primary_log_path();
            if primary_log.exists() {
                let tail = logging::read_log_tail(&primary_log, 100);
                if !tail.is_empty() {
                    event.extra.insert("app.log".to_string(), tail.into());
                }
            }
        }
        Some(event)
    }));
    options.before_send_log = Some(opted_in_before_send_log());

    let anonymous_id = get_or_create_anonymous_id();
    let client = TelemetryClient::new(options, Some(anonymous_id));

    client.hub.configure_scope(|scope| {
        scope.set_tag("Opted", "in");
        scope.set_tag("distribution", logging::get_distribution_type());
    });

    state.client = Some(client);
}

fn build_opt_out_options() -> ClientOptions {
    let environment_str: Cow<'static, str> = Cow::Borrowed(get_environment());
    let mut options = ClientOptions::default();
    options.dsn = SENTRY_DSN.parse().ok();
    options.release = None;
    options.environment = Some(environment_str);
    options.server_name = None;
    options.default_integrations = false;
    options.auto_session_tracking = false;
    options.send_default_pii = false;
    options.before_send_log = Some(Arc::new(|mut log: Log| {
        log.attributes.remove("server.address");
        log.attributes.remove("sentry.release");
        log.attributes.remove("user.name");
        log.attributes.remove("user.email");
        log.attributes.remove("os.name");
        log.attributes.remove("os.version");
        log.attributes.remove("os.arch");
        log.attributes.insert("opted".to_string(), "out".into());
        log.attributes.insert(
            "distribution".to_string(),
            logging::get_distribution_type().into(),
        );
        Some(log)
    }));
    options
}

fn send_opt_out_with_options(options: ClientOptions, id: sentry::types::Uuid) {
    // Keep the temporary opt-out client isolated from the opted-in client/hubs.
    let client = TelemetryClient::new(options, Some(id.to_string()));
    client.capture_log(build_info_log(
        "Telemetry opted out",
        "telemetry.opted_out",
        Vec::new(),
    ));
    client.guard.flush(Some(Duration::from_secs(2)));
}

/// Sends a pseudonymous structured log reporting opt-out.
fn report_opt_out(id: sentry::types::Uuid) {
    send_opt_out_with_options(build_opt_out_options(), id);
}

/// Reports application startup as a Sentry structured log
pub fn track_app_started() {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(client) = &state.client {
        client.track_app_started();
    }
}

/// Reports a song play as a Sentry structured log
pub fn track_playback_started(event: &PlaybackMetricEvent) {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(client) = &state.client {
        client.track_playback_started(event);
    }
}

/// Sends a test message with a 10-minute cooldown
pub fn send_test_message() -> Result<String, String> {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let message = send_test_message_with_state(&mut state)?;
    logging::log_step("SENTRY_TEST", Some(&message), None, None, None);
    Ok(message)
}

fn send_test_message_with_state(state: &mut TelemetryState) -> Result<String, String> {
    let client = state
        .client
        .as_ref()
        .ok_or("Cannot send test event: Telemetry is currently disabled (opted out).")?;
    if !client.guard.is_enabled() {
        return Err("Cannot send test event: Sentry client is not active.".into());
    }

    if let Some(last_sent) = state.last_test_sent_at {
        let elapsed = last_sent.elapsed();
        if elapsed < Duration::from_secs(SENTRY_TEST_COOLDOWN_SECS) {
            let remaining = Duration::from_secs(SENTRY_TEST_COOLDOWN_SECS) - elapsed;
            let mins = remaining.as_secs() / 60;
            let secs = remaining.as_secs() % 60;
            return Err(format!(
                "Sentry test on cooldown. Please wait {}m {}s before sending another test message.",
                mins, secs
            ));
        }
    }

    let event_id = client.capture_message("Test Message", Level::Info);
    if event_id.is_nil() {
        return Err("Sentry did not capture the test event. No cooldown was applied.".into());
    }
    if !client.guard.flush(Some(Duration::from_secs(10))) {
        return Err(format!(
            "Sentry test is still pending after 10 seconds. Event ID: {event_id}. No cooldown was applied."
        ));
    }
    state.last_test_sent_at = Some(Instant::now());

    // SDK flush confirms queue drainage, not server acceptance or ingestion.
    let message = format!(
        "Sentry test queued and flushed. Event ID: {event_id}. Environment: {}. Check Sentry for receipt.",
        get_environment()
    );
    Ok(message)
}

/// Routes all explicit events through the live client and honors opt-out.
pub fn capture_message(message: &str, level: Level) {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(client) = &state.client {
        client.capture_message(message, level);
    }
}

/// Captures an explicit error into Sentry and local logs
pub fn capture_error(error_type: &str, message: &str, stack_trace: Option<&str>) {
    logging::log_exception(error_type, message, stack_trace, None, None, None);

    let err_msg = format!("{}: {}", error_type, message);
    capture_message(&err_msg, Level::Error);
}

/// Registers a global Rust panic hook to write to errors.log and flush Sentry
pub fn register_panic_hook() {
    let default_hook = std::panic::take_hook();

    std::panic::set_hook(Box::new(move |panic_info| {
        let payload = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            *s
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "Box<Any>"
        };

        let location = panic_info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());

        let msg = format!("PANIC at {}: {}", location, payload);
        logging::write_log_line(LogChannel::Errors, &msg, Some("panic_hook"), None, None);
        logging::write_log_line(LogChannel::App, &msg, Some("panic_hook"), None, None);

        // If sentry is enabled, capture event
        let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(client) = &state.client {
            client.capture_message(&msg, Level::Fatal);
            client.guard.flush(Some(Duration::from_secs(2)));
        }

        // Call the previous hook for standard stderr reporting
        default_hook(panic_info);
    }));
}

#[cfg(test)]
#[path = "telemetry_tests.rs"]
mod tests;
