//! Persist custom and shuffled positions independently of the order used for scanning and playback.
use super::LibraryDatabase;
use chrono::Utc;
use rusqlite::{params, Connection, Error, OpenFlags};
use std::collections::{HashMap, HashSet};

const ORDER_MIGRATION: &str = "library-and-shuffle-order-v1";

fn imported(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM LibraryMigrations WHERE Id = ?1)",
        [ORDER_MIGRATION],
        |row| row.get(0),
    )
}

#[derive(PartialEq)]
struct Positions {
    songs: HashMap<String, Option<i64>>,
    queue: HashMap<String, Option<i64>>,
    normal: Vec<(String, i64)>,
}

impl Positions {
    fn read(conn: &Connection) -> rusqlite::Result<Self> {
        let songs = conn
            .prepare("SELECT Id, SortOrder FROM Songs")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut queue = HashMap::new();
        let mut normal = Vec::new();
        let mut stmt = conn.prepare(
            "SELECT SongId, SortOrder, ShuffleOrder FROM Queue ORDER BY SortOrder, SongId",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            queue.insert(id.clone(), row.get(2)?);
            normal.push((id, row.get(1)?));
        }
        Ok(Self {
            songs,
            queue,
            normal,
        })
    }

    fn apply(&mut self, library: &[String], shuffled: &[String]) {
        // Preserve all rows, even if a file is temporarily missing or blocked.
        set_ranks(&mut self.songs, library);
        let mut next = set_ranks(&mut self.queue, shuffled);
        if !shuffled.is_empty() {
            for (id, _) in &self.normal {
                if let Some(slot @ None) = self.queue.get_mut(id) {
                    *slot = Some(next);
                    next += 1;
                }
            }
        }
    }

    fn save(&self, conn: &Connection) -> rusqlite::Result<()> {
        for (ranks, sql) in [
            (&self.songs, "UPDATE Songs SET SortOrder = ?1 WHERE Id = ?2"),
            (
                &self.queue,
                "UPDATE Queue SET ShuffleOrder = ?1 WHERE SongId = ?2",
            ),
        ] {
            let mut stmt = conn.prepare(sql)?;
            for (id, rank) in ranks {
                if let Some(rank) = rank {
                    stmt.execute(params![rank, id])?;
                }
            }
        }
        if Self::read(conn)? != *self {
            return Err(Error::InvalidParameterName(
                "Saved library or queue positions failed verification".into(),
            ));
        }
        Ok(())
    }
}

fn set_ranks(rows: &mut HashMap<String, Option<i64>>, ids: &[String]) -> i64 {
    for rank in rows.values_mut() {
        *rank = None;
    }
    let (mut next, mut repeated, mut stale) = (0, 0, 0);
    for id in ids {
        match rows.get_mut(id) {
            Some(slot @ None) => {
                *slot = Some(next);
                next += 1;
            }
            Some(Some(_)) => repeated += 1,
            None => stale += 1,
        }
    }
    if repeated + stale > 0 {
        log::info!("Migrated {next} positions, ignoring {repeated} repeated and {stale} stale IDs");
    }
    next
}

impl LibraryDatabase {
    /// The marker and both orderings commit together. A retry must never replay old JSON over a later reorder.
    pub fn migrate_storage_order(
        &self,
        library: &[String],
        shuffled: &[String],
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut migrate = || -> rusqlite::Result<()> {
            let tx = conn.transaction()?;
            if imported(&tx)? {
                return Ok(());
            }
            let mut expected = Positions::read(&tx)?;
            expected.apply(library, shuffled);
            expected.save(&tx)?;
            tx.execute(
                "INSERT INTO LibraryMigrations (Id, AppliedAt) VALUES (?1, ?2)",
                params![ORDER_MIGRATION, Utc::now().to_rfc3339()],
            )?;
            tx.commit()
        };
        migrate().map_err(|e| e.to_string())
    }

    /// Read through a new SQLite connection (including the WAL) before discarding the source arrays.
    pub fn verify_storage_order(
        &self,
        library: &[String],
        shuffled: &[String],
    ) -> Result<(), String> {
        let mut db = Connection::open_with_flags(self.path(), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| e.to_string())?;
        let tx = db.transaction().map_err(|e| e.to_string())?;
        if !imported(&tx).map_err(|e| e.to_string())? {
            return Err("Library order migration is incomplete".into());
        }
        let mut expected = Positions::read(&tx).map_err(|e| e.to_string())?;
        expected.apply(library, shuffled);
        if Positions::read(&tx).map_err(|e| e.to_string())? != expected {
            return Err("The stored song order does not match the migrated preferences".into());
        }
        Ok(())
    }

    /// Replace only visible slots. New songs follow the saved ranks and acquire a rank on their first drag.
    pub fn reorder_library(&self, song_ids: &[String]) -> rusqlite::Result<()> {
        self.reorder_visible(
            song_ids,
            "SELECT Id, SortOrder FROM Songs ORDER BY SortOrder IS NULL, SortOrder, DateAdded DESC",
            "UPDATE Songs SET SortOrder = ?1 WHERE Id = ?2",
        )
    }

    /// Toggling shuffle is not a queue replacement. A filtered UI can omit unavailable files.
    pub fn set_shuffle_order(&self, shuffled: &[String]) -> rusqlite::Result<()> {
        if shuffled.is_empty() {
            self.conn
                .lock()
                .unwrap()
                .execute("UPDATE Queue SET ShuffleOrder = NULL", [])?;
            return Ok(());
        }
        self.reorder_visible(
            shuffled,
            "SELECT SongId, ShuffleOrder FROM Queue ORDER BY ShuffleOrder IS NULL, ShuffleOrder, SortOrder",
            "UPDATE Queue SET ShuffleOrder = ?1 WHERE SongId = ?2",
        )
    }

    fn reorder_visible(
        &self,
        song_ids: &[String],
        read: &str,
        update: &str,
    ) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let existing = tx
            .prepare(read)?
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let selected: HashSet<_> = song_ids.iter().collect();
        if selected.len() != song_ids.len()
            || existing
                .iter()
                .filter(|(id, _)| selected.contains(id))
                .count()
                != selected.len()
        {
            return Err(Error::InvalidParameterName(
                "Reordered songs must be unique members of the current list".into(),
            ));
        }

        let mut reordered = song_ids.iter();
        {
            let mut stmt = tx.prepare(update)?;
            for (slot, (id, rank)) in existing.iter().enumerate() {
                let target = if selected.contains(id) {
                    reordered.next().unwrap()
                } else if rank.is_none() {
                    continue;
                } else {
                    id
                };
                stmt.execute(params![slot as i64, target])?;
            }
        }
        tx.commit()
    }

    /// Callers changing just the normal queue preserve the relative order of existing shuffled entries.
    pub fn set_queue(&self, song_ids: &[String]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let retained: HashSet<_> = song_ids.iter().collect();
        let mut shuffled = tx
            .prepare(
                "SELECT SongId FROM Queue WHERE ShuffleOrder IS NOT NULL ORDER BY ShuffleOrder",
            )?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !shuffled.is_empty() {
            shuffled.retain(|id| retained.contains(id));
            let ranked: HashSet<_> = shuffled.iter().cloned().collect();
            shuffled.extend(song_ids.iter().filter(|id| !ranked.contains(*id)).cloned());
        }
        replace_queue(&tx, song_ids, &shuffled)?;
        tx.commit()
    }

    pub fn set_queue_with_shuffle(
        &self,
        song_ids: &[String],
        shuffled: &[String],
    ) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        replace_queue(&tx, song_ids, shuffled)?;
        tx.commit()
    }
}

fn replace_queue(
    conn: &Connection,
    song_ids: &[String],
    shuffled: &[String],
) -> rusqlite::Result<()> {
    let ranks: HashMap<_, _> = shuffled
        .iter()
        .enumerate()
        .map(|(i, id)| (id, i as i64))
        .collect();
    if !shuffled.is_empty()
        && (ranks.len() != shuffled.len()
            || ranks.len() != song_ids.len()
            || song_ids.iter().any(|id| !ranks.contains_key(id)))
    {
        return Err(Error::InvalidParameterName(
            "Shuffle must contain every queued song exactly once".into(),
        ));
    }
    conn.execute("DELETE FROM Queue", [])?;
    let mut stmt =
        conn.prepare("INSERT INTO Queue (SongId, SortOrder, ShuffleOrder) VALUES (?1, ?2, ?3)")?;
    for (i, id) in song_ids.iter().enumerate() {
        stmt.execute(params![id, i as i64, ranks.get(id)])?;
    }
    Ok(())
}
