use super::*;

fn extract_from_args<I, S>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for arg in args.into_iter().skip(1) {
        if let Some(manifest_url) = parse_add_source_url(arg.as_ref()) {
            if seen.insert(manifest_url.clone()) {
                result.push(manifest_url);
            }
        }
    }
    result
}

#[test]
fn parses_valid_and_normalizes_deep_links() {
    assert_eq!(
        parse_add_source_url(
            "automidiplayer://add-source?url=https%3A%2F%2Fexample.com%2Fmanifest.json"
        )
        .as_deref(),
        Some("https://example.com/manifest.json")
    );
    assert_eq!(
        parse_add_source_url(
            "  AutoMidiPlayer://ADD-SOURCE/?foo=bar&url=https%3A%2F%2Fnanomidi.amp.dev%2F  "
        )
        .as_deref(),
        Some("https://nanomidi.amp.dev/manifest.json")
    );
}

#[test]
fn rejects_invalid_or_unsafe_deep_links() {
    let invalid = [
        "https://example.com/manifest.json",
        "javascript:alert(1)",
        "automidiplayer://open?url=https%3A%2F%2Fexample.com%2Fmanifest.json",
        "automidiplayer://add-source/extra?url=https%3A%2F%2Fexample.com%2Fmanifest.json",
        "automidiplayer://user@add-source?url=https%3A%2F%2Fexample.com%2Fmanifest.json",
        "automidiplayer://add-source:8080?url=https%3A%2F%2Fexample.com%2Fmanifest.json",
        "automidiplayer://add-source",
        "automidiplayer://add-source?url=",
        "automidiplayer://add-source?url=http%3A%2F%2Fexample.com%2Fmanifest.json",
        "automidiplayer://add-source?url=https%3A%2F%2F127.0.0.1%2Fmanifest.json",
        "automidiplayer://add-source?url=https%3A%2F%2F192.168.1.10%2Fmanifest.json",
        "automidiplayer://add-source?url=https%3A%2F%2Fuser%3Apass%40example.com%2Fmanifest.json",
        "automidiplayer://add-source?url=https%3A%2F%2Fexample.com%2Fmanifest.json%23frag",
    ];
    for raw in invalid {
        assert_eq!(parse_add_source_url(raw), None, "expected None for {raw}");
    }
}

#[test]
fn extracts_deduplicated_urls_from_args_skipping_argv0() {
    let args = [
        "automidiplayer://add-source?url=https%3A%2F%2Fignored.example.com%2Fmanifest.json",
        "--minimized",
        "automidiplayer://add-source?url=https%3A%2F%2Fone.example.com%2F",
        "automidiplayer://add-source?url=https%3A%2F%2Fone.example.com%2Fmanifest.json",
        "automidiplayer://add-source?url=http%3A%2F%2Finsecure.example.com%2Fmanifest.json",
        "automidiplayer://add-source?url=https%3A%2F%2Ftwo.example.com%2Fmanifest.json",
    ];
    assert_eq!(
        extract_from_args(args),
        vec![
            "https://one.example.com/manifest.json".to_string(),
            "https://two.example.com/manifest.json".to_string(),
        ]
    );
}

#[test]
fn deep_link_state_deduplicates_caps_and_drains() {
    let state = DeepLinkState::default();
    assert!(state.push("https://a.example.com/manifest.json".into()));
    assert!(!state.push("https://a.example.com/manifest.json".into()));
    for i in 1..MAX_PENDING_URLS {
        assert!(state.push(format!("https://{i}.example.com/manifest.json")));
    }
    assert!(!state.push("https://overflow.example.com/manifest.json".into()));

    let drained = state.take_all();
    assert_eq!(drained.len(), MAX_PENDING_URLS);
    assert!(state.take_all().is_empty());
}

#[test]
fn formats_windows_registry_commands_safely() {
    let exe = Path::new(r"C:\Apps\Auto MIDI Player\Auto MIDI Player Portable.exe");
    assert_eq!(
        format_windows_open_command(exe).unwrap(),
        r#""C:\Apps\Auto MIDI Player\Auto MIDI Player Portable.exe" "%1""#
    );
    assert_eq!(
        format_windows_default_icon(exe).unwrap(),
        r#""C:\Apps\Auto MIDI Player\Auto MIDI Player Portable.exe",0"#
    );

    assert!(format_windows_open_command(Path::new("")).is_err());
    assert!(format_windows_open_command(Path::new(r#"C:\bad"path\app.exe"#)).is_err());
    assert!(format_windows_open_command(Path::new("C:\\bad\npath\\app.exe")).is_err());
}

#[test]
fn renders_linux_desktop_entry_with_freedesktop_escaping() {
    let exe = Path::new("/opt/Auto MIDI Player/Auto$MIDI%Player\"\\Bin");
    let entry = render_linux_desktop_entry(exe).unwrap();
    assert!(entry.contains("NoDisplay=true\n"));
    assert!(entry.contains("MimeType=x-scheme-handler/automidiplayer;\n"));
    assert!(entry.contains(
        r#"Exec="/opt/Auto MIDI Player/Auto\$MIDI%%Player\"\\Bin" %u"#
    ));
    assert!(render_linux_desktop_entry(Path::new("/bad\npath")).is_err());
}

#[test]
fn resolves_macos_bundle_root_from_executable() {
    assert_eq!(
        resolve_macos_bundle_path(Path::new(
            "/Users/me/Portable/Auto MIDI Player.app/Contents/MacOS/Auto MIDI Player"
        )),
        Some(PathBuf::from("/Users/me/Portable/Auto MIDI Player.app"))
    );
    assert_eq!(
        resolve_macos_bundle_path(Path::new("/usr/local/bin/auto-midi-player")),
        None
    );
}
