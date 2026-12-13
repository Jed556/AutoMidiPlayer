use super::*;

impl PathRedactor {
    fn new(home: Option<&str>, windows: bool) -> Self {
        Self::with_env(RedactEnv {
            home,
            local_app_data: None,
            roaming_app_data: None,
            user: None,
            xdg_data_home: None,
            windows,
        })
    }
}

#[test]
fn redacts_config_reload_and_preserves_application_author_directory() {
    let r = PathRedactor::new(None, true);
    let message = r#"[ConfigManager] Reloading configs from "C:\\Users\\Jane Smith\\AppData\\Local\\Jed556\\AutoMIDIPlayer""#;
    assert_eq!(
        r.redact(message),
        r#"[ConfigManager] Reloading configs from "%LOCALAPPDATA%\\Jed556\\AutoMIDIPlayer""#
    );
}

#[test]
fn shortens_windows_appdata_paths_before_userprofile() {
    let r = PathRedactor::with_env(RedactEnv {
        home: Some(r"C:\Users\Jane Smith"),
        local_app_data: Some(r"C:\Users\Jane Smith\AppData\Local"),
        roaming_app_data: Some(r"D:\CustomRoaming"),
        user: None,
        xdg_data_home: None,
        windows: true,
    });
    assert_eq!(
        r.redact(r"C:\Users\Jane Smith\AppData\Local\Jed556\AutoMIDIPlayer\app.log"),
        r"%LOCALAPPDATA%\Jed556\AutoMIDIPlayer\app.log"
    );
    assert_eq!(
        r.redact(r"C:\Users\Other User\AppData\Roaming\AutoMidiPlayer\user.config"),
        r"%APPDATA%\AutoMidiPlayer\user.config"
    );
    assert_eq!(
        r.redact(r"D:\CustomRoaming\AutoMidiPlayer\user.config"),
        r"%APPDATA%\AutoMidiPlayer\user.config"
    );
    assert_eq!(
        r.redact(r"C:\Users\Jane Smith\AppData\LocalLow\Temp\test.log"),
        r"%USERPROFILE%\AppData\LocalLow\Temp\test.log"
    );
}

#[test]
fn handles_multiple_paths_unicode_case_and_separator_styles() {
    let r = PathRedactor::new(None, true);
    assert_eq!(
        r.redact("c:\\uSeRs\\María 李\\Music\\a.mid -> D:/Users/Other Person/Desktop/a.mid"),
        "%USERPROFILE%\\Music\\a.mid -> %USERPROFILE%/Desktop/a.mid"
    );
    assert_eq!(
        r.redact(r#"\\?\C:\Users\Jane Smith\Music\a.mid"#),
        r#"%USERPROFILE%\Music\a.mid"#
    );
    assert_eq!(
        r.redact("file:///C:/Users/Jane%20Smith/Music/a.mid"),
        "file:///%USERPROFILE%/Music/a.mid"
    );
}

#[test]
fn custom_home_matches_boundaries_and_debug_escaping() {
    let r = PathRedactor::new(Some(r"D:\Profiles\Jane Smith"), true);
    assert_eq!(
        r.redact(r#""d:\profiles\Jane Smith\a.mid" "D:\\Profiles\\Jane Smith\\b.mid""#),
        r#""%USERPROFILE%\a.mid" "%USERPROFILE%\\b.mid""#
    );
    assert_eq!(
        r.redact("D:/Profiles/Jane Smith/a.mid"),
        "%USERPROFILE%/a.mid"
    );
    assert_eq!(
        r.redact(r"D:\Profiles\Jane Smithsonian\a.mid"),
        r"D:\Profiles\Jane Smithsonian\a.mid"
    );
}

#[test]
fn handles_unix_profiles_and_is_idempotent_without_changing_other_text() {
    let r = PathRedactor::new(Some("/mnt/profiles/Jane Smith"), false);
    let text = "/home/Jane Smith/a.mid /Users/María/b.mid /var/home/alice/c.mid /mnt/profiles/Jane Smith/d.mid";
    let expected = "$HOME/a.mid $HOME/b.mid $HOME/c.mid $HOME/d.mid";
    assert_eq!(r.redact(text), expected);
    assert_eq!(r.redact(expected), expected);
    let ordinary = r"C:\Music\Artist\a.mid; user Jane Smith; %USERPROFILE%\Music\a.mid; https://example.com/users/Jane";
    assert_eq!(r.redact(ordinary), ordinary);
    assert_eq!(
        PathRedactor::new(Some("/"), false).redact("/tmp/a.mid"),
        "/tmp/a.mid"
    );
}

#[test]
fn masks_unix_media_and_custom_xdg_paths_without_altering_default_xdg() {
    let default_xdg = PathRedactor::with_env(RedactEnv {
        home: Some("/home/alice"),
        local_app_data: None,
        roaming_app_data: None,
        user: Some("alice"),
        xdg_data_home: Some("/home/alice/.local/share"),
        windows: false,
    });
    assert_eq!(
        default_xdg.redact("/home/alice/.local/share/Jed556/AutoMIDIPlayer"),
        "$HOME/.local/share/Jed556/AutoMIDIPlayer"
    );
    assert_eq!(
        default_xdg.redact("/media/alice/USB/song.mid /run/media/bob/MIDI/a.mid /media/cdrom/b.mid"),
        "/media/$USER/USB/song.mid /run/media/$USER/MIDI/a.mid /media/cdrom/b.mid"
    );

    let custom_xdg = PathRedactor::with_env(RedactEnv {
        home: Some("/Users/alice"),
        local_app_data: None,
        roaming_app_data: None,
        user: Some("alice"),
        xdg_data_home: Some("/data/alice/share"),
        windows: false,
    });
    assert_eq!(
        custom_xdg.redact("/data/alice/share/Jed556/AutoMIDIPlayer"),
        "$XDG_DATA_HOME/Jed556/AutoMIDIPlayer"
    );
    assert_eq!(
        custom_xdg.redact("/Users/alice/Library/Application Support/Jed556/AutoMIDIPlayer"),
        "$HOME/Library/Application Support/Jed556/AutoMIDIPlayer"
    );
}
