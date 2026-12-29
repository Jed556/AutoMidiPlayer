//! A save freezes the displayed selection. Only the native file picker or the
//! configured Songs folder supplies a destination. Never overwrite a song.
use super::{background, drafts, hex, lock, Converter, Result, Store};
use crate::discovery::{download_folder, download_stem};
use amp_core::{
    import_files,
    transcription::{export_midi, ChannelPolicy, ExportError, Track},
    LibraryDatabase, SongDefaults,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Destination {
    Songs,
    Export,
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    Save {
        draft_id: String,
        version_id: String,
        part_ids: Vec<String>,
        destination: Destination,
        allow_sharing: bool,
        title: String,
    },
    Resolve {
        token: String,
        keep_both: bool,
    },
}

#[derive(Serialize, Debug)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Outcome {
    ChannelWarning,
    Cancelled,
    Conflict {
        token: String,
        path: PathBuf,
    },
    Duplicate {
        song_id: String,
        title: String,
        path: PathBuf,
    },
    Saved {
        path: PathBuf,
        song_id: Option<String>,
    },
}

pub(super) struct Pending {
    token: String,
    path: PathBuf,
    bytes: Vec<u8>,
    destination: Destination,
}

enum Preparation {
    Ready(Pending, bool),
    Done(Outcome),
}

pub(super) struct Selection {
    title: String,
    tracks: Vec<Track>,
}

impl Store {
    pub(super) fn selection(&self, key: &str, version: &str, ids: &[String]) -> Result<Selection> {
        let draft = self.draft(key)?;
        let v = draft
            .versions
            .iter()
            .find(|v| v.id == version && v.status == drafts::Status::Complete)
            .ok_or("Select a completed version first.")?;
        if !v
            .parts
            .iter()
            .filter(|p| p.controls.save)
            .map(|p| &p.id)
            .eq(ids)
        {
            return Err(
                "The track selection changed. Review the selected tracks and try again.".into(),
            );
        }
        let result = self.read_result(version)?;
        if v.parts.len() != result.tracks.len() || result.duration_us != draft.duration_us {
            return Err("The saved tracks do not match this version.".into());
        }
        let tracks = v
            .parts
            .iter()
            .zip(result.tracks)
            .filter_map(|(p, t)| p.controls.save.then_some(t))
            .collect();
        let title = Path::new(&draft.name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled")
            .to_owned();
        Ok(Selection { title, tracks })
    }
}

impl Selection {
    pub(super) fn encode(&self, allow_sharing: bool) -> Result<Option<Vec<u8>>> {
        let policy = if allow_sharing {
            ChannelPolicy::AllowSharing
        } else {
            ChannelPolicy::RequireDistinct
        };
        let selected: Vec<_> = self.tracks.iter().collect();
        match export_midi(&self.title, &selected, policy) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(ExportError::ChannelSharingRequired) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn export_path(mut path: PathBuf) -> Result<PathBuf> {
    if !path.is_absolute() || path.file_name().is_none() {
        return Err("Choose a local MIDI file.".into());
    }
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("mid") || s.eq_ignore_ascii_case("midi"))
    {
        path.as_mut_os_string().push(".mid");
    }
    Ok(path)
}

impl Converter {
    fn prepare_save(
        &self,
        request: Request,
        settings: &serde_json::Value,
        choose: impl FnOnce(String, &str) -> Result<Option<PathBuf>>,
    ) -> Result<Preparation> {
        match request {
            Request::Resolve { token, keep_both } => {
                let mut slot = lock(&self.0.pending_save)?;
                if !slot.as_ref().is_some_and(|p| p.token == token) {
                    return Err("That save request expired.".into());
                }
                let pending = slot.take().unwrap();
                if !keep_both {
                    return Ok(Preparation::Done(Outcome::Cancelled));
                }
                Ok(Preparation::Ready(pending, true))
            }
            Request::Save {
                draft_id,
                version_id,
                part_ids,
                destination,
                allow_sharing,
                title,
            } => {
                let (folder, selection) = {
                    let store = self.store()?;
                    (
                        download_folder(&store.root, settings),
                        store.selection(&draft_id, &version_id, &part_ids)?,
                    )
                };
                let Some(bytes) = selection.encode(allow_sharing)? else {
                    return Ok(Preparation::Done(Outcome::ChannelWarning));
                };
                let name = format!("{}.mid", download_stem(&selection.title));
                // Never hold Converter or library locks while the dialog is open.
                let path = match destination {
                    Destination::Songs => folder.join(name),
                    Destination::Export => {
                        let Some(path) = choose(name, &title)? else {
                            return Ok(Preparation::Done(Outcome::Cancelled));
                        };
                        export_path(path)?
                    }
                };
                Ok(Preparation::Ready(
                    Pending {
                        path,
                        destination,
                        bytes,
                        token: drafts::id()?,
                    },
                    false,
                ))
            }
        }
    }

    fn publish(
        &self,
        pending: Pending,
        keep_both: bool,
        db: &LibraryDatabase,
        defaults: &SongDefaults,
    ) -> Result<Outcome> {
        let songs = pending.destination == Destination::Songs;
        let hash = hex(&Sha256::digest(&pending.bytes));
        if songs {
            let matches = db.get_song_by_hash(&hash).map_err(|e| e.to_string())?;
            if let Some(song) = db
                .available_songs(matches.into_iter().collect())?
                .into_iter()
                .next()
            {
                if !amp_core::compute_file_hash(Path::new(&song.path))
                    .is_ok_and(|value| value == hash)
                {
                    return Err(
                        "An existing song changed or moved. Rescan Songs and try again.".into(),
                    );
                }
                return Ok(Outcome::Duplicate {
                    title: song.title.unwrap_or_else(|| song.path.clone()),
                    path: song.path.into(),
                    song_id: song.id,
                });
            }
        }
        let folder = pending.path.parent().ok_or("Missing MIDI folder.")?;
        if songs && folder == self.store()?.root.join("MIDIs") {
            fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        if !folder.is_absolute() || !folder.is_dir() {
            return Err("The selected MIDI folder is unavailable.".into());
        }
        let stem = pending
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("Missing MIDI file name.")?;
        let ext = pending
            .path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("mid");
        let mut path = pending.path.clone();
        let mut suffix = 2;
        let mut tmp = tempfile::NamedTempFile::new_in(folder).map_err(|e| e.to_string())?;
        tmp.write_all(&pending.bytes).map_err(|e| e.to_string())?;
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        loop {
            // Treat missing registered files as occupied too. Reusing their
            // names would attach an unrelated song's settings and provenance.
            let registered = db
                .get_song_by_path(&path.to_string_lossy())
                .map_err(|e| e.to_string())?
                .is_some();
            if !registered {
                match tmp.persist_noclobber(&path) {
                    Ok(_) => break,
                    Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => tmp = e.file,
                    Err(e) => return Err(e.error.to_string()),
                }
            }
            if !keep_both {
                let token = pending.token.clone();
                *lock(&self.0.pending_save)? = Some(pending);
                return Ok(Outcome::Conflict { token, path });
            }
            path = folder.join(format!("{stem} ({suffix}).{ext}"));
            suffix += 1;
        }
        if !songs {
            return Ok(Outcome::Saved {
                path,
                song_id: None,
            });
        }
        let imported =
            import_files(db, std::slice::from_ref(&path), Some(defaults)).and_then(|mut items| {
                items
                    .pop()
                    .ok_or_else(|| "Could not import the converted MIDI.".to_string())
            });
        match imported {
            Ok(song) => Ok(Outcome::Saved {
                path,
                song_id: Some(song.id),
            }),
            Err(e) => {
                // Roll back only our new file, never a concurrent replacement.
                if amp_core::compute_file_hash(&path).is_ok_and(|value| value == hash) {
                    let _ = fs::remove_file(&path);
                    let _ = db.clear_file_issue(&path.to_string_lossy());
                }
                Err(e)
            }
        }
    }
}

#[tauri::command]
pub async fn converter_save(
    window: tauri::Window,
    service: State<'_, Converter>,
    state: State<'_, crate::AppState>,
    request: Request,
) -> Result<Outcome> {
    let c = service.inner().clone();
    let settings = state.settings.get().map_err(|e| e.to_string())?;
    let db = state.db.clone();
    let updates = state.library_updates.clone();
    let defaults = state.song_defaults.clone();
    background(move || {
        let prepared = c.prepare_save(request, &settings, |name, title| {
            window
                .app_handle()
                .dialog()
                .file()
                .set_parent(&window)
                .set_title(title)
                .set_file_name(name)
                .add_filter("MIDI", &["mid", "midi"])
                .blocking_save_file()
                .map(|v| v.into_path().map_err(|e| e.to_string()))
                .transpose()
        })?;
        let (pending, keep) = match prepared {
            Preparation::Ready(pending, keep) => (pending, keep),
            Preparation::Done(outcome) => return Ok(outcome),
        };
        let _update = lock(&updates)?;
        let defaults = defaults.read().map_err(|e| e.to_string())?.clone();
        let outcome = c.publish(pending, keep, &db, &defaults)?;
        if matches!(
            outcome,
            Outcome::Saved {
                song_id: Some(_),
                ..
            }
        ) {
            let _ = window.app_handle().emit("library:updated", ());
        }
        Ok(outcome)
    })
    .await
}

#[cfg(test)]
#[path = "save_tests.rs"]
mod tests;
