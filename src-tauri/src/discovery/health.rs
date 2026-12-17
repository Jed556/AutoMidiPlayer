use super::{
    custom, endpoint, installed_or_directory_source, read_limited, ManifestAccess, Source,
    SourceWarning,
};
use reqwest::StatusCode;
use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant};

pub(super) enum EndpointKind {
    Manifest,
    Api,
}

#[derive(Default)]
pub(super) struct ServerErrors {
    manifest: Option<u16>,
    api: Option<u16>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionCheck {
    pub(super) warning: Option<SourceWarning>,
    pub(super) has_health: bool,
    pub(super) server_error: Option<u16>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub(super) http_status: u16,
    pub(super) elapsed_ms: u128,
    pub(super) body: Value,
}

impl Source {
    // Keep failures from a real catalog request even when Discover served a cached page.
    // A successful manifest refresh says nothing about the catalog itself.
    pub(super) fn record_status(&self, status: StatusCode, kind: EndpointKind) {
        let failure = status.is_server_error().then(|| status.as_u16());
        let mut errors = self.errors.lock().unwrap();
        match kind {
            EndpointKind::Manifest => errors.manifest = failure,
            EndpointKind::Api => errors.api = failure,
        }
    }

    pub(super) fn connection_check(&self, access: &ManifestAccess) -> ConnectionCheck {
        let errors = self.errors.lock().unwrap();
        ConnectionCheck {
            warning: access.warning,
            has_health: access.paths.contains_key("health"),
            server_error: errors.manifest.or(errors.api),
        }
    }
}

pub(super) async fn read_health(
    response: reqwest::Response,
    start: Instant,
) -> Result<HealthResponse, String> {
    let status = response.status();
    let body = match read_limited(response, 128 * 1024).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            Value::String(String::from_utf8_lossy(&bytes).chars().take(4096).collect())
        }),
        Err(error) if status.is_server_error() => Value::String(error),
        Err(error) => return Err(error),
    };
    Ok(HealthResponse {
        http_status: status.as_u16(),
        elapsed_ms: start.elapsed().as_millis(),
        body,
    })
}

#[tauri::command]
pub async fn discovery_health(
    state: tauri::State<'_, super::super::AppState>,
    source_id: String,
) -> Result<HealthResponse, String> {
    let source = installed_or_directory_source(&state.settings, &source_id)?;
    let mut paths = source.known_endpoints();
    if !paths.contains_key("health") {
        paths = source.current_manifest(true).await?.paths;
    }
    let url = endpoint(&source, &paths, "health", "")?;
    // Health never uses saved account cookies, including for a disconnected add-on.
    let start = Instant::now();
    let response = custom::client_for(&url)?
        .get(url)
        .timeout(Duration::from_secs(12))
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    read_health(response, start).await
}
