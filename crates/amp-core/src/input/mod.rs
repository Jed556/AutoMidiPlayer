pub mod config;
pub mod config_scan;
pub mod defaults_sync;
pub mod key_pages;
#[cfg(any(target_os = "macos", test))]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::initialize_keyboard_layout;
pub mod mapping;
pub mod simulator;
pub mod chord_wheel;

pub use config::{
    scan_games, scan_keyboard_layouts, ChordConfigJson, FretLayoutJson, GameConfig, GuitarConfigJson, InstrumentConfigJson,
    InstrumentPageJson, KeyPageMode, KeyPagesConfigJson, KeyboardLayoutJson, LoadedGameBundle, StrumButtonsJson,
};
pub use chord_wheel::{parse_wheel_binding, GuitarTimbre, GuitarTimbreMode, StrumDirection, WheelBinding};
pub use key_pages::{KeyPageState, ResolvedKeyPages};
pub use mapping::{char_to_key, parse_key_str, parse_key_stroke, KeyStroke, KeyboardLayout, NoteKeyMapping};
pub use simulator::KeySimulator;
