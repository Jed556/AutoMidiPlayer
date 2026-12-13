use super::*;
use crate::input::{char_to_key, parse_key_stroke};

fn key(c: char) -> Key { char_to_key(c).unwrap() }

#[test]
fn wheel_process_target_accepts_game_aliases_and_custom_executable_paths() {
    let names = vec!["GameMain".into(), "Alternate.EXE".into(), "C:\\Games\\CustomGame.exe".into()];
    assert!(matches_game_process("C:\\Game\\GAMEMAIN.EXE", &names));
    assert!(matches_game_process("alternate.exe", &names));
    assert!(matches_game_process("D:\\Other\\CustomGame.EXE", &names));
    assert!(!matches_game_process("unrelated.exe", &names));
    assert!(!matches_game_process("GameMain.exe", &[]));
}

#[test]
fn wheel_page_state_is_scoped_to_its_game_and_layout_context() {
    let mut simulator = KeySimulator::new();
    simulator.set_wheel_context(Some("game-a/wheel".into()));
    simulator.wheel.assume_page(2);
    simulator.set_wheel_context(None); // The same game switches to keyboard mode.
    simulator.set_wheel_context(Some("game-a/wheel".into()));
    assert_eq!(simulator.wheel_state().page, Some(2));
    simulator.set_wheel_context(Some("game-b/wheel".into()));
    assert_eq!(simulator.wheel_state().page, None);
    simulator.set_wheel_context(Some("game-a/wheel".into()));
    assert_eq!(simulator.wheel_state().page, Some(2));
}

#[test]
fn wayland_detection_ignores_empty_display_and_accepts_session_type() {
    use std::ffi::OsStr;
    assert!(!wayland_session(None, None));
    assert!(!wayland_session(Some(OsStr::new("")), Some(OsStr::new("x11"))));
    assert!(wayland_session(Some(OsStr::new("wayland-0")), None));
    assert!(wayland_session(None, Some(OsStr::new("Wayland"))));
}

#[cfg(windows)]
#[test]
fn windows_preserves_existing_backend_prepare_and_failure_ownership() {
    use std::sync::{Arc, Mutex};
    struct Output(Arc<Mutex<Vec<(Key, bool)>>>);
    impl KeyboardOutput for Output {
        fn key(&mut self, key: Key, up: bool) -> Result<(), String> {
            self.0.lock().unwrap().push((key, up));
            if up { Ok(()) } else { Err("output failed".into()) }
        }
    }
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut sim = KeySimulator::new();
    sim.set_output(Some(Box::new(Output(events.clone()))));
    let key = key('a');
    sim.send_owned_key(0, key, false);
    assert!(sim.owners[0].contains(&key));
    assert!(sim.is_ready(), "Windows readiness retains its backend health semantics");
    sim.send_owned_key(2, key, false);
    assert_eq!(*events.lock().unwrap(), [(key, false)]);
    sim.release_source(0);
    sim.release_source(2);
    assert_eq!(*events.lock().unwrap(), [(key, false), (key, true)]);
    assert_eq!(sim.take_error().as_deref(), Some("output failed"));

    struct Revoked;
    impl KeyboardOutput for Revoked {
        fn key(&mut self, _: Key, _: bool) -> Result<(), String> { Ok(()) }
        fn error(&self) -> Option<String> { Some("unavailable".into()) }
    }
    sim.set_output(Some(Box::new(Revoked)));
    assert!(sim.prepare().is_ok(), "Windows keeps existing-backend preparation unchanged");
    assert!(!sim.is_ready());
}

#[test]
fn source_release_preserves_other_keys_and_reports_output_failure() {
    use std::sync::{Arc, Mutex};
    struct Output(Arc<Mutex<Vec<(Key, bool)>>>);
    impl KeyboardOutput for Output {
        fn key(&mut self, key: Key, up: bool) -> Result<(), String> {
            self.0.lock().unwrap().push((key, up)); Ok(())
        }
    }
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut sim = KeySimulator::new();
    sim.set_output(Some(Box::new(Output(events.clone()))));
    let key = parse_key_stroke("a").unwrap().key;
    sim.send_key(key, false);
    sim.send_owned_key(2, key, false);
    sim.release_all(&[key]); // seek, pause, stop, EOF: song only
    assert_eq!(*events.lock().unwrap(), [(key, false)]);
    sim.send_owned_key(4, key, false);
    sim.release_source(2);
    assert_eq!(events.lock().unwrap().len(), 1);
    sim.release_source(4);
    assert_eq!(*events.lock().unwrap(), [(key, false), (key, true)]);
    struct Denied;
    impl KeyboardOutput for Denied {
        fn key(&mut self, _: Key, _: bool) -> Result<(), String> { Err("permission denied".into()) }
    }
    sim.set_output(Some(Box::new(Denied)));
    sim.send_owned_key(2, key, false);
    assert_eq!(sim.take_error().as_deref(), Some("permission denied"));
}

#[test]
fn status_reads_are_passive_and_failures_survive_backend_retirement() {
    struct Failing;
    impl KeyboardOutput for Failing {
        fn key(&mut self, _: Key, _: bool) -> Result<(), String> { Err("output disconnected".into()) }
    }
    let mut sim = KeySimulator::new();
    for _ in 0..3 { assert_eq!(sim.status().state, ServiceState::NotChecked); }
    assert!(sim.output.is_none());
    sim.set_output(Some(Box::new(Failing)));
    assert_eq!(sim.status().state, ServiceState::Ready);
    sim.send_owned_key(2, key('a'), false);
    sim.take_error();
    sim.set_output(None);
    assert_eq!(sim.status().state, ServiceState::Unavailable);
    assert_eq!(sim.status().detail.as_deref(), Some("output disconnected"));
    sim.observe(ServiceStatus::new(ServiceState::PermissionRequired));
    assert_eq!(sim.status().state, ServiceState::PermissionRequired);
    assert!(sim.output.is_none());
}

#[cfg(not(windows))]
#[test]
fn prepare_rejects_revoked_permissions_without_sending_native_events() {
    struct Revoked;
    impl KeyboardOutput for Revoked {
        fn key(&mut self, _: Key, _: bool) -> Result<(), String> {
            panic!("revoked output must not receive key events");
        }
        fn error(&self) -> Option<String> { Some("keyboard permission revoked".into()) }
        fn failure_state(&self) -> ServiceState { ServiceState::PermissionRequired }
    }
    let mut sim = KeySimulator::new();
    sim.set_output(Some(Box::new(Revoked)));
    assert!(!sim.is_ready());
    assert_eq!(sim.prepare().unwrap_err(), "keyboard permission revoked");
    assert_eq!(sim.status().state, ServiceState::PermissionRequired);
    sim.send_owned_key(2, key('a'), false);
    assert_eq!(sim.take_error().as_deref(), Some("keyboard permission revoked"));
    assert!(sim.owners[2].is_empty());
}

#[cfg(not(windows))]
#[test]
fn failed_press_does_not_claim_a_key_or_suppress_another_source() {
    use std::sync::{Arc, Mutex};
    struct Output(Arc<Mutex<Vec<(Key, bool)>>>);
    impl KeyboardOutput for Output {
        fn key(&mut self, key: Key, up: bool) -> Result<(), String> {
            let mut events = self.0.lock().unwrap();
            events.push((key, up));
            if events.len() == 1 { Err("temporary output failure".into()) }
            else { Ok(()) }
        }
    }
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut sim = KeySimulator::new();
    sim.set_output(Some(Box::new(Output(events.clone()))));
    let key = key('a');
    sim.send_owned_key(0, key, false);
    assert!(!sim.is_ready());
    assert!(sim.owners[0].is_empty());
    sim.send_owned_key(2, key, false);
    sim.release_source(2);
    assert_eq!(*events.lock().unwrap(), [(key, false), (key, false), (key, true)]);
    assert_eq!(sim.take_error().as_deref(), Some("temporary output failure"));
    assert!(sim.is_ready());
}

#[cfg(not(windows))]
#[test]
fn failed_release_is_retried_before_backend_replacement() {
    use std::sync::{Arc, Mutex};
    struct Output(Arc<Mutex<Vec<(Key, bool)>>>);
    impl KeyboardOutput for Output {
        fn key(&mut self, key: Key, up: bool) -> Result<(), String> {
            let mut events = self.0.lock().unwrap();
            events.push((key, up));
            if events.len() == 2 { Err("temporary release failure".into()) }
            else { Ok(()) }
        }
    }
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut sim = KeySimulator::new();
    sim.set_output(Some(Box::new(Output(events.clone()))));
    let key = key('a');
    sim.send_owned_key(0, key, false);
    sim.release_source(0);
    assert!(sim.owners[0].contains(&key));
    sim.set_output(None);
    assert_eq!(*events.lock().unwrap(), [(key, false), (key, true), (key, true)]);
    assert!(sim.owners.iter().all(HashSet::is_empty));
}

#[cfg(not(windows))]
#[test]
fn replacement_does_not_inherit_unreleased_keys_from_the_old_backend() {
    struct Disconnected;
    impl KeyboardOutput for Disconnected {
        fn key(&mut self, _: Key, up: bool) -> Result<(), String> {
            if up { Err("disconnected".into()) } else { Ok(()) }
        }
    }
    let mut sim = KeySimulator::new();
    sim.set_output(Some(Box::new(Disconnected)));
    sim.send_owned_key(0, key('a'), false);
    sim.set_output(None);
    assert!(sim.owners.iter().all(HashSet::is_empty));
}

fn bindings() -> [Option<KeyStroke>; 3] {
    ["space", "Enter", "^q"].map(parse_key_stroke)
}

#[test]
fn game_pedals_hold_until_cc_release_instead_of_using_note_tap_deadlines() {
    let mut output = PedalOutput::default();
    assert_eq!(output.reconcile(&bindings(), [true, false, false], true), vec![(Key::Space, false)]);
    // Repeated control messages and playback ticks must not retrigger the pedal.
    assert!(output.reconcile(&bindings(), [true, false, false], true).is_empty());
    assert_eq!(output.reconcile(&bindings(), [true, true, false], true), vec![(Key::Return, false)]);
    assert_eq!(output.reconcile(&bindings(), [false, true, false], true), vec![(Key::Space, true)]);
    assert_eq!(output.reconcile(&bindings(), [false, false, true], true), vec![
        (Key::Return, true), (Key::Control, false), (key('q'), false), (Key::Control, true),
    ]);
    assert_eq!(output.reconcile(&bindings(), [false; 3], true), vec![(key('q'), true)]);
}

#[test]
fn disabling_game_output_releases_pedals_and_reenabling_restores_the_current_midi_state() {
    let mut output = PedalOutput::default();
    let down = [true, false, false];
    assert_eq!(output.reconcile(&bindings(), down, true), vec![(Key::Space, false)]);
    // Used for the pedal toggle, pause, stopped seeks, Listen Mode and disabled input.
    assert_eq!(output.reconcile(&bindings(), down, false), vec![(Key::Space, true)]);
    assert!(output.reconcile(&bindings(), down, false).is_empty());
    assert_eq!(output.reconcile(&bindings(), down, true), vec![(Key::Space, false)]);
    // A seek past the pedal-up, stop or song completion clears the hold.
    assert_eq!(output.reconcile(&bindings(), [false; 3], true), vec![(Key::Space, true)]);
}

#[test]
fn absent_bindings_are_ignored_and_shared_pedal_keys_release_only_after_all_owners() {
    let mut output = PedalOutput::default();
    assert!(output.reconcile(&[None; 3], [true; 3], true).is_empty());
    let shared = [parse_key_stroke("space"), parse_key_stroke("space"), None];
    assert_eq!(output.reconcile(&shared, [true, true, false], true), vec![(Key::Space, false)]);
    assert!(output.reconcile(&shared, [false, true, false], true).is_empty());
    assert_eq!(output.reconcile(&shared, [false; 3], true), vec![(Key::Space, true)]);
}

#[test]
fn changing_layouts_releases_the_old_pedal_before_pressing_the_new_binding() {
    let mut output = PedalOutput::default();
    output.reconcile(&bindings(), [true, false, false], true);
    let replacement = [parse_key_stroke("Tab"), None, None];
    assert_eq!(output.reconcile(&replacement, [true, false, false], true), vec![
        (Key::Space, true), (Key::Tab, false),
    ]);
    assert_eq!(output.reconcile(&[None; 3], [true; 3], true), vec![(Key::Tab, true)]);
}

#[test]
fn releasing_all_keys_invalidates_cached_holds_for_seek_and_resume() {
    let mut output = PedalOutput::default();
    let down = [true, false, false];
    output.reconcile(&bindings(), down, true);
    output.clear(); // The simulator has sent key-up for every mapped key.
    assert_eq!(output.reconcile(&bindings(), down, true), vec![(Key::Space, false)]);
}
