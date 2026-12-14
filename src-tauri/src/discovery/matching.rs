//! Match public catalog records locally. No requests are made to discover a file's identity.
use super::{
    album_art_folder, digest, enabled_sources, find_cached_image, resolve_image_url, save_local_artwork,
    sources, Source,
};
use amp_core::library::provenance::{Editor, SongProvenance};
use amp_core::{LibraryDatabase, SongMetadataUpdate, SongRecord};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Default)]
pub(crate) struct Index {
    pages: HashMap<PathBuf, Cached<Vec<Item>>>,
    midi: HashMap<PathBuf, Cached<String>>,
    art: HashMap<PathBuf, Cached<String>>,
    // The filename of a preview is the digest of its source-local ID, not its content.
    hashes: HashMap<String, HashMap<String, String>>,
    local: HashSet<String>,
    pending_art: HashSet<(String, String)>,
}

struct Cached<T> {
    modified: SystemTime,
    size: u64,
    value: T,
}

fn cached<'a, T>(
    entries: &'a mut HashMap<PathBuf, Cached<T>>,
    path: &Path,
    limit: u64,
    read: impl FnOnce(&Path) -> Option<T>,
) -> Option<&'a T> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || super::super::storage::is_link(&meta) || meta.len() > limit {
        return None;
    }
    let modified = meta.modified().ok()?;
    if !entries.get(path).is_some_and(|old| old.modified == modified && old.size == meta.len()) {
        entries.insert(path.into(), Cached { modified, size: meta.len(), value: read(path)? });
    }
    Some(&entries.get(path)?.value)
}

fn value(item: &Value, key: &str) -> Option<String> {
    let nonempty = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    nonempty(&item[key]).or_else(|| {
        item["details"].as_array()?.iter().find_map(|d| {
            if !d["label"].as_str()?.trim().eq_ignore_ascii_case(key) {
                return None;
            }
            nonempty(&d["value"])
        })
    })
}

fn published_hash(item: &Value) -> Option<String> {
    ["fileHash", "sha256"].iter().find_map(|key| {
        let hash = item[*key].as_str()?.trim();
        (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
    })
}

struct Item {
    id_digest: String,
    published: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    artwork: Option<String>,
}

fn read_page(path: &Path) -> Option<Vec<Item>> {
    let data: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let rows = data["items"].as_array().map(Vec::as_slice).unwrap_or_else(|| std::slice::from_ref(&data));
    Some(
        rows.iter()
            .filter_map(|row| {
                let id = row["id"].as_str()?;
                if id.is_empty() || id.len() > 512 {
                    return None;
                }
                Some(Item {
                    id_digest: digest(id),
                    published: published_hash(row),
                    title: value(row, "title"),
                    artist: value(row, "artist"),
                    album: value(row, "album"),
                    artwork: value(row, "artwork"),
                })
            })
            .collect(),
    )
}

fn files(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path())
}

#[derive(Default)]
struct Match {
    details: SongMetadataUpdate,
    artwork: Vec<PathBuf>,
}

impl Match {
    fn cover(
        &self,
        root: &Path,
        settings: &Value,
        song: &SongRecord,
        downloaded: bool,
        art: &mut HashMap<PathBuf, Cached<String>>,
    ) -> Option<String> {
        // Keep the registration if someone removed the file outside the editor.
        if song.image_missing || self.artwork.is_empty() {
            return None;
        }
        // Avoid re-reading all artwork on each library refresh. Reuse a download's copy
        // or an existing registration only when the image bytes match the ranked result.
        let mut fingerprint = |path: &Path| {
            cached(art, path, 2 << 20, |p| {
                let bytes = fs::read(p).ok()?;
                super::image_extension(&bytes)?;
                Some(digest(bytes))
            })
            .cloned()
        };
        let existing = song.image_path.as_deref().map(PathBuf::from).or_else(|| {
            if !downloaded {
                return None;
            }
            find_cached_image(&album_art_folder(root, settings), Path::new(&song.path).file_stem()?.to_str()?)
        });
        let current = existing.as_deref().and_then(&mut fingerprint);
        self.artwork.iter().find_map(|image| {
            let hash = fingerprint(image)?;
            let path = if current.as_ref() == Some(&hash) {
                existing.clone()?
            } else {
                save_local_artwork(root, settings, image).ok()?
            };
            Some(path.to_string_lossy().into_owned())
        })
    }
}

impl Index {
    pub(crate) fn remember(&mut self, source: &str, id: &str, hash: &str) {
        self.hashes.entry(source.to_owned()).or_default().insert(digest(id), hash.to_owned());
    }

    /// Add known identities to the live response without changing a source's cached JSON.
    pub(crate) fn annotate(&self, source: &Source, data: &mut Value) -> bool {
        let mut matched = false;
        let mut annotate = |item: &mut Value| {
            let Some(id) = item["id"].as_str() else {
                return;
            };
            let known = self.hashes.get(&source.id).and_then(|entries| entries.get(&digest(id))).cloned();
            let hash = published_hash(item).or(known);
            if let Some(hash) = hash {
                matched |= self.local.contains(&hash);
                item["fileHash"] = Value::String(hash);
            }
        };
        if let Some(rows) = data.get_mut("items").and_then(Value::as_array_mut) {
            for item in rows {
                annotate(item);
            }
        } else {
            annotate(data);
        }
        matched
    }

    pub(crate) fn art_ready(&mut self, source: &str, url: &str) -> bool {
        self.pending_art.remove(&(source.to_owned(), url.trim().to_owned()))
    }

    pub(crate) fn sync(
        &mut self,
        root: &Path,
        settings: &Value,
        db: &LibraryDatabase,
        songs: &mut [SongRecord],
    ) -> Result<(), String> {
        let active = enabled_sources(sources(), settings);
        self.sync_sources(root, settings, db, songs, &active)
    }

    pub(super) fn sync_sources(
        &mut self,
        root: &Path,
        settings: &Value,
        db: &LibraryDatabase,
        songs: &mut [SongRecord],
        active: &[Source],
    ) -> Result<(), String> {
        let fetch_details = settings["fetchSongDetailsFromSources"].as_bool().unwrap_or(true);
        let downloads = db.discovery_downloads(&root.join("MIDIs")).map_err(|e| e.to_string())?;
        let mut origins = HashMap::new();
        self.hashes.clear();
        self.local =
            songs.iter().filter(|_| fetch_details).filter_map(|song| song.file_hash.clone()).collect();
        self.pending_art.clear();
        let mut matched = HashMap::<String, Match>::new();
        let mut seen_pages = HashSet::new();
        let mut seen_midi = HashSet::new();

        for (source, id, path) in downloads {
            origins.insert(path.clone(), source.clone());
            if let Some(hash) =
                cached(&mut self.midi, &path, 8 << 20, |path| amp_core::compute_file_hash(path).ok())
            {
                self.hashes.entry(source).or_default().insert(digest(id), hash.clone());
                seen_midi.insert(path);
            }
        }
        // Only enabled, public sources can contribute background metadata. Highest priority wins per field.
        for source in active.iter().filter(|s| s.auth.is_none() && !s.unsupported_auth) {
            let dir = root.join("cache/discover").join(&source.id);
            let hashes = self.hashes.entry(source.id.clone()).or_default();
            let mut pages: Vec<_> =
                if fetch_details { files(&dir.join("catalog")).collect() } else { Vec::new() };
            // A detail response may omit the SHA-256 supplied on a browse or search page.
            // Prefer actual downloads, then the newest published hash, then a cached preview.
            pages.sort_by_cached_key(|path| {
                std::cmp::Reverse(path.metadata().and_then(|m| m.modified()).ok())
            });
            pages.retain(|path| {
                let Some(items) = cached(&mut self.pages, path, 2 << 20, read_page) else {
                    return false;
                };
                seen_pages.insert(path.clone());
                for item in items {
                    if let Some(hash) = &item.published {
                        hashes.entry(item.id_digest.clone()).or_insert_with(|| hash.clone());
                    }
                }
                true
            });
            for path in files(&dir.join("midi")) {
                if path.extension().is_none_or(|ext| ext != "mid") {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|v| v.to_str()) else {
                    continue;
                };
                if let Some(hash) =
                    cached(&mut self.midi, &path, 8 << 20, |path| amp_core::compute_file_hash(path).ok())
                {
                    hashes.entry(stem.to_owned()).or_insert_with(|| hash.clone());
                    seen_midi.insert(path);
                }
            }
            for path in pages {
                for item in &self.pages[&path].value {
                    let hash = hashes.get(&item.id_digest);
                    let Some(hash) = hash.filter(|hash| self.local.contains(*hash)) else {
                        continue;
                    };
                    let candidate = matched.entry(hash.clone()).or_default();
                    let details = &mut candidate.details;
                    if details.title.is_none() {
                        details.title.clone_from(&item.title);
                    }
                    if details.artist.is_none() {
                        details.artist.clone_from(&item.artist);
                    }
                    if details.album.is_none() {
                        details.album.clone_from(&item.album);
                    }
                    let Some(raw) = &item.artwork else {
                        continue;
                    };
                    let Ok(url) = resolve_image_url(source, raw) else {
                        continue;
                    };
                    if let Some(image) = find_cached_image(&dir.join("images"), &digest(url.as_str())) {
                        if !candidate.artwork.contains(&image) {
                            candidate.artwork.push(image);
                        }
                    } else if candidate.artwork.is_empty() {
                        self.pending_art.insert((source.id.clone(), raw.clone()));
                    }
                }
            }
        }
        self.pages.retain(|key, _| seen_pages.contains(key));
        self.midi.retain(|key, _| seen_midi.contains(key));
        if self.art.len() > matched.len().saturating_mul(4) {
            self.art.clear();
        }
        for song in songs {
            let download = origins.get(Path::new(&song.path)).map(String::as_str);
            let Some(hash) = song.file_hash.as_deref() else {
                continue;
            };
            let candidate = matched.get(hash);
            if candidate.is_none() && download.is_none() && song.provenance.is_some() {
                continue;
            }
            let mut details = candidate.map(|m| m.details.clone()).unwrap_or_default();
            let origin = song.provenance.clone().unwrap_or_else(|| SongProvenance::infer(song));
            if origin.cover != Editor::User {
                details.image_path =
                    candidate.and_then(|m| m.cover(root, settings, song, download.is_some(), &mut self.art));
            }
            if db.apply_source_details(&song.id, hash, &details, download).map_err(|e| e.to_string())? {
                if let Some(updated) = db.get_song_by_id(&song.id).map_err(|e| e.to_string())? {
                    *song = updated;
                }
            }
        }
        Ok(())
    }
}
