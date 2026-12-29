use super::*;

#[test]
fn resume_requires_the_installed_version_and_a_recent_marker() {
    let marker = ResumeMarker { version: "8.1.0".into(), created_at: 100 };
    assert!(marker_matches(&marker, "8.1.0", 101));
    assert!(!marker_matches(&marker, "8.0.0", 101));
    assert!(!marker_matches(&marker, "8.1.0", 86_500));
    assert!(!marker_matches(&marker, "8.1.0", 99));
}

#[test]
fn releases_cannot_redirect_the_manifest_to_another_host_or_path() {
    assert!(release_endpoint("v8.1.0-beta.1").unwrap().ends_with("/v8.1.0-beta.1/latest.json"));
    for tag in ["", ".", "..", "../other", "v8.1.0?x=y", "https://example.com", "v8.1.0#x"] {
        assert!(release_endpoint(tag).is_err());
    }
}

#[test]
fn operations_are_exclusive_and_failures_release_the_guard() {
    let state = UpdateState::default();
    let operation = state.begin().unwrap();
    assert!(state.begin().is_err());
    drop(operation);
    assert!(state.begin().is_ok());
}

#[cfg(windows)]
mod portable_tests {
    use super::portable::*;
    use std::ffi::OsString;
    use std::fs;
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(prefix: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "amp-portable-{prefix}-{}-{}",
                std::process::id(),
                TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn build_portable_zip(entries: &[(&str, Option<&[u8]>, zip::CompressionMethod)], symlink: Option<(&str, &str)>) -> Vec<u8> {
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            for (name, content, method) in entries {
                let options = zip::write::SimpleFileOptions::default().compression_method(*method);
                if let Some(bytes) = content {
                    writer.start_file(*name, options).unwrap();
                    writer.write_all(bytes).unwrap();
                } else {
                    writer.add_directory(*name, options).unwrap();
                }
            }
            if let Some((name, target)) = symlink {
                let options = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored);
                writer.add_symlink(name, target, options).unwrap();
            }
            writer.finish().unwrap();
        }
        buffer.into_inner()
    }

    #[test]
    fn portable_writability_probe_cleans_up() {
        let temp = TempDir::new("detect");

        ensure_writable(temp.path()).unwrap();
        let leftover: Vec<_> = fs::read_dir(temp.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(".amp-update-"))
            .collect();
        assert!(leftover.is_empty());
    }

    #[test]
    fn portable_archive_extraction_validates_payload_and_blocks_unsafe_entries() {
        let valid_bytes = build_portable_zip(
            &[
                ("Auto MIDI Player.exe", Some(b"MZvalid-portable-binary"), zip::CompressionMethod::Deflated),
                ("amp-muscriptor.exe", Some(b"MZworker"), zip::CompressionMethod::Deflated),
                ("resources/", None, zip::CompressionMethod::Stored),
                ("resources/soundfonts/test.sf2", Some(b"sf2-data"), zip::CompressionMethod::Deflated),
            ],
            None,
        );
        let valid_stage = TempDir::new("valid-stage");
        extract_and_validate_archive(&valid_bytes, valid_stage.path()).unwrap();
        assert_eq!(fs::read(valid_stage.path().join("Auto MIDI Player.exe")).unwrap(), b"MZvalid-portable-binary");
        assert_eq!(fs::read(valid_stage.path().join("amp-muscriptor.exe")).unwrap(), b"MZworker");
        assert_eq!(fs::read(valid_stage.path().join("resources/soundfonts/test.sf2")).unwrap(), b"sf2-data");

        let traversal_parent = TempDir::new("traversal");
        let traversal_stage = traversal_parent.path().join("stage");
        fs::create_dir(&traversal_stage).unwrap();
        let traversal_bytes = build_portable_zip(
            &[
                ("../escape.txt", Some(b"bad"), zip::CompressionMethod::Stored),
                ("Auto MIDI Player.exe", Some(b"MZexe"), zip::CompressionMethod::Stored),
                ("resources/file.txt", Some(b"r"), zip::CompressionMethod::Stored),
            ],
            None,
        );
        assert!(extract_and_validate_archive(&traversal_bytes, &traversal_stage).is_err());
        assert!(!traversal_parent.path().join("escape.txt").exists());

        let symlink_bytes = build_portable_zip(
            &[
                ("Auto MIDI Player.exe", Some(b"MZexe"), zip::CompressionMethod::Stored),
                ("resources/file.txt", Some(b"r"), zip::CompressionMethod::Stored),
            ],
            Some(("resources/link", "outside")),
        );
        let symlink_stage = TempDir::new("symlink-stage");
        assert!(extract_and_validate_archive(&symlink_bytes, symlink_stage.path()).is_err());

        let bad_exe_bytes = build_portable_zip(
            &[
                ("Auto MIDI Player.exe", Some(b"not-a-pe-exe"), zip::CompressionMethod::Stored),
                ("resources/file.txt", Some(b"r"), zip::CompressionMethod::Stored),
            ],
            None,
        );
        let bad_exe_stage = TempDir::new("bad-exe-stage");
        assert!(extract_and_validate_archive(&bad_exe_bytes, bad_exe_stage.path()).is_err());

        let missing_resources_bytes = build_portable_zip(
            &[
                ("Auto MIDI Player.exe", Some(b"MZexe"), zip::CompressionMethod::Stored),
            ],
            None,
        );
        let missing_resources_stage = TempDir::new("missing-res-stage");
        assert!(extract_and_validate_archive(&missing_resources_bytes, missing_resources_stage.path()).is_err());
    }

    #[test]
    #[ignore = "set AMP_PORTABLE_ZIP to a locally built and verified Windows release"]
    fn packaged_portable_converter_survives_update_and_rollback() {
        let zip = std::env::var_os("AMP_PORTABLE_ZIP").unwrap();
        let root = TempDir::new("portable-package");
        let dir = root.path();
        let current = dir.join("Renamed AMP.exe");
        let worker = dir.join("amp-muscriptor.exe");
        let staging = dir.join(".amp-update-staging-verified");
        fs::create_dir(&staging).unwrap();
        fs::write(&current, b"MZprevious").unwrap();
        fs::write(&worker, b"MZprevious-worker").unwrap();
        fs::write(dir.join("user.mid"), b"user-file").unwrap();
        extract_and_validate_archive(&fs::read(zip).unwrap(), &staging).unwrap();

        let tx = swap_in_place(&current, dir, &staging).unwrap();
        assert!(fs::metadata(&current).unwrap().len() > 1_000_000);
        assert!(fs::metadata(&worker).unwrap().len() > 1_000_000);
        assert!(dir.join("resources/docs/THIRD-PARTY-LICENSES.md").is_file());
        tx.rollback();
        assert_eq!(fs::read(current).unwrap(), b"MZprevious");
        assert_eq!(fs::read(worker).unwrap(), b"MZprevious-worker");
        assert_eq!(fs::read(dir.join("user.mid")).unwrap(), b"user-file");
    }

    #[test]
    fn portable_swap_preserves_user_files_supports_renamed_exe_and_rolls_back_on_lock() {
        let root = TempDir::new("swap");
        let portable_dir = root.path().join("portable");
        let staging_dir = portable_dir.join(".amp-update-staging-test");
        fs::create_dir_all(portable_dir.join("resources/subdir")).unwrap();
        fs::create_dir_all(portable_dir.join("UserFolder")).unwrap();
        fs::create_dir_all(staging_dir.join("resources")).unwrap();

        let renamed_exe = portable_dir.join("AMP.exe");
        fs::write(&renamed_exe, b"MZold-exe").unwrap();
        let worker = portable_dir.join("amp-muscriptor.exe");
        fs::write(&worker, b"MZold-worker").unwrap();
        fs::write(staging_dir.join("amp-muscriptor.exe"), b"MZnew-worker").unwrap();
        fs::write(portable_dir.join("resources/old.sf2"), b"old-sf2").unwrap();
        fs::write(portable_dir.join("resources/subdir/keep.txt"), b"old-sub").unwrap();
        fs::write(portable_dir.join("my-song.mid"), b"user-midi").unwrap();
        fs::write(portable_dir.join("UserFolder/notes.txt"), b"user-notes").unwrap();

        fs::write(staging_dir.join("Auto MIDI Player.exe"), b"MZnew-exe").unwrap();
        fs::write(staging_dir.join("resources/new.sf2"), b"new-sf2").unwrap();

        let tx = swap_in_place(&renamed_exe, &portable_dir, &staging_dir).unwrap();
        assert_eq!(fs::read(&renamed_exe).unwrap(), b"MZnew-exe");
        assert_eq!(fs::read(&worker).unwrap(), b"MZnew-worker");
        assert!(!portable_dir.join("Auto MIDI Player.exe").exists());
        assert_eq!(fs::read(portable_dir.join("resources/new.sf2")).unwrap(), b"new-sf2");
        assert!(!portable_dir.join("resources/old.sf2").exists());
        assert_eq!(fs::read(portable_dir.join("my-song.mid")).unwrap(), b"user-midi");
        assert_eq!(fs::read(portable_dir.join("UserFolder/notes.txt")).unwrap(), b"user-notes");

        tx.rollback();
        assert_eq!(fs::read(&renamed_exe).unwrap(), b"MZold-exe");
        assert_eq!(fs::read(portable_dir.join("resources/old.sf2")).unwrap(), b"old-sf2");
        assert_eq!(fs::read(portable_dir.join("resources/subdir/keep.txt")).unwrap(), b"old-sub");
        assert!(!portable_dir.join("resources/new.sf2").exists());
        assert_eq!(fs::read(staging_dir.join("Auto MIDI Player.exe")).unwrap(), b"MZnew-exe");

        assert_eq!(fs::read(&worker).unwrap(), b"MZold-worker");
        let busy = fs::OpenOptions::new().read(true).share_mode(0).open(&worker).unwrap();
        assert!(swap_in_place(&renamed_exe, &portable_dir, &staging_dir).is_err());
        drop(busy);
        assert_eq!(fs::read(&worker).unwrap(), b"MZold-worker");
        assert_eq!(fs::read(&renamed_exe).unwrap(), b"MZold-exe");
        assert_eq!(fs::read(staging_dir.join("amp-muscriptor.exe")).unwrap(), b"MZnew-worker");
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(portable_dir.join("resources/old.sf2"))
            .unwrap();
        assert!(swap_in_place(&renamed_exe, &portable_dir, &staging_dir).is_err());
        drop(locked);
        assert_eq!(fs::read(&renamed_exe).unwrap(), b"MZold-exe");
        assert_eq!(fs::read(portable_dir.join("resources/old.sf2")).unwrap(), b"old-sf2");
        assert_eq!(fs::read(portable_dir.join("my-song.mid")).unwrap(), b"user-midi");
        let backups: Vec<_> = fs::read_dir(&portable_dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(".amp-update-backup-"))
            .collect();
        assert!(backups.is_empty());
    }

    #[test]
    fn portable_launch_args_parse_and_strip_finish_flag() {
        let args = ["--minimized", "--finish-portable-update", "4242", "--song", "test.mid"]
            .map(OsString::from);
        assert_eq!(parse_finish_portable_update_pid(args.clone()), Some(4242));
        assert_eq!(
            forwarded_launch_args(args),
            vec![OsString::from("--minimized"), OsString::from("--song"), OsString::from("test.mid")]
        );
        assert_eq!(
            parse_finish_portable_update_pid([OsString::from("--finish-portable-update=987")]),
            Some(987)
        );
        assert_eq!(
            forwarded_launch_args([OsString::from("--finish-portable-update=987"), OsString::from("--flag")]),
            vec![OsString::from("--flag")]
        );
    }

    #[test]
    fn portable_self_swap_replaces_running_executable_and_cleans_up_on_relaunch() {
        const TEST_NAME: &str = "updates::tests::portable_tests::portable_self_swap_replaces_running_executable_and_cleans_up_on_relaunch";
        const ENV_ZIP: &str = "AMP_PORTABLE_TEST_ZIP";
        const ENV_DONE: &str = "AMP_PORTABLE_TEST_DONE";
        const ENV_OLD_PID: &str = "AMP_PORTABLE_TEST_OLD_PID";

        if let Some(old_pid_val) = std::env::var_os(ENV_OLD_PID) {
            let portable_dir = current_exe_dir().unwrap();
            let old_pid = old_pid_val.to_string_lossy().parse::<u32>().unwrap();
            finish_startup_in(&portable_dir, Some(old_pid));
            let done_path = std::env::var_os(ENV_DONE).unwrap();
            fs::write(done_path, std::process::id().to_string()).unwrap();
            return;
        }

        if let Some(zip_path) = std::env::var_os(ENV_ZIP) {
            let current_exe = std::env::current_exe().unwrap();
            let portable_dir = current_exe_dir().unwrap();
            let bytes = fs::read(zip_path).unwrap();
            let staging_dir = portable_dir.join(format!(".amp-update-staging-{}", std::process::id()));
            fs::create_dir_all(&staging_dir).unwrap();
            extract_and_validate_archive(&bytes, &staging_dir).unwrap();
            let _tx = swap_in_place(&current_exe, &portable_dir, &staging_dir).unwrap();
            let done_path = std::env::var_os(ENV_DONE).unwrap();
            // Rust's libtest harness rejects unknown CLI flags like --finish-portable-update,
            // so pass the old PID via env to re-enter this test in the swapped binary.
            let child = Command::new(&current_exe)
                .args(["--exact", TEST_NAME, "--nocapture"])
                .env_remove(ENV_ZIP)
                .env(ENV_OLD_PID, std::process::id().to_string())
                .env(ENV_DONE, done_path)
                .current_dir(&portable_dir)
                .spawn()
                .unwrap();
            // The replacement waits for this process to exit. The outer test waits for it by PID.
            drop(child);
            fs::remove_dir_all(&staging_dir).unwrap();
            return;
        }

        let root = TempDir::new("self-swap");
        let portable_dir = root.path().join("portable");
        fs::create_dir_all(portable_dir.join("resources")).unwrap();

        let self_exe = std::env::current_exe().unwrap();
        let self_bytes = fs::read(&self_exe).unwrap();
        let target_exe = portable_dir.join("AMP-test.exe");
        fs::write(&target_exe, &self_bytes).unwrap();
        fs::write(portable_dir.join("resources/old.txt"), b"old-resource").unwrap();
        fs::write(portable_dir.join("user-song.mid"), b"user-data").unwrap();

        let zip_bytes = build_portable_zip(
            &[
                ("Auto MIDI Player.exe", Some(&self_bytes), zip::CompressionMethod::Deflated),
                ("resources/new.txt", Some(b"new-resource"), zip::CompressionMethod::Deflated),
            ],
            None,
        );
        let zip_path = root.path().join("update.zip");
        let done_path = root.path().join("relaunch.done");
        fs::write(&zip_path, zip_bytes).unwrap();

        let output = Command::new(&target_exe)
            .args(["--exact", TEST_NAME, "--nocapture"])
            .env(ENV_ZIP, &zip_path)
            .env(ENV_DONE, &done_path)
            .current_dir(&portable_dir)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        let deadline = Instant::now() + Duration::from_secs(15);
        let child_b_pid = loop {
            if let Ok(text) = fs::read_to_string(&done_path) {
                if let Ok(pid) = text.trim().parse::<u32>() {
                    break pid;
                }
            }
            assert!(Instant::now() < deadline, "Relaunched portable executable did not finish startup cleanup in time");
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(wait_for_process_exit(child_b_pid));

        assert_eq!(fs::read_to_string(portable_dir.join("resources/new.txt")).unwrap(), "new-resource");
        assert!(!portable_dir.join("resources/old.txt").exists());
        assert_eq!(fs::read_to_string(portable_dir.join("user-song.mid")).unwrap(), "user-data");
        let leftovers: Vec<_> = fs::read_dir(&portable_dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(".amp-update-"))
            .collect();
        assert!(leftovers.is_empty(), "Unexpected leftover update artifacts: {leftovers:?}");

        // Also verify spawn_updated_executable launches with --finish-portable-update <pid> and strips stale flags.
        let marker_out = root.path().join("spawn-args.txt");
        let system_root = std::env::var_os("SystemRoot").unwrap_or_else(|| OsString::from(r"C:\Windows"));
        let cmd_exe = PathBuf::from(system_root).join("System32").join("cmd.exe");
        let mut child = spawn_updated_executable(
            &cmd_exe,
            7788,
            [
                OsString::from("/C"),
                OsString::from(">"),
                marker_out.as_os_str().to_os_string(),
                OsString::from("echo"),
                OsString::from("--finish-portable-update"),
                OsString::from("1122"),
            ],
        )
        .unwrap();
        assert!(child.wait().unwrap().success());
        let echoed = fs::read_to_string(&marker_out).unwrap();
        assert!(echoed.contains("--finish-portable-update 7788"), "echoed args: {echoed}");
        assert!(!echoed.contains("1122"), "stale handoff pid was not stripped: {echoed}");
    }
}
