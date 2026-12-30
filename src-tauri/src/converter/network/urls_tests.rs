#[test]
fn only_known_release_redirects_are_allowed_for_downloads() {
    let url = |s: &str| reqwest::Url::parse(s).unwrap();
    let asset = url("https://github.com/owner/models/releases/latest/download/manifest.json");
    for target in [
        "https://github.com/owner/models/releases/download/v1.2.0/manifest.json",
        "https://release-assets.githubusercontent.com/assets/123?signature=example",
    ] {
        assert!(release_redirect(&asset, &url(target), true), "{target}");
    }
    for target in [
        "http://release-assets.githubusercontent.com/123",
        "https://github.com/owner/other/releases/download/v1.2.0/manifest.json",
        "https://github.com/owner/models/releases/download/v1.2.0/different.json",
        "https://github.com/owner/models/releases/download/v1.2.0/manifest.json#fragment",
        "https://release-assets.githubusercontent.com.example.org/123",
        "https://account@release-assets.githubusercontent.com/123",
        "https://huggingface.co/owner/models",
    ] {
        assert!(!release_redirect(&asset, &url(target), true), "{target}");
    }
    let direct = url("https://audio.example/manifest.json");
    assert!(!release_redirect(&direct, &asset, true));
    let weights = url("https://huggingface.co/owner/model/resolve/v1/model.gguf");
    let cdn = url("https://cas-bridge.xethub.hf.co/files/123");
    assert!(release_redirect(&weights, &cdn, false));
    assert!(!release_redirect(&weights, &cdn, true));
    assert!(!release_redirect(&weights, &direct, false));
}
