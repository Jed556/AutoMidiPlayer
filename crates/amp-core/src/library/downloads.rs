use super::LibraryDatabase;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use std::path::{Path, PathBuf};

fn download_path(folder: &Path, filename: String) -> rusqlite::Result<PathBuf> {
    let path = Path::new(&filename);
    if (!path.is_absolute() && path.file_name() != Some(path.as_os_str()))
        || path.extension().is_none_or(|ext| ext != "mid")
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(folder.join(path))
}

impl LibraryDatabase {
    pub fn discovery_download(
        &self,
        folder: &Path,
        source: &str,
        id: &str,
    ) -> rusqlite::Result<Option<PathBuf>> {
        let filename = self
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT Filename FROM DiscoveryDownloads WHERE SourceId = ?1 AND ItemId = ?2",
                [source, id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(filename
            .map(|name| download_path(folder, name))
            .transpose()?
            .filter(|path| path.is_file()))
    }

    pub fn discovery_downloads(
        &self,
        folder: &Path,
    ) -> rusqlite::Result<Vec<(String, String, PathBuf)>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT SourceId, ItemId, Filename FROM DiscoveryDownloads")?;
        let mut rows = stmt.query([])?;
        let mut downloads = Vec::new();
        while let Some(row) = rows.next()? {
            let path = download_path(folder, row.get(2)?)?;
            if path.is_file() {
                downloads.push((row.get(0)?, row.get(1)?, path));
            }
        }
        Ok(downloads)
    }

    /// Publish the new ownership record only if the MIDI was successfully installed.
    pub fn publish_discovery_download(
        &self,
        key: &str,
        source: &str,
        id: &str,
        publish: impl FnOnce() -> std::io::Result<()>,
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        tx.execute("INSERT OR REPLACE INTO DiscoveryDownloads(SourceId, ItemId, Filename) VALUES (?1, ?2, ?3)",
            params![source, id, key]).map_err(|e| e.to_string())?;
        publish().map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }
}
