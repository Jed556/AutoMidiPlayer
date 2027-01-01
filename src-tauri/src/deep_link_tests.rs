use super::*;

fn source(url: &str) -> DeepLink {
    DeepLink::AddSource { url: url.into() }
}

fn extract_from_args(args: &[&str]) -> Vec<DeepLink> {
    let state = DeepLinkState::default();
    let added = state.enqueue(launch_urls(args));
    let links = state.take_all();
    assert_eq!(links.len(), added);
    links
}

#[test]
fn parses_valid_and_normalizes_deep_links() {
    assert_eq!(
        parse("automidiplayer://add-source?url=https%3A%2F%2Fexample.com%2Fmanifest.json"),
        Some(source("https://example.com/manifest.json"))
    );
    assert_eq!(
        parse("  AutoMidiPlayer://ADD-SOURCE/?foo=bar&url=https%3A%2F%2Fnanomidi.amp.dev%2F  "),
        Some(source("https://nanomidi.amp.dev/manifest.json"))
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
        assert_eq!(parse(raw), None, "expected None for {raw}");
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
        extract_from_args(&args),
        vec![
            source("https://one.example.com/manifest.json"),
            source("https://two.example.com/manifest.json"),
        ]
    );
}

#[test]
fn deep_link_state_deduplicates_caps_and_drains() {
    let state = DeepLinkState::default();
    assert!(state.push(source("https://a.example.com/manifest.json")));
    assert!(!state.push(source("https://a.example.com/manifest.json")));
    for i in 1..MAX_PENDING_URLS {
        assert!(state.push(source(&format!("https://{i}.example.com/manifest.json"))));
    }
    assert!(!state.push(source("https://overflow.example.com/manifest.json")));

    let drained = state.take_all();
    assert_eq!(drained.len(), MAX_PENDING_URLS);
    assert!(state.take_all().is_empty());
}

#[test]
fn model_links_normalize_like_add_custom_and_serialize_separate_destinations() {
    let url = "https://github.com/artist/model/releases/latest/download/manifest.json";
    let link = parse("  AutoMidiPlayer://ADD-MODEL/?model=solo-2&url=https%3A%2F%2Fgithub.com%2Fartist%2Fmodel.git  ").unwrap();
    assert_eq!(
        serde_json::to_value(link).unwrap(),
        serde_json::json!({
            "kind": "addModel", "url": url, "model": "solo-2"
        })
    );
    let links = extract_from_args(&[
        "automidiplayer://add-model?url=https://ignored.example",
        "automidiplayer://add-model?url=https://github.com/artist/model",
        &format!("automidiplayer://add-model?url={url}"),
        "automidiplayer://add-source?url=https://music.example",
        "automidiplayer://add-model?url=https%3A%2F%2Fmusic.example%2F",
        "automidiplayer://add-model?url=https://music.example/manifest.json&model=flute",
        "automidiplayer://source-auth/callback?code=private",
    ]);
    let common = "https://music.example/manifest.json";
    assert_eq!(
        serde_json::to_value(links).unwrap(),
        serde_json::json!([
            {"kind":"addModel","url":url,"model":null},
            {"kind":"addSource","url":common},
            {"kind":"addModel","url":common,"model":null},
            {"kind":"addModel","url":common,"model":"flute"}
        ])
    );
}

#[test]
fn built_in_links_select_only_the_requested_catalogs_models() {
    for (address, expected) in [
        ("https://github.com/Jed556/amp-model-muscriptor", "medium"),
        (
            "https://github.com/jed556/amp-model-muscriptor.git/&model=large",
            "large",
        ),
        (
            "https://github.com/Jed556/amp-model-dettato/releases/latest/download/manifest.json",
            "dettato",
        ),
    ] {
        let link = parse(&format!("automidiplayer://add-model?url={address}")).unwrap();
        assert_eq!(
            serde_json::to_value(link).unwrap(),
            serde_json::json!({
                "kind":"selectModel", "model":expected
            })
        );
    }
    assert!(parse(
        "automidiplayer://add-model?url=https://github.com/Jed556/amp-model-dettato&model=large"
    )
    .is_none());
    assert!(matches!(
        parse("automidiplayer://add-model?url=https://github.com/other/amp-model-dettato"),
        Some(DeepLink::AddModel { .. })
    ));
}

#[test]
fn invalid_model_links_cannot_reference_files_local_services_or_commands() {
    for suffix in [
        "",
        "?model=large",
        "?url=",
        "?url=../manifest.json",
        "?url=file:///C:/model.gguf",
        "?url=http://localhost:8765",
        "?url=https://localhost/",
        "?url=https://192.168.1.2",
        "?url=https://0x7f000001",
        "?url=https://[::1]/",
        "?url=https://model.internal/",
        "?url=https://user:pass@site.example/",
        "?url=https://site.example/%23name%23%0A",
        "?url=https://site.example/%FF",
        "?url=https://site.example/%3Ftoken%3Dprivate",
        "?url=https://site.example/%23x",
        "?url=https://site.example/#frag",
        "?url=https://github.com/owner/repo/tree/main",
        "?url=https://one.example&url=https://two.example",
        "?url=https://site.example&model=",
        "?url=https://site.example&model=one&model=two",
        "?url=https://site.example&model=USER",
        "?url=https://site.example&model=published%3Ax%3Amedium",
        "?url=https://site.example&model=../small",
        "?url=https://site.example&download=true",
        "?url=https://site.example&command=run",
        "/more?url=https://site.example",
        "/more/..?url=https://site.example",
        ":80?url=https://site.example",
        "?url=https%253A%252F%252Fsite.example",
    ] {
        let raw = format!("automidiplayer://add-model{suffix}");
        assert!(parse(&raw).is_none(), "{raw}");
    }
    assert!(parse("automidiplayer://user@add-model?url=https://site.example").is_none());
    assert!(parse(&format!(
        "automidiplayer://add-model?url=https://site.example/{}",
        "x".repeat(2048)
    ))
    .is_none());
    assert!(parse(&format!(
        "automidiplayer://add-model?url=https://site.example&model={}",
        "x".repeat(64)
    ))
    .is_none());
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
    assert!(entry.contains(r#"Exec="/opt/Auto MIDI Player/Auto\$MIDI%%Player\"\\Bin" %u"#));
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
