fn main() {
  println!("cargo:rustc-env=AMP_WORKER_TARGET={}", std::env::var("TARGET").unwrap());
  println!("cargo:rerun-if-env-changed=AMP_UPDATER_PUBLIC_KEY");
  println!("cargo:rerun-if-env-changed=AMP_MODEL_PUBLIC_KEYS");

  // Local signing is opt-in via scripts/stage-model-addons.mjs. Never read
  // signing keys from the user's writable model installation directory.
  if std::env::var("PROFILE").as_deref() == Ok("debug") {
    let path = "../target/transcription/local-packages/public.key";
    println!("cargo:rerun-if-changed={path}");
    if let Ok(key) = std::fs::read_to_string(path) {
      let keys = std::env::var("AMP_MODEL_PUBLIC_KEYS").unwrap_or_default();
      let key = key.trim();
      assert!(key.len() == 44 && !key.chars().any(char::is_control));
      println!("cargo:rustc-env=AMP_MODEL_PUBLIC_KEYS={keys},{key}");
    }
  }

  if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
    && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
  {
    // Imports are resolved before main(), so runtime DLL search settings alone
    // cannot protect them from unrelated DLLs beside a portable executable.
    // LOAD_LIBRARY_SEARCH_SYSTEM32 applies to our Windows system imports.
    println!("cargo:rustc-link-arg=/DEPENDENTLOADFLAG:0x800");
  }

  println!("cargo:rerun-if-changed=windows-app-manifest.xml");
  let windows =
    tauri_build::WindowsAttributes::new().app_manifest(include_str!("windows-app-manifest.xml"));
  tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
    .expect("failed to run Tauri build script");
}
