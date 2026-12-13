use super::*;
#[test]
fn session_and_backend_mapping_does_not_assume_linux_is_x11() {
    for (os, session, wayland, x11, expected, backend) in [
        (
            "windows",
            None,
            false,
            false,
            DesktopSession::Windows,
            "enigoWindows",
        ),
        (
            "macos",
            None,
            false,
            false,
            DesktopSession::Macos,
            "enigoMacos",
        ),
        (
            "linux",
            Some("x11"),
            false,
            true,
            DesktopSession::X11,
            "enigoX11",
        ),
        (
            "linux",
            Some("wayland"),
            true,
            true,
            DesktopSession::Wayland,
            "remoteDesktopPortal",
        ),
        (
            "linux",
            None,
            true,
            true,
            DesktopSession::Wayland,
            "remoteDesktopPortal",
        ),
        (
            "linux",
            None,
            false,
            false,
            DesktopSession::Unknown,
            "unknown",
        ),
        (
            "other",
            None,
            false,
            false,
            DesktopSession::Unknown,
            "unknown",
        ),
    ] {
        assert_eq!(desktop_session(os, session, wayland, x11), expected);
        assert_eq!(keyboard_backend(expected), backend);
    }
}
#[test]
fn static_environment_is_cached() {
    assert!(std::ptr::eq(environment(), environment()));
}
