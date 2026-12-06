use super::{digest, fetch_with, locked_url, Source};
use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    Client, Url,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    net::{IpAddr, ToSocketAddrs},
    sync::{Arc, OnceLock},
    time::Duration,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    protocol_version: u32,
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    endpoints: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomSource {
    pub manifest_url: String,
    pub manifest: Manifest,
}

impl CustomSource {
    pub fn descriptor(&self) -> Result<Source, String> {
        let url = manifest_url(&self.manifest_url)?;
        let origin = url.origin().ascii_serialization();
        let m = &self.manifest;
        if m.protocol_version != 1
            || m.name.trim().is_empty()
            || m.name.len() > 200
            || m.id.trim().is_empty()
            || m.id.len() > 200
            || !m.endpoints.contains_key("browse")
        {
            return Err(
                "Expected a version 1 MIDI source manifest with an ID, name and browse endpoint"
                    .into(),
            );
        }
        for path in m.endpoints.values() {
            if path.trim().is_empty() || path.len() > 2048 {
                return Err("Invalid source endpoint".into());
            }
            locked_url(&origin, path, std::slice::from_ref(&origin))?;
        }
        if let Some(ref icon) = m.icon {
            if icon.trim().is_empty() || icon.len() > 2048 {
                return Err("Invalid source icon".into());
            }
            let resolved = Url::parse(&origin)
                .and_then(|u| u.join(icon))
                .map_err(|_| "Invalid source icon")?;
            check_url(&resolved)?;
        }
        Ok(Source {
            id: format!("custom-{}", digest(url.as_str())),
            name: m.name.clone(),
            origin,
            protocol_version: 1,
            icon: m.icon.clone(),
            endpoints: m.endpoints.clone(),
            media_origins: vec![],
            shared_midi: false,
            verified: false,
        })
    }
}

pub fn manifest_url(input: &str) -> Result<Url, String> {
    let mut url = Url::parse(input.trim()).map_err(|_| "Invalid manifest URL")?;
    check_url(&url)?;
    if url.path() == "/" {
        url.set_path("/manifest.json");
    }
    Ok(url)
}

fn public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !v4.is_private()
                && !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_documentation()
                && a != 0
                && a < 224
                && !(a == 100 && (64..128).contains(&b))
                && !(a == 198 && (b == 18 || b == 19))
                && !(a == 192 && ((b == 0 && c == 0) || (b == 88 && c == 99)))
        }
        IpAddr::V6(v6) => {
            let [a, b, ..] = v6.segments();
            (a & 0xe000) == 0x2000
                && a != 0x2002
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
                && !(a == 0x3fff && b < 0x1000)
        }
    }
}

fn check_url(url: &Url) -> Result<(), String> {
    let host = url
        .host_str()
        .ok_or("Missing source host")?
        .trim_matches(['[', ']']);
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || host.parse::<IpAddr>().is_ok_and(|ip| !public_address(ip))
    {
        return Err(
            "MIDI sources require a public HTTPS URL without credentials or a fragment".into(),
        );
    }
    Ok(())
}

// Validate the addresses the connector actually uses, including hosts returned by media APIs.
struct PublicDns;
impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses = tauri::async_runtime::spawn_blocking(move || {
                (name.as_str(), 0)
                    .to_socket_addrs()
                    .map(|all| all.filter(|a| public_address(a.ip())).collect::<Vec<_>>())
            })
            .await??;
            if addresses.is_empty() {
                return Err("Source host has no public addresses".into());
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

pub async fn fetch(url: Url, limit: usize) -> Result<Vec<u8>, String> {
    check_url(&url)?;
    static CLIENT: OnceLock<Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        Client::builder()
            .no_proxy()
            .dns_resolver(Arc::new(PublicDns))
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(35))
            .build()
            .expect("Custom source HTTP client")
    });
    fetch_with(client, url, limit).await
}
