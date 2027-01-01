use crate::transcription::catalog::RefreshInterval;
use serde_json::Value;

// Picker preferences contain the same opaque keys as a snapshot. Never
// store a catalog URL, service address or local path as a model preference.
fn model_keys(value: &Value) -> bool {
    let Some(keys) = value.as_array() else {
        return false;
    };
    let mut seen = std::collections::HashSet::new();
    keys.iter().all(|key| {
        key.as_str().is_some_and(|id| {
            !id.is_empty()
                && id.len() <= 256
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_'))
                && seen.insert(id)
        })
    })
}

fn valid(key: &str, value: &Value) -> bool {
    match key {
        "whenModelCanPause" | "whenModelCannotPause" => {
            matches!(
                value.as_str(),
                Some("alwaysAsk" | "keepConverting" | "stopConversion")
            ) || key == "whenModelCanPause" && value == "pauseConversion"
        }
        "playbackProtection" | "paceWhenBackgrounded" | "preloadModels" => value.is_boolean(),
        "resumeDelaySeconds" | "modelRetentionSeconds" => {
            value.as_u64().is_some_and(|n| n < 100 * 3600)
        }
        "modelOrder" | "hiddenModels" => model_keys(value),
        "catalogRefreshInterval" => RefreshInterval::from_setting(value).is_some(),
        "modelRetention" => matches!(value.as_str(), Some("adaptive" | "immediate" | "custom")),
        "gameFocus" => matches!(value.as_str(), Some("throttle" | "pauseAndUnload")),
        "backgroundSpeed" => {
            value.is_null() || value.as_u64().is_some_and(|n| (1..=100).contains(&n))
        }
        "cpuThreads" => value.is_null() || value.as_u64().is_some_and(|n| n > 0),
        "processingDevice" => value
            .as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= 512),
        _ => true,
    }
}

pub(super) fn normalize(document: &mut Value) {
    let defaults = &super::defaults::document()["midiTranscription"];
    let section = &mut document["midiTranscription"];
    if !section.is_object() {
        *section = defaults.clone();
        return;
    }
    for (key, default) in defaults.as_object().expect("transcription defaults") {
        if section.get(key).is_none_or(|v| !valid(key, v)) {
            section[key] = default.clone();
        }
    }
}

pub(super) fn validate_patch(patch: &Value) -> Result<(), String> {
    if let Some(section) = patch.get("midiTranscription") {
        for (key, value) in section
            .as_object()
            .ok_or("Expected MIDI transcription settings")?
        {
            if !valid(key, value) {
                return Err(format!("Invalid MIDI transcription preference: {key}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "transcription_tests.rs"]
mod tests;
