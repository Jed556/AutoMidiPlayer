use super::*;

#[test]
fn release_logs_drop_decoder_and_redraw_chatter_but_keep_actionable_diagnostics() {
    let mp3 = "symphonia_bundle_mp3::layer3";
    let underflow = "mpa: invalid main_data_begin, underflow by 450 bytes";
    for (target, level, message, filtered) in [
        (
            "tao::platform_impl::platform::event_loop::runner",
            Level::Debug,
            "NewEvents emitted",
            true,
        ),
        (
            "symphonia_core::formats::probe",
            Level::Debug,
            "selected format reader",
            true,
        ),
        (
            "symphonia_metadata::utils::images",
            Level::Debug,
            "detecting format of image",
            true,
        ),
        (
            "symphonia_bundle_flac::demuxer",
            Level::Info,
            "seeking to frame_ts=1",
            true,
        ),
        (
            "symphonia_bundle_mp3::demuxer",
            Level::Info,
            "using xing header for duration",
            true,
        ),
        (mp3, Level::Warn, underflow, true),
        (mp3, Level::Error, underflow, false),
        (mp3, Level::Warn, "invalid frame", false),
        ("tao::window", Level::Warn, "window unavailable", false),
        ("transcription", Level::Info, "Transcription started", false),
        (
            "amp_core::player::note_diagnostics",
            Level::Info,
            "note",
            false,
        ),
    ] {
        let check = |debug| {
            release_noise(
                &Record::builder()
                    .target(target)
                    .level(level)
                    .args(format_args!("{message}"))
                    .build(),
                debug,
            )
        };
        assert!(!check(true), "{target} {message}");
        assert_eq!(check(false), filtered, "{target} {message}");
    }
}

#[test]
fn test_channel_resolution() {
    assert_eq!(diagnostic_channel("amp_core::player::note_diagnostics"), Some(LogChannel::InputOutput));
    assert_eq!(diagnostic_channel("amp_core::player::scheduler_diagnostics"), Some(LogChannel::Scheduler));
    assert_eq!(diagnostic_channel("amp_core::player::engine"), None);
    assert_eq!(resolve_step_channel("MIDI_PARSE_HEADER"), LogChannel::MidiParser);
    assert_eq!(resolve_step_channel("TRACK_CHUNK"), LogChannel::MidiParser);
    assert_eq!(resolve_step_channel("PLAYBACK_START"), LogChannel::Playback);
    assert_eq!(resolve_step_channel("GAME_FOCUS_LOST"), LogChannel::Playback);
    assert_eq!(resolve_step_channel("SEEK_OFFSET"), LogChannel::Playback);
    assert_eq!(resolve_step_channel("SCHEDULER_TICK"), LogChannel::Scheduler);
    assert_eq!(resolve_step_channel("MAPPING_RESOLVE"), LogChannel::Mapping);
    assert_eq!(resolve_step_channel("PERF_STATS"), LogChannel::Performance);
    assert_eq!(resolve_step_channel("INPUT_KEY_DOWN"), LogChannel::InputOutput);
    assert_eq!(resolve_step_channel("CUSTOM_EVENT"), LogChannel::App);
}

#[test]
fn test_log_channel_filenames() {
    assert_eq!(LogChannel::App.file_name(), "app.log");
    assert_eq!(LogChannel::Errors.file_name(), "errors.log");
    assert_eq!(LogChannel::MidiParser.file_name(), "midi-parser.log");
    assert_eq!(LogChannel::Playback.file_name(), "playback.log");
    assert_eq!(LogChannel::Scheduler.file_name(), "scheduler.log");
    assert_eq!(LogChannel::InputOutput.file_name(), "input-output.log");
    assert_eq!(LogChannel::Mapping.file_name(), "mapping.log");
    assert_eq!(LogChannel::Performance.file_name(), "performance.log");
}

#[test]
fn test_should_write_message_verbosity() {
    // Errors only (0)
    assert!(should_write_message("Failed to open file", ERRORS_ONLY_VERBOSITY));
    assert!(should_write_message("Fatal crash encountered", ERRORS_ONLY_VERBOSITY));
    assert!(!should_write_message("Everything normal", ERRORS_ONLY_VERBOSITY));
    assert!(!should_write_message("Missing fallback warning", ERRORS_ONLY_VERBOSITY));

    // Warnings and errors (1)
    assert!(should_write_message("Failed to open file", WARNINGS_AND_ERRORS_VERBOSITY));
    assert!(should_write_message("Missing fallback warning", WARNINGS_AND_ERRORS_VERBOSITY));
    assert!(!should_write_message("Everything normal", WARNINGS_AND_ERRORS_VERBOSITY));

    // All steps (2)
    assert!(should_write_message("Everything normal", ALL_STEPS_VERBOSITY));
}

#[test]
fn formatted_line_redacts_message_stack_and_caller_without_mutating_input() {
    let message = r#"Failed to read "C:\\Users\\Jane Smith\\Music\\song.mid"
  at C:\Users\Jane Smith\source\player.rs:42"#;
    let original = message.to_owned();
    let line = format_log_line(
        message,
        Some(r"C:\Users\Jane Smith\renderer"),
        Some("config_manager.rs"),
        Some(62),
    );
    assert!(!line.contains("Jane Smith"));
    assert!(line.contains("[config_manager.rs:62]"));
    assert!(line.contains(r"[%USERPROFILE%\renderer]"));
    assert!(line.contains(r"%USERPROFILE%\\Music\\song.mid"));
    assert!(line.contains(r"%USERPROFILE%\source\player.rs:42"));
    assert_eq!(message, original);
}

#[test]
fn old_log_tail_is_redacted_without_rewriting_the_file() {
    let directory =
        std::env::temp_dir().join(format!("amp-private-tail-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("old.log");
    let original = "old entry\nC:\\Users\\Jane Smith\\Music\\song.mid\n";
    fs::write(&path, original).unwrap();
    assert_eq!(read_log_tail(&path, 1), r"%USERPROFILE%\Music\song.mid");
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    fs::remove_file(path).unwrap();
    fs::remove_dir(directory).unwrap();
}

#[test]
fn log_tail_skips_invalid_utf8_and_keeps_later_lines() {
    let mut log = tempfile::NamedTempFile::new().unwrap();
    log.write_all(b"first\nsecond\n\xff\nlast\n").unwrap();
    assert_eq!(read_log_tail(log.path(), 2), "second\nlast");
}

#[test]
fn test_read_log_tail() {
    let temp_dir = std::env::temp_dir().join("amp_log_test");
    let _ = fs::create_dir_all(&temp_dir);
    let log_file = temp_dir.join("test_tail.log");

    let content = "Line 1\nLine 2\nLine 3\nLine 4\nLine 5\n";
    fs::write(&log_file, content).unwrap();

    let tail = read_log_tail(&log_file, 3);
    assert_eq!(tail, "Line 3\nLine 4\nLine 5");

    let tail_all = read_log_tail(&log_file, 10);
    assert_eq!(tail_all, "Line 1\nLine 2\nLine 3\nLine 4\nLine 5");

    let _ = fs::remove_dir_all(temp_dir);
}

#[test]
fn test_distribution_type_detection() {
    assert_eq!(distribution_type_for(true, true), "development");
    assert_eq!(distribution_type_for(true, false), "development");
    assert_eq!(distribution_type_for(false, true), "portable");
    assert_eq!(distribution_type_for(false, false), "install");
}

#[test]
fn formatted_line_omits_unknown_location() {
    let without_location = format_log_line("PAGE_VISIT: page=songs", Some("renderer"), None, None);
    assert!(!without_location.contains("unknown"));
    assert!(!without_location.contains(":0]"));
    assert!(without_location.contains("] [renderer] PAGE_VISIT: page=songs"));

    let file_only = format_log_line("Loaded", Some("renderer"), Some("App.svelte"), None);
    assert!(file_only.contains("] [App.svelte] [renderer] Loaded"));
    assert!(!file_only.contains(":0]"));
}
