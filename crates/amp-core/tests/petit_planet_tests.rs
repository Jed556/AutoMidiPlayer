use amp_core::{
    parse_key_stroke, InstrumentConfigJson, KeyboardLayout, KeyboardLayoutJson, NoteKeyMapping,
};
use std::fs;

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
