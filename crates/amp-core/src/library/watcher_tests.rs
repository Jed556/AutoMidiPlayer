use super::{is_config_removal_event, is_relevant_config_event, needs_scan};
use notify::event::{
    AccessKind, CreateKind, DataChange, Flag, MetadataKind, ModifyKind, RemoveKind, RenameMode,
};
use notify::{Event, EventKind};
use std::path::Path;

fn event(kind: EventKind, path: &Path) -> Event {
    Event::new(kind).add_path(path.to_path_buf())
}

#[test]
fn needs_scan_accepts_midi_and_guitar_pro_extensions_case_insensitively() {
    for name in [
        "song.mid",
        "song.MIDI",
        "tab.gp",
        "tab.GPX",
        "tab.gp5",
        "tab.Gp4",
        "tab.gp3",
    ] {
        let p = Path::new(name);
        assert!(needs_scan(&event(EventKind::Create(CreateKind::File), p)), "{name}");
        assert!(needs_scan(&event(EventKind::Modify(ModifyKind::Data(DataChange::Content)), p)), "{name}");
    }
    for ignored in ["notes.txt", "audio.mp3", "tab.gp2", "cover.png"] {
        let p = Path::new(ignored);
        assert!(!needs_scan(&event(EventKind::Create(CreateKind::File), p)), "{ignored}");
    }
}

#[test]
fn ignores_root_creation_metadata_and_unrelated_appdata_events() {
    let root = Path::new("/tmp/amp-appdata");
    let ignored = [
        event(EventKind::Create(CreateKind::Folder), root),
        event(EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)), root),
        event(EventKind::Modify(ModifyKind::Data(DataChange::Content)), root),
        event(EventKind::Modify(ModifyKind::Any), root),
        event(EventKind::Create(CreateKind::File), &root.join("settings.json")),
        event(EventKind::Create(CreateKind::File), &root.join("GamesBackup/game.json")),
        event(
            EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)),
            &root.join("Games/NTE/game.json"),
        ),
        event(
            EventKind::Access(AccessKind::Read),
            &root.join("Games/NTE/game.json"),
        ),
    ];

    for ev in &ignored {
        assert!(!is_relevant_config_event(root, ev), "Expected ignored event: {ev:?}");
    }
}

#[test]
fn detects_config_edits_removals_root_renames_and_rescan_events() {
    let root = Path::new("/tmp/amp-appdata");
    let cases = [
        (event(EventKind::Remove(RemoveKind::Folder), root), true, true),
        (event(EventKind::Modify(ModifyKind::Name(RenameMode::From)), root), true, true),
        (event(EventKind::Create(CreateKind::File), &root.join("Games/NTE/game.json")), true, false),
        (
            event(EventKind::Modify(ModifyKind::Data(DataChange::Content)), &root.join("Games/NTE/game.json")),
            true,
            false,
        ),
        (event(EventKind::Remove(RemoveKind::File), &root.join("Games/NTE/game.json")), true, true),
        (
            event(EventKind::Create(CreateKind::File), &root.join("KeyboardLayouts/qwerty.json")),
            true,
            false,
        ),
        (
            event(EventKind::Modify(ModifyKind::Name(RenameMode::Any)), &root.join("KeyboardLayouts/qwerty.json")),
            true,
            true,
        ),
        (Event::new(EventKind::Other).set_flag(Flag::Rescan), true, true),
    ];

    for (ev, expected_relevant, expected_removal) in &cases {
        assert_eq!(
            is_relevant_config_event(root, ev),
            *expected_relevant,
            "Unexpected relevance for {ev:?}"
        );
        assert_eq!(
            is_config_removal_event(ev),
            *expected_removal,
            "Unexpected removal flag for {ev:?}"
        );
    }
}
