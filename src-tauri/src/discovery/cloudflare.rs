//! Interactive verification for anonymous sources. The browser owns its private
//! session. No clearance cookies or challenge responses cross the browser boundary.
use super::{bitmidi, custom, digest, health::EndpointKind, read_limited, Source};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tauri::{webview::NewWindowResponse, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::{
    sync::Mutex,
    time::{sleep, timeout},
};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Config {
    pub origin: String,
}

#[derive(Clone, Default)]
pub(super) struct Browser {
    pub app: Option<tauri::AppHandle>,
    // Source clones share the same in-flight verification and private session.
    serial: Arc<Mutex<Option<tauri::async_runtime::JoinHandle<()>>>>,
}

impl Browser {
    fn label(id: &str) -> String {
        format!("source-verify-{}", &digest(id)[..20])
    }

    pub(super) fn active(&self, s: &Source) -> bool {
        self.app
            .as_ref()
            .is_some_and(|app| app.get_webview_window(&Self::label(&s.id)).is_some())
    }
}

pub(crate) fn close_disconnected(app: &tauri::AppHandle, sources: &Value) {
    for (label, view) in app.webview_windows() {
        if !label.starts_with("source-verify-") {
            continue;
        }
        let connected = sources.as_array().into_iter().flatten().any(|s| {
            s["enabled"] == true
                && s["id"]
                    .as_str()
                    .is_some_and(|id| Browser::label(id) == label)
        });
        if !connected {
            let _ = view.destroy();
        }
    }
}

pub(crate) fn close_sessions(app: &tauri::AppHandle) {
    close_disconnected(app, &Value::Null);
}

impl Source {
    pub(super) fn challenge_origin(&self) -> Option<&str> {
        if self.auth.is_some() || self.unsupported_auth {
            return None;
        }
        let origin = &self.cloudflare.as_ref()?.origin;
        // A custom source can only ask to verify its own public HTTPS origin.
        let allowed = origin == &self.origin
            || (self.verified
                && self.id == "bitmidi"
                && self.origin == "https://amp-source-bitmidi.vercel.app"
                && origin == bitmidi::ORIGIN
                && self.media_origins.contains(origin));
        allowed.then_some(origin)
    }
}

pub(super) struct Reply {
    pub status: StatusCode,
    pub bytes: Vec<u8>,
    pub challenge: bool,
}

impl Reply {
    pub(super) fn success(self) -> Result<Vec<u8>, String> {
        if self.challenge {
            Err("Cloudflare verification is required. Open the source’s Health dialog to try again.".into())
        } else if self.status.is_success() {
            Ok(self.bytes)
        } else {
            Err(format!("Source returned HTTP {}", self.status))
        }
    }
}

fn is_challenge(status: StatusCode, marker: Option<&str>) -> bool {
    status == StatusCode::FORBIDDEN && marker == Some("challenge")
}

pub(super) async fn get(s: &Source, url: Url, limit: usize, json: bool) -> Result<Reply, String> {
    let reply = load(s, url, limit, json, true).await?;
    s.record_status(reply.status, EndpointKind::Api);
    Ok(reply)
}

pub(super) async fn probe(
    s: &Source,
    url: Url,
    limit: usize,
    interactive: bool,
) -> Result<Reply, String> {
    load(s, url, limit, true, interactive).await
}

fn same_site(url: &Url, origin: &str) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.origin().ascii_serialization() == origin
}

async fn load(
    s: &Source,
    url: Url,
    limit: usize,
    json: bool,
    interactive: bool,
) -> Result<Reply, String> {
    let origin = s
        .challenge_origin()
        .filter(|origin| same_site(&url, origin))
        .ok_or("Unapproved verification origin")?;
    let client = custom::client_for(&url)?;
    let label = Browser::label(&s.id);
    let window = || {
        s.browser
            .app
            .as_ref()
            .and_then(|app| app.get_webview_window(&label))
    };
    // A cross-origin JSON operation is only reachable after the hosted
    // adapter explicitly signalled a challenge. Start in the private browser.
    if window().is_none() && (!json || origin == s.origin) {
        let response = client
            .get(url.clone())
            .header(
                "Accept",
                if json {
                    "application/json"
                } else {
                    "audio/midi, application/octet-stream"
                },
            )
            .header(
                "User-Agent",
                concat!("AutoMidiPlayer/", env!("CARGO_PKG_VERSION")),
            )
            .timeout(Duration::from_secs(if limit <= 1024 * 1024 {
                12
            } else {
                35
            }))
            .send()
            .await
            .map_err(|e| e.without_url().to_string())?;
        let status = response.status();
        let challenge = is_challenge(
            status,
            response
                .headers()
                .get("cf-mitigated")
                .and_then(|v| v.to_str().ok()),
        );
        if !challenge || !interactive {
            let bytes = if challenge {
                vec![]
            } else {
                read_limited(response, limit).await?
            };
            return Ok(Reply {
                status,
                bytes,
                challenge,
            });
        }
    }

    let app = s
        .browser
        .app
        .as_ref()
        .ok_or("Open Auto MIDI Player to verify this source.")?;
    let mut idle = s.browser.serial.lock().await;
    if let Some(timer) = idle.take() {
        timer.abort();
    }
    let mut existing = window();
    // A protected JSON document supplies the same-origin context. Never navigate
    // to a media download or put request data in an app IPC message.
    let entry = if origin == bitmidi::ORIGIN && s.verified {
        Url::parse(bitmidi::PROBE).unwrap()
    } else if json {
        url.clone()
    } else {
        s.manifest_url()?
    };
    if !same_site(&entry, origin) {
        return Err("Invalid verification page".into());
    }

    let result = async {
        if let Some(view) = &existing {
            let reply = browser_get(view, &url, limit).await?;
            if !reply.challenge || !interactive {
                return Ok(reply);
            }
        }
        if !interactive {
            return Ok(Reply {
                status: StatusCode::FORBIDDEN,
                bytes: vec![],
                challenge: true,
            });
        }
        let view = match existing.take() {
            Some(view) => {
                view.navigate(entry.clone())
                    .map_err(|_| "Could not refresh verification")?;
                sleep(Duration::from_millis(100)).await;
                view
            }
            None => open(app, &label, &entry)?,
        };
        verify(&view, &entry).await?;
        browser_get(&view, &url, limit).await
    }
    .await;

    if let Some(view) = window() {
        if result.as_ref().is_ok_and(|r| !r.challenge) {
            *idle = Some(tauri::async_runtime::spawn(async move {
                sleep(Duration::from_secs(300)).await;
                let _ = view.destroy();
            }));
        } else {
            let _ = view.destroy();
        }
    }
    result
}

fn open(app: &tauri::AppHandle, label: &str, entry: &Url) -> Result<WebviewWindow, String> {
    let origin = entry.origin().ascii_serialization();
    let mut builder = WebviewWindowBuilder::new(app, label, WebviewUrl::External(entry.clone()))
        .title(format!("Verify {origin} — Auto MIDI Player"))
        .inner_size(600.0, 560.0)
        .center()
        .visible(false)
        .focused(false)
        .incognito(true)
        .devtools(false)
        .disable_drag_drop_handler()
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .on_navigation(move |url| same_site(url, &origin));
    if let Some(main) = app.get_webview_window("main") {
        builder = builder
            .parent(&main)
            .map_err(|_| "Cannot attach verification window")?;
    }
    builder
        .build()
        .map_err(|_| "Cannot open verification window".into())
}

async fn evaluate(view: &WebviewWindow, script: &str) -> Result<Value, String> {
    let (send, mut receive) = tokio::sync::mpsc::channel(1);
    view.eval_with_callback(script.to_owned(), move |data| {
        let _ = send.try_send(data);
    })
    .map_err(|_| "Verification window closed")?;
    let data = timeout(Duration::from_secs(5), receive.recv())
        .await
        .ok()
        .flatten()
        .ok_or("Verification window closed")?;
    serde_json::from_str(&data).map_err(|_| "Invalid verification response".into())
}

async fn verify(view: &WebviewWindow, entry: &Url) -> Result<(), String> {
    let expected = entry.origin().ascii_serialization();
    let title = format!("Verify {expected} — Auto MIDI Player");
    timeout(Duration::from_secs(180), async {
        let mut shown = false;
        loop {
            sleep(Duration::from_millis(250)).await;
            let location = view.url().map_err(|_| "Verification cancelled")?;
            if location.as_str() == "about:blank" {
                continue;
            }
            if !same_site(&location, &expected) || location.path() != entry.path() {
                return Err("Verification left the source".to_string());
            }
            // Only inspect the document type. The user interacts with Cloudflare
            // directly, and the browser reloads the JSON document on success.
            let page = evaluate(
                view,
                "({type:document.contentType, state:document.readyState})",
            )
            .await?;
            if page["type"] == "application/json" && page["state"] == "complete" {
                view.hide().map_err(|_| "Verification cancelled")?;
                return Ok(());
            }
            if !shown && page["type"] == "text/html" {
                view.set_title(&title)
                    .map_err(|_| "Verification cancelled")?;
                view.show().map_err(|_| "Verification cancelled")?;
                let _ = view.set_focus();
                shown = true;
            }
        }
    })
    .await
    .map_err(|_| "Cloudflare verification timed out")?
}

async fn browser_get(view: &WebviewWindow, url: &Url, limit: usize) -> Result<Reply, String> {
    // The target is a JSON string literal. Source-provided text is never evaluated.
    let script = format!(
        "({})({}, {})",
        include_str!("browser_get.js"),
        json!(url.as_str()),
        limit
    );
    let started = evaluate(view, &script).await?;
    if started["started"] != true {
        return Err("Invalid verification session".into());
    }
    let result = timeout(Duration::from_secs(35), async {
        loop {
            sleep(Duration::from_millis(100)).await;
            let result = evaluate(view, "window.__ampResult || {}").await?;
            if result.as_object().is_some_and(|v| !v.is_empty()) {
                break Ok::<_, String>(result);
            }
        }
    })
    .await
    .map_err(|_| "Source request timed out")??;
    let _ = view.eval("delete window.__ampResult");
    let status = result["status"]
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .and_then(|v| StatusCode::from_u16(v).ok())
        .ok_or("Source request failed in verification window")?;
    let challenge = is_challenge(status, result["marker"].as_str());
    let encoded = result["data"].as_str().ok_or("Invalid browser response")?;
    if encoded.len() > limit.div_ceil(3) * 4 {
        return Err("Source response too large".into());
    }
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| "Invalid response encoding")?;
    if bytes.len() > limit {
        return Err("Source response too large".into());
    }
    Ok(Reply {
        status,
        bytes,
        challenge,
    })
}

#[cfg(all(test, target_os = "windows"))]
pub(super) use tests::check_cancellation;

#[cfg(test)]
mod tests {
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
    pub(in crate::discovery) async fn check_cancellation(
        app: &tauri::AppHandle,
    ) -> Result<(), String> {
        let entry = Url::parse(bitmidi::PROBE).unwrap();
        let view = open(app, "source-verify-cancellation", &entry)?;
        view.destroy().map_err(|e| e.to_string())?;
        match timeout(Duration::from_secs(7), verify(&view, &entry)).await {
            Ok(Err(_)) => Ok(()),
            _ => Err("Closing the verification window did not cancel verification".into()),
        }
    }
}
