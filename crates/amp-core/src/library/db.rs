use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use uuid::Uuid;
use chrono::Utc;
use crate::library::models::{AlbumRecord, PlaylistRecord, SongDetailsUpdate, SongMetadataUpdate, SongRecord, SongSettingsUpdate};
use crate::library::models::{SongDefaults, SongSettingsContext, SongSettingsScope};
use super::provenance::{Editor, SongProvenance};

// One source for schema validation and additive upgrades, including early WPF libraries.
const SONG_COLUMNS: &[(&str, &str)] = &[
    ("BaseKey", "INTEGER"), ("Key", "INTEGER NOT NULL DEFAULT 0"),
    ("FileHash", "TEXT"), ("Title", "TEXT"), ("Artist", "TEXT"), ("Album", "TEXT"),
    ("AlbumId", "TEXT REFERENCES Albums(Id) ON DELETE SET NULL"), ("DateAdded", "TEXT"),
    ("Transpose", "INTEGER NOT NULL DEFAULT 0"), ("Speed", "REAL DEFAULT 1.0"), ("Bpm", "REAL"),
    ("DisabledTracks", "TEXT"), ("MergeNotes", "INTEGER"), ("MergeMilliseconds", "INTEGER"),
    ("HoldNotes", "INTEGER"), ("TapThresholdMs", "INTEGER DEFAULT 0"), ("ImagePath", "TEXT"),
    ("CachedDurationMs", "INTEGER"), ("CachedNativeBpm", "REAL"),
    ("ChordDetectionMilliseconds", "INTEGER"), ("KeyChanges", "TEXT"),
    ("EnableKeyChangeMarkers", "INTEGER DEFAULT 1"), ("SortOrder", "INTEGER"),
];
const LEGACY_SONG_SETTINGS_MIGRATION: &str = "legacy-instrument-song-settings-v1";
const MARKER_LABEL_MIGRATION: &str = "marker-label-offsets-v1";
pub const LIKED_SONGS_PLAYLIST_ID: &str = "liked-songs";
const TECHNICAL_SONG_FIELDS: &[&str] = &[
    "baseKey", "key", "transpose", "speed", "bpm", "disabledTracks", "mergeNotes",
    "mergeMilliseconds", "holdNotes", "tapThresholdMs",
    "chordDetectionMilliseconds", "keyChanges", "enableKeyChangeMarkers",
];
const SONG_SELECT_COLUMNS: &str =
    "s.Id, s.BaseKey, s.Key, s.Path, s.FileHash, s.Title, s.Artist, s.Album, s.AlbumId, s.DateAdded,
     s.Transpose, s.Speed, s.Bpm, s.DisabledTracks, s.MergeNotes, s.MergeMilliseconds, s.HoldNotes,
     s.ImagePath, s.CachedDurationMs, s.CachedNativeBpm, s.ChordDetectionMilliseconds,
     s.KeyChanges, s.EnableKeyChangeMarkers, s.TapThresholdMs,
     (SELECT json_extract(Settings, '$.metadata') FROM SongSettings
        WHERE SongId = s.Id AND GameId = '' AND InstrumentId = ''), s.SortOrder";

fn song_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SongRecord> {
    let path_str: String = row.get(3)?;
    let is_missing = !Path::new(&path_str).exists();
    let image_path: Option<String> = row.get(17)?;
    let image_missing = image_path.as_deref().map(Path::new).is_some_and(|p| p.is_absolute() && !p.is_file());
    Ok(SongRecord {
        id: row.get(0)?,
        sort_order: row.get(25)?,
        shuffle_order: None,
        base_key: row.get(1)?,
        key: row.get(2)?,
        path: path_str,
        file_hash: row.get(4)?,
        title: row.get(5)?,
        artist: row.get(6)?,
        album: row.get(7)?,
        album_id: row.get(8)?,
        date_added: row.get(9)?,
        transpose: row.get::<_, Option<i32>>(10)?.unwrap_or(0),
        speed: row.get(11)?,
        bpm: row.get(12)?,
        disabled_tracks: row.get(13)?,
        merge_notes: row.get::<_, Option<i32>>(14)?.map(|v| v != 0),
        merge_milliseconds: row.get(15)?,
        hold_notes: row.get::<_, Option<i32>>(16)?.map(|v| v != 0),
        tap_threshold_ms: row.get(23)?,
        image_path,
        image_missing,
        provenance: row.get::<_, Option<String>>(24)?.map(|raw| serde_json::from_str(&raw))
            .transpose().map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
        cached_duration_ms: row.get(18)?,
        cached_native_bpm: row.get(19)?,
        chord_detection_milliseconds: row.get(20)?,
        key_changes: row.get(21)?,
        enable_key_change_markers: row.get::<_, Option<i32>>(22)?.map(|v| v != 0),
        is_missing,
    })
}

fn merge_json_object(target: &mut Value, patch: &Value) {
    let (Value::Object(target), Value::Object(patch)) = (target, patch) else {
        return;
    };

    for (key, patch_value) in patch {
        match (target.get_mut(key), patch_value) {
            (Some(existing), Value::Object(_)) if existing.is_object() => {
                merge_json_object(existing, patch_value);
            }
            _ => {
                target.insert(key.clone(), patch_value.clone());
            }
        }
    }
}

// Strip only a trailing offset that agrees with KeyOffset. Keep octave digits,
// custom label text, timing, transpose, and any unknown marker metadata intact.
fn normalize_marker_labels(json: &str, suffix: &regex::Regex) -> Option<String> {
    let mut markers: Value = serde_json::from_str(json).ok()?;
    let mut changed = false;
    for marker in markers.as_array_mut()? {
        let Some(offset) = marker.get("KeyOffset").and_then(Value::as_i64) else { continue; };
        let Some(label) = marker.get_mut("Label") else { continue; };
        let Some(original) = label.as_str() else { continue; };
        let mut name = original;
        while let Some(captures) = suffix.captures(name) {
            if captures[1].parse::<i64>().ok() != Some(offset) { break; }
            let text = name[..captures.get(0).unwrap().start()].trim_end();
            if text.trim().is_empty() { break; }
            name = text;
        }
        if name != original {
            *label = Value::String(name.to_owned());
            changed = true;
        }
    }
    changed.then(|| markers.to_string())
}

pub struct LibraryDatabase {
    pub(super) conn: Arc<Mutex<Connection>>,
    db_path: PathBuf,
}

impl LibraryDatabase {
    /// Returns default location at %LocalAppData%\Jed556\AutoMIDIPlayer\AutoMidiPlayer.db
    pub fn default_path() -> PathBuf {
        crate::paths::app_data_dir().join("AutoMidiPlayer.db")
    }

    /// Opens or creates database at specified path and runs migrations
    pub fn new(path: Option<PathBuf>) -> Result<Self, rusqlite::Error> {
        Self::new_with_migration_callback(path, || {})
    }

    /// Report migrations only for an existing database that needs schema changes.
    pub fn new_with_migration_callback(
        path: Option<PathBuf>,
        on_migration: impl FnOnce(),
    ) -> Result<Self, rusqlite::Error> {
        let db_path = path.unwrap_or_else(Self::default_path);
        let existed = db_path.is_file();
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let conn = Connection::open(&db_path)?;
        if existed && Self::needs_migration(&conn)? {
            on_migration();
        }
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path,
        };

        Self::init_schema(&mut db.conn.lock().unwrap())?;
        Ok(db)
    }

    fn has_shuffle_order(conn: &Connection) -> rusqlite::Result<bool> {
        conn.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('Queue') WHERE name = 'ShuffleOrder' COLLATE NOCASE)",
            [], |row| row.get(0))
    }

    fn needs_migration(conn: &Connection) -> Result<bool, rusqlite::Error> {
        let table_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'
             AND name IN ('Albums', 'Songs', 'Playlists', 'PlaylistSongs', 'Queue', 'SongSettings', 'LibraryFileIssues', 'LibraryMigrations')",
            [], |row| row.get(0),
        )?;
        if table_count != 8 || !Self::has_shuffle_order(conn)? { return Ok(true); }
        let mut pragma = conn.prepare("PRAGMA table_info(Songs)")?;
        let columns = pragma.query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        if SONG_COLUMNS.iter().any(|(required, _)| !columns.iter().any(|column| column.eq_ignore_ascii_case(required))) {
            return Ok(true);
        }
        let marker_labels_applied: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM LibraryMigrations WHERE Id = ?1)",
            [MARKER_LABEL_MIGRATION], |row| row.get(0))?;
        Ok(!marker_labels_applied)
    }

    pub fn path(&self) -> &Path {
        &self.db_path
    }

    /// Clear user library data in one transaction while keeping the live SQLite
    /// connection, schema, and migration history. Never touch source MIDI files.
    pub fn clear_data(&self) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute_batch("DELETE FROM Queue;
            DELETE FROM PlaylistSongs;
            DELETE FROM SongSettings;
            DELETE FROM LibraryFileIssues;
            DELETE FROM Songs;
            DELETE FROM Albums;
            DELETE FROM Playlists;")?;
        Self::seed_playlists(&tx)?;
        tx.commit()?;
        // Reclaim the cleared records' pages rather than leaving a full-sized DB.
        conn.execute_batch("VACUUM;")
    }

    fn seed_playlists(conn: &Connection) -> Result<(), rusqlite::Error> {
        conn.execute(
            "INSERT INTO Playlists (Id, Title, Subtitle, Icon, Gradient, BannerColor, DateCreated)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![LIKED_SONGS_PLAYLIST_ID, "Liked Songs", "Favorite songs", "Heart",
                "linear-gradient(135deg, #450af5 0%, #8e8ee5 100%)",
                "rgba(69, 10, 245, 0.45)", Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    /// Read song and playlist counts from an external SQLite database without locking it.
    pub fn inspect_db_counts(path: &Path) -> Result<(usize, usize), rusqlite::Error> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let song_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM Songs", [], |row| row.get(0))
            .unwrap_or(0);
        let playlist_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM Playlists", [], |row| row.get(0))
            .unwrap_or(0);
        Ok((
            usize::try_from(song_count).unwrap_or(0),
            usize::try_from(playlist_count).unwrap_or(0),
        ))
    }

    /// Only swap after the selected legacy database has been copied, upgraded and checked.
    /// SQLite's backup API includes committed WAL pages and rolls back an interrupted restore.
    pub fn replace_with_legacy_database(&self, legacy_db_path: &Path) -> rusqlite::Result<()> {
        use rusqlite::backup::{Backup, StepResult, NO_PROGRESS};

        fn copy(source: &Connection, destination: &mut Connection) -> rusqlite::Result<()> {
            let backup = Backup::new(source, destination)?;
            match backup.step(-1)? {
                StepResult::Done => Ok(()),
                _ => Err(rusqlite::Error::InvalidParameterName("Database is busy during legacy import".into())),
            }
        }

        let source = Connection::open_with_flags(legacy_db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        // Refuse empty or unrelated databases before creating any tables.
        source.prepare("SELECT Id, Path FROM Songs")?;
        let mut staged = Connection::open_in_memory()?;
        let page_size: i64 = source.query_row("PRAGMA page_size", [], |row| row.get(0))?;
        staged.pragma_update(None, "page_size", page_size)?;
        copy(&source, &mut staged)?;
        Self::init_schema(&mut staged)?;
        staged.prepare(&format!("SELECT {SONG_SELECT_COLUMNS} FROM Songs s"))?;
        let check: String = staged.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
        if check != "ok" {
            return Err(rusqlite::Error::InvalidParameterName(format!("Invalid legacy database: {check}")));
        }

        let mut current = self.conn.lock().unwrap();
        // A later settings or archive failure must leave the pre-import library recoverable.
        // On a retry, do not replace the original snapshot with a partially imported library.
        let recovery = self.db_path.with_extension("db.pre-legacy-import");
        if !recovery.try_exists().map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))? {
            let temporary = self.db_path.with_extension(format!("db.{}.tmp", Uuid::new_v4()));
            let saved = current.backup(rusqlite::MAIN_DB, &temporary, NO_PROGRESS)
                .and_then(|_| std::fs::rename(&temporary, &recovery)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e))));
            if saved.is_err() {
                let _ = std::fs::remove_file(&temporary);
            }
            saved?;
        }
        copy(&staged, &mut current)
    }

    /// Call only after the selected import, preference writes and legacy archive all succeeded.
    pub fn finish_legacy_database_import(&self) -> std::io::Result<()> {
        match std::fs::remove_file(self.db_path.with_extension("db.pre-legacy-import")) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    /// Ensure tables and columns exist while maintaining 100% backward compatibility
    fn init_schema(connection: &mut Connection) -> Result<(), rusqlite::Error> {

        // Enforce SQLite foreign key cascades
        connection.execute("PRAGMA foreign_keys = ON;", [])?;
        let transaction = connection.transaction()?;
        let conn = &transaction;
        conn.execute_batch("CREATE TABLE IF NOT EXISTS DiscoveryDownloads (
            SourceId TEXT NOT NULL,
            ItemId TEXT NOT NULL,
            Filename TEXT NOT NULL COLLATE NOCASE UNIQUE,
            PRIMARY KEY (SourceId, ItemId)
        );")?;
        conn.execute_batch("CREATE TABLE IF NOT EXISTS LibraryMigrations (
            Id TEXT PRIMARY KEY,
            AppliedAt TEXT NOT NULL
        );")?;
        let aliases_applied: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM LibraryMigrations WHERE Id = 'song-column-aliases-v1')",
            [], |row| row.get(0))?;

        // 1. Create Albums table
        conn.execute(
            "CREATE TABLE IF NOT EXISTS Albums (
                Id TEXT PRIMARY KEY,
                Title TEXT NOT NULL UNIQUE,
                Artist TEXT,
                CoverArtPath TEXT,
                ReleaseYear INTEGER,
                DateAdded TEXT NOT NULL
            );",
            [],
        )?;

        // 2. Create Songs table (matches original AutoMidiPlayer.db)
        conn.execute(
            "CREATE TABLE IF NOT EXISTS Songs (
                Id TEXT PRIMARY KEY,
                BaseKey INTEGER,
                Key INTEGER NOT NULL DEFAULT 0,
                Path TEXT NOT NULL UNIQUE,
                FileHash TEXT,
                Title TEXT,
                Artist TEXT,
                Album TEXT,
                AlbumId TEXT,
                DateAdded TEXT,
                Transpose INTEGER NOT NULL DEFAULT 0,
                Speed REAL DEFAULT 1.0,
                Bpm REAL,
                DisabledTracks TEXT,
                MergeNotes INTEGER,
                MergeMilliseconds INTEGER,
                HoldNotes INTEGER,
                TapThresholdMs INTEGER DEFAULT 0,
                ImagePath TEXT,
                CachedDurationMs INTEGER,
                CachedNativeBpm REAL,
                ChordDetectionMilliseconds INTEGER,
                KeyChanges TEXT,
                EnableKeyChangeMarkers INTEGER DEFAULT 1,
                SortOrder INTEGER,
                FOREIGN KEY (AlbumId) REFERENCES Albums(Id) ON DELETE SET NULL
            );",
            [],
        )?;

        // 3. Upgrade in place without replacing IDs, relationships, or song data.
        let mut columns = {
            let mut pragma = conn.prepare("PRAGMA table_info(Songs)")?;
            let rows = pragma.query_map([], |row| row.get::<_, String>(1))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for (old, new) in [("Author", "Artist"), ("DefaultKey", "BaseKey")] {
            if let Some(index) = columns.iter().position(|c| c.eq_ignore_ascii_case(old)) {
                if columns.iter().any(|c| c.eq_ignore_ascii_case(new)) {
                    // A partial older upgrade may contain both; prefer the canonical value.
                    if !aliases_applied {
                        conn.execute(&format!("UPDATE Songs SET {new} = COALESCE({new}, {old}) WHERE {old} IS NOT NULL"), [])?;
                    }
                } else {
                    conn.execute(&format!("ALTER TABLE Songs RENAME COLUMN {old} TO {new}"), [])?;
                    columns[index] = new.into();
                }
            }
        }
        for (name, definition) in SONG_COLUMNS {
            if !columns.iter().any(|c| c.eq_ignore_ascii_case(name)) {
                conn.execute(&format!("ALTER TABLE Songs ADD COLUMN {name} {definition}"), [])?;
            }
        }

        // 4. Create Playlists table
        conn.execute(
            "CREATE TABLE IF NOT EXISTS Playlists (
                Id TEXT PRIMARY KEY,
                Title TEXT NOT NULL,
                Subtitle TEXT,
                Icon TEXT DEFAULT 'MusicNote2',
                Gradient TEXT,
                BannerColor TEXT,
                GameId TEXT,
                DateCreated TEXT NOT NULL
            );",
            [],
        )?;

        // 5. Create PlaylistSongs join table
        conn.execute(
            "CREATE TABLE IF NOT EXISTS PlaylistSongs (
                PlaylistId TEXT NOT NULL,
                SongId TEXT NOT NULL,
                SortOrder INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (PlaylistId, SongId),
                FOREIGN KEY (PlaylistId) REFERENCES Playlists(Id) ON DELETE CASCADE,
                FOREIGN KEY (SongId) REFERENCES Songs(Id) ON DELETE CASCADE
            );",
            [],
        )?;

        // 6. Seed default playlists if table is empty
        let playlist_count: i64 = conn.query_row("SELECT COUNT(*) FROM Playlists", [], |r| r.get(0))?;
        if playlist_count == 0 {
            Self::seed_playlists(conn)?;
        }

        // 7. Create Queue table
        conn.execute(
            "CREATE TABLE IF NOT EXISTS Queue (
                SongId TEXT PRIMARY KEY,
                SortOrder INTEGER NOT NULL,
                ShuffleOrder INTEGER,
                FOREIGN KEY (SongId) REFERENCES Songs(Id) ON DELETE CASCADE
            );",
            [],
        )?;

        if !Self::has_shuffle_order(conn)? {
            conn.execute("ALTER TABLE Queue ADD COLUMN ShuffleOrder INTEGER", [])?;
        }

        // Existing Songs columns remain the global defaults for old libraries.
        conn.execute_batch("CREATE TABLE IF NOT EXISTS SongSettings (
            SongId TEXT NOT NULL REFERENCES Songs(Id) ON DELETE CASCADE,
            GameId TEXT NOT NULL,
            InstrumentId TEXT NOT NULL DEFAULT '',
            Settings TEXT NOT NULL,
            PRIMARY KEY (SongId, GameId, InstrumentId)
        );")?;
        conn.execute_batch("CREATE TABLE IF NOT EXISTS LibraryFileIssues (
            Path TEXT PRIMARY KEY,
            Data TEXT NOT NULL
        );")?;
        conn.execute("INSERT OR IGNORE INTO LibraryMigrations (Id, AppliedAt) VALUES ('song-column-aliases-v1', ?1)",
            [Utc::now().to_rfc3339()])?;
        Self::migrate_marker_labels(conn)?;
        transaction.commit()
    }

    /// Applies inside the schema transaction, including to profiles copied by
    /// the previous migration version. Existing per-instrument offsets win.
    fn migrate_marker_labels(conn: &Connection) -> Result<(), rusqlite::Error> {
        let applied: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM LibraryMigrations WHERE Id = ?1)",
            [MARKER_LABEL_MIGRATION], |row| row.get(0))?;
        if applied { return Ok(()); }
        let suffix = regex::Regex::new(r"\s*\(([+-]?\d+)\)\s*$").unwrap();
        let songs = {
            let mut stmt = conn.prepare("SELECT Id, KeyChanges FROM Songs WHERE KeyChanges IS NOT NULL")?;
            let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for (id, json) in songs {
            if let Some(markers) = normalize_marker_labels(&json, &suffix) {
                conn.execute("UPDATE Songs SET KeyChanges = ?1 WHERE Id = ?2", params![markers, id])?;
            }
        }
        let profiles = {
            let mut stmt = conn.prepare("SELECT SongId, GameId, InstrumentId, Settings FROM SongSettings")?;
            let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?,
                row.get::<_, String>(2)?, row.get::<_, String>(3)?)))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for (song, game, instrument, json) in profiles {
            let Ok(mut settings) = serde_json::from_str::<Value>(&json) else { continue; };
            let Some(stored) = settings.get_mut("keyChanges") else { continue; };
            let Some(markers) = stored.as_str().and_then(|json| normalize_marker_labels(json, &suffix)) else { continue; };
            *stored = Value::String(markers);
            conn.execute("UPDATE SongSettings SET Settings = ?1 WHERE SongId = ?2 AND GameId = ?3 AND InstrumentId = ?4",
                params![settings.to_string(), song, game, instrument])?;
        }
        conn.execute("INSERT INTO LibraryMigrations (Id, AppliedAt) VALUES (?1, ?2)",
            params![MARKER_LABEL_MIGRATION, Utc::now().to_rfc3339()])?;
        Ok(())
    }

    /// Copy legacy technical settings once to every existing instrument. Shared
    /// metadata stays in Songs, which also remains the explicit global baseline.
    /// Run only after all game configs have loaded successfully; an empty target
    /// list leaves the upgrade pending so unavailable configs can be retried.
    pub fn migrate_legacy_song_settings(
        &self,
        contexts: &[SongSettingsContext],
        on_migration: impl FnOnce(),
    ) -> Result<usize, rusqlite::Error> {
        if contexts.is_empty() { return Ok(0); }
        for context in contexts {
            SongSettingsScope::Instrument { game_id: context.game_id.clone(), instrument_id: context.instrument_id.clone() }
                .validate().map_err(rusqlite::Error::InvalidParameterName)?;
        }
        let mut conn = self.conn.lock().unwrap();
        let transaction = conn.transaction()?;
        let applied: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM LibraryMigrations WHERE Id = ?1)",
            [LEGACY_SONG_SETTINGS_MIGRATION], |row| row.get(0))?;
        if applied { return Ok(0); }
        on_migration();
        let songs = {
            let mut stmt = transaction.prepare("SELECT Id, BaseKey, Key, Transpose, Speed, Bpm, DisabledTracks,
                MergeNotes, MergeMilliseconds, HoldNotes, TapThresholdMs,
                ChordDetectionMilliseconds, KeyChanges, EnableKeyChangeMarkers FROM Songs")?;
            let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, serde_json::json!({
                "baseKey": row.get::<_, Option<i32>>(1)?, "key": row.get::<_, i32>(2)?,
                "transpose": row.get::<_, Option<i32>>(3)?.unwrap_or(0), "speed": row.get::<_, Option<f64>>(4)?,
                "bpm": row.get::<_, Option<f64>>(5)?, "disabledTracks": row.get::<_, Option<String>>(6)?,
                "mergeNotes": row.get::<_, Option<bool>>(7)?, "mergeMilliseconds": row.get::<_, Option<u32>>(8)?,
                "holdNotes": row.get::<_, Option<bool>>(9)?, "tapThresholdMs": row.get::<_, Option<u32>>(10)?,
                "chordDetectionMilliseconds": row.get::<_, Option<u32>>(11)?,
                "keyChanges": row.get::<_, Option<String>>(12)?, "enableKeyChangeMarkers": row.get::<_, Option<bool>>(13)?,
            }))))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let mut count = 0;
        for context in contexts {
            for (id, legacy) in &songs {
                let mut settings = legacy.clone();
                // Preserve newer game/instrument overrides, including explicit nulls.
                let mut stmt = transaction.prepare("SELECT Settings FROM SongSettings WHERE SongId = ?1
                    AND GameId = ?2 AND (InstrumentId = '' OR InstrumentId = ?3) ORDER BY (InstrumentId = '') DESC")?;
                let rows = stmt.query_map(params![id, context.game_id, context.instrument_id], |row| row.get::<_, String>(0))?;
                for row in rows {
                    let patch: Value = serde_json::from_str(&row?).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
                    if !patch.is_object() { return Err(rusqlite::Error::InvalidParameterName("SongSettings must contain an object".into())); }
                    merge_json_object(&mut settings, &patch);
                }
                settings.as_object_mut().unwrap().retain(|key, _| TECHNICAL_SONG_FIELDS.contains(&key.as_str()));
                transaction.execute("INSERT INTO SongSettings (SongId, GameId, InstrumentId, Settings) VALUES (?1, ?2, ?3, ?4)
                    ON CONFLICT (SongId, GameId, InstrumentId) DO UPDATE SET Settings = excluded.Settings",
                    params![id, context.game_id, context.instrument_id, settings.to_string()])?;
                count += 1;
            }
        }
        transaction.execute("INSERT INTO LibraryMigrations (Id, AppliedAt) VALUES (?1, ?2)",
            params![LEGACY_SONG_SETTINGS_MIGRATION, Utc::now().to_rfc3339()])?;
        transaction.commit()?;
        Ok(count)
    }

    /// Apply only the fields offered in onboarding. Keep metadata, markers,
    /// track selections and all other per-song settings, including scoped ones.
    pub fn apply_onboarding_song_defaults(
        &self,
        defaults: &SongDefaults,
        song_settings: bool,
        note_settings: bool,
    ) -> Result<(), rusqlite::Error> {
        if !song_settings && !note_settings { return Ok(()); }
        let mut patches = Vec::new();
        for song in self.get_all_songs()? {
            let mut patch = serde_json::json!({});
            if song_settings {
                let detected = if defaults.auto_detect_base_key {
                    std::fs::read(&song.path).ok()
                        .and_then(|bytes| crate::midi::parser::parse_midi_bytes(&bytes).ok())
                        .and_then(|parsed| crate::midi::detect::detect_key_changes(&parsed).first().map(|marker| marker.key_offset as i32))
                } else { None };
                patch["baseKey"] = Value::from(detected.unwrap_or(defaults.default_base_key_offset));
                patch["key"] = Value::from(if detected.is_some() { 0 } else { defaults.default_key_offset });
                patch["transpose"] = Value::from(defaults.transpose_mode_int());
                patch["speed"] = Value::from(defaults.default_speed);
            }
            if note_settings {
                patch["holdNotes"] = Value::from(defaults.default_hold_notes);
                patch["tapThresholdMs"] = Value::from(defaults.default_tap_threshold_ms);
                patch["mergeNotes"] = Value::from(defaults.default_merge_notes);
                patch["mergeMilliseconds"] = Value::from(defaults.default_merge_tolerance_ms);
            }
            patches.push((song.id, patch));
        }
        let mut conn = self.conn.lock().unwrap();
        let transaction = conn.transaction()?;
        for (id, patch) in patches {
            // Clear only these overridden fields at every scope, otherwise a
            // migrated instrument's Hold Notes would mask the new default.
            Self::write_song_settings_patch(&transaction, &id, &SongSettingsScope::Global, &patch)?;
        }
        transaction.commit()
    }

    /// Resolve global defaults, then game settings, then instrument settings.
    pub fn resolve_song_settings(&self, songs: Vec<SongRecord>, context: Option<&SongSettingsContext>) -> Result<Vec<SongRecord>, rusqlite::Error> {
        let Some(context) = context else { return Ok(songs); };
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT SongId, Settings FROM SongSettings
            WHERE GameId = ?1 AND (InstrumentId = '' OR InstrumentId = ?2)
            ORDER BY (InstrumentId = '') DESC")?;
        let mut patches = std::collections::HashMap::<String, Vec<Value>>::new();
        for row in stmt.query_map(params![context.game_id, context.instrument_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })? {
            let (id, json) = row?;
            let patch = serde_json::from_str(&json).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            patches.entry(id).or_default().push(patch);
        }
        songs.into_iter().map(|song| {
            let Some(patches) = patches.get(&song.id) else { return Ok(song); };
            let mut resolved = serde_json::to_value(&song).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            for patch in patches { merge_json_object(&mut resolved, patch); }
            let mut result: SongRecord = serde_json::from_value(resolved)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            // Game/instrument settings cannot override a library or queue position.
            result.sort_order = song.sort_order;
            result.shuffle_order = song.shuffle_order;
            Ok(result)
        }).collect()
    }

    pub fn update_song_settings_scoped(&self, id: &str, settings: &SongSettingsUpdate, scope: &SongSettingsScope) -> Result<(), rusqlite::Error> {
        let mut patch = serde_json::json!({
            "key": settings.key, "baseKey": settings.base_key, "transpose": settings.transpose,
            "disabledTracks": settings.disabled_tracks, "keyChanges": settings.key_changes,
        });
        for (key, value) in [
            ("speed", settings.speed.map(Value::from)),
            ("holdNotes", settings.hold_notes.map(Value::from)),
            ("tapThresholdMs", settings.tap_threshold_ms.map(Value::from)),
            ("chordDetectionMilliseconds", settings.chord_detection_milliseconds.map(Value::from)),
            ("enableKeyChangeMarkers", settings.enable_key_change_markers.map(Value::from)),
        ] {
            if let Some(value) = value { patch[key] = value; }
        }
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        Self::write_song_settings_patch(&tx, id, scope, &patch)?;
        tx.commit()
    }

    pub fn update_song_details_scoped(&self, id: &str, details: &SongDetailsUpdate, album_id: Option<&str>, scope: &SongSettingsScope) -> Result<(), rusqlite::Error> {
        self.update_song_details_with_cleanup(id, details, album_id, scope, |_| Ok(()))
    }

    fn write_song_details(conn: &Connection, song: &SongRecord, details: &SongDetailsUpdate, album_id: Option<&str>) -> rusqlite::Result<()> {
        if details.title.is_none() && details.artist.is_none() && details.album.is_none()
            && details.image_path.is_none() && !details.remove_cover { return Ok(()); }
        let new_album = match (album_id, details.album.as_deref()) {
            (None, Some(name)) if !name.is_empty() => Some(Self::album_id(conn, name,
                details.artist.as_deref().or(song.artist.as_deref()))?),
            _ => None,
        };
        conn.execute("UPDATE Songs SET Title = COALESCE(?1, Title),
            Artist = CASE WHEN ?2 IS NULL THEN Artist ELSE NULLIF(?2, '') END,
            Album = CASE WHEN ?3 IS NULL THEN Album ELSE NULLIF(?3, '') END,
            AlbumId = CASE WHEN ?3 IS NULL THEN AlbumId ELSE ?4 END,
            ImagePath = CASE WHEN ?6 THEN NULL ELSE COALESCE(?5, ImagePath) END WHERE Id = ?7",
            params![details.title, details.artist, details.album, album_id.or(new_album.as_deref()),
                details.image_path, details.remove_cover, song.id])?;
        SongProvenance::record_edit(conn, song, details)
    }

    pub fn update_song_details_with_cleanup(&self, id: &str, details: &SongDetailsUpdate, album_id: Option<&str>,
        scope: &SongSettingsScope, recycle: impl FnOnce(&SongRecord) -> std::io::Result<()>) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let old = tx.query_row(&format!("SELECT {SONG_SELECT_COLUMNS} FROM Songs s WHERE s.Id = ?1"), [id], song_from_row)?;
        Self::write_song_details(&tx, &old, details, album_id)?;
        let patch = serde_json::json!({
            "baseKey": details.base_key, "key": details.key, "transpose": details.transpose,
            "bpm": details.bpm, "speed": details.speed, "mergeNotes": details.merge_notes,
            "mergeMilliseconds": details.merge_milliseconds, "holdNotes": details.hold_notes,
            "tapThresholdMs": details.tap_threshold_ms,
            "enableKeyChangeMarkers": details.enable_key_change_markers,
        });
        Self::write_song_settings_patch(&tx, id, scope, &patch)?;
        if details.remove_cover && old.image_path.is_some() {
            let shared: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM Songs WHERE ImagePath = ?1 COLLATE NOCASE
                UNION ALL SELECT 1 FROM Albums WHERE CoverArtPath = ?1 COLLATE NOCASE)", [&old.image_path], |row| row.get(0))?;
            if !shared { recycle(&old).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?; }
        }
        tx.commit()
    }

    fn write_song_settings_patch(conn: &Connection, id: &str, scope: &SongSettingsScope, patch: &Value) -> Result<(), rusqlite::Error> {
        scope.validate().map_err(rusqlite::Error::InvalidParameterName)?;
        let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM Songs WHERE Id = ?1)", [id], |row| row.get(0))?;
        if !exists { return Err(rusqlite::Error::QueryReturnedNoRows); }
        let (game_id, instrument_id) = match scope {
            SongSettingsScope::Global => ("", ""),
            SongSettingsScope::Game { game_id } => (game_id.as_str(), ""),
            SongSettingsScope::Instrument { game_id, instrument_id } => (game_id.as_str(), instrument_id.as_str()),
        };
        if matches!(scope, SongSettingsScope::Global) {
            // Keys are internal, typed payload fields; identifiers never come from user input.
            for (key, value) in patch.as_object().unwrap() {
                let sql_value = match value {
                    Value::Null => rusqlite::types::Value::Null,
                    Value::Bool(v) => rusqlite::types::Value::Integer(i64::from(*v)),
                    Value::Number(v) => rusqlite::types::Value::Real(v.as_f64().unwrap()),
                    Value::String(v) => rusqlite::types::Value::Text(v.clone()),
                    _ => return Err(rusqlite::Error::InvalidParameterName(key.clone())),
                };
                conn.execute(&format!("UPDATE Songs SET {key} = ?1 WHERE Id = ?2"), params![sql_value, id])?;
            }
        } else {
            let stored: Option<String> = conn.query_row("SELECT Settings FROM SongSettings WHERE SongId = ?1 AND GameId = ?2 AND InstrumentId = ?3",
                params![id, game_id, instrument_id], |row| row.get(0)).optional()?;
            let mut settings = stored.map(|json| serde_json::from_str::<Value>(&json))
                .transpose().map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?
                .unwrap_or_else(|| serde_json::json!({}));
            merge_json_object(&mut settings, patch);
            conn.execute("INSERT INTO SongSettings (SongId, GameId, InstrumentId, Settings) VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT (SongId, GameId, InstrumentId) DO UPDATE SET Settings = excluded.Settings",
                params![id, game_id, instrument_id, settings.to_string()])?;
        }
        // A broad save applies its edited fields to all instruments in that scope.
        // Keep unrelated Studio settings (tracks and key markers) intact.
        if !matches!(scope, SongSettingsScope::Instrument { .. }) {
            let mut stmt = conn.prepare("SELECT GameId, InstrumentId, Settings FROM SongSettings
                WHERE SongId = ?1 AND GameId != '' AND (?2 = '' OR (GameId = ?2 AND InstrumentId != ''))")?;
            let rows = stmt.query_map(params![id, game_id], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            for (game, instrument, json) in rows {
                let mut settings: Value = serde_json::from_str(&json).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
                for key in patch.as_object().unwrap().keys() { settings.as_object_mut().unwrap().remove(key); }
                if settings.as_object().unwrap().is_empty() {
                    conn.execute("DELETE FROM SongSettings WHERE SongId = ?1 AND GameId = ?2 AND InstrumentId = ?3", params![id, game, instrument])?;
                } else {
                    conn.execute("UPDATE SongSettings SET Settings = ?4 WHERE SongId = ?1 AND GameId = ?2 AND InstrumentId = ?3", params![id, game, instrument, settings.to_string()])?;
                }
            }
        }
        Ok(())
    }

    // Read once when moving preferences from older rewrite builds to settings.json.
    pub fn legacy_app_settings(&self) -> Result<Option<Value>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        Self::read_legacy_app_settings(&conn)
    }

    fn read_legacy_app_settings(conn: &Connection) -> rusqlite::Result<Option<Value>> {
        let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'AppSettings')", [], |row| row.get(0))?;
        if !exists { return Ok(None); }
        let raw: Option<String> = conn.query_row("SELECT Value FROM AppSettings WHERE Key = 'renderer'", [], |row| row.get(0)).optional()?;
        raw.map(|raw| {
            let value: Value = serde_json::from_str(&raw).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            if !value.is_object() { return Err(rusqlite::Error::InvalidParameterName("Legacy preferences must contain an object".into())); }
            Ok(value)
        }).transpose()
    }

    /// Retire only the verified renderer row. Other keys may belong to a different version.
    pub(crate) fn remove_legacy_app_settings(&self, expected: &Value) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let Some(current) = Self::read_legacy_app_settings(&tx)? else {
            return Ok(()); // Cleanup already committed on the previous launch.
        };
        if &current != expected {
            return Err(rusqlite::Error::InvalidParameterName(
                "AppSettings changed during the upgrade. Both versions were kept.".into(),
            ));
        }
        tx.execute("DELETE FROM AppSettings WHERE Key = 'renderer'", [])?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM AppSettings)", [], |row| row.get::<_, bool>(0))? {
            tx.execute("DROP TABLE AppSettings", [])?;
        }
        tx.commit()
    }

    pub fn canonical_song_id(&self, id: &str) -> Result<Option<String>, rusqlite::Error> {
        self.conn.lock().unwrap().query_row("SELECT Id FROM Songs WHERE lower(Id) = lower(?1)", [id], |row| row.get(0)).optional()
    }

    /// Preserve an existing rewrite queue. Legacy GUIDs may use different casing.
    pub fn import_legacy_queue(&self, ids: &str) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().unwrap();
        let transaction = conn.transaction()?;
        let count: i64 = transaction.query_row("SELECT COUNT(*) FROM Queue", [], |row| row.get(0))?;
        if count == 0 {
            for (index, id) in ids.split([',', ';']).map(str::trim).filter(|id| !id.is_empty()).enumerate() {
                transaction.execute("INSERT OR IGNORE INTO Queue (SongId, SortOrder) SELECT Id, ?2 FROM Songs WHERE lower(Id) = lower(?1)", params![id, index as i64])?;
            }
        }
        transaction.commit()
    }

    /// Retrieve all songs from database with active missing-file check
    pub fn get_all_songs(&self) -> Result<Vec<SongRecord>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {SONG_SELECT_COLUMNS} FROM Songs s ORDER BY s.DateAdded DESC"
        ))?;
        let songs = stmt.query_map([], song_from_row)?.collect();
        songs
    }

    /// Find song by ID
    pub fn get_song_by_id(&self, id: &str) -> Result<Option<SongRecord>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {SONG_SELECT_COLUMNS} FROM Songs s WHERE s.Id = ?1"
        ))?;
        stmt.query_row([id], song_from_row).optional()
    }

    /// Find song by file path
    pub fn get_song_by_path(&self, path: &str) -> Result<Option<SongRecord>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {SONG_SELECT_COLUMNS} FROM Songs s WHERE s.Path = ?1"
        ))?;
        stmt.query_row([path], song_from_row).optional()
    }

    /// Find song by SHA-256 hash
    pub fn get_song_by_hash(&self, hash: &str) -> Result<Option<SongRecord>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {SONG_SELECT_COLUMNS} FROM Songs s WHERE s.FileHash = ?1"
        ))?;
        stmt.query_row([hash], song_from_row).optional()
    }

    /// Insert a new song or update an existing one
    pub fn upsert_song(&self, song: &SongRecord) -> Result<(), rusqlite::Error> {
        let mut connection = self.conn.lock().unwrap();
        let conn = connection.transaction()?;
        // Legacy EF databases only guarantee that Id is unique; Path has no
        // UNIQUE constraint. Resolve the existing path's ID in the same statement
        // so rescanning preserves references without requiring a schema rebuild.
        conn.execute(
            "INSERT INTO Songs (
                Id, BaseKey, Key, Path, FileHash, Title, Artist, Album, AlbumId, DateAdded,
                Transpose, Speed, Bpm, DisabledTracks, MergeNotes, MergeMilliseconds, HoldNotes,
                ImagePath, CachedDurationMs, CachedNativeBpm, ChordDetectionMilliseconds,
                KeyChanges, EnableKeyChangeMarkers, TapThresholdMs
            ) VALUES (
                COALESCE((SELECT Id FROM Songs WHERE Path = ?4 LIMIT 1), ?1),
                ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
                ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                ?18, ?19, ?20, ?21,
                ?22, ?23, ?24
            )
            ON CONFLICT(Id) DO UPDATE SET
                Path = excluded.Path,
                FileHash = excluded.FileHash,
                Title = COALESCE(excluded.Title, Songs.Title),
                Artist = COALESCE(excluded.Artist, Songs.Artist),
                Album = COALESCE(excluded.Album, Songs.Album),
                AlbumId = COALESCE(excluded.AlbumId, Songs.AlbumId),
                CachedDurationMs = COALESCE(excluded.CachedDurationMs, Songs.CachedDurationMs),
                CachedNativeBpm = COALESCE(excluded.CachedNativeBpm, Songs.CachedNativeBpm)",
            params![
                song.id,
                song.base_key,
                song.key,
                song.path,
                song.file_hash,
                song.title,
                song.artist,
                song.album,
                song.album_id,
                song.date_added,
                song.transpose,
                song.speed,
                song.bpm,
                song.disabled_tracks,
                song.merge_notes.map(|b| if b { 1 } else { 0 }),
                song.merge_milliseconds,
                song.hold_notes.map(|b| if b { 1 } else { 0 }),
                song.image_path,
                song.cached_duration_ms,
                song.cached_native_bpm,
                song.chord_detection_milliseconds,
                song.key_changes,
                song.enable_key_change_markers.map(|b| if b { 1 } else { 0 }),
                song.tap_threshold_ms,
            ],
        )?;
        if let Some(provenance) = &song.provenance {
            conn.execute("INSERT OR IGNORE INTO SongSettings (SongId, GameId, InstrumentId, Settings)
                SELECT Id, '', '', json_object('metadata', json(?2)) FROM Songs WHERE Id = ?1",
                params![song.id, serde_json::json!(provenance).to_string()])?;
        }
        conn.commit()
    }

    /// Only update file-derived fields. A global settings save would also
    /// clear the user's game and instrument overrides.
    pub(super) fn refresh_song_file(
        &self,
        song: &mut SongRecord,
        meta: &super::metadata::ExtractedMetadata,
    ) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        song.base_key = conn.query_row(
            "UPDATE Songs SET FileHash = ?1, CachedDurationMs = ?2, CachedNativeBpm = ?3,
                BaseKey = CASE WHEN FileHash <> '' AND FileHash COLLATE NOCASE <> ?1
                               THEN COALESCE(?4, BaseKey) ELSE BaseKey END
             WHERE Id = ?5 RETURNING BaseKey",
            params![meta.file_hash, meta.duration_ms, meta.native_bpm, meta.detected_key_offset, song.id],
            |row| row.get(0),
        )?;
        song.file_hash = Some(meta.file_hash.clone());
        song.cached_duration_ms = Some(meta.duration_ms);
        song.cached_native_bpm = Some(meta.native_bpm);
        song.is_missing = false;
        Ok(())
    }

    /// Relink a moved file without replacing its song ID or cascading saved settings.
    pub fn update_song_path(&self, id: &str, path: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("UPDATE Songs SET Path = ?1 WHERE Id = ?2", params![path, id])?;
        Ok(())
    }

    /// Auto-persist per-song settings (key, transpose, disabled tracks, key changes)
    pub fn update_song_settings(&self, id: &str, settings: &SongSettingsUpdate) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE Songs SET
                Key = ?1,
                BaseKey = ?2,
                Transpose = ?3,
                DisabledTracks = ?4,
                KeyChanges = ?5,
                Speed = COALESCE(?6, Speed),
                HoldNotes = COALESCE(?7, HoldNotes),
                EnableKeyChangeMarkers = COALESCE(?8, EnableKeyChangeMarkers),
                TapThresholdMs = COALESCE(?9, TapThresholdMs),
                ChordDetectionMilliseconds = COALESCE(?10, ChordDetectionMilliseconds)
             WHERE Id = ?11",
            params![
                settings.key,
                settings.base_key,
                settings.transpose,
                settings.disabled_tracks,
                settings.key_changes,
                settings.speed,
                settings.hold_notes.map(|b| if b { 1 } else { 0 }),
                settings.enable_key_change_markers.map(|b| if b { 1 } else { 0 }),
                settings.tap_threshold_ms,
                settings.chord_detection_milliseconds,
                id
            ],
        )?;
        Ok(())
    }

    /// Apply a verified match without overwriting any field edited after it was indexed.
    pub fn apply_source_details(&self, id: &str, hash: &str, metadata: &SongMetadataUpdate,
        downloaded_from: Option<&str>) -> rusqlite::Result<bool> {
        let mut connection = self.conn.lock().unwrap();
        let tx = connection.transaction()?;
        let Some(song) = tx.query_row(&format!("SELECT {SONG_SELECT_COLUMNS} FROM Songs s WHERE s.Id = ?1 AND s.FileHash = ?2"),
            params![id, hash], song_from_row).optional()? else { return Ok(false); };
        let mut origin = song.provenance.clone().unwrap_or_else(|| SongProvenance::infer(&song));
        if let Some(source) = downloaded_from {
            origin.downloaded_from = Some(source.to_owned());
            if song.provenance.is_none() {
                // A pre-existing download may already contain the source's values.
                if song.title.is_some() && song.title == metadata.title { origin.title = Editor::Source; }
                if song.artist.is_some() && song.artist == metadata.artist { origin.artist = Editor::Source; }
                if song.album.is_some() && song.album == metadata.album { origin.album = Editor::Source; }
                if song.image_path.as_deref().is_some_and(|path|
                    Path::new(path).file_stem() == Path::new(&song.path).file_stem()) { origin.cover = Editor::Source; }
                let fields = [origin.title, origin.artist, origin.album, origin.cover];
                if !fields.contains(&Editor::User) && fields.contains(&Editor::Source) {
                    origin.last_edited_by = Editor::Source;
                }
            }
        }
        fn field(value: &Option<String>, proposed: &Option<String>, owner: &mut Editor) -> Option<String> {
            if *owner == Editor::User { return None; }
            let proposed = proposed.as_deref()?.trim();
            if proposed.is_empty() || (*owner == Editor::Source && value.as_deref() == Some(proposed)) { return None; }
            *owner = Editor::Source;
            Some(proposed.to_owned())
        }
        let title = field(&song.title, &metadata.title, &mut origin.title);
        let artist = field(&song.artist, &metadata.artist, &mut origin.artist);
        let album = field(&song.album, &metadata.album, &mut origin.album);
        let image = if song.image_path.is_none() || (!song.image_missing && origin.cover == Editor::Source) {
            field(&song.image_path, &metadata.image_path, &mut origin.cover)
        } else { None };
        let changed = title.is_some() || artist.is_some() || album.is_some() || image.is_some();
        if changed {
            let album_id = album.as_deref().map(|name|
                Self::album_id(&tx, name, artist.as_deref().or(song.artist.as_deref()))).transpose()?;
            tx.execute("UPDATE Songs SET Title = COALESCE(?1, Title), Artist = COALESCE(?2, Artist),
                Album = COALESCE(?3, Album), AlbumId = COALESCE(?4, AlbumId), ImagePath = COALESCE(?5, ImagePath)
                WHERE Id = ?6", params![title, artist, album, album_id, image, id])?;
            origin.last_edited_by = Editor::Source;
        }
        if song.provenance.as_ref() == Some(&origin) && !changed { return Ok(false); }
        origin.save(&tx, id)?;
        tx.commit()?;
        Ok(true)
    }

    /// Explicit save from Edit Song Details dialog
    pub fn update_song_metadata(&self, id: &str, metadata: &SongMetadataUpdate) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE Songs SET
                Title = COALESCE(?1, Title),
                Artist = COALESCE(?2, Artist),
                Album = COALESCE(?3, Album),
                AlbumId = COALESCE(?4, AlbumId),
                Bpm = COALESCE(?5, Bpm),
                ImagePath = COALESCE(?6, ImagePath)
             WHERE Id = ?7",
            params![
                metadata.title,
                metadata.artist,
                metadata.album,
                metadata.album_id,
                metadata.bpm,
                metadata.image_path,
                id
            ],
        )?;
        Ok(())
    }

    /// Save the complete editor draft atomically, including clearing a BPM override.
    pub fn update_song_details(&self, id: &str, details: &SongDetailsUpdate, album_id: Option<&str>) -> Result<(), rusqlite::Error> {
        let mut connection = self.conn.lock().unwrap();
        let conn = connection.transaction()?;
        let old = conn.query_row(&format!("SELECT {SONG_SELECT_COLUMNS} FROM Songs s WHERE s.Id = ?1"), [id], song_from_row)?;
        Self::write_song_details(&conn, &old, details, album_id)?;
        conn.execute(
            "UPDATE Songs SET BaseKey = ?1, Key = ?2, Transpose = ?3, Bpm = ?4,
                Speed = ?5, MergeNotes = ?6, MergeMilliseconds = ?7, HoldNotes = ?8,
                EnableKeyChangeMarkers = ?9, TapThresholdMs = ?10 WHERE Id = ?11",
            params![details.base_key,
                details.key, details.transpose, details.bpm, details.speed, details.merge_notes,
                details.merge_milliseconds, details.hold_notes,
                details.enable_key_change_markers, details.tap_threshold_ms, id],
        )?;
        conn.commit()
    }

    /// Delete song from database
    pub fn delete_song(&self, id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM Songs WHERE Id = ?1", [id])?;
        Ok(())
    }

    // --- Albums ---

    /// Gets or creates album by title and returns its ID
    pub fn get_or_create_album(&self, title: &str, artist: Option<&str>) -> Result<String, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        Self::album_id(&conn, title, artist)
    }

    fn album_id(conn: &Connection, title: &str, artist: Option<&str>) -> rusqlite::Result<String> {
        let existing: Option<String> = conn
            .query_row("SELECT Id FROM Albums WHERE Title = ?1", [title], |r| r.get(0))
            .optional()?;

        if let Some(id) = existing {
            return Ok(id);
        }

        let new_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO Albums (Id, Title, Artist, DateAdded) VALUES (?1, ?2, ?3, ?4)",
            params![new_id, title, artist, now],
        )?;

        Ok(new_id)
    }

    pub fn get_albums(&self) -> Result<Vec<AlbumRecord>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT Id, Title, Artist, CoverArtPath, ReleaseYear, DateAdded FROM Albums ORDER BY Title ASC")?;
        let rows = stmt.query_map([], |row| {
            Ok(AlbumRecord {
                id: row.get(0)?,
                title: row.get(1)?,
                artist: row.get(2)?,
                cover_art_path: row.get(3)?,
                release_year: row.get(4)?,
                date_added: row.get(5)?,
            })
        })?;

        let mut albums = Vec::new();
        for r in rows {
            albums.push(r?);
        }
        Ok(albums)
    }

    // --- Playlists ---

    fn playlist_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PlaylistRecord> {
        Ok(PlaylistRecord {
            id: row.get(0)?,
            title: row.get(1)?,
            subtitle: row.get(2)?,
            icon: row.get(3)?,
            gradient: row.get(4)?,
            banner_color: row.get(5)?,
            game_id: row.get(6)?,
            date_created: row.get(7)?,
            song_count: row.get::<_, i64>(8)? as usize,
        })
    }

    pub fn get_playlists(&self) -> Result<Vec<PlaylistRecord>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT p.Id, p.Title, p.Subtitle, p.Icon, p.Gradient, p.BannerColor, p.GameId, p.DateCreated,
                    COUNT(ps.SongId) as SongCount
             FROM Playlists p
             LEFT JOIN PlaylistSongs ps ON p.Id = ps.PlaylistId
             GROUP BY p.Id
             ORDER BY p.DateCreated ASC",
        )?;

        let rows = stmt.query_map([], Self::playlist_from_row)?;

        let mut playlists = Vec::new();
        for r in rows {
            playlists.push(r?);
        }
        Ok(playlists)
    }

    pub fn create_playlist_with_details(
        &self,
        title: &str,
        subtitle: Option<&str>,
        icon: Option<&str>,
        gradient: Option<&str>,
        banner_color: Option<&str>,
    ) -> Result<PlaylistRecord, rusqlite::Error> {
        let trimmed_title = title.trim();
        if trimmed_title.is_empty() {
            return Err(rusqlite::Error::InvalidParameterName("Playlist title cannot be empty".into()));
        }
        let normalized_subtitle = subtitle.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let icon_str = icon.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("MusicNote2");
        let gradient_str = gradient.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("linear-gradient(135deg, #1DB954 0%, #0d9488 100%)");
        let banner_str = banner_color.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("rgba(29, 185, 84, 0.45)");

        let conn = self.conn.lock().unwrap();
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        conn.execute(
            "INSERT INTO Playlists (Id, Title, Subtitle, Icon, Gradient, BannerColor, DateCreated)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, trimmed_title, normalized_subtitle, icon_str, gradient_str, banner_str, now],
        )?;

        Ok(PlaylistRecord {
            id,
            title: trimmed_title.to_string(),
            subtitle: normalized_subtitle,
            icon: Some(icon_str.to_string()),
            gradient: Some(gradient_str.to_string()),
            banner_color: Some(banner_str.to_string()),
            game_id: None,
            date_created: now,
            song_count: 0,
        })
    }

    pub fn create_playlist(&self, title: &str, icon: Option<&str>, banner_color: Option<&str>) -> Result<PlaylistRecord, rusqlite::Error> {
        self.create_playlist_with_details(title, None, icon, None, banner_color)
    }

    pub fn update_playlist(
        &self,
        id: &str,
        title: &str,
        subtitle: Option<&str>,
        icon: Option<&str>,
        gradient: Option<&str>,
        banner_color: Option<&str>,
    ) -> Result<PlaylistRecord, rusqlite::Error> {
        if id == LIKED_SONGS_PLAYLIST_ID {
            return Err(rusqlite::Error::InvalidParameterName("Built-in playlist cannot be modified".into()));
        }
        let trimmed_title = title.trim();
        if trimmed_title.is_empty() {
            return Err(rusqlite::Error::InvalidParameterName("Playlist title cannot be empty".into()));
        }
        let normalized_subtitle = subtitle.map(str::trim).filter(|s| !s.is_empty());
        let normalized_icon = icon.map(str::trim).filter(|s| !s.is_empty());
        let normalized_gradient = gradient.map(str::trim).filter(|s| !s.is_empty());
        let normalized_banner = banner_color.map(str::trim).filter(|s| !s.is_empty());

        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE Playlists
             SET Title = ?1,
                 Subtitle = ?2,
                 Icon = COALESCE(?3, Icon),
                 Gradient = COALESCE(?4, Gradient),
                 BannerColor = COALESCE(?5, BannerColor)
             WHERE Id = ?6",
            params![trimmed_title, normalized_subtitle, normalized_icon, normalized_gradient, normalized_banner, id],
        )?;
        if changed == 0 {
            return Err(rusqlite::Error::InvalidParameterName("Playlist does not exist".into()));
        }

        conn.query_row(
            "SELECT p.Id, p.Title, p.Subtitle, p.Icon, p.Gradient, p.BannerColor, p.GameId, p.DateCreated,
                    COUNT(ps.SongId) as SongCount
             FROM Playlists p
             LEFT JOIN PlaylistSongs ps ON p.Id = ps.PlaylistId
             WHERE p.Id = ?1
             GROUP BY p.Id",
            [id],
            Self::playlist_from_row,
        )
    }

    pub fn delete_playlist(&self, id: &str) -> Result<(), rusqlite::Error> {
        if id == LIKED_SONGS_PLAYLIST_ID {
            return Err(rusqlite::Error::InvalidParameterName("Built-in playlist cannot be deleted".into()));
        }
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute("DELETE FROM Playlists WHERE Id = ?1", [id])?;
        if changed == 0 {
            return Err(rusqlite::Error::InvalidParameterName("Playlist does not exist".into()));
        }
        Ok(())
    }

    pub fn add_to_playlist(&self, playlist_id: &str, song_id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let max_order: i32 = conn
            .query_row(
                "SELECT COALESCE(MAX(SortOrder), 0) FROM PlaylistSongs WHERE PlaylistId = ?1",
                [playlist_id],
                |r| r.get(0),
            )?;
        let next_order = max_order + 1;

        conn.execute(
            "INSERT OR IGNORE INTO PlaylistSongs (PlaylistId, SongId, SortOrder) VALUES (?1, ?2, ?3)",
            params![playlist_id, song_id, next_order],
        )?;
        Ok(())
    }

    pub fn remove_from_playlist(&self, playlist_id: &str, song_id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM PlaylistSongs WHERE PlaylistId = ?1 AND SongId = ?2",
            params![playlist_id, song_id],
        )?;
        Ok(())
    }

    /// Replace visible members' ordering without dropping hidden or missing files.
    pub fn reorder_playlist(&self, playlist_id: &str, song_ids: &[String]) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM Playlists WHERE Id = ?1)",
            [playlist_id], |row| row.get(0))?;
        if !exists {
            return Err(rusqlite::Error::InvalidParameterName("Playlist does not exist".into()));
        }
        let existing = {
            let mut stmt = tx.prepare("SELECT SongId FROM PlaylistSongs WHERE PlaylistId = ?1 ORDER BY SortOrder, SongId")?;
            let rows = stmt.query_map([playlist_id], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let existing_ids: std::collections::HashSet<_> = existing.iter().collect();
        let selected: std::collections::HashSet<_> = song_ids.iter().collect();
        if selected.len() != song_ids.len() || song_ids.iter().any(|id| !existing_ids.contains(id)) {
            return Err(rusqlite::Error::InvalidParameterName("Reordered songs must be unique playlist members".into()));
        }
        let mut reordered = song_ids.iter();
        for (index, id) in existing.iter().enumerate() {
            let id = if selected.contains(id) { reordered.next().unwrap() } else { id };
            tx.execute("UPDATE PlaylistSongs SET SortOrder = ?3 WHERE PlaylistId = ?1 AND SongId = ?2",
                params![playlist_id, id, index as i64])?;
        }
        tx.commit()
    }

    pub fn get_playlist_songs(&self, playlist_id: &str) -> Result<Vec<SongRecord>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {SONG_SELECT_COLUMNS}
             FROM Songs s
             INNER JOIN PlaylistSongs ps ON s.Id = ps.SongId
             WHERE ps.PlaylistId = ?1
             ORDER BY ps.SortOrder ASC"
        ))?;
        let songs = stmt.query_map([playlist_id], song_from_row)?.collect();
        songs
    }

    // --- Queue ---

    pub fn get_queue_songs(&self) -> Result<Vec<SongRecord>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {SONG_SELECT_COLUMNS}, q.ShuffleOrder
             FROM Songs s
             INNER JOIN Queue q ON s.Id = q.SongId
             ORDER BY q.SortOrder ASC"
        ))?;
        let songs = stmt.query_map([], |row| {
            let mut song = song_from_row(row)?;
            song.shuffle_order = row.get(26)?;
            Ok(song)
        })?.collect();
        songs
    }

    pub fn add_to_queue(&self, song_ids: &[String]) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().unwrap();
        let max_order: i32 = conn
            .query_row("SELECT COALESCE(MAX(SortOrder), 0) FROM Queue", [], |r| r.get(0))?;

        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare("INSERT INTO Queue (SongId, SortOrder) VALUES (?1, ?2)
                ON CONFLICT(SongId) DO UPDATE SET SortOrder = excluded.SortOrder")?;
            for (idx, song_id) in song_ids.iter().enumerate() {
                stmt.execute(params![song_id, max_order + 1 + (idx as i32)])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove_from_queue(&self, song_ids: &[String]) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare("DELETE FROM Queue WHERE SongId = ?1")?;
            for song_id in song_ids {
                stmt.execute([song_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn clear_queue(&self) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM Queue", [])?;
        Ok(())
    }

    pub fn reorder_queue(&self, song_ids: &[String]) -> Result<(), rusqlite::Error> {
        self.set_queue(song_ids)
    }
}
