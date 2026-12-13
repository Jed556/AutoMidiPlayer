use super::*;

#[test]
fn test_compute_file_hash_known_vectors() {
    let path = std::env::temp_dir().join(format!("amp_hash_{}", uuid::Uuid::new_v4()));
    for (contents, expected) in [
        ("", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        ("abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
    ] {
        std::fs::write(&path, contents).unwrap();
        assert_eq!(compute_file_hash(&path).unwrap(), expected);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn test_sanitize_tag() {
    assert_eq!(sanitize_tag("Cupid (Official Video)"), "Cupid");
    assert_eq!(sanitize_tag("Song Title [HQ Audio]"), "Song Title");
    assert_eq!(sanitize_tag("Track [Remastered] (Lyrics)"), "Track");
}

#[test]
fn test_title_artist_split() {
    let input = "APT - Rosé, Bruno Mars";
    let (t, a) = input.split_once(" - ").unwrap();
    assert_eq!(t, "APT");
    assert_eq!(a, "Rosé, Bruno Mars");
}
