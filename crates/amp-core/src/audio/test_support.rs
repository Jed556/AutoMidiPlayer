use rustysynth::SoundFont;
use std::sync::Arc;

/// Derive a deliberately incomplete bank in memory so gap tests need no extra asset.
pub(super) fn limited_test_font() -> Arc<SoundFont> {
    let mut bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src-tauri/resources/soundfonts/Roland GM.sf2"
    )).unwrap();
    let mut chunk = 12;
    let mut patched = false;
    while chunk + 12 <= bytes.len() {
        let size = u32::from_le_bytes(bytes[chunk + 4..chunk + 8].try_into().unwrap()) as usize;
        if &bytes[chunk..chunk + 4] == b"LIST" && &bytes[chunk + 8..chunk + 12] == b"pdta" {
            let end = chunk + 8 + size;
            let mut sub = chunk + 12;
            while sub + 8 <= end {
                let len = u32::from_le_bytes(bytes[sub + 4..sub + 8].try_into().unwrap()) as usize;
                if &bytes[sub..sub + 4] == b"igen" {
                    for generator in bytes[sub + 8..sub + 8 + len].as_chunks_mut::<4>().0 {
                        // SF2 keyRange generator: cap its inclusive range below key 84.
                        if u16::from_le_bytes([generator[0], generator[1]]) == 43 {
                            generator[2] = generator[2].min(83);
                            generator[3] = generator[3].min(83);
                            patched = true;
                        }
                    }
                }
                sub += 8 + len + len % 2;
            }
        }
        chunk += 8 + size + size % 2;
    }
    assert!(patched, "fixture must contain instrument key ranges");
    Arc::new(SoundFont::new(&mut std::io::Cursor::new(bytes)).unwrap())
}
