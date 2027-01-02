use super::*;

#[test]
fn item_ids_and_cursors_are_canonical() {
    assert!(valid_id("101554-117279"));
    for id in [
        "0-1",
        "01-2",
        "1-0",
        "1-2-3",
        "/1-2",
        "1-2?x",
        "1-20000000000",
    ] {
        assert!(!valid_id(id), "{id}");
    }
    for cursor in ["0", "1", "99"] {
        assert!(list_params("", Some(cursor), None).is_ok());
    }
    for cursor in ["-1", "", "01", "100", "+2"] {
        assert!(list_params("", Some(cursor), None).is_err());
    }
    assert!(list_params(&"a".repeat(201), None, None).is_err());
    let query = "Bach & \"Friends\"\\\n";
    let params = list_params(query, None, Some("artist")).unwrap();
    let js = script(&params);
    assert!(js.contains(&params.to_string()));
    assert!(!js.contains("export default"));
    assert!(!js.contains("const getFileUrl"));
    assert!(script(&json!({"action":"media"})).contains("const getFileUrl"));
}

#[test]
fn media_is_restricted_to_score_files() {
    assert!(is_midi(
        &Url::parse(
            "https://s3w.musescore.com/musescore.scoredata/g/abc/score.mid?signature=example"
        )
        .unwrap()
    ));
    for link in [
        "https://s3w.musescore.com/musescore.scoredata/g/abc/score.mid#other",
        "https://s3w.musescore.com/musescore.scoredata/g/abc/score.mp3",
        "https://s3w.musescore.com/unrelated/score.mid",
        "https://another.example/musescore.scoredata/g/abc/score.mid",
        "http://s3w.musescore.com/musescore.scoredata/g/abc/score.mid",
    ] {
        assert!(!is_midi(&Url::parse(link).unwrap()));
    }
}

#[test]
#[cfg(target_os = "windows")]
#[ignore = "Opens a private Windows WebView for MuseScore metadata and LibreScore URL resolution"]
fn musescore_browser_session() {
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
        let mut source = super::super::sources()
            .iter()
            .find(|s| s.id == "musescore")
            .unwrap()
            .clone();
        source.browser.app = Some(handle.clone());
        let tx = tx.clone();
        let app = handle.clone();
        tauri::async_runtime::spawn(async move {
            let result = tokio::time::timeout(std::time::Duration::from_secs(135), async {
                let report = probe(&source, true).await;
                if report["reachable"] != true {
                    return Err(format!("Probe failed: {report}"));
                }
                for (query, cursor) in [
                    ("", None),
                    ("do re mi", None),
                    ("do re mi", Some("1")),
                    ("onyx", None),
                ] {
                    let bytes = catalog(&source, query, cursor, None, None)
                        .await
                        .map_err(|err| format!("Search {query:?} cursor {cursor:?}: {err}"))?;
                    let page: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    if page["items"].as_array().is_none_or(Vec::is_empty) {
                        return Err("Unexpected empty page".into());
                    }
                }
                let id = "101554-117279";
                let bytes = catalog(&source, "", None, Some(id), None).await?;
                let item: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                if item["id"] != id {
                    return Err("Unexpected score identity".into());
                }
                let url = media_url(&source, id).await?;
                // Verify only the Standard MIDI File header on this public-domain score.
                let mut response = super::super::public_client()
                    .get(url)
                    .header(reqwest::header::RANGE, "bytes=0-13")
                    .send()
                    .await
                    .map_err(|e| e.without_url().to_string())?;
                if !response.status().is_success() {
                    return Err(format!("MIDI header returned HTTP {}", response.status()));
                }
                let mut header = Vec::new();
                while header.len() < 14 {
                    let chunk = response
                        .chunk()
                        .await
                        .map_err(|e| e.without_url().to_string())?
                        .ok_or("Missing MIDI header")?;
                    header.extend(chunk.iter().take(14 - header.len()));
                }
                if !header.starts_with(b"MThd") {
                    return Err("Invalid MIDI header".into());
                }
                Ok::<_, String>(())
            })
            .await;
            let _ = tx.send(result);
            cloudflare::close_sessions(&app);
            app.exit(0);
        });
    });
    rx.recv_timeout(std::time::Duration::from_secs(2))
        .unwrap()
        .unwrap()
        .unwrap();
}
