use super::*;
use crate::converter::protection::{Plan, Routes};
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    Pause,
    Continue,
    Park,
    Stop,
    Protect { routes: Routes, pause: bool },
}

impl Converter {
    pub(in crate::converter) fn control(
        &self,
        attempt: &str,
        action: Command,
        settings: Processing,
    ) -> Result<()> {
        let confirmed;
        let mut stop = false;
        {
            let mut slot = lock(&self.0.operation)?;
            let active = slot
                .as_mut()
                .filter(|a| a.progress.attempt == attempt)
                .ok_or("The conversion has already ended or changed.")?;
            let p = &mut active.progress;
            let run = &mut active.policy;
            if active.cancel.load(Ordering::Acquire) || run.park || p.draft_id.is_none() {
                return Err("This operation cannot be changed.".into());
            }
            match action {
                Command::Stop if !p.can_cancel => {
                    return Err("This provider cannot cancel an active job.".into())
                }
                Command::Stop => {
                    stop = true;
                    active.request_stop();
                }
                Command::Protect { routes, pause } => {
                    if pause && !run.can_pause {
                        return Err("This model cannot pause.".into());
                    }
                    run.arm(routes, pause, Instant::now());
                    return Ok(());
                }
                Command::Pause if run.can_pause => {
                    run.manual = true;
                    return Ok(());
                }
                Command::Continue if run.manual && !run.park => {
                    if active.cpu_threads != settings.cpu_threads && run.can_resume {
                        active.cpu_threads = settings.cpu_threads;
                        run.reload = true;
                    }
                    run.resume(Instant::now());
                    return Ok(());
                }
                Command::Park if run.can_pause && run.can_resume && p.version_id.is_some() => {
                    run.manual = true;
                    run.park = true;
                }
                _ => return Err("This model cannot perform that action.".into()),
            }
            confirmed = active.confirmed.clone();
        }
        // Only a confirmed stop may release a pending game play request.
        // Do not signal completion when just the cancellation flag is set.
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if !lock(&self.0.operation)?
                .as_ref()
                .is_some_and(|a| a.progress.attempt == attempt)
            {
                if confirmed.load(Ordering::Acquire) {
                    return Ok(());
                }
                return Err(if stop {
                    "The conversion did not confirm stopping."
                } else {
                    "The conversion did not confirm pausing."
                }
                .into());
            }
            if Instant::now() >= deadline {
                return Err("Timed out waiting for the conversion.".into());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    pub(super) fn plan(&self, cold: bool) -> Result<Plan> {
        let signals = *lock(&self.0.signals)?;
        let mut slot = lock(&self.0.operation)?;
        let active = slot.as_mut().ok_or("Conversion slot closed.")?;
        let policy = &mut active.policy;
        let reloading = policy.reload;
        if cold {
            policy.reload = false;
            policy.acknowledged = None;
        }
        let now = Instant::now();
        let plan = policy.plan(signals, now);
        let p = &mut active.progress;
        p.reason = plan.reason;
        p.remaining_seconds = plan.seconds;
        p.duty = plan.duty;
        p.unloaded = cold && plan.reason.is_some();
        if !active.cancel.load(Ordering::Acquire) {
            if plan.reason.is_some() {
                p.set_stage(if cold || policy.acknowledged.is_some() {
                    "paused"
                } else {
                    "pausing"
                });
            } else {
                policy.acknowledged = None;
                // With new settings, wait for the replacement worker's own
                // loading event. The old one is still shutting down here.
                if !reloading && matches!(p.stage, "paused" | "pausing") {
                    p.set_stage(if cold || !active.loaded {
                        "loading"
                    } else {
                        "running"
                    });
                }
            }
        }
        let running = !reloading && p.stage == "running";
        active.time_running(running, now);
        // A slow batch can take much longer than the interval between clock ticks.
        // Save just the draft between batches, leaving its recovery cursor untouched.
        if running
            && active
                .elapsed_at(now)
                .is_some_and(|ms| ms.saturating_sub(active.saved_ms) >= 2_000)
        {
            if let (Some(key), Some(id)) = (
                active.progress.draft_id.clone(),
                active.progress.version_id.clone(),
            ) {
                drop(slot);
                self.update_version(&key, &id, |_| ())?;
            }
        }
        Ok(plan)
    }

    pub(super) fn observe_worker(
        &self,
        job: &Job<'_>,
        shutdown: &AtomicBool,
        next_check: &mut Instant,
    ) -> Result<()> {
        let plan = self.plan(false)?;
        let slot = lock(&self.0.operation)?;
        let active = slot.as_ref().ok_or("Conversion slot closed.")?;
        let policy = &active.policy;
        job.set_gpu_duty(plan.duty).map_err(|e| e.to_string())?;
        job.set_paused(plan.reason.is_some());
        let confirmed = policy.acknowledged.is_some();
        let paused = policy
            .acknowledged
            .filter(|_| policy.manual && policy.can_resume);
        // Verification and loading have no new notes or ready model to retain.
        // Abort preparation now and let the supervisor wait on the saved seed.
        let pause_before_load = plan.reason.is_some() && policy.can_resume && !active.loaded;
        let stop = active.cancel.load(Ordering::Acquire)
            || policy.reload
            || pause_before_load
            || (plan.unload && confirmed);
        drop(slot);
        if stop || paused.is_some_and(|since| self.release_paused(since, next_check)) {
            shutdown.store(true, Ordering::Release);
        }
        Ok(())
    }
}
