use super::*;
use enigo::{InputError, InputResult};

#[derive(Debug, PartialEq)]
enum Event {
    Named(Key, Direction),
    Raw(u16, Direction),
}

#[derive(Default)]
struct Recorder {
    events: Vec<Event>,
    fail_raw: bool,
}

impl Keyboard for Recorder {
    fn fast_text(&mut self, _: &str) -> InputResult<Option<()>> {
        panic!("game keys must not use text input")
    }

    fn key(&mut self, key: Key, direction: Direction) -> InputResult<()> {
        assert!(
            !matches!(key, Key::Unicode(_)),
            "would query HIToolbox on the playback thread"
        );
        self.events.push(Event::Named(key, direction));
        Ok(())
    }

    fn raw(&mut self, code: u16, direction: Direction) -> InputResult<()> {
        if self.fail_raw {
            return Err(InputError::Simulate("failed key event"));
        }
        self.events.push(Event::Raw(code, direction));
        Ok(())
    }
}

#[test]
fn typing_keys_follow_the_active_layout_without_keypad_or_shift_overrides() {
    let codes = build_keycodes(|code, shifted| match (code, shifted) {
        (0x00, false) => Some('q'),
        (0x0c, false) => Some('a'),
        (0x12, true) | (0x53, false) => Some('1'),
        (0x10, true) | (0x2b, false) => Some(','),
        (0x13, false) => Some('é'),
        _ => None,
    });
    assert_eq!(codes[&'q'], 0);
    assert_eq!(codes[&'a'], 0x0c);
    assert_eq!(codes[&'1'], 0x12);
    assert_eq!(codes[&','], 0x2b);
    assert_eq!(codes[&'é'], 0x13);
}

#[test]
fn roblox_modifiers_stay_named_and_notes_use_raw_codes_on_both_edges() {
    use Direction::{Press, Release};
    use Event::{Named, Raw};
    let mut recorder = Recorder::default();
    let mut held = HashMap::new();
    let lookup = |c| match c {
        '1' => Some(0x12),
        'q' => Some(0x0c),
        _ => None,
    };
    for (key, direction) in [
        (Key::Shift, Press),
        (Key::Unicode('1'), Press),
        (Key::Shift, Release),
        (Key::Unicode('1'), Release),
        (Key::Control, Press),
        (Key::Unicode('q'), Press),
        (Key::Control, Release),
        (Key::Unicode('q'), Release),
        (Key::Space, Press),
        (Key::Space, Release),
    ] {
        send_key(&mut recorder, &mut held, key, direction, lookup).unwrap();
    }
    assert_eq!(
        recorder.events,
        [
            Named(Key::Shift, Press),
            Raw(0x12, Press),
            Named(Key::Shift, Release),
            Raw(0x12, Release),
            Named(Key::Control, Press),
            Raw(0x0c, Press),
            Named(Key::Control, Release),
            Raw(0x0c, Release),
            Named(Key::Space, Press),
            Named(Key::Space, Release),
        ]
    );
    assert!(held.is_empty());
}

#[test]
fn layout_change_and_failed_release_preserve_the_held_code() {
    use Direction::{Press, Release};
    use Event::Raw;
    let mut recorder = Recorder::default();
    let mut held = HashMap::new();
    let key = Key::Unicode('a');
    send_key(&mut recorder, &mut held, key, Press, |_| Some(0)).unwrap();
    send_key(&mut recorder, &mut held, key, Press, |_| Some(12)).unwrap();
    recorder.fail_raw = true;
    assert!(send_key(&mut recorder, &mut held, key, Release, |_| Some(12)).is_err());
    recorder.fail_raw = false;
    send_key(&mut recorder, &mut held, key, Release, |_| None).unwrap();
    send_key(&mut recorder, &mut held, key, Press, |_| Some(12)).unwrap();
    assert_eq!(
        recorder.events,
        [
            Raw(0, Press),
            Raw(0, Press),
            Raw(0, Release),
            Raw(12, Press)
        ]
    );
}

#[test]
fn layout_switch_cannot_release_another_notes_physical_key() {
    use Direction::{Press, Release};
    use Event::Raw;
    let mut recorder = Recorder::default();
    let mut held = HashMap::new();
    let a = Key::Unicode('a');
    let q = Key::Unicode('q');
    send_key(&mut recorder, &mut held, a, Press, |_| Some(0)).unwrap();
    send_key(&mut recorder, &mut held, q, Press, |_| Some(0)).unwrap();
    send_key(&mut recorder, &mut held, a, Release, |_| Some(12)).unwrap();
    assert_eq!(recorder.events, [Raw(0, Press), Raw(0, Press)]);
    send_key(&mut recorder, &mut held, q, Release, |_| Some(0)).unwrap();
    assert_eq!(recorder.events.last(), Some(&Raw(0, Release)));
    assert!(held.is_empty());
}

#[test]
fn unknown_characters_and_failed_presses_do_not_inject_or_own_keys() {
    let mut recorder = Recorder::default();
    let mut held = HashMap::new();
    let key = Key::Unicode('λ');
    let error = send_key(&mut recorder, &mut held, key, Direction::Press, |_| None).unwrap_err();
    assert!(error.contains('λ'));
    recorder.fail_raw = true;
    let lookup = |_| Some(37);
    assert!(send_key(&mut recorder, &mut held, key, Direction::Press, lookup).is_err());
    recorder.fail_raw = false;
    send_key(&mut recorder, &mut held, key, Direction::Release, lookup).unwrap();
    assert!(held.is_empty());
    assert!(recorder.events.is_empty());
}
