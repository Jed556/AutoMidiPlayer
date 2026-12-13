use amp_core::{
    input::config_scan::{scan_games_checked, scan_layouts_checked},
    parse_key_stroke, InstrumentConfigJson, KeyboardLayout, KeyboardLayoutJson, NoteKeyMapping,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const DEFAULTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src-tauri/resources/defaults");

fn instrument(path: &str) -> InstrumentConfigJson {
    serde_json::from_str(
        &fs::read_to_string(format!("{DEFAULTS}/Games/Petit Planet/Instruments/{path}")).unwrap(),
    )
    .unwrap()
}

fn layout(id: &str) -> KeyboardLayoutJson {
    serde_json::from_str(
        &fs::read_to_string(format!("{DEFAULTS}/KeyboardLayouts/{id}.json")).unwrap(),
    )
    .unwrap()
}

fn mapping(instrument: &InstrumentConfigJson, layout: &KeyboardLayoutJson) -> NoteKeyMapping {
    let pairs: Vec<_> = instrument
        .notes
        .iter()
        .copied()
        .zip(layout.keys.iter().cloned())
        .collect();
    NoteKeyMapping::from_key_pairs(KeyboardLayout::Diatonic21, &pairs)
}

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn bundled_petit_planet_configs_scan_cleanly() {
    let temp = unique_temp_dir("amp_petit_planet_scan");
    let defaults = Path::new(DEFAULTS);
    copy_dir(&defaults.join("KeyboardLayouts"), &temp.join("KeyboardLayouts"));
    copy_dir(
        &defaults.join("Games/Petit Planet"),
        &temp.join("Games/Petit Planet"),
    );

    let (_layouts, layout_issues) = scan_layouts_checked(&temp.join("KeyboardLayouts"));
    assert!(layout_issues.is_empty(), "layout issues: {layout_issues:?}");
    let (games, game_issues) = scan_games_checked(&temp.join("Games"));
    assert!(game_issues.is_empty(), "game issues: {game_issues:?}");

    let game = games
        .iter()
        .find(|g| g.config.id == "Petit Planet")
        .expect("Petit Planet bundle missing");
    assert_eq!(game.config.default_instrument.as_deref(), Some("Melody Recorder"));
    assert_eq!(game.config.process_names, ["PetitPlanet"]);
    assert_eq!(game.instruments.len(), 4);
    assert!(game.icon_path.as_deref().is_some_and(|p| p.ends_with("icon.png")));

    let _ = fs::remove_dir_all(temp);
}

#[test]
fn recorder_plays_do_re_mi_on_home_row() {
    let qwerty = layout("PetitPlanet_QWERTY");
    let recorder = instrument("Winds/Recorder.json");
    assert!(recorder.supports_keyboard_layout(&qwerty.id));
    assert_eq!(recorder.notes, [60, 62, 64, 65, 67, 69, 71]);
    assert_eq!(mapping(&recorder, &qwerty).playable_notes().len(), 7);
}

#[test]
fn guitar_chord_pads_are_c_dm_em_f_g_am_g7_on_home_row() {
    let guitar = instrument("Strings/Guitar.json");
    let chords = layout("PetitPlanet_QWERTY_Chords");
    assert!(guitar.keyboard_layouts.is_empty());
    assert_eq!(guitar.chord_layouts, [chords.id.as_str()]);
    assert!(guitar.fret_layouts.is_empty());
    let names: Vec<_> = guitar.chords.iter().map(|chord| chord.name.as_str()).collect();
    assert_eq!(names, ["C", "Dm", "Em", "F", "G", "Am", "G7"]);
    let pads = NoteKeyMapping::from_key_pairs(KeyboardLayout::Diatonic21, &[])
        .with_chord_pads(&guitar, &chords);
    assert_eq!(pads.chord_pads().len(), 7);
}

#[test]
fn percussion_maps_f_and_j_stage_pads() {
    let percussion = layout("PetitPlanet_QWERTY_Percussion");
    assert!(percussion.key_pages.is_none());
    for path in ["Percussion/Maracas.json", "Percussion/SnareDrum.json"] {
        let instrument = instrument(path);
        assert!(instrument.pages.is_empty());
        assert_eq!(instrument.notes, [60, 67]);
        let mapped = mapping(&instrument, &percussion);
        assert_eq!(mapped.playable_notes(), [60, 67]);
        assert_eq!(mapped.get_key(60), Some(parse_key_stroke("f").unwrap().key));
        assert_eq!(mapped.get_key(67), Some(parse_key_stroke("j").unwrap().key));
    }

    #[cfg(windows)]
    assert_eq!(
        parse_key_stroke("mouseLeft").map(|stroke| stroke.key),
        Some(amp_core::OutputKey::LButton)
    );
}
