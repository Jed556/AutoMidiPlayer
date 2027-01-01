//! Catalog artwork is optional and separate from model identity. Only pass
//! bounded inline raster data to the webview, never an address from a manifest.
use crate::converter::regular_file;
use amp_core::transcription::catalog::valid_file_name;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

const MAX_BYTES: usize = 64 * 1024;

fn matches_image(bytes: &[u8], format: &str) -> bool {
    bytes.len() <= MAX_BYTES
        && match format {
            "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
            "webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
            _ => false,
        }
}

fn embedded(data: &str) -> Option<&str> {
    let (format, encoded) = data.strip_prefix("data:image/")?.split_once(";base64,")?;
    if !matches!(format, "png" | "jpeg" | "webp") || encoded.len() > MAX_BYTES.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    matches_image(&bytes, format).then_some(data)
}

// Only a local file chosen or discovered on disk may name a sibling. Never
// resolve paths from a loopback response or a published catalog.
pub(in crate::converter) fn local_icon(manifest: &Path, name: &str) -> Option<String> {
    if !valid_file_name(name) {
        return None;
    }
    let format = match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "png" => "png",
        "jpeg" | "jpg" => "jpeg",
        "webp" => "webp",
        _ => return None,
    };
    let path = manifest.with_file_name(name);
    if !regular_file(&path).ok()? {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    matches_image(&bytes, format)
        .then(|| format!("data:image/{format};base64,{}", STANDARD.encode(bytes)))
}

#[derive(Default, Serialize)]
pub(in crate::converter) struct Icons(BTreeMap<String, String>);

impl Icons {
    pub fn add(&mut self, source: &str, icon: Option<&str>) {
        if let Some(image) = icon.and_then(embedded) {
            self.0.insert(source.to_owned(), image.to_owned());
        }
    }

    pub fn extend(&mut self, other: Icons) {
        self.0.extend(other.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn renderer_only_receives_bounded_raster_data_with_matching_headers() {
        for (format, header) in [
            ("png", b"\x89PNG\r\n\x1a\n".as_slice()),
            ("jpeg", b"\xff\xd8\xff".as_slice()),
            ("webp", b"RIFF\0\0\0\0WEBP".as_slice()),
        ] {
            let mut bytes = header.to_vec();
            bytes.resize(MAX_BYTES, 0);
            let icon = format!("data:image/{format};base64,{}", STANDARD.encode(&bytes));
            assert_eq!(embedded(&icon), Some(icon.as_str()));
            bytes.push(0);
            assert!(embedded(&format!(
                "data:image/{format};base64,{}",
                STANDARD.encode(&bytes)
            ))
            .is_none());
        }
        for bad in [
            "https://example.org/icon.png",
            "file:///icon.png",
            "data:image/svg+xml;base64,PHN2Zy8+",
            "data:image/png;base64,/9j/",
            "data:image/png;base64,!!!!",
            "data:image/png;base64,iVBORw0KGgo=\n",
            "data:image/jpeg;base64,",
        ] {
            assert!(embedded(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn sibling_icons_require_a_regular_file_in_the_manifest_folder() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("model");
        fs::create_dir(&folder).unwrap();
        let manifest = folder.join("manifest.json");
        let png = b"\x89PNG\r\n\x1a\n";
        fs::write(root.path().join("icon.png"), png).unwrap();
        for name in [
            "icon.png",
            "../icon.png",
            r"..\icon.png",
            "NUL.png",
            "photo.svg",
            "https://example.com/i.png",
        ] {
            assert!(local_icon(&manifest, name).is_none(), "{name}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.path().join("icon.png"), folder.join("link.png"))
                .unwrap();
            assert!(local_icon(&manifest, "link.png").is_none());
        }
        let file = folder.join("icon.png");
        fs::write(&file, png).unwrap();
        assert_eq!(
            local_icon(&manifest, "icon.png").as_deref(),
            Some("data:image/png;base64,iVBORw0KGgo=")
        );
        fs::write(&file, b"<svg/>").unwrap();
        assert!(local_icon(&manifest, "icon.png").is_none());
    }
}
