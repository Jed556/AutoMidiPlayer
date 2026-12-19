use super::*;
fn target(names: &[&str], titles: &[&str]) -> GameProcessTarget {
    GameProcessTarget {
        id: "game".into(),
        display_name: "Game".into(),
        process_names: names.iter().map(|s| s.to_string()).collect(),
        window_names: titles.iter().map(|s| s.to_string()).collect(),
    }
}
fn process(pid: u32, names: &[&str]) -> ProcessIdentity {
    ProcessIdentity {
        pid,
        names: names.iter().map(|s| normalize_executable(s)).collect(),
    }
}
#[test]
fn matches_full_executables_without_prefix_collisions() {
    let target = target(&["Client-Win64-Shipping.EXE"], &[]);
    let processes = [
        process(1, &["Client-Win64-Shi", "/games/Client-Win64-Shipping.exe"]),
        process(2, &["Client-Win64-Shipping-launcher.exe"]),
    ];
    assert_eq!(
        status_for_target(&target, None, &processes, &WindowSnapshot::default()).pid,
        Some(1)
    );
    assert!(
        !status_for_target(&target, None, &processes[1..], &WindowSnapshot::default())
            .is_running
    );
    assert_eq!(
        normalize_executable(r#" "C:\Games\RobloxPlayerBeta.EXE" "#),
        "robloxplayerbeta"
    );
}
#[test]
fn prefers_focused_instance_and_clears_exited_processes() {
    let target = target(&["Sky"], &[]);
    let processes = [
        process(9, &["Sky.exe"]),
        process(7, &["Sky"]),
        process(3, &["Sky"]),
    ];
    let mut windows = WindowSnapshot {
        foreground_pid: Some(7),
        ..Default::default()
    };
    let status = status_for_target(&target, None, &processes, &windows);
    assert_eq!(status.pid, Some(7));
    assert!(status.is_focused);
    windows.foreground_pid = Some(100);
    assert_eq!(
        status_for_target(&target, None, &processes, &windows).pid,
        Some(3)
    );
    assert!(!status_for_target(&target, None, &[], &windows).is_running);
}
#[test]
fn bundled_roblox_detects_the_player_without_a_window_title() {
    let roblox: GameProcessTarget =
        serde_json::from_str(include_str!("../resources/defaults/Games/Roblox/game.json")).unwrap();
    let player = [process(
        7,
        &["/Applications/Roblox.app/Contents/MacOS/RobloxPlayer"],
    )];
    let mut windows = WindowSnapshot::default();
    let status = status_for_target(&roblox, None, &player, &windows);
    assert!(status.is_running);
    assert!(!status.is_focused);
    assert_eq!(status.pid, Some(7));

    windows.foreground_pid = Some(7);
    assert!(status_for_target(&roblox, None, &player, &windows).is_focused);
    let studio = process(8, &["RobloxStudio"]);
    assert!(!status_for_target(&roblox, None, &[studio], &windows).is_running);
}
#[test]
fn titles_disambiguate_generic_launchers_and_cannot_match_other_processes() {
    let target = target(&["launcher"], &["Harry Potter: Magic Awakened"]);
    let processes = [process(1, &["launcher.exe"]), process(2, &["browser"])];
    let mut windows = WindowSnapshot::default();
    assert!(!status_for_target(&target, None, &processes, &windows).is_running);
    windows.windows.push(GameWindow {
        pid: 2,
        title: "Harry Potter: Magic Awakened".into(),
    });
    assert!(!status_for_target(&target, None, &processes, &windows).is_running);
    windows.windows.push(GameWindow {
        pid: 1,
        title: "Harry Potter: Magic Awakened".into(),
    });
    assert!(status_for_target(&target, None, &processes, &windows).is_running);
}
#[test]
fn supports_custom_executables_legacy_roblox_profiles_and_empty_targets() {
    let windows = WindowSnapshot::default();
    let processes = [
        process(1, &["/Applications/Custom.app/Contents/MacOS/Custom"]),
        process(2, &["RobloxPlayerBeta.exe"]),
    ];
    assert_eq!(
        status_for_target(
            &target(&[], &[]),
            Some("/games/Custom"),
            &processes,
            &windows
        )
        .pid,
        Some(1)
    );
    #[cfg(not(windows))]
    assert_eq!(
        status_for_target(&target(&[], &[]), Some("/Applications/Custom.app/"), &processes, &windows).pid,
        Some(1),
        "a selected application bundle should match its conventional executable"
    );
    assert_eq!(
        status_for_target(
            &target(&["Roblox Game Client"], &[]),
            None,
            &processes,
            &windows
        )
        .pid,
        Some(2)
    );
    assert!(
        !status_for_target(&target(&["", " "], &[]), None, &processes, &windows).is_running
    );
}
#[test]
fn detects_real_process_and_clears_removed_targets_and_locations() {
    let mut monitor = ProcessMonitor::new(vec![target(&[], &[])]);
    #[cfg(windows)]
    {
        monitor.set_locations(
            &serde_json::json!({"gameLocations": {"game": std::env::current_exe().unwrap()}}),
        );
        assert!(monitor.check_statuses()[0].is_running);
    }
    #[cfg(not(windows))]
    {
        for key in ["Game", "game"] {
            monitor.set_locations(
                &serde_json::json!({"gameLocations": {(key): std::env::current_exe().unwrap()}}),
            );
            assert!(monitor.check_statuses()[0].is_running, "configured location key: {key}");
        }
        monitor.set_locations(&serde_json::json!({"gameLocations": {
            "Game": "missing-custom-game", "game": std::env::current_exe().unwrap()
        }}));
        assert!(!monitor.check_statuses()[0].is_running,
            "the current display-name preference must override a stale ID preference");
    }
    monitor.set_locations(&serde_json::json!({}));
    assert!(!monitor.check_statuses()[0].is_running);
    monitor.set_targets(vec![]);
    assert!(monitor.check_statuses().is_empty());
}
