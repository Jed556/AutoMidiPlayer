use super::*;
use std::ffi::OsStr;

#[test]
fn browser_links_use_the_platform_handler_and_one_url_argument() {
    let url = "https://example.test/music?q=a%20b&track=1#preview";
    for (platform, program, expected_args) in [
        (Platform::Windows, "rundll32", vec!["url.dll,FileProtocolHandler", url]),
        (Platform::Macos, "open", vec![url]),
        (Platform::Linux, "xdg-open", vec![url]),
    ] {
        let command = url_command(platform, url).unwrap();
        assert_eq!(command.get_program(), OsStr::new(program));
        assert_eq!(command.get_args().collect::<Vec<_>>(), expected_args.iter().map(OsStr::new).collect::<Vec<_>>());
    }
}

#[test]
fn macos_permissions_open_only_the_fixed_settings_panes() {
    for (command, name) in [
        (accessibility_settings_command(), "Accessibility"),
        (screen_recording_settings_command(), "ScreenCapture"),
    ] {
        let pane = format!("x-apple.systempreferences:com.apple.preference.security?Privacy_{name}");
        assert_eq!(command.get_program(), OsStr::new("/usr/bin/open"));
        assert_eq!(command.get_args().collect::<Vec<_>>(), [OsStr::new(&pane)]);
        assert!(url_command(Platform::Macos, &pane).is_err());
    }
}

#[test]
fn invalid_links_and_desktop_options_are_rejected_before_spawning() {
    for url in ["", "-a Calculator", "file:///tmp/song.mid", "javascript:alert(1)", "https://"] {
        for platform in [Platform::Windows, Platform::Macos, Platform::Linux] {
            assert!(url_command(platform, url).is_err(), "{url}");
        }
    }
}

#[test]
fn paths_with_spaces_or_leading_dashes_are_single_absolute_arguments() {
    for path in ["a folder with spaces", "-a", "--help"] {
        for (platform, program) in [
            (Platform::Windows, "explorer"), (Platform::Macos, "open"), (Platform::Linux, "xdg-open"),
        ] {
            let path = Path::new(path);
            let command = path_command(platform, path).unwrap();
            assert_eq!(command.get_program(), OsStr::new(program));
            let arguments: Vec<_> = command.get_args().collect();
            assert_eq!(arguments.len(), 1);
            assert_eq!(arguments[0], std::path::absolute(path).unwrap().as_os_str());
            assert!(Path::new(arguments[0]).is_absolute());
        }
    }
    assert!(path_command(Platform::Macos, Path::new("")).is_err());
}
