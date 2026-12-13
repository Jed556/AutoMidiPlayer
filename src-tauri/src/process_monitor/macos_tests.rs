use super::*;
#[test]
fn application_location_resolves_the_manifest_executable_after_a_bundle_is_renamed() {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("amp-bundle-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let bundle = root.join("Renamed Game.app");
    let contents = bundle.join("Contents");
    let executable = contents.join("MacOS/ActualGameLauncher");
    std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
    std::fs::write(&executable, b"#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(contents.join("Info.plist"), br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>ActualGameLauncher</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIdentifier</key><string>com.jed556.amp-bundle-fixture</string>
</dict></plist>"#).unwrap();
    assert_eq!(bundle_executable(&bundle), Some(executable));
    assert_eq!(super::super::normalize_game_location(&bundle.to_string_lossy()), "actualgamelauncher");
    std::fs::remove_dir_all(root).unwrap();
}
