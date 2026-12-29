//! Isolate loopback connections from HTTPS providers. Never follow a
//! response URL, use a machine's credentials, or accept paths from job data.
use super::Result;
use amp_core::transcription::catalog::{local::Manifest, MAX_BYTES};
use reqwest::{redirect::Policy, Client, RequestBuilder};
use serde::{de::DeserializeOwned, Serialize};
use std::time::Duration;

pub(in crate::converter) fn address(input: &str) -> Result<String> {
    let invalid = "Use a local HTTP address such as http://127.0.0.1:8765 with no credentials, query or fragment.";
    let input = input.trim().strip_prefix("http://").unwrap_or(input.trim());
    let (host, path) = input.split_once('/').unwrap_or((input, ""));
    let (host, port) = host.rsplit_once(':').ok_or(invalid)?;
    let host = match host {
        "127.0.0.1" | "localhost" => "127.0.0.1",
        "[::1]" => "[::1]",
        _ => return Err(invalid.into()),
    };
    if port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid.into());
    }
    let port = port
        .parse::<u16>()
        .ok()
        .filter(|n| *n != 0)
        .ok_or(invalid)?;
    let path = path.trim_end_matches('/');
    let path = if path == "manifest.json" {
        ""
    } else {
        path.strip_suffix("/manifest.json").unwrap_or(path)
    };
    if input.len() > 2048
        || (!path.is_empty()
            && path.split('/').any(|s| {
                matches!(s, "" | "." | "..")
                    || !s
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            }))
    {
        return Err(invalid.into());
    }
    let mut base = format!("http://{host}:{port}");
    if !path.is_empty() {
        base.push('/');
        base.push_str(path);
    }
    Ok(base)
}

pub(in crate::converter) struct Api {
    client: Client,
    base: String,
}

impl Api {
    pub fn new(endpoint: &str) -> Result<Self> {
        let base = address(endpoint)?;
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { client, base })
    }

    pub fn hosted(endpoint: &str) -> Result<Self> {
        use crate::converter::network;
        let base = network::urls::endpoint(endpoint)?;
        let client = network::public_client(&base)
            .connect_timeout(Duration::from_secs(6))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| "Could not initialize the hosted connection.")?;
        Ok(Self { client, base })
    }

    // These calls live on a blocking converter thread, never the UI or a
    // Tokio executor thread. Read in bounded chunks even without Content-Length.
    fn receive(&self, request: RequestBuilder, limit: usize) -> Result<Vec<u8>> {
        let hosted = self.base.starts_with("https:");
        tauri::async_runtime::block_on(async move {
            let mut response = request.send().await.map_err(|e| {
                if e.is_timeout() {
                    "The provider timed out."
                } else if hosted {
                    "Cannot reach this hosted provider."
                } else {
                    "Cannot reach this local provider. Start it and refresh Models."
                }
            })?;
            if !response.status().is_success() {
                return Err(format!(
                    "Provider returned HTTP {}.",
                    response.status().as_u16()
                ));
            }
            if hosted
                && !response
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|t| t.to_str().ok())
                    .and_then(|t| t.split(';').next())
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json"))
            {
                return Err("The hosted provider did not return JSON.".into());
            }
            if response.content_length().is_some_and(|n| n > limit as u64) {
                return Err("The provider response is too large.".into());
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| "Provider disconnected.")?
            {
                if chunk.len() > limit - bytes.len() {
                    return Err("The provider response is too large.".into());
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(bytes)
        })
    }

    pub fn manifest(&self) -> Result<Manifest> {
        let request = self
            .client
            .get(format!("{}/manifest.json", self.base))
            .timeout(Duration::from_secs(3));
        let data = self.receive(request, MAX_BYTES as usize)?;
        let doc = Manifest::parse(&data)?;
        if doc.models.iter().any(|item| {
            item.endpoint
                .as_deref()
                .and_then(|s| address(s).ok())
                .as_ref()
                != Some(&self.base)
        }) {
            return Err("An API must describe services at its own approved address only.".into());
        }
        Ok(doc)
    }

    pub fn post<T: DeserializeOwned>(&self, path: &str, value: &impl Serialize) -> Result<T> {
        let data = serde_json::to_vec(value).map_err(|e| e.to_string())?;
        let request = self
            .client
            .post(format!("{}/{path}", self.base))
            .header("Content-Type", "application/json")
            .body(data);
        self.json(request, 16 * 1024)
    }

    pub fn audio<T: DeserializeOwned>(&self, path: &str, data: &[u8]) -> Result<T> {
        let request = self
            .client
            .put(format!("{}/{path}", self.base))
            .header("Content-Type", "application/octet-stream")
            .body(data.to_vec());
        self.json(request, 16 * 1024)
    }

    pub fn event<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.json(
            self.client.get(format!("{}/{path}", self.base)),
            16 * 1024 * 1024,
        )
    }

    pub fn query<T: DeserializeOwned>(&self, path: &str, timeout: u64) -> Result<T> {
        self.json(
            self.client
                .get(format!("{}/{path}", self.base))
                .timeout(Duration::from_secs(timeout)),
            16 * 1024,
        )
    }

    fn json<T: DeserializeOwned>(&self, request: RequestBuilder, limit: usize) -> Result<T> {
        let bytes = self.receive(request, limit)?;
        serde_json::from_slice(&bytes).map_err(|e| {
            if self.base.starts_with("https:") {
                "The hosted provider sent an invalid response.".to_string()
            } else {
                format!("Invalid local provider response. {e}")
            }
        })
    }
}
