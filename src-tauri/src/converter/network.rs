//! Read-only transport for release manifests and weight assets. This code
//! has no access to recordings, custom provider credentials or upload APIs.
pub(super) mod urls;
use super::Result;
use amp_core::transcription::catalog::{Model, MAX_BYTES};
use reqwest::{redirect::Policy, Client, Response, Url};
use sha2::{Digest, Sha256};
use std::{
    future::Future,
    io::{BufWriter, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tempfile::NamedTempFile;

pub fn allowed(raw: &str, catalog: bool) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    matches!(
        host,
        "github.com"
            | "release-assets.githubusercontent.com"
            | "objects.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    ) || (!catalog
        && (host == "huggingface.co"
            || host.ends_with(".huggingface.co")
            || host.ends_with(".hf.co")))
}

pub(super) fn public_client(_address: &str) -> reqwest::ClientBuilder {
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .referer(false)
        .dns_resolver(std::sync::Arc::new(crate::discovery::PublicDns))
        .retry(reqwest::retry::never())
        .redirect(Policy::none());
    // The opt-in HTTPS integration fixture lives on loopback with a private,
    // ephemeral CA. This branch is absent from every application build.
    #[cfg(test)]
    if let (Ok(base), Ok(cert)) = (
        std::env::var("AMP_TEST_HOSTED_BASE"),
        std::env::var("AMP_TEST_HOSTED_CERT"),
    ) {
        if base.starts_with("https://amp-provider.test:")
            && _address.starts_with(&format!("{base}/"))
        {
            let root = reqwest::Certificate::from_pem(&std::fs::read(cert).unwrap()).unwrap();
            return client
                .resolve("amp-provider.test", "127.0.0.1:0".parse().unwrap())
                .add_root_certificate(root);
        }
    }
    client
}

pub(super) async fn get(url: &str, catalog: bool, custom: bool) -> Result<Response> {
    if !custom && !allowed(url, catalog) {
        return Err("Unsupported model download location.".into());
    }
    let first = urls::public(url)?;
    let client = public_client(url)
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(if catalog { 15 } else { 45 }))
        .timeout(Duration::from_secs(if catalog { 30 } else { 7200 }))
        .user_agent(concat!("AutoMidiPlayer/", env!("CARGO_PKG_VERSION")))
        .redirect(Policy::custom(move |attempt| {
            if attempt.previous().len() >= 8
                || !urls::release_redirect(&first, attempt.url(), catalog)
            {
                attempt.error("Untrusted model redirect")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Could not reach the model server. {}", e.without_url()))?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!(
            "{} unavailable (HTTP {}).",
            if catalog {
                "Catalog update"
            } else {
                "Download"
            },
            response.status().as_u16()
        ));
    }
    Ok(response)
}

pub(super) async fn catalog(source: super::models::Official) -> Result<Vec<u8>> {
    read_catalog(source.url(), false).await
}

pub(super) async fn read_catalog(url: &str, custom: bool) -> Result<Vec<u8>> {
    let mut response = get(url, true, custom).await?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if bytes.len() + chunk.len() > MAX_BYTES as usize {
            return Err("Catalog exceeds 1 MiB.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub struct Verified {
    pub(super) model: Model,
    pub(super) file: NamedTempFile,
}

pub(super) struct Download {
    model: Model,
    file: BufWriter<NamedTempFile>,
    hash: Sha256,
    bytes: u64,
}

impl Download {
    pub fn new(root: &Path, model: Model) -> Result<Self> {
        let file = tempfile::Builder::new()
            .prefix(".amp-download-")
            .suffix(".part")
            .tempfile_in(root)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            model,
            file: BufWriter::with_capacity(256 * 1024, file),
            hash: Sha256::new(),
            bytes: 0,
        })
    }
    pub fn push(&mut self, chunk: &[u8]) -> Result<()> {
        if chunk.len() as u64 > self.model.bytes - self.bytes {
            return Err("Download exceeded the advertised size.".into());
        }
        self.file.write_all(chunk).map_err(|e| e.to_string())?;
        self.hash.update(chunk);
        self.bytes += chunk.len() as u64;
        Ok(())
    }
    pub fn finish(self) -> Result<Verified> {
        if self.bytes != self.model.bytes || super::hex(&self.hash.finalize()) != self.model.sha256
        {
            return Err("Model size or SHA-256 does not match the catalog. Please retry.".into());
        }
        let file = self.file.into_inner().map_err(|e| e.to_string())?;
        file.as_file().sync_all().map_err(|e| e.to_string())?;
        Ok(Verified {
            model: self.model,
            file,
        })
    }
}

// Keep a pending transfer alive across polls, but drop it promptly on Cancel
// (including while establishing a connection or stalled between chunks).
pub(super) async fn cancellable<T>(
    cancel: &AtomicBool,
    request: impl Future<Output = Result<T>>,
) -> Result<T> {
    let mut request = std::pin::pin!(request);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Download cancelled.".into());
        }
        if let Ok(result) = tokio::time::timeout(Duration::from_millis(120), &mut request).await {
            return result;
        }
    }
}

pub async fn download(
    root: &Path,
    model: Model,
    cancel: &AtomicBool,
    report: impl Fn(f32),
) -> Result<Verified> {
    fetch_weight(root, model, cancel, report, false).await
}

pub(super) async fn fetch_weight(
    root: &Path,
    model: Model,
    cancel: &AtomicBool,
    report: impl Fn(f32),
    custom: bool,
) -> Result<Verified> {
    let mut response = cancellable(cancel, get(&model.download_url, false, custom)).await?;
    if response
        .content_length()
        .is_some_and(|len| len != model.bytes)
    {
        return Err("Unexpected model download size.".into());
    }
    let mut transfer = Download::new(root, model)?;
    while let Some(chunk) = cancellable(cancel, async {
        response
            .chunk()
            .await
            .map_err(|e| e.without_url().to_string())
    })
    .await?
    {
        transfer.push(&chunk)?;
        report(transfer.bytes as f32 / transfer.model.bytes as f32);
    }
    transfer.finish()
}
