use std::fs::File;
use std::io::Read;
use std::path::Path;
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use regex::Regex;
use crate::midi::parser::parse_song_source;

pub struct ExtractedMetadata {
    pub title: String,
    pub artist: Option<String>,
    pub duration_ms: i64,
    pub native_bpm: f64,
    pub file_hash: String,
    pub modified: DateTime<Utc>,
    pub detected_key_offset: Option<i8>,
}

/// Computes SHA-256 hash of a file
pub fn compute_file_hash(path: &Path) -> Result<String, std::io::Error> {
    compute_reader_hash(&mut File::open(path)?)
}

pub(crate) fn compute_reader_hash(file: &mut impl Read) -> Result<String, std::io::Error> {
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(digest_hex(&hasher.finalize()))
}

fn digest_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut text, "{byte:02x}").unwrap();
    }
    text
}

/// Strips common noise tags from a song title or artist string
pub fn sanitize_tag(text: &str) -> String {
    static TAG: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)\s*[\(\[][^()\[\]]*(?:official|audio|video|lyrics?|karaoke|instrumental|midi|mid|mp3|hq|hd|remaster|slowed|reverb|nightcore|sped\s*up|ver\b|version|full)[^()\[\]]*[\)\]]").unwrap());
    let cleaned = TAG.replace_all(text, "").to_string();
    cleaned.trim().to_string()
}

pub(super) fn filename_details(path: &Path) -> (String, Option<String>) {
    let file_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown Song");

    let clean_stem = sanitize_tag(file_stem);

    // Split on " - " for Title and Artist
    if let Some((part1, part2)) = clean_stem.split_once(" - ") {
        (sanitize_tag(part1), Some(sanitize_tag(part2)))
    } else {
        (clean_stem, None)
    }
}

/// Hybrid filename & embedded MIDI metadata extractor
pub fn extract_metadata(path: &Path) -> Result<ExtractedMetadata, String> {
    extract_for_import(path, true, true, None)
}

pub(super) fn extract_for_import(
    path: &Path,
    resolve_filename: bool,
    detect_key: bool,
    previous_hash: Option<&str>,
) -> Result<ExtractedMetadata, String> {
    let (parsed, bytes, metadata) = parse_song_source(path)
        .map_err(|e| format!("Failed to parse song {}: {}", path.display(), e))?;
    let hash = digest_hex(&Sha256::digest(&bytes));
    drop(bytes);
    let modified = metadata.modified()
        .map_err(|e| format!("Failed to read file date for {}: {}", path.display(), e))?;
    let (mut title, mut artist) = if resolve_filename {
        filename_details(path)
    } else {
        (String::new(), None)
    };

    let duration_ms = (parsed.duration_us / 1000) as i64;
    let native_bpm = parsed.bpm;

    if let Some(ref gp) = parsed.guitar_pro {
        let mut artist_from_gp = false;
        if artist.is_none() {
            if let Some(ref gp_artist) = gp.artist {
                let cleaned_artist = sanitize_tag(gp_artist);
                if !cleaned_artist.is_empty() {
                    artist = Some(cleaned_artist);
                    artist_from_gp = true;
                }
            }
        }
        let gp_title = sanitize_tag(&parsed.title);
        if !gp_title.is_empty()
            && !gp_title.eq_ignore_ascii_case("untitled")
            && !gp_title.eq_ignore_ascii_case("unknown song")
            && (artist_from_gp || title.is_empty() || title.eq_ignore_ascii_case("untitled"))
        {
            title = gp_title;
        }
    }

    // Fall back to track name if title was blank or generic
    if resolve_filename && (title.is_empty() || title.eq_ignore_ascii_case("untitled")) {
        if let Some(track) = parsed.tracks.first() {
            if !track.name.is_empty() {
                title = sanitize_tag(&track.name);
            }
        }
    }

    if resolve_filename && title.is_empty() {
        title = "Unknown Song".into();
    }

    if let Some(ref a) = artist {
        if a.is_empty() {
            artist = None;
        }
    }

    let unchanged = previous_hash.is_some_and(|previous| previous.eq_ignore_ascii_case(&hash));
    let detected_key_offset = if detect_key && !unchanged {
        crate::midi::detect::detect_key_changes(&parsed).first().map(|m| m.key_offset)
    } else {
        None
    };

    Ok(ExtractedMetadata {
        title,
        artist,
        duration_ms,
        native_bpm,
        file_hash: hash,
        modified: modified.into(),
        detected_key_offset,
    })
}

#[cfg(test)]
#[path = "metadata_tests.rs"]
mod tests;
