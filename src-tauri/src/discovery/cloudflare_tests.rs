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

#[test]
fn only_pinned_origins_get_branded_headers() {
    for (url, name) in [
        (musescore::PROBE, "MuseScore"),
        (bitmidi::PROBE, "BitMidi"),
        ("https://bitmidi.com.example/api", "bitmidi.com.example"),
    ] {
        assert_eq!(source_name(&Url::parse(url).unwrap()), name);
    }
}

#[test]
#[cfg(target_os = "windows")]
#[ignore = "Open each private verification landing page without fetching any media"]
fn verification_landing_pages() {
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    let (tx, rx) = std::sync::mpsc::channel();
    let app = tauri::Builder::default()
        .any_thread()
        .build(context)
        .unwrap();
    app.run_return(move |handle, event| {
        if !matches!(event, tauri::RunEvent::Ready) {
            return;
        }
        let tx = tx.clone();
        let app = handle.clone();
        tauri::async_runtime::spawn(async move {
            let result = async {
                for (probe, score) in [(bitmidi::PROBE, false), (musescore::PROBE, true)] {
                    let entry = Url::parse(probe).unwrap();
                    let name = source_name(&entry);
                    let view = open(&app, &format!("source-verify-{name}"), &entry)?;
                    let mut displayed = false;
                    let check = verify(&view, &entry, score);
                    tokio::pin!(check);
                    loop {
                        tokio::select! {
                            result = &mut check => {
                                result.map_err(|err| format!("{name}: {err}"))?;
                                break;
                            }
                            _ = sleep(Duration::from_millis(50)) => {
                                displayed |= view.is_visible().unwrap_or(false);
                            }
                        }
                    }
                    eprintln!("{name} ready, popup displayed: {displayed}");
                    if view.is_visible().map_err(|e| e.to_string())? {
                        return Err(format!("{name} window visible after verification"));
                    }
                }
                check_cancellation(&app).await
            }
            .await;
            let _ = tx.send(result);
            close_sessions(&app);
            app.exit(0);
        });
    });
    rx.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
}

#[cfg(target_os = "windows")]
pub(in crate::discovery) async fn check_cancellation(app: &tauri::AppHandle) -> Result<(), String> {
    let entry = Url::parse(bitmidi::PROBE).unwrap();
    let view = open(app, "source-verify-cancellation", &entry)?;
    view.destroy().map_err(|e| e.to_string())?;
    match timeout(Duration::from_secs(7), verify(&view, &entry, false)).await {
        Ok(Err(_)) => Ok(()),
        _ => Err("Closing the verification window did not cancel verification".into()),
    }
}
