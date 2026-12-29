//! Section order follows Settings. The renderer and native services still share
//! their existing flat API, including the hotkey and MIDI source arrays.
use serde::{ser::SerializeMap, Serialize, Serializer};
use serde_json::Value;

// Only list fields that move from the root. Existing nested preferences
// (audio, pedals, accents and alerts) retain their own names and ownership.
const SECTIONS: &[(&str, &[&str])] = &[
    (
        "player",
        &[
            "autoEnableListenMode",
            "keypressMethod",
            "enableKeyUp",
            "keyPressDelayMs",
            "doNotRepeatPlayedSongs",
            "overlapBehavior",
            "repressGapMs",
            "autoCorrectThreshold",
            "autoCorrectDefault",
        ],
    ),
    (
        "audio",
        &[
            "gamePreviewFollowNoteTiming",
            "volumeNormalization",
            "customSoundFontPaths",
        ],
    ),
    ("input", &["midiInputPortId"]),
    (
        "shortcuts",
        &["hotkeysEnabled", "mouseStopClick", "hotkeys"],
    ),
    (
        "songDefaults",
        &[
            "fetchSongDetailsFromSources",
            "resolveSongDetailsFromFilename",
            "defaultBaseKeyOffset",
            "defaultKeyOffset",
            "autoDetectBaseKey",
            "defaultTranspose",
            "defaultEnableKeyChangeMarkers",
            "defaultSpeed",
            "defaultHoldNotes",
            "defaultTapThresholdMs",
            "defaultMergeNotes",
            "defaultMergeToleranceMs",
            "defaultChordDetectionMilliseconds",
        ],
    ),
    ("midiSources", &[]),
    ("midiTranscription", &[]),
    (
        "ui",
        &["theme", "smoothScrolling", "reducePianoRollEffects"],
    ),
    ("system", &["minimizeToTray", "closeToTray"]),
    (
        "updates",
        &[
            "autoCheckUpdates",
            "updateCheckFrequency",
            "autoDownloadUpdates",
            "includeBetaUpdates",
        ],
    ),
    (
        "locations",
        &[
            "gameLocations",
            "midiFolder",
            "autoScanMidiFolder",
            "downloadToMidiFolder",
        ],
    ),
    (
        "storage",
        &["cacheAutoClean", "cacheMaxSizeMb", "pageCaching"],
    ),
    ("crashReporting", &["telemetryOptIn"]),
    ("alerts", &["notifyAccountRisk"]),
    (
        "debug",
        &["debugModeEnabled", "crashLogVerbosity", "logPlayedNotes"],
    ),
];

fn member(key: &str) -> &str {
    match key {
        "hotkeysEnabled" => "enabled",
        "hotkeys" => "bindings",
        "defaultBaseKeyOffset" => "baseKeyOffset",
        "defaultKeyOffset" => "keyOffset",
        "defaultTranspose" => "transpose",
        "defaultEnableKeyChangeMarkers" => "enableKeyChangeMarkers",
        "defaultSpeed" => "speed",
        "defaultHoldNotes" => "holdNotes",
        "defaultTapThresholdMs" => "tapThresholdMs",
        "defaultMergeNotes" => "mergeNotes",
        "defaultMergeToleranceMs" => "mergeToleranceMs",
        "defaultChordDetectionMilliseconds" => "chordDetectionMilliseconds",
        _ => key,
    }
}

pub(super) fn validate(document: &Value) -> Result<(), String> {
    for &(section, _) in SECTIONS {
        let Some(value) = document.get(section) else {
            continue;
        };
        if section == "midiSources" {
            if !value.is_array() {
                return Err("Expected an array at /midiSources".into());
            }
        } else if !value.is_object() {
            return Err(format!("Expected an object at /{section}"));
        }
    }
    Ok(())
}

pub(super) fn group(settings: &mut Value) {
    for &(section, fields) in SECTIONS {
        for &key in fields {
            if let Some(value) = settings.as_object_mut().unwrap().remove(key) {
                settings[section][member(key)] = value;
            }
        }
    }
}

/// Extract only recognized fields. A grouped value takes precedence over a
/// legacy copy even when it is false, zero, null, or an empty collection.
pub(super) fn flatten(document: &mut Value) {
    let root = document.as_object_mut().unwrap();
    for &(section, fields) in SECTIONS {
        let Some(mut group) = root.remove(section) else {
            continue;
        };
        let Some(object) = group.as_object_mut() else {
            root.insert(section.into(), group);
            continue;
        };
        for &key in fields {
            if let Some(value) = object.remove(member(key)) {
                root.insert(key.into(), value);
            }
        }
        if !object.is_empty() {
            root.insert(section.into(), group);
        }
    }
}

/// serde_json normally sorts object keys alphabetically. Keep the Settings
/// navigation order on disk without changing serialization for other files.
pub(super) struct Ordered<'a>(pub &'a Value);

impl Serialize for Ordered<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let root = self.0.as_object().unwrap();
        let mut map = serializer.serialize_map(Some(root.len()))?;
        for &(section, _) in SECTIONS {
            if let Some(value) = root.get(section) {
                map.serialize_entry(section, value)?;
            }
        }
        for (key, value) in root {
            if !SECTIONS.iter().any(|(section, _)| key == section) {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}
