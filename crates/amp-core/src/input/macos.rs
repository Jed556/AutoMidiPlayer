//! HIToolbox requires main-queue access to the active keyboard layout.
//! Only the resulting virtual keycodes cross over to the playback thread.

use enigo::{Direction, Key, Keyboard};
use std::collections::HashMap;

#[cfg(target_os = "macos")]
mod system;
#[cfg(target_os = "macos")]
pub use system::initialize_keyboard_layout;
#[cfg(target_os = "macos")]
pub(super) use system::keycode;

fn build_keycodes(mut translate: impl FnMut(u16, bool) -> Option<char>) -> HashMap<char, u16> {
    let mut codes = HashMap::new();
    // Search the typing area (including ISO and JIS keys), never the keypad.
    // Prefer an unshifted match. AMP's KeyStroke already sends modifiers.
    for shifted in [false, true] {
        for code in (0x00..=0x23)
            .chain(0x25..=0x2f)
            .chain([0x31, 0x32, 0x5d, 0x5e])
        {
            if let Some(c) = translate(code, shifted).filter(|c| !c.is_control()) {
                codes.entry(c).or_insert(code);
            }
        }
    }
    codes
}

pub(super) fn send_key(
    keyboard: &mut impl Keyboard,
    held: &mut HashMap<char, u16>,
    key: Key,
    direction: Direction,
    lookup: impl FnOnce(char) -> Option<u16>,
) -> Result<(), String> {
    let Key::Unicode(c) = key else {
        return keyboard.key(key, direction).map_err(|e| e.to_string());
    };

    // Enigo 0.6.1 resolves Unicode through TIS even on key-up. Use raw for
    // both edges and keep the original code if the user switches layouts.
    let code = match held.get(&c) {
        Some(&code) => code,
        // A cancelled page switch may clean up a press that never succeeded.
        None if direction == Direction::Release => return Ok(()),
        None => lookup(c).ok_or_else(|| {
            format!("No key for {c:?} in the current macOS keyboard layout. Check your input source and AMP bindings.")
        })?,
    };
    // A layout change can assign an already-held physical key to a second
    // character. Only the last owner should send the physical key-up.
    let shared_release = direction == Direction::Release
        && held
            .iter()
            .any(|(&other, &value)| other != c && value == code);
    if !shared_release {
        keyboard.raw(code, direction).map_err(|e| e.to_string())?;
    }
    match direction {
        Direction::Press => {
            held.insert(c, code);
        }
        Direction::Release => {
            held.remove(&c);
        }
        Direction::Click => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests;
