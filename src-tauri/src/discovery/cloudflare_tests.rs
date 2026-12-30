use super::*;

#[test]
fn challenge_requires_both_the_exact_marker_and_status() {
    assert!(is_challenge(StatusCode::FORBIDDEN, Some("challenge")));
    assert!(!is_challenge(StatusCode::FORBIDDEN, None));
    assert!(!is_challenge(StatusCode::BAD_GATEWAY, Some("challenge")));
    assert!(!is_challenge(StatusCode::FORBIDDEN, Some("other")));
}

#[test]
fn verification_is_confined_to_the_pinned_https_origin() {
    let origin = "https://source.example";
    assert!(same_site(
        &Url::parse("https://source.example/api/browse?page=0").unwrap(),
        origin
    ));
    for value in [
        "http://source.example/",
        "https://source.example:8443/",
        "https://evil.example/",
        "https://source.example.evil.example/",
        "https://user@source.example/",
        "tauri://localhost/",
    ] {
        assert!(!same_site(&Url::parse(value).unwrap(), origin), "{value}");
    }
}

#[cfg(target_os = "windows")]
pub(in crate::discovery) async fn check_cancellation(app: &tauri::AppHandle) -> Result<(), String> {
    let entry = Url::parse(bitmidi::PROBE).unwrap();
    let view = open(app, "source-verify-cancellation", &entry)?;
    view.destroy().map_err(|e| e.to_string())?;
    match timeout(Duration::from_secs(7), verify(&view, &entry)).await {
        Ok(Err(_)) => Ok(()),
        _ => Err("Closing the verification window did not cancel verification".into()),
    }
}
