//! Song details are global. The empty game/instrument pair is never an instrument profile.
use super::models::{SongDetailsUpdate, SongRecord};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Editor {
    #[default]
    None,
    Auto,
    Source,
    User,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SongProvenance {
    pub last_edited_by: Editor,
    pub downloaded_from: Option<String>,
    pub title: Editor,
    pub artist: Editor,
    pub album: Editor,
    pub cover: Editor,
}

impl SongProvenance {
    pub(super) fn imported(title: bool, artist: bool) -> Self {
        Self {
            last_edited_by: if title || artist { Editor::Auto } else { Editor::None },
            title: if title { Editor::Auto } else { Editor::None },
            artist: if artist { Editor::Auto } else { Editor::None },
            ..Default::default()
        }
    }

    /// Older entries have no edit history. Recognize only the importer's filename defaults.
    pub fn infer(song: &SongRecord) -> Self {
        let mut origin = Self::imported(
            song.title.as_deref().is_some_and(|s| !s.trim().is_empty()),
            song.artist.as_deref().is_some_and(|s| !s.trim().is_empty()),
        );
        let (title, artist) = super::metadata::filename_details(Path::new(&song.path));
        if song.title.as_deref().is_some_and(|value| !value.trim().is_empty() && value != title) {
            origin.title = Editor::User;
        }
        if song
            .artist
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty() && Some(value) != artist.as_deref())
        {
            origin.artist = Editor::User;
        }
        if song.album.as_deref().is_some_and(|value| !value.trim().is_empty()) {
            origin.album = Editor::User;
        }
        if song.image_path.is_some() {
            origin.cover = Editor::User;
        }
        if [origin.title, origin.artist, origin.album, origin.cover].contains(&Editor::User) {
            origin.last_edited_by = Editor::User;
        }
        origin
    }

    pub(super) fn record_edit(
        conn: &Connection,
        song: &SongRecord,
        edit: &SongDetailsUpdate,
    ) -> rusqlite::Result<()> {
        let changed = |old: &Option<String>, new: &Option<String>| {
            new.as_deref().is_some_and(|value| old.as_deref().unwrap_or_default() != value)
        };
        let title = changed(&song.title, &edit.title);
        let artist = changed(&song.artist, &edit.artist);
        let album = changed(&song.album, &edit.album);
        let cover =
            (edit.remove_cover && song.image_path.is_some()) || changed(&song.image_path, &edit.image_path);
        if !title && !artist && !album && !cover {
            return Ok(());
        }
        let mut origin = song.provenance.clone().unwrap_or_else(|| Self::infer(song));
        if title {
            origin.title = Editor::User;
        }
        if artist {
            origin.artist = Editor::User;
        }
        if album {
            origin.album = Editor::User;
        }
        if cover {
            origin.cover = Editor::User;
        }
        origin.last_edited_by = Editor::User;
        origin.save(conn, &song.id)
    }

    pub(super) fn save(&self, conn: &Connection, id: &str) -> rusqlite::Result<()> {
        let data =
            serde_json::to_string(self).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        conn.execute(
            "INSERT INTO SongSettings (SongId, GameId, InstrumentId, Settings)
            VALUES (?1, '', '', json_object('metadata', json(?2)))
            ON CONFLICT(SongId, GameId, InstrumentId) DO UPDATE SET
            Settings = json_set(SongSettings.Settings, '$.metadata', json(?2))",
            params![id, data],
        )?;
        Ok(())
    }
}
