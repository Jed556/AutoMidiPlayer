//! Optional native work that can be shared between local conversions.
//! No network, model download, inference, or serialized audio in this cache.
use super::{
    addons::Runtime, devices, jobs::Action, lock, models::Revision, Converter, Result, Shared,
};
use amp_core::transcription::{
    audio::{AudioInfo, PreparedAudio},
    ModelFile, ModelVerifier, WorkerSession,
};
use serde::Deserialize;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
    thread,
    time::{Duration, Instant},
};

const ADAPTIVE_IDLE: Duration = Duration::from_secs(60);
const UNUSED_PRELOAD: Duration = Duration::from_secs(60);
const SWITCH_GRACE: Duration = Duration::from_secs(10);
const AUDIO_IDLE: Duration = Duration::from_secs(300);
const PRESSURE_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    model_id: String,
    sha256: String,
}

/// A new import has no draft yet. Reopened drafts only supply IDs. Read
/// the original device and pinned revision from the native record.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Opening {
    draft_id: Option<String>,
    version_id: Option<String>,
}

impl Selection {
    fn matches(&self, id: &str, digest: &str) -> bool {
        self.model_id == id && self.sha256 == digest
    }
}

struct Idle {
    worker: WorkerSession,
    finished: Instant,
    model: Selection,
    switch_at: Option<Instant>,
    unused: bool,
}

impl Idle {
    fn selection_changed(&mut self, selected: Option<&Selection>, now: Instant) {
        if selected == Some(&self.model) {
            self.switch_at = None;
        } else {
            // Browsing yet another model does not extend the original grace.
            self.switch_at.get_or_insert(now + SWITCH_GRACE);
        }
    }

    fn expired(&self, retention: Retention, now: Instant) -> bool {
        if self.unused {
            return !retention.visible
                || now.saturating_duration_since(self.finished) >= UNUSED_PRELOAD;
        }
        self.switch_at.is_some_and(|deadline| now >= deadline)
            || retention.expired(self.finished, now)
    }
}

/// Both completed and manually paused workers follow the same idle clock.
/// Approval, download and playback-resume timers are independent of it.
#[derive(Default, Clone, Copy)]
struct Retention {
    fixed: Option<Duration>,
    visible: bool,
    listening: bool,
    left: Option<Instant>,
}

impl Retention {
    fn configure(&mut self, settings: &serde_json::Value) {
        let prefs = &settings["midiTranscription"];
        self.fixed = match prefs["modelRetention"].as_str() {
            Some("immediate") => Some(Duration::ZERO),
            Some("custom") => Some(Duration::from_secs(
                prefs["modelRetentionSeconds"]
                    .as_u64()
                    .filter(|v| *v < 360_000)
                    .unwrap_or(120),
            )),
            _ => None,
        };
    }

    fn update(&mut self, visible: bool, listening: bool, now: Instant) {
        if (self.visible || self.listening) && !(visible || listening) {
            self.left = Some(now);
        }
        self.visible = visible;
        self.listening = listening;
    }

    fn expired(self, since: Instant, now: Instant) -> bool {
        if let Some(duration) = self.fixed {
            return now.saturating_duration_since(since) >= duration;
        }
        // Starting in the background still gives a newly idle worker a full
        // minute. Returning to the page or playing the output resets the wait.
        let start = self.left.map_or(since, |left| left.max(since));
        !self.visible && !self.listening && now.saturating_duration_since(start) >= ADAPTIVE_IDLE
    }
}

struct Audio {
    key: String,
    data: Arc<PreparedAudio>,
    deadline: Instant,
}

#[derive(Default)]
struct State {
    selected: Option<Selection>,
    checking: Option<Arc<AtomicBool>>,
    device: String,
    preload_disabled: bool,
    // The latest hint also identifies the only task allowed to publish a
    // worker. Keep it through a used model's switch-back grace period.
    opening: Option<Arc<Opening>>,
    retention: Retention,
    idle: Option<Idle>,
    audio: Option<Audio>,
    watching: bool,
}

impl State {
    fn requested(&self, opening: &Arc<Opening>) -> bool {
        self.opening
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, opening))
    }

    fn hint(
        &mut self,
        selection: Option<Selection>,
        opening: Option<Opening>,
        now: Instant,
    ) -> Option<Idle> {
        let retired = self.select(selection, now);
        self.opening = opening
            .filter(|_| self.selected.is_some() && !self.preload_disabled && self.retention.visible)
            .map(Arc::new);
        if self.opening.is_none() && self.idle.as_ref().is_some_and(|idle| idle.unused) {
            return self.idle.take();
        }
        retired
    }

    fn stop_check(&mut self) {
        if let Some(cancel) = self.checking.take() {
            cancel.store(true, Ordering::Release);
        }
    }

    fn select(&mut self, next: Option<Selection>, now: Instant) -> Option<Idle> {
        if self.selected == next {
            return None;
        }
        self.stop_check();
        self.selected = next;
        if let Some(idle) = self.idle.as_mut() {
            if idle.unused || idle.expired(self.retention, now) {
                return self.idle.take();
            }
            idle.selection_changed(self.selected.as_ref(), now);
        }
        None
    }

    fn trim(&mut self, now: Instant, busy: bool, pressure: bool, check_gpu: bool) -> Option<Idle> {
        if busy || pressure {
            self.opening = None;
            self.stop_check();
        }
        if busy || pressure || self.audio.as_ref().is_some_and(|a| now >= a.deadline) {
            self.audio = None;
        }
        if let Some(idle) = self.idle.as_mut() {
            if busy
                || pressure
                || idle.expired(self.retention, now)
                || (check_gpu && !idle.worker.check_idle())
            {
                return self.idle.take();
            }
        }
        None
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.stop_check();
    }
}

#[derive(Default)]
pub(super) struct Startup {
    pub hardware: devices::Cache,
    pub(super) verifier: Arc<ModelVerifier>,
    state: Mutex<State>,
}

fn low_memory(total: u64, available: u64) -> bool {
    total > 0 && available < (total / 10).max(1024 * 1024 * 1024)
}

fn pressure() -> bool {
    let Ok(mut system) = sysinfo::System::new() else {
        return true;
    };
    system.refresh_memory_specifics(sysinfo::MemoryRefreshKind::nothing().with_ram());
    low_memory(system.total_memory(), system.available_memory())
}

impl Startup {
    #[cfg(test)]
    pub(super) fn idle_reused(&self) -> Option<bool> {
        self.state
            .lock()
            .unwrap()
            .idle
            .as_ref()
            .map(|v| v.worker.reused())
    }

    #[cfg(test)]
    pub(super) fn preload_ready(&self) -> bool {
        self.state
            .lock()
            .unwrap()
            .idle
            .as_mut()
            .is_some_and(|idle| {
                idle.unused && !idle.worker.preloading() && idle.worker.check_idle()
            })
    }

    pub fn configure(&self, settings: &serde_json::Value) {
        let next = devices::Processing::from_settings(settings).processing_device;
        let disabled = settings["midiTranscription"]["preloadModels"] == false;
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        state.retention.configure(settings);
        if state.device != next || state.preload_disabled != disabled {
            state.opening = None;
            state.preload_disabled = disabled;
        }
        // Recalculate from completion, never from the time a setting changed.
        if state.device != next
            || state.idle.as_ref().is_some_and(|v| {
                (disabled && v.unused) || v.expired(state.retention, Instant::now())
            })
        {
            state.device = next;
            let retired = state.idle.take();
            drop(state);
            drop(retired);
        }
    }

    pub(super) fn visibility(&self, visible: bool) {
        if let Ok(mut state) = self.state.lock() {
            let listening = state.retention.listening;
            state.retention.update(visible, listening, Instant::now());
            if !visible {
                state.opening = None;
                if state.idle.as_ref().is_some_and(|idle| idle.unused) {
                    let retired = state.idle.take();
                    drop(state);
                    drop(retired);
                }
            }
        }
    }

    pub fn forget_audio(&self, id: &str) {
        if let Ok(mut state) = self.state.lock() {
            if state.audio.as_ref().is_some_and(|a| a.key == id) {
                state.audio = None;
            }
        }
    }

    pub fn audio(&self, key: &str, info: &AudioInfo) -> Option<Arc<PreparedAudio>> {
        let now = Instant::now();
        let mut state = self.state.lock().ok()?;
        let entry = state.audio.as_mut()?;
        if entry.key != key || entry.deadline <= now || !entry.data.matches(info) {
            return None;
        }
        entry.deadline = now + AUDIO_IDLE;
        Some(entry.data.clone())
    }

    pub fn before_request(&self, action: Action, id: &str, digest: &str) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let converting = matches!(action, Action::Convert | Action::DownloadAndConvert);
        state.opening = None;
        // Managing a different download is not a request to switch workers.
        // Keep any existing deadline, but release a model before touching its files.
        if !converting
            && state
                .idle
                .as_ref()
                .is_some_and(|idle| idle.model.model_id != id && idle.model.sha256 != digest)
        {
            return;
        }
        if !converting
            || !state
                .selected
                .as_ref()
                .is_some_and(|s| s.matches(id, digest))
        {
            state.stop_check();
            if converting {
                state.selected = Some(Selection {
                    model_id: id.into(),
                    sha256: digest.into(),
                });
            }
        }
        // An explicit job takes precedence over browsing. Do not keep two
        // workers, or wait for the grace period before starting a new job.
        if action == Action::Convert {
            if let Some(idle) = state.idle.as_mut() {
                if idle.model.matches(id, digest)
                    && !idle.switch_at.is_some_and(|at| Instant::now() >= at)
                {
                    idle.switch_at = None;
                    return;
                }
            }
        }
        let retired = state.idle.take();
        drop(state);
        drop(retired);
    }

    pub fn checkout(&self) -> WorkerSession {
        if let Ok(mut state) = self.state.lock() {
            let retention = state.retention;
            let idle = state.idle.take();
            drop(state);
            if let Some(entry) = idle.filter(|v| !v.expired(retention, Instant::now())) {
                return entry.worker;
            }
        }
        WorkerSession::new(self.verifier.clone())
    }
}

impl Converter {
    pub(super) fn can_prepare(&self) -> bool {
        !self.input_held() && self.0.signals.lock().is_ok_and(|s| s.quiet())
    }

    // A minimized webview may stop polling. Read the native preview rather
    // than relying on a Stop event from the renderer. Never wait on a seek.
    fn observe_listening(&self) {
        let Ok(slot) = self.0.preview.try_lock() else {
            return;
        };
        let listening = slot.as_ref().is_some_and(|p| p.player.playing_midi());
        drop(slot);
        if let Ok(mut state) = self.0.startup.state.lock() {
            let visible = state.retention.visible;
            state.retention.update(visible, listening, Instant::now());
        }
    }

    pub(super) fn release_paused(&self, since: Instant, next_check: &mut Instant) -> bool {
        let now = Instant::now();
        if now >= *next_check {
            *next_check = now + PRESSURE_INTERVAL;
            if pressure() {
                return true;
            }
        }
        self.observe_listening();
        self.0
            .startup
            .state
            .lock()
            .map_or(true, |state| state.retention.expired(since, now))
    }

    pub(super) fn remember_audio(&self, key: &str, pcm: Option<PreparedAudio>) {
        let Some(pcm) = pcm else { return };
        if !self.can_prepare() {
            return;
        }
        if let Ok(mut state) = self.0.startup.state.lock() {
            state.audio = Some(Audio {
                key: key.into(),
                data: Arc::new(pcm),
                deadline: Instant::now() + AUDIO_IDLE,
            });
            self.monitor(&mut state);
        }
    }

    pub(super) fn keep_worker(&self, worker: WorkerSession, id: &str, digest: &str, device: &str) {
        if !self.can_prepare() || pressure() {
            return;
        }
        if let Ok(mut state) = self.0.startup.state.lock() {
            if (!state.device.is_empty() && state.device != device)
                || state.retention.fixed == Some(Duration::ZERO)
            {
                return;
            }
            // A switch during inference never terminates a running job. Start
            // the grace period only after its result is safely committed.
            let finished = Instant::now();
            let mut idle = Idle {
                worker,
                finished,
                model: Selection {
                    model_id: id.into(),
                    sha256: digest.into(),
                },
                switch_at: None,
                unused: false,
            };
            idle.selection_changed(state.selected.as_ref(), finished);
            state.idle = Some(idle);
            self.monitor(&mut state);
        }
    }

    // Retire on a native clock, including when minimized. Hold only a weak
    // service reference during sleep so closing AMP cannot orphan a worker.
    fn monitor(&self, state: &mut State) {
        if state.watching {
            return;
        }
        let weak = Arc::downgrade(&self.0);
        state.watching = thread::Builder::new()
            .name("converter-idle".into())
            .spawn(move || watch(weak))
            .is_ok();
        if !state.watching {
            state.idle = None;
            state.audio = None;
        }
    }

    fn selection_file(
        &self,
        selected: &Selection,
        exact: Option<&Revision>,
    ) -> Result<Option<ModelFile>> {
        let id = &selected.model_id;
        if id.starts_with("local:") {
            let root = self.store()?.root.clone();
            let local = self.0.addons.resolve(&root, id, &selected.sha256)?;
            return Ok(match local.runtime {
                Runtime::File(file) if exact.is_none_or(|v| v == &local.revision) => Some(file),
                _ => None,
            });
        }
        let store = self.store()?;
        let record = store.installed(id, exact)?;
        if record.model.sha256 != selected.sha256 {
            return Ok(None);
        }
        Ok(Some(record.file(&store.installations(id)?.root)?))
    }

    /// A hint from the model picker. It carries an identity, never a file
    /// path. Failures here are retried and reported by manual Transcribe.
    pub(super) async fn prepare(
        &self,
        selection: Option<Selection>,
        opening: Option<Opening>,
    ) -> Result<()> {
        // Record the selection before queuing disk work. A late task must
        // never switch the picker back or discard a newer model.
        let (retired, preload) = {
            let mut state = lock(&self.0.startup.state)?;
            let retired = state.hint(selection.clone(), opening, Instant::now());
            (retired, state.opening.clone())
        };
        let service = self.clone();
        super::background(move || {
            drop(retired);
            service.check_selection(selection, preload)
        })
        .await
    }

    fn preload(&self, selected: &Selection, opening: &Arc<Opening>) -> Result<()> {
        let mut processing = devices::Processing::default();
        {
            let state = lock(&self.0.startup.state)?;
            if !state.requested(opening)
                || state.idle.as_ref().is_some_and(|i| i.switch_at.is_some())
            {
                return Ok(());
            }
            if !state.device.is_empty() {
                processing.processing_device.clone_from(&state.device);
            }
        }
        let mut exact = None;
        if let Some(id) = &opening.draft_id {
            let store = self.store()?;
            let draft = store.draft(id)?;
            store
                .info(id)?
                .validate_link(&draft.path)
                .map_err(|e| e.to_string())?;
            if let Some(version) = &opening.version_id {
                let Some(saved) = draft.versions.into_iter().find(|v| {
                    &v.id == version
                        && v.status.unfinished()
                        && v.remote.is_none()
                        && v.checkpoint.as_ref().is_none_or(|p| p.can_resume)
                }) else {
                    return Ok(());
                };
                if !saved
                    .model
                    .as_ref()
                    .is_some_and(|m| selected.matches(&m.model, &m.sha256))
                {
                    return Ok(());
                }
                exact = saved.model;
                processing = saved.processing;
            } else if !draft.versions.is_empty() {
                return Ok(());
            }
        } else if opening.version_id.is_some() {
            return Ok(());
        }
        let Some(file) = self.selection_file(selected, exact.as_ref())? else {
            return Ok(());
        };
        let hw = self.engine_hardware(&selected.model_id, &selected.sha256)?;
        let Some(path) = hw.worker.as_deref() else {
            return Ok(());
        };
        let (device, _, _) = hw.resolve(&processing);
        if !self.can_prepare() || self.progress()?.is_some() || pressure() {
            return Ok(());
        }
        // Recheck after file lookup and device discovery. A click that won
        // the race already owns the worker slot. Never start a second one.
        let mut state = lock(&self.0.startup.state)?;
        if let Some(idle) = &state.idle {
            if !state.requested(opening)
                || idle.switch_at.is_some()
                || idle.worker.matches(path, &file, device)
            {
                return Ok(());
            }
            // An unfinished draft can pin a different device. Retire that
            // process outside the lock before allocating another model.
            let retired = state.idle.take();
            drop(state);
            drop(retired);
            state = lock(&self.0.startup.state)?;
        }
        if !state.requested(opening) || state.idle.is_some() {
            return Ok(());
        }
        state.opening = None;
        let worker = WorkerSession::preload_with_guard(
            self.0.startup.verifier.clone(),
            path,
            file,
            device,
            hw.guard,
        )
        .map_err(|e| e.to_string())?;
        state.idle = Some(Idle {
            worker,
            model: selected.clone(),
            finished: Instant::now(),
            switch_at: None,
            unused: true,
        });
        self.monitor(&mut state);
        Ok(())
    }

    fn check_selection(
        &self,
        selection: Option<Selection>,
        opening: Option<Arc<Opening>>,
    ) -> Result<()> {
        let Some(selection) = selection else {
            return Ok(());
        };
        if !self.can_prepare() || self.progress()?.is_some() || pressure() {
            return Ok(());
        }
        if let Some(opening) = opening {
            // Invalid or unavailable hints are silent. Transcribe always
            // checks the source, permissions, device and weights again.
            let _ = self.preload(&selection, &opening);
            return Ok(());
        }
        let token = Arc::new(AtomicBool::new(false));
        {
            let mut state = lock(&self.0.startup.state)?;
            if state.selected.as_ref() != Some(&selection)
                || state.checking.is_some()
                || state
                    .idle
                    .as_ref()
                    .is_some_and(|idle| idle.switch_at.is_some())
            {
                return Ok(());
            }
            state.checking = Some(token.clone());
            self.monitor(&mut state);
        }
        if let Ok(Some(file)) = self.selection_file(&selection, None) {
            let _ = self.0.startup.verifier.verify(&file, &token);
        }
        let mut state = lock(&self.0.startup.state)?;
        if state
            .checking
            .as_ref()
            .is_some_and(|t| Arc::ptr_eq(t, &token))
        {
            state.checking = None;
        }
        Ok(())
    }
}

fn watch(weak: Weak<Shared>) {
    let mut next_check = Instant::now();
    loop {
        thread::sleep(Duration::from_millis(250));
        let Some(shared) = weak.upgrade() else { return };
        let service = Converter(shared);
        service.observe_listening();
        let busy = !service.can_prepare();
        let now = Instant::now();
        let check = now >= next_check;
        if check {
            next_check = now + PRESSURE_INTERVAL;
        }
        let low = check && pressure();
        let Ok(mut state) = service.0.startup.state.lock() else {
            return;
        };
        let retired = state.trim(now, busy, low, check);
        let prepare = if !busy && !low && retired.as_ref().is_some_and(|v| v.switch_at.is_some()) {
            state
                .selected
                .clone()
                .map(|selection| (selection, state.opening.clone()))
        } else {
            None
        };
        let done = state.idle.is_none() && state.audio.is_none() && state.checking.is_none();
        state.watching = !done;
        drop(state);
        drop(retired);
        if let Some((selection, opening)) = prepare {
            let service = service.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let _ = service.check_selection(Some(selection), opening);
            });
        }
        if done {
            return;
        }
    }
}

#[cfg(test)]
#[path = "startup_tests.rs"]
mod tests;
