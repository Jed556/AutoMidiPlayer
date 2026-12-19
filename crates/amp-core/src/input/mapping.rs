use std::collections::{HashMap, HashSet};
use enigo::Key;
use super::chord_wheel::StrumDirection;

/// A game binding is a physical key plus modifiers, not a text character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyStroke {
    pub key: Key,
    pub shift: bool,
    pub control: bool,
}

/// A pre-composed instrument chord paired with its selected layout binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordPad {
    pub slot: usize,
    pub pitch_classes: Vec<u8>,
    pub binding: ChordBinding,
    pub bass_pitch_class: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordBinding {
    Key(KeyStroke),
    Wheel(usize),
    WheelUp(usize),
    FretStrum { slot: usize, direction: StrumDirection },
    Pluck { slot: usize, strings: u8 },
    Frets { slot: usize, strings: u8 },
}

impl ChordBinding {
    pub fn strum_direction(self) -> Option<StrumDirection> {
        match self {
            Self::Wheel(_) => Some(StrumDirection::Down),
            Self::WheelUp(_) => Some(StrumDirection::Up),
            Self::FretStrum { direction, .. } => Some(direction),
            _ => None,
        }
    }

    pub fn is_wheel_strum(self) -> bool {
        self.strum_direction().is_some()
    }
}

#[derive(Debug, Clone)]
pub struct FretMapping {
    pub tuning: Vec<u8>,
    pub fret_count: u8,
    pub string_strokes: Vec<KeyStroke>,
    pub mode_key: Option<KeyStroke>,
}

impl KeyStroke {
    pub fn plain(key: Key) -> Self {
        Self { key, shift: false, control: false }
    }

    /// Modifiers apply only to this key-down. Releasing them immediately keeps
    /// subsequent white notes in a mixed chord from inheriting Shift or Ctrl.
    /// The base key stays held until the engine's NoteOff or tap deadline.
    pub fn press_events(self) -> Vec<(Key, bool)> {
        let mut events = Vec::with_capacity(5);
        if self.control { events.push((Key::Control, false)); }
        if self.shift { events.push((Key::Shift, false)); }
        events.push((self.key, false));
        if self.shift { events.push((Key::Shift, true)); }
        if self.control { events.push((Key::Control, true)); }
        events
    }
}

/// Parse the same binding syntax as the original player: uppercase and US
/// shifted punctuation use Shift, ^x uses Ctrl, and ^ alone means Shift+6.
pub fn parse_key_stroke(binding: &str) -> Option<KeyStroke> {
    if binding == " " { return Some(KeyStroke::plain(Key::Space)); }
    let binding = binding.trim();
    if binding.is_empty() { return None; }
    if binding.len() > 1 && binding.starts_with('^') {
        let mut stroke = parse_key_stroke(&binding[1..])?;
        stroke.control = true;
        return Some(stroke);
    }
    if binding.chars().count() != 1 {
        return parse_key_str(binding).map(KeyStroke::plain);
    }
    let character = binding.chars().next()?;
    let shifted_base = match character {
        '!' => Some('1'), '@' => Some('2'), '#' => Some('3'),
        '$' => Some('4'), '%' => Some('5'), '^' => Some('6'),
        '&' => Some('7'), '*' => Some('8'), '(' => Some('9'), ')' => Some('0'),
        '_' => Some('-'), '+' => Some('='), '{' => Some('['), '}' => Some(']'),
        '|' => Some('\\'), ':' => Some(';'), '"' => Some('\''),
        '<' => Some(','), '>' => Some('.'), '?' => Some('/'), '~' => Some('`'),
        'A'..='Z' => Some(character.to_ascii_lowercase()),
        _ => None,
    };
    let base = shifted_base.unwrap_or(character);
    // Named OEM keys send physical punctuation keys on Windows rather than
    // asking the text-input path to interpret a printable symbol as a key.
    #[cfg(target_os = "windows")]
    let key = match base {
        '-' => Some(Key::OEMMinus), '=' => Some(Key::OEMPlus),
        '[' => Some(Key::OEM4), ']' => Some(Key::OEM6), '\\' => Some(Key::OEM5),
        ';' => Some(Key::OEM1), '\'' => Some(Key::OEM7), ',' => Some(Key::OEMComma),
        '.' => Some(Key::OEMPeriod), '/' => Some(Key::OEM2), '`' => Some(Key::OEM3),
        _ => char_to_key(base),
    }?;
    #[cfg(not(target_os = "windows"))]
    let key = char_to_key(base)?;
    Some(KeyStroke { key, shift: shifted_base.is_some(), control: false })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum KeyboardLayout {
    /// 21-Key diatonic 3-octave layout (Genshin, Heartopia, etc.)
    Diatonic21,
    /// 15-Key diatonic layout (Sky: Children of the Light)
    Diatonic15,
    /// 8-Pad drum layout (Djem-djem, Halcyon, etc.)
    Drum8,
    /// 36-Key chromatic layout
    Chromatic36,
}

pub const DIATONIC_21_NOTES: [u8; 21] = [
    48, 50, 52, 53, 55, 57, 59, // Octave 3 (Z X C V B N M)
    60, 62, 64, 65, 67, 69, 71, // Octave 4 (A S D F G H J)
    72, 74, 76, 77, 79, 81, 83, // Octave 5 (Q W E R T Y U)
];

#[derive(Debug, Clone)]
pub struct NoteKeyMapping {
    layout: KeyboardLayout,
    map: HashMap<u8, KeyStroke>,
    playable_notes: Vec<u8>,
    pedal_bindings: [Option<KeyStroke>; 3],
    chord_pads: Vec<ChordPad>,
    chord_wheel: Option<super::config::ChordWheelConfigJson>,
    fret_wheel: Option<super::config::ChordWheelConfigJson>,
    timbre_key: Option<KeyStroke>,
    chord_strings: Vec<Vec<Option<u8>>>,
    chord_names: Vec<String>,
    chord_has_unknown_string: Vec<bool>,
    mixed: bool,
    frets: Option<FretMapping>,
    note_pages: HashMap<u8, usize>,
    key_pages: Option<super::key_pages::ResolvedKeyPages>,
    game_process_names: Vec<String>,
    game_target_id: Option<String>,
}

impl NoteKeyMapping {
    pub fn new(layout: KeyboardLayout) -> Self {
        let mut map = HashMap::new();
        let mut playable_notes = Vec::new();

        match layout {
            KeyboardLayout::Diatonic21 => {
                // Lower Octave (C3 - B3) -> Z X C V B N M
                let lower = [(48, 'z'), (50, 'x'), (52, 'c'), (53, 'v'), (55, 'b'), (57, 'n'), (59, 'm')];
                for (note, ch) in lower {
                    if let Some(key) = char_to_key(ch) {
                        map.insert(note, KeyStroke::plain(key));
                        playable_notes.push(note);
                    }
                }

                // Middle Octave (C4 - B4) -> A S D F G H J
                let middle = [(60, 'a'), (62, 's'), (64, 'd'), (65, 'f'), (67, 'g'), (69, 'h'), (71, 'j')];
                for (note, ch) in middle {
                    if let Some(key) = char_to_key(ch) {
                        map.insert(note, KeyStroke::plain(key));
                        playable_notes.push(note);
                    }
                }

                // Higher Octave (C5 - B5) -> Q W E R T Y U
                let upper = [(72, 'q'), (74, 'w'), (76, 'e'), (77, 'r'), (79, 't'), (81, 'y'), (83, 'u')];
                for (note, ch) in upper {
                    if let Some(key) = char_to_key(ch) {
                        map.insert(note, KeyStroke::plain(key));
                        playable_notes.push(note);
                    }
                }
            }
            KeyboardLayout::Diatonic15 => {
                let keys = [
                    (60, 'q'), (62, 'w'), (64, 'e'), (65, 'r'), (67, 't'),
                    (69, 'y'), (71, 'u'), (72, 'i'), (74, 'o'), (76, 'p'),
                    (77, 'a'), (79, 's'), (81, 'd'), (83, 'f'), (84, 'g'),
                ];
                for (note, ch) in keys {
                    if let Some(key) = char_to_key(ch) {
                        map.insert(note, KeyStroke::plain(key));
                        playable_notes.push(note);
                    }
                }
            }
            KeyboardLayout::Drum8 => {
                let keys = [
                    (36, '1'), (38, '2'), (42, '3'), (46, '4'),
                    (49, '5'), (51, '6'), (50, '7'), (45, '8'),
                ];
                for (note, ch) in keys {
                    if let Some(key) = char_to_key(ch) {
                        map.insert(note, KeyStroke::plain(key));
                        playable_notes.push(note);
                    }
                }
            }
            KeyboardLayout::Chromatic36 => {
                let chars: Vec<char> = "1234567890qwertyuiopasdfghjklzxcvbnm".chars().collect();
                for note in 48u8..=84u8 {
                    let idx = ((note - 48) as usize) % chars.len();
                    if let Some(key) = char_to_key(chars[idx]) {
                        map.insert(note, KeyStroke::plain(key));
                        playable_notes.push(note);
                    }
                }
            }
        }

        Self {
            layout,
            map,
            playable_notes,
            pedal_bindings: [None; 3],
            chord_pads: Vec::new(),
            chord_wheel: None,
            fret_wheel: None,
            timbre_key: None,
            chord_strings: Vec::new(),
            chord_names: Vec::new(),
            chord_has_unknown_string: Vec::new(),
            mixed: false,
            frets: None,
            note_pages: HashMap::new(),
            key_pages: None,
            game_process_names: Vec::new(),
            game_target_id: None,
        }
    }

    /// Creates a custom NoteKeyMapping from note pitch to character pairs.
    pub fn from_pairs(layout: KeyboardLayout, pairs: &[(u8, char)]) -> Self {
        let pairs: Vec<_> = pairs.iter().map(|&(note, ch)| (note, ch.to_string())).collect();
        Self::from_key_pairs(layout, &pairs)
    }

    /// Preserve complete config bindings, including ^1, ^A, and named keys.
    pub fn from_key_pairs(layout: KeyboardLayout, pairs: &[(u8, String)]) -> Self {
        let mut map = HashMap::new();
        let mut playable_notes = Vec::new();
        for (note, binding) in pairs {
            if let Some(stroke) = parse_key_stroke(binding) {
                map.insert(*note, stroke);
                playable_notes.push(*note);
            }
        }
        playable_notes.sort_unstable();
        playable_notes.dedup();
        Self {
            layout,
            map,
            playable_notes,
            pedal_bindings: [None; 3],
            chord_pads: Vec::new(),
            chord_wheel: None,
            fret_wheel: None,
            timbre_key: None,
            chord_strings: Vec::new(),
            chord_names: Vec::new(),
            chord_has_unknown_string: Vec::new(),
            mixed: false,
            frets: None,
            note_pages: HashMap::new(),
            key_pages: None,
            game_process_names: Vec::new(),
            game_target_id: None,
        }
    }

    /// Pedal order follows MIDI CC64 (sustain), CC66 (sostenuto), CC67 (soft).
    pub fn with_pedal_bindings(mut self, layout: &super::config::KeyboardLayoutJson) -> Self {
        self.pedal_bindings = [
            layout.sustain_key.as_deref(),
            layout.sostenuto_key.as_deref(),
            layout.una_corda_key.as_deref(),
        ].map(|binding| binding.and_then(parse_key_stroke));
        self
    }

    pub fn pedal_bindings(&self) -> &[Option<KeyStroke>; 3] {
        &self.pedal_bindings
    }

    pub fn with_chord_bindings(mut self, pads: Vec<ChordPad>) -> Self {
        self.chord_pads = pads;
        self.chord_wheel = None;
        self.fret_wheel = None;
        self.timbre_key = None;
        self.chord_strings.clear();
        self.chord_names.clear();
        self.chord_has_unknown_string.clear();
        self.mixed = false;
        self.frets = None;
        self
    }

    pub fn with_chord_pads(mut self, instrument: &super::config::InstrumentConfigJson, layout: &super::config::KeyboardLayoutJson) -> Self {
        if instrument.supports_chords == Some(false) || !instrument.supports_chord_layout(&layout.id) {
            return self.with_chord_bindings(Vec::new());
        }
        let wheel = (instrument.chord_mode == super::config::ChordMode::Wheel)
            .then(|| layout.chord_wheel.as_ref().filter(|wheel| wheel.is_valid())).flatten();
        if instrument.chord_mode == super::config::ChordMode::Wheel && wheel.is_none() { return self.with_chord_bindings(Vec::new()); }
        let pads = instrument.chords.iter().enumerate()
            .filter_map(|(index, pad)| {
                let binding = if let Some(wheel) = wheel {
                    let pages = if instrument.paged_chords == Some(false) { 1 } else { wheel.page_count };
                    if index >= wheel.positions.len() * pages { return None; }
                    ChordBinding::Wheel(index)
                } else {
                    ChordBinding::Key(parse_key_stroke(layout.chord_keys.as_ref()?.get(index)?)?)
                };
                if pad.pitch_classes.iter().any(|&pitch| pitch > 11)
                    || pad.bass_pitch_class.is_some_and(|pitch| pitch > 11)
                    || pad.pitch_classes.iter().copied().collect::<HashSet<_>>().len() < 2 { return None; }
                Some(ChordPad { slot: index, pitch_classes: pad.pitch_classes.clone(), binding, bass_pitch_class: pad.bass_pitch_class })
            }).collect();
        self = self.with_chord_bindings(pads);
        self.chord_names = instrument.chords.iter().map(|chord| chord.name.clone()).collect();
        self.chord_has_unknown_string = instrument
            .chords
            .iter()
            .map(|shape| {
                shape
                    .string_pitches
                    .as_ref()
                    .is_some_and(|sp| sp.iter().any(Option::is_none))
            })
            .collect();
        // Pad-only layouts still need the instrument's pitch set for chord
        // detection and adapted listening, without acquiring melody key output.
        if self.map.is_empty() {
            self.playable_notes = instrument.notes.clone();
            self.playable_notes.sort_unstable();
            self.playable_notes.dedup();
        }
        if let Some(wheel) = wheel {
            let mut wheel = wheel.clone();
            if instrument.paged_chords == Some(false) { wheel.page_count = 1; }
            self.timbre_key = wheel.timbre_key.as_deref().and_then(parse_key_stroke);
            self.chord_wheel = Some(wheel);
            // Chord mode has no chromatic keys. Keep its pitch set for detection
            // and Listen Mode without sending piano-mode keys for unmatched notes.
            self.map.clear();
            self.playable_notes = instrument.notes.clone();
            self.playable_notes.sort_unstable();
            self.playable_notes.dedup();
        }
        self
    }

    pub fn chord_pads(&self) -> &[ChordPad] { &self.chord_pads }
    pub fn chord_slot(&self, binding: ChordBinding) -> Option<usize> {
        self.chord_pads.iter().find(|pad| pad.binding == binding).map(|pad| pad.slot)
    }
    pub fn has_playable_bindings(&self) -> bool {
        !self.map.is_empty() || !self.chord_pads.is_empty() || self.frets.is_some()
    }
    /// Default physical wheel when the selected input mode is entered.
    pub fn chord_wheel(&self) -> Option<&super::config::ChordWheelConfigJson> {
        self.chord_wheel.as_ref().or(self.fret_wheel.as_ref())
    }
    pub fn wheel_for_mode(&self, frets: bool) -> Option<&super::config::ChordWheelConfigJson> {
        if frets { self.fret_wheel.as_ref() } else { self.chord_wheel.as_ref() }
    }
    pub fn timbre_key(&self) -> Option<KeyStroke> { self.timbre_key }
    pub fn is_mixed(&self) -> bool { self.mixed }
    pub fn is_chord_only(&self) -> bool { self.map.is_empty() && !self.chord_pads.is_empty() }
    pub fn is_pad_only(&self) -> bool { self.is_chord_only() && self.chord_wheel().is_none() }
    pub fn string_pitches(&self, slot: usize) -> &[Option<u8>] {
        self.chord_strings.get(slot).map(Vec::as_slice).unwrap_or_default()
    }
    pub fn chord_name(&self, slot: usize) -> Option<&str> {
        self.chord_names.get(slot).map(String::as_str)
    }
    pub fn chord_has_unknown_string(&self, slot: usize) -> bool {
        self.chord_has_unknown_string.get(slot).copied().unwrap_or(false)
    }
    pub fn frets(&self) -> Option<&FretMapping> { self.frets.as_ref() }
    pub fn note_page(&self, note: u8) -> Option<usize> { self.note_pages.get(&note).copied() }
    pub fn key_pages(&self) -> Option<&super::key_pages::ResolvedKeyPages> { self.key_pages.as_ref() }
    pub fn key_page_context(&self) -> Option<String> {
        self.key_pages.as_ref().map(|pages| {
            let slots: Vec<String> = pages.page_slots.iter().map(usize::to_string).collect();
            format!(
                "{}:{}",
                self.game_target_id.as_deref().unwrap_or(""),
                slots.join(",")
            )
        })
    }

    /// Pair a paged keyboard instrument with its layout's key rows and page controls.
    pub fn with_key_pages(
        mut self,
        instrument: &super::config::InstrumentConfigJson,
        layout: &super::config::KeyboardLayoutJson,
    ) -> Self {
        self.map.clear();
        self.playable_notes.clear();
        self.note_pages.clear();
        self.key_pages = None;
        let Some(config) = layout.key_pages.as_ref() else {
            return self;
        };
        let Some(resolved) = super::key_pages::ResolvedKeyPages::from_config(
            &instrument.pages,
            instrument.default_page,
            config,
        ) else {
            return self;
        };
        for (page_index, page) in instrument.pages.iter().enumerate() {
            let mut flat_index = 0usize;
            for (row_index, row) in page.keys.iter().enumerate() {
                for (col_index, cell) in row.iter().enumerate() {
                    let Some(pitch) = cell else {
                        continue;
                    };
                    let binding = layout
                        .key_rows
                        .as_ref()
                        .and_then(|rows| rows.get(row_index))
                        .and_then(|r| r.get(col_index))
                        .and_then(|b| b.as_deref())
                        .or_else(|| layout.keys.get(flat_index).map(String::as_str));
                    flat_index += 1;
                    if let Some(stroke) = binding.and_then(parse_key_stroke) {
                        self.map.insert(*pitch, stroke);
                        self.note_pages.insert(*pitch, page_index);
                        self.playable_notes.push(*pitch);
                    }
                }
            }
        }
        self.playable_notes.sort_unstable();
        self.playable_notes.dedup();
        self.key_pages = Some(resolved);
        self
    }

    pub fn with_frets(mut self, instrument: &super::config::InstrumentConfigJson,
        layout: &super::config::KeyboardLayoutJson, wheel: &super::config::ChordWheelConfigJson) -> Self {
        self = self.with_chord_bindings(Vec::new());
        self.map.clear();
        self.playable_notes.clear();
        let Some(guitar) = instrument.guitar.as_ref().filter(|guitar| guitar.is_valid()) else { return self; };
        let Some(fretboard) = layout.fretboard.as_ref().filter(|fretboard| fretboard.is_valid()) else { return self; };
        if !instrument.supports_fret_layout(&layout.id) || !wheel.is_valid()
            || fretboard.string_keys.len() != guitar.tuning.len() { return self; }
        let Some(strokes) = fretboard.string_keys.iter().map(|binding| parse_key_stroke(binding))
            .collect::<Option<Vec<_>>>() else { return self; };
        // One held selector applies to all six strings in the reference game.
        // The last page contains the open-string selector; frets start at slot 0.
        let mut resolved_wheel = wheel.clone();
        if let Some(page_keys) = &fretboard.page_keys {
            resolved_wheel.page_keys.clone_from(page_keys);
        }
        if let Some(strum_buttons) = &fretboard.strum_buttons {
            resolved_wheel.strum_buttons = Some(strum_buttons.clone());
        }
        if let Some(mode_key) = &fretboard.mode_key {
            resolved_wheel.mode_key = Some(mode_key.clone());
        }
        if let Some(timbre_key) = &fretboard.timbre_key {
            resolved_wheel.timbre_key = Some(timbre_key.clone());
        }
        resolved_wheel.page_count = if instrument.paged_frets == Some(false) { 1 }
            else { (guitar.fret_count as usize).div_ceil(wheel.positions.len()) + 1 };
        self.timbre_key = resolved_wheel.timbre_key.as_deref().and_then(parse_key_stroke);
        self.fret_wheel = Some(resolved_wheel);
        self.playable_notes = guitar.tuning.iter().flat_map(|pitch| *pitch..=(*pitch + guitar.fret_count)).collect();
        self.playable_notes.sort_unstable();
        self.playable_notes.dedup();
        self.frets = Some(FretMapping { tuning: guitar.tuning.clone(), fret_count: guitar.fret_count,
            string_strokes: strokes,
            mode_key: fretboard.mode_key.as_deref().or(wheel.mode_key.as_deref()).and_then(parse_key_stroke) });
        self
    }

    /// Combine one chord wheel and its linked fret layout, which owns the string bindings.
    pub fn with_guitar_chords(self, instrument: &super::config::InstrumentConfigJson,
        chord_layout: &super::config::KeyboardLayoutJson, fret_layout: &super::config::KeyboardLayoutJson,
        mixed: bool) -> Self {
        let mut chord = self.with_chord_pads(instrument, chord_layout);
        let unavailable = || Self::from_pairs(chord.layout, &[]);
        let Some(wheel) = chord_layout.chord_wheel.as_ref() else { return unavailable(); };
        if !instrument.pluck_strings || chord.chord_wheel.is_none() || chord.chord_pads.is_empty()
            || !fret_layout.fretboard.as_ref().is_some_and(|f| f.wheel_layout.eq_ignore_ascii_case(&chord_layout.id)) {
            return if mixed { unavailable() } else { chord };
        }
        let fret = unavailable().with_frets(instrument, fret_layout, wheel);
        if fret.frets.is_none() { return if mixed { unavailable() } else { chord }; }
        chord.chord_strings = instrument.chords.iter().map(|shape| {
            shape.string_pitches.iter().flatten().map(|entry| match entry {
                Some(super::config::StringPitch::Pitch(pitch @ 0..=127)) => Some(*pitch),
                _ => None,
            }).collect()
        }).collect();
        chord.frets = fret.frets;
        chord.playable_notes = fret.playable_notes;
        chord.timbre_key = fret.timbre_key.or(chord.timbre_key);
        if mixed { chord.fret_wheel = fret.fret_wheel; }
        chord.mixed = mixed;
        chord
    }

    /// Runtime target inherited from the owning game's definition and preferences.
    /// Layout files contain controls only, never executable metadata.
    pub fn with_game_process_names(mut self, names: &[String]) -> Self {
        self.game_process_names = names.to_vec();
        self
    }

    pub fn game_process_names(&self) -> &[String] { &self.game_process_names }

    pub fn with_game_target(mut self, game: &super::config::GameConfig) -> Self {
        self.game_target_id = Some(game.id.clone());
        self.game_process_names = game.process_names.clone();
        self
    }

    pub fn wheel_context(&self) -> Option<String> {
        self.wheel_context_for_mode(self.chord_wheel.is_none())
    }
    pub fn wheel_context_for_mode(&self, frets: bool) -> Option<String> {
        self.wheel_for_mode(frets).map(|wheel| {
            // Rebinding page, strum, mode, or timbre keys does not change the current page in the game.
            let mut identity = wheel.clone();
            identity.page_keys = Default::default();
            identity.strum_buttons = None;
            identity.mode_key = None;
            identity.timbre_key = None;
            format!("{}:{}:{frets}:{}", self.game_target_id.as_deref().unwrap_or(""),
                self.game_process_names.join("|"), serde_json::to_string(&identity).unwrap_or_default())
        })
    }

    pub fn game_identity(&self) -> Option<String> {
        self.chord_wheel().map(|_| {
            format!("{}:{}", self.game_target_id.as_deref().unwrap_or(""), self.game_process_names.join("|"))
        })
    }

    /// Resolves a MIDI note to an Enigo physical Key, if mapped.
    pub fn get_key(&self, note: u8) -> Option<Key> {
        self.get_stroke(note).map(|stroke| stroke.key)
    }

    pub fn get_stroke(&self, note: u8) -> Option<KeyStroke> {
        self.map.get(&note).copied()
    }

    /// Returns the active keyboard layout.
    pub fn layout(&self) -> KeyboardLayout {
        self.layout
    }

    /// Returns a slice of all directly playable note numbers in this layout.
    pub fn playable_notes(&self) -> &[u8] {
        &self.playable_notes
    }

    /// Returns the minimum and maximum playable note pitches in this layout.
    pub fn pitch_range(&self) -> (u8, u8) {
        let min = *self.playable_notes.first().unwrap_or(&48);
        let max = *self.playable_notes.last().unwrap_or(&83);
        (min, max)
    }

    /// Returns all distinct physical keys in this layout (used for panic release).
    pub fn all_keys(&self) -> Vec<Key> {
        let mut keys = HashSet::new();
        let page_strokes: Vec<KeyStroke> = self
            .key_pages
            .iter()
            .flat_map(|pages| pages.all_key_strokes())
            .collect();
        for stroke in self.map.values().chain(self.pedal_bindings.iter().flatten())
            .chain(self.chord_pads.iter().filter_map(|pad| match &pad.binding {
                ChordBinding::Key(stroke) => Some(stroke), _ => None,
            })).chain(self.frets.iter().flat_map(|frets| &frets.string_strokes))
            .chain(&page_strokes) {
            keys.insert(stroke.key);
            if stroke.shift { keys.insert(Key::Shift); }
            if stroke.control { keys.insert(Key::Control); }
        }
        keys.into_iter().collect()
    }

    /// Converts a Key to a printable char for logging.
    pub fn key_to_char(key: Key) -> char {
        key_to_char(key)
    }
}

/// Maps a character to a physical key. Letters are case-folded; Shift is
/// tracked separately by `KeyStroke`.
///
/// On Windows, ASCII letters and digits use enigo's layout-independent virtual
/// key variants (`Key::A`, `Key::Num1`, ...). Those variants only exist on
/// Windows. Other platforms represent them as `Key::Unicode` until output,
/// where macOS uses the virtual keycode from the main thread's layout snapshot.
pub fn char_to_key(c: char) -> Option<Key> {
    let c = if c.is_ascii_alphabetic() { c.to_ascii_lowercase() } else { c };
    #[cfg(target_os = "windows")]
    if let Some(key) = windows_virtual_key(c) {
        return Some(key);
    }
    Some(Key::Unicode(c))
}

#[cfg(target_os = "windows")]
fn windows_virtual_key(c: char) -> Option<Key> {
    match c {
        'a'..='z' => {
            match c {
                'a' => Some(Key::A),
                'b' => Some(Key::B),
                'c' => Some(Key::C),
                'd' => Some(Key::D),
                'e' => Some(Key::E),
                'f' => Some(Key::F),
                'g' => Some(Key::G),
                'h' => Some(Key::H),
                'i' => Some(Key::I),
                'j' => Some(Key::J),
                'k' => Some(Key::K),
                'l' => Some(Key::L),
                'm' => Some(Key::M),
                'n' => Some(Key::N),
                'o' => Some(Key::O),
                'p' => Some(Key::P),
                'q' => Some(Key::Q),
                'r' => Some(Key::R),
                's' => Some(Key::S),
                't' => Some(Key::T),
                'u' => Some(Key::U),
                'v' => Some(Key::V),
                'w' => Some(Key::W),
                'x' => Some(Key::X),
                'y' => Some(Key::Y),
                'z' => Some(Key::Z),
                _ => None,
            }
        }
        '0' => Some(Key::Num0),
        '1' => Some(Key::Num1),
        '2' => Some(Key::Num2),
        '3' => Some(Key::Num3),
        '4' => Some(Key::Num4),
        '5' => Some(Key::Num5),
        '6' => Some(Key::Num6),
        '7' => Some(Key::Num7),
        '8' => Some(Key::Num8),
        '9' => Some(Key::Num9),
        _ => None,
    }
}

pub fn parse_key_str(s: &str) -> Option<Key> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    match lower.as_str() {
        "space" => Some(Key::Space),
        "enter" | "return" => Some(Key::Return),
        "tab" => Some(Key::Tab),
        "backspace" => Some(Key::Backspace),
        "escape" | "esc" => Some(Key::Escape),
        "shift" => Some(Key::Shift),
        "control" | "ctrl" => Some(Key::Control),
        "alt" => Some(Key::Alt),
        #[cfg(not(windows))]
        "option" => Some(Key::Alt),
        "capslock" | "caps_lock" => Some(Key::CapsLock),
        "meta" => Some(Key::Meta),
        #[cfg(not(windows))]
        "command" | "cmd" | "super" | "win" | "windows" => Some(Key::Meta),
        "arrowup" | "up" => Some(Key::UpArrow),
        "arrowdown" | "down" => Some(Key::DownArrow),
        "arrowleft" | "left" => Some(Key::LeftArrow),
        "arrowright" | "right" => Some(Key::RightArrow),
        "delete" => Some(Key::Delete),
        "home" => Some(Key::Home),
        "end" => Some(Key::End),
        "pageup" => Some(Key::PageUp),
        "pagedown" => Some(Key::PageDown),
        "numpad0" => Some(Key::Numpad0),
        "numpad1" => Some(Key::Numpad1),
        "numpad2" => Some(Key::Numpad2),
        "numpad3" => Some(Key::Numpad3),
        "numpad4" => Some(Key::Numpad4),
        "numpad5" => Some(Key::Numpad5),
        "numpad6" => Some(Key::Numpad6),
        "numpad7" => Some(Key::Numpad7),
        "numpad8" => Some(Key::Numpad8),
        "numpad9" => Some(Key::Numpad9),
        "numpadadd" => Some(Key::Add),
        "numpadsubtract" => Some(Key::Subtract),
        "numpadmultiply" => Some(Key::Multiply),
        "numpaddivide" => Some(Key::Divide),
        "numpaddecimal" => Some(Key::Decimal),
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "insert" => Some(Key::Insert),
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "numlock" => Some(Key::Numlock),
        #[cfg(target_os = "windows")]
        "scrolllock" => Some(Key::Scroll),
        #[cfg(all(unix, not(target_os = "macos")))]
        "scrolllock" => Some(Key::ScrollLock),
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "pause" => Some(Key::Pause),
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "printscreen" => Some(Key::PrintScr),
        "f1" => Some(Key::F1), "f2" => Some(Key::F2), "f3" => Some(Key::F3),
        "f4" => Some(Key::F4), "f5" => Some(Key::F5), "f6" => Some(Key::F6),
        "f7" => Some(Key::F7), "f8" => Some(Key::F8), "f9" => Some(Key::F9),
        "f10" => Some(Key::F10), "f11" => Some(Key::F11), "f12" => Some(Key::F12),
        "f13" => Some(Key::F13), "f14" => Some(Key::F14), "f15" => Some(Key::F15),
        "f16" => Some(Key::F16), "f17" => Some(Key::F17), "f18" => Some(Key::F18),
        "f19" => Some(Key::F19), "f20" => Some(Key::F20),
        // Mouse buttons as note bindings (e.g. custom layouts). The
        // Windows output backend turns these virtual keys into real clicks.
        #[cfg(target_os = "windows")]
        "mouseleft" | "mouse_left" | "mouse-left" | "leftclick" | "left_click" | "lmb" => Some(Key::LButton),
        #[cfg(target_os = "windows")]
        "mouseright" | "mouse_right" | "mouse-right" | "rightclick" | "right_click" | "rmb" => Some(Key::RButton),
        #[cfg(target_os = "windows")]
        "mousemiddle" | "mouse_middle" | "mouse-middle" | "middleclick" | "middle_click" | "mmb" => Some(Key::MButton),
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "f21" => Some(Key::F21),
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "f22" => Some(Key::F22),
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "f23" => Some(Key::F23),
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "f24" => Some(Key::F24),
        _ => {
            if trimmed.chars().count() == 1 {
                let c = trimmed.chars().next().unwrap();
                char_to_key(c)
            } else if let Some(rest) = trimmed.strip_prefix('^') {
                if rest.chars().count() == 1 {
                    let c = rest.chars().next().unwrap();
                    char_to_key(c)
                } else {
                    parse_key_str(rest)
                }
            } else {
                None
            }
        }
    }
}

pub fn key_to_char(key: Key) -> char {
    #[cfg(target_os = "windows")]
    if let Some(c) = windows_virtual_key_char(key) {
        return c;
    }
    match key {
        Key::Unicode(c) => c,
        _ => '?',
    }
}

#[cfg(target_os = "windows")]
fn windows_virtual_key_char(key: Key) -> Option<char> {
    Some(match key {
        Key::A => 'a',
        Key::B => 'b',
        Key::C => 'c',
        Key::D => 'd',
        Key::E => 'e',
        Key::F => 'f',
        Key::G => 'g',
        Key::H => 'h',
        Key::I => 'i',
        Key::J => 'j',
        Key::K => 'k',
        Key::L => 'l',
        Key::M => 'm',
        Key::N => 'n',
        Key::O => 'o',
        Key::P => 'p',
        Key::Q => 'q',
        Key::R => 'r',
        Key::S => 's',
        Key::T => 't',
        Key::U => 'u',
        Key::V => 'v',
        Key::W => 'w',
        Key::X => 'x',
        Key::Y => 'y',
        Key::Z => 'z',
        Key::Num0 => '0',
        Key::Num1 => '1',
        Key::Num2 => '2',
        Key::Num3 => '3',
        Key::Num4 => '4',
        Key::Num5 => '5',
        Key::Num6 => '6',
        Key::Num7 => '7',
        Key::Num8 => '8',
        Key::Num9 => '9',
        _ => return None,
    })
}
