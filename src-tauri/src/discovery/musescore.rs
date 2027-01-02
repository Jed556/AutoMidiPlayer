//! On-device requests for the opt-in MuseScore preset. The two ES modules
//! are reviewed snapshots from amp-source-musescore/lib, embedded at build time.
use super::{cloudflare, EndpointKind, Source};
use reqwest::Url;
use serde_json::{json, Value};
use std::time::Instant;

pub(super) const ORIGIN: &str = "https://musescore.com";
pub(super) const PROBE: &str = "https://musescore.com/sheetmusic/interactive";

pub(super) fn script(params: &Value) -> String {
    // Only local functions are executable. The query is a JSON literal, and
    // the resolver is needed solely when previewing or downloading a file.
    let reader = include_str!("musescore/reader.js").replacen("export default ", "", 1);
    let resolver = if params["action"] == "media" {
        include_str!("musescore/librescore.js").trim_start_matches("export default ")
    } else {
        "undefined"
    };
    format!(
        "({})({params}, {reader}, {resolver})",
        include_str!("musescore/browser.js")
    )
}

fn valid_id(id: &str) -> bool {
    id.split_once('-').is_some_and(|(owner, score)| {
        [owner, score].iter().all(|part| {
            (1..=10).contains(&part.len())
                && !part.starts_with('0')
                && part.bytes().all(|b| b.is_ascii_digit())
        })
    })
}

fn list_params(query: &str, cursor: Option<&str>, field: Option<&str>) -> Result<Value, String> {
    let raw = cursor.unwrap_or("0");
    let page = raw
        .parse::<u8>()
        .ok()
        .filter(|n| *n < 100 && n.to_string() == raw)
        .ok_or("Invalid MuseScore cursor")?;
    if query.encode_utf16().count() > 200 {
        return Err("MuseScore searches are limited to 200 characters".into());
    }
    Ok(json!({"action":"list","q":query.trim(),"page":page,"field":field}))
}

async fn request(s: &Source, params: Value) -> Result<Vec<u8>, String> {
    let reply = cloudflare::score_request(s, &params, true).await?;
    s.record_status(reply.status, EndpointKind::Api);
    reply.success()
}

pub(super) async fn catalog(
    s: &Source,
    query: &str,
    cursor: Option<&str>,
    id: Option<&str>,
    field: Option<&str>,
) -> Result<Vec<u8>, String> {
    let params = match id {
        Some(id) if valid_id(id) => json!({"action":"details","id":id}),
        Some(_) => return Err("Invalid MuseScore item ID".into()),
        None => list_params(query, cursor, field)?,
    };
    request(s, params).await
}

pub(super) fn is_midi(url: &Url) -> bool {
    url.origin().ascii_serialization() == "https://s3w.musescore.com"
        && url.fragment().is_none()
        && url
            .path()
            .strip_prefix("/musescore.scoredata/")
            .and_then(|path| path.strip_suffix("/score.mid"))
            .is_some_and(|dir| {
                !dir.is_empty()
                    && dir
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_'))
            })
}

pub(super) async fn media_url(s: &Source, id: &str) -> Result<Url, String> {
    if !valid_id(id) {
        return Err("Invalid MuseScore item ID".into());
    }
    let bytes = request(s, json!({"action":"media","id":id})).await?;
    super::media_url(s, bytes)
}

pub(super) async fn probe(s: &Source, interactive: bool) -> Value {
    let start = Instant::now();
    let result = cloudflare::score_request(s, &json!({"action":"probe"}), interactive).await;
    let mut report = json!({"mode":"device","origin":ORIGIN,"reachable":false,"latencyMs":start.elapsed().as_millis()});
    match result {
        Ok(reply) => {
            report["httpStatus"] = json!(reply.status.as_u16());
            if reply.challenge {
                report["verificationRequired"] = json!(true);
            } else if !reply.status.is_success() {
                report["error"] = json!(format!("MuseScore returned HTTP {}", reply.status));
            } else if let Some(total) = serde_json::from_slice::<Value>(&reply.bytes)
                .ok()
                .and_then(|data| data["catalogItems"].as_u64())
            {
                report["reachable"] = json!(true);
                report["catalogItems"] = json!(total);
            } else {
                report["error"] = json!("Invalid MuseScore catalog");
            }
        }
        Err(error) => report["error"] = json!(error),
    }
    report
}

#[cfg(test)]
#[path = "musescore_tests.rs"]
mod tests;
