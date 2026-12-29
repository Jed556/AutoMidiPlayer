//! A service returns only new, confirmed notes. Validate the entire update
//! before a checkpoint or a live preview can observe any part of it.
use super::*;
use amp_core::transcription::{catalog::Capabilities, Resume, TrackDelta, Transcription};

#[derive(Deserialize)]
pub(in crate::converter::jobs) struct Event {
    attempt: String,
    #[serde(flatten)]
    data: Data,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Data {
    Pending,
    Error { message: String },
    Batch(Update),
    Complete(Update),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Update {
    sequence: usize,
    fraction: f32,
    through_us: u64,
    tracks: Vec<TrackDelta>,
    resume_point: Option<String>,
}

pub(in crate::converter::jobs) struct Feed {
    pub after: usize,
    pub state: Resume,
    pub duration: u64,
    pub count: usize,
}

pub(in crate::converter::jobs) enum Step {
    Pending,
    Ignore,
    Batch(WorkerEvent),
    Complete(Transcription, Vec<TrackDelta>),
}

impl Feed {
    pub fn accept(&mut self, event: Event, attempt: &str, caps: &Capabilities) -> Result<Step> {
        if event.attempt != attempt {
            return Ok(Step::Ignore);
        }
        let (update, done) = match event.data {
            Data::Pending => return Ok(Step::Pending),
            Data::Error { message } => {
                let msg: String = message
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(512)
                    .collect();
                return Err(format!("Provider error. {msg}"));
            }
            Data::Batch(update) => (update, false),
            Data::Complete(update) => (update, true),
        };
        if update.sequence <= self.after {
            return Ok(Step::Ignore);
        }
        if update.sequence != self.after + 1
            || update.sequence > 100_001
            || !(self.state.fraction..=1.).contains(&update.fraction)
            || !(self.state.through_us..=self.duration).contains(&update.through_us)
            || (done && (update.through_us != self.duration || update.fraction != 1.))
            || (!done && !caps.progressive && (!update.tracks.is_empty() || update.through_us != 0))
        {
            return Err("Out-of-order or incompatible provider update.".into());
        }
        if update.resume_point.is_some() != (caps.resume && !done)
            || update.resume_point.as_ref().is_some_and(|token| {
                token.is_empty() || token.len() > 16384 || token.chars().any(char::is_control)
            })
        {
            return Err("The restart data does not match this provider's capabilities.".into());
        }
        let mut previous = None;
        let mut slots = self.state.tracks.len();
        let mut count = self.count;
        for change in &update.tracks {
            let t = &change.track;
            if change.index >= 256
                || change.index > slots
                || previous.is_some_and(|i| change.index <= i)
                || t.name.trim().is_empty()
                || t.name.chars().count() > 200
                || t.name.chars().any(char::is_control)
                || t.program.is_some_and(|p| p > 127)
                || self
                    .state
                    .tracks
                    .get(change.index)
                    .is_some_and(|old| old.name != t.name || old.program != t.program)
            {
                return Err("Invalid or changed provider track ID, name or instrument.".into());
            }
            count += t.notes.len();
            if count > 2_000_000
                || t.notes.iter().any(|n| {
                    n.pitch > 127
                        || !(1..=127).contains(&n.velocity.unwrap_or(100))
                        || n.start_us < self.state.through_us
                        || n.start_us >= n.end_us
                        || n.end_us > self.duration
                        || n.start_us >= update.through_us
                })
            {
                return Err("Provider notes exceed the timeline or MIDI limits.".into());
            }
            previous = Some(change.index);
            slots = slots.max(change.index + 1);
        }
        for change in &update.tracks {
            if let Some(t) = self.state.tracks.get_mut(change.index) {
                t.notes.extend_from_slice(&change.track.notes);
            } else {
                self.state.tracks.push(change.track.clone());
            }
        }
        self.count = count;
        self.after = update.sequence;
        self.state.fraction = update.fraction;
        self.state.through_us = update.through_us;
        if done {
            return Ok(Step::Complete(
                Transcription {
                    duration_us: self.duration,
                    tracks: std::mem::take(&mut self.state.tracks),
                },
                update.tracks,
            ));
        }
        Ok(Step::Batch(WorkerEvent::Chunk {
            fraction: update.fraction,
            through_us: update.through_us,
            tracks: update.tracks,
            resume_point: update.resume_point.unwrap_or_default(),
        }))
    }
}
