//! In-memory, version-scoped note batches for an active worker. Polling
//! progress is constant size. Only a visible review requests note payloads.
use super::{background, lock, Converter, Result};
use amp_core::{audio::ReviewScore, transcription::TrackDelta};
use serde::Serialize;
use std::sync::Arc;

#[derive(Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub revision: usize,
    pub through_us: u64,
    pub notes: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Updates {
    pub draft_id: String,
    pub version_id: String,
    pub after: usize,
    #[serde(flatten)]
    pub summary: Summary,
    pub tracks: Vec<TrackDelta>,
}

pub(super) struct Stream {
    pub score: Arc<ReviewScore>,
    batches: Vec<Arc<[TrackDelta]>>,
    summary: Summary,
}

impl Stream {
    pub fn new(duration_us: u64) -> Self {
        Self {
            score: Arc::new(ReviewScore::progressive(duration_us)),
            batches: vec![],
            summary: Summary::default(),
        }
    }

    pub fn publish(&mut self, through_us: u64, changes: Vec<TrackDelta>) -> Result<Summary> {
        self.score.confirm(through_us, &changes)?;
        self.summary.notes += changes.iter().map(|d| d.track.notes.len()).sum::<usize>();
        self.batches.push(changes.into());
        self.summary.revision = self.batches.len();
        self.summary.through_us = through_us;
        Ok(self.summary)
    }

    fn read(&self, after: usize) -> Result<(Summary, Vec<Arc<[TrackDelta]>>)> {
        let tail = self
            .batches
            .get(after..)
            .ok_or("Invalid conversion cursor.")?;
        Ok((self.summary, tail.to_vec()))
    }
}

impl Converter {
    pub(super) fn live_score(
        &self,
        draft_id: &str,
        version_id: &str,
    ) -> Result<Option<Arc<ReviewScore>>> {
        let operation = lock(&self.0.operation)?;
        Ok(operation
            .as_ref()
            .and_then(|op| op.stream_for(draft_id, version_id))
            .map(|s| s.score.clone()))
    }

    pub(super) fn updates(
        &self,
        draft_id: String,
        version_id: String,
        after: usize,
    ) -> Result<Option<Updates>> {
        let (summary, batches) = {
            let operation = lock(&self.0.operation)?;
            let Some(stream) = operation
                .as_ref()
                .and_then(|op| op.stream_for(&draft_id, &version_id))
            else {
                // A poll racing the last callback will load the saved result.
                return Ok(None);
            };
            stream.read(after)?
        };
        // Merge catch-up data outside the worker lock. Returning to a hidden
        // page requests one current snapshot instead of replaying callbacks.
        let mut tracks = std::collections::BTreeMap::<usize, TrackDelta>::new();
        for batch in batches {
            for delta in batch.iter() {
                tracks
                    .entry(delta.index)
                    .and_modify(|t| t.track.notes.extend_from_slice(&delta.track.notes))
                    .or_insert_with(|| delta.clone());
            }
        }
        Ok(Some(Updates {
            draft_id,
            version_id,
            after,
            summary,
            tracks: tracks.into_values().collect(),
        }))
    }
}

#[tauri::command]
pub async fn converter_notes(
    service: tauri::State<'_, Converter>,
    draft_id: String,
    version_id: String,
    after: usize,
) -> Result<Option<Updates>> {
    let converter = service.inner().clone();
    background(move || converter.updates(draft_id, version_id, after)).await
}
