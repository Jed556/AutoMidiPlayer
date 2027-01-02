use super::{
    cloudflare, custom, endpoint, installed_or_directory_source, read_limited, upstream,
    ManifestAccess, Source, SourceWarning,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) device: Option<Value>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) verification_required: bool,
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
        Ok(bytes) => health_body(&bytes),
        Err(error) if status.is_server_error() => Value::String(error),
        Err(error) => return Err(error),
    };
    Ok(HealthResponse {
        http_status: status.as_u16(),
        elapsed_ms: start.elapsed().as_millis(),
        body,
        device: None,
        verification_required: false,
    })
}

fn health_body(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or_else(|_| {
        Value::String(String::from_utf8_lossy(bytes).chars().take(4096).collect())
    })
}

#[tauri::command]
pub async fn discovery_health(
    app: tauri::AppHandle,
    state: tauri::State<'_, super::super::AppState>,
    source_id: String,
    interactive: Option<bool>,
) -> Result<HealthResponse, String> {
    let mut source = installed_or_directory_source(&state.settings, &source_id)?;
    source.browser.app = Some(app);
    source_health(&source, interactive.unwrap_or(false)).await
}

pub(super) async fn source_health(
    source: &Source,
    interactive: bool,
) -> Result<HealthResponse, String> {
    let mut paths = source.known_endpoints();
    if !paths.contains_key("health") {
        paths = source.current_manifest(true).await?.paths;
    }
    let access = if source.challenge_origin().is_some() {
        source.current_manifest(false).await.ok()
    } else {
        None
    };
    let url = endpoint(
        source,
        access.as_ref().map_or(&paths, |a| &a.paths),
        "health",
        "",
    )?;
    // Health never uses saved account cookies, including for a disconnected add-on.
    let start = Instant::now();
    if access.as_ref().is_some_and(|a| a.cloudflare)
        && source.challenge_origin() == Some(&source.origin)
    {
        let reply = cloudflare::probe(source, url, 128 * 1024, interactive).await?;
        return Ok(HealthResponse {
            http_status: reply.status.as_u16(),
            elapsed_ms: start.elapsed().as_millis(),
            body: if reply.challenge {
                serde_json::json!({"verificationRequired":true})
            } else {
                health_body(&reply.bytes)
            },
            device: None,
            verification_required: reply.challenge,
        });
    }
    let response = custom::client_for(&url)?
        .get(url)
        .timeout(Duration::from_secs(12))
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    let mut report = read_health(response, start).await?;
    if let Some(provider) = access
        .as_ref()
        .filter(|_| (200..300).contains(&report.http_status))
        .and_then(|a| upstream::active(source, a))
    {
        let challenge = upstream::needs_verification(&report.body);
        if source.browser.active(source) || (challenge && interactive) {
            report.device = Some(provider.probe(source, interactive).await);
        } else {
            report.verification_required = challenge;
        }
    }
    Ok(report)
}
