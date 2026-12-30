//! Only the bundled BitMidi preset can use this public upstream protocol.
//! The hosted add-on still declares its actions and supplies service health.
use super::{
    cloudflare, locked_url, public_client, read_success, request, EndpointKind, ManifestAccess,
    Source,
};
use reqwest::{StatusCode, Url};
use serde_json::{json, Value};
use std::time::Instant;

pub(super) const ORIGIN: &str = "https://bitmidi.com";
pub(super) const PROBE: &str = "https://bitmidi.com/api/midi/all?page=0&pageSize=25";
const PAGE_SIZE: usize = 25;
const MAX_BYTES: usize = 1024 * 1024;

pub(super) fn active(s: &Source, access: &ManifestAccess) -> bool {
    access.cloudflare
        && s.verified
        && s.id == "bitmidi"
        && s.origin == "https://amp-source-bitmidi.vercel.app"
        && s.challenge_origin() == Some(ORIGIN)
}

pub(super) enum Route {
    Hosted(Vec<u8>),
    VerifyOnDevice,
}

fn hosted_challenge(status: StatusCode, marker: Option<&str>) -> bool {
    status == StatusCode::BAD_GATEWAY && marker == Some("cloudflare")
}

// The normal route remains the add-on's own API. Only a reviewed provider
// reporting an explicit upstream challenge can start an on-device session.
pub(super) async fn route(
    s: &Source,
    access: &ManifestAccess,
    url: Url,
    limit: usize,
) -> Result<Route, String> {
    if !active(s, access) {
        return access.fetch_api(s, url, limit).await.map(Route::Hosted);
    }
    if s.browser.active(s) {
        return Ok(Route::VerifyOnDevice);
    }
    let response = request(public_client(), url).await?;
    s.record_status(response.status(), EndpointKind::Api);
    if hosted_challenge(
        response.status(),
        response
            .headers()
            .get("x-amp-verify")
            .and_then(|v| v.to_str().ok()),
    ) {
        return Ok(Route::VerifyOnDevice);
    }
    read_success(response, limit).await.map(Route::Hosted)
}

pub(super) fn needs_verification(health: &Value) -> bool {
    let upstream = &health["service"]["upstream"];
    upstream["httpStatus"] == 403
        && upstream["verificationRequired"] == true
        && upstream["reachable"] == false
}

fn valid_id(id: &str) -> bool {
    (1..=10).contains(&id.len()) && !id.starts_with('0') && id.bytes().all(|b| b.is_ascii_digit())
}

pub(super) fn media_url(s: &Source, id: &str) -> Result<Url, String> {
    if !valid_id(id) {
        return Err("Invalid BitMidi item ID".into());
    }
    locked_url(ORIGIN, &format!("/uploads/{id}.mid"), &s.media_origins)
}

fn normalize(record: &Value) -> Result<Value, String> {
    let id = record["id"]
        .as_u64()
        .ok_or("Invalid BitMidi ID")?
        .to_string();
    let name = record["name"].as_str().unwrap_or("").trim();
    if !valid_id(&id) || name.is_empty() {
        return Err("Invalid BitMidi record".into());
    }
    let title = name
        .rsplit_once('.')
        .filter(|(stem, ext)| {
            !stem.trim().is_empty()
                && (ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi"))
        })
        .map_or(name, |(stem, _)| stem.trim());
    let mut details = Vec::new();
    for (key, label) in [("views", "Views"), ("plays", "Plays")] {
        if let Some(n) = record[key].as_u64() {
            details.push(json!({"label":label,"value":n.to_string()}));
        }
    }
    if let Some((date, _)) = record["createdAt"].as_str().and_then(|v| v.split_once(' ')) {
        if chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok() {
            details.push(json!({"label":"Uploaded","value":date}));
        }
    }
    let media = record["downloadUrl"] == format!("/uploads/{id}.mid");
    let mut item = json!({"id":id,"title":title,"details":details,"tags":[],"instruments":[],
        "canPreview":media,"canDownload":media});
    if let Some(image) = record["image"].as_str() {
        if let Some((name, ext)) = image
            .strip_prefix("/img/covers/")
            .and_then(|s| s.rsplit_once('.'))
        {
            if !name.is_empty()
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                && matches!(ext.to_ascii_lowercase().as_str(), "jpg" | "png" | "webp")
            {
                item["artwork"] = json!(format!("{ORIGIN}{image}"));
            }
        }
    }
    Ok(item)
}

fn page_number(cursor: Option<&str>) -> Result<u32, String> {
    let raw = cursor.unwrap_or("0");
    raw.parse::<u32>()
        .ok()
        .filter(|n| raw.len() <= 8 && n.to_string() == raw)
        .ok_or_else(|| "Invalid BitMidi cursor".into())
}

fn page_url(query: &str, page: u32) -> Result<Url, String> {
    if query.encode_utf16().count() > 200 {
        return Err("BitMidi searches are limited to 200 characters".into());
    }
    let action = if query.is_empty() { "all" } else { "search" };
    let mut url = Url::parse(&format!("{ORIGIN}/api/midi/{action}")).unwrap();
    url.query_pairs_mut()
        .append_pair("page", &page.to_string())
        .append_pair("pageSize", &PAGE_SIZE.to_string());
    if !query.is_empty() {
        url.query_pairs_mut().append_pair("q", query);
    }
    Ok(url)
}

fn normalize_result(data: &Value, page: u32, id: Option<&str>) -> Result<Value, String> {
    let result = &data["result"];
    if let Some(id) = id {
        let item = normalize(&result["result"])?;
        return if item["id"] == id {
            Ok(item)
        } else {
            Err("BitMidi item ID mismatch".into())
        };
    }
    let records = result["results"]
        .as_array()
        .filter(|rows| rows.len() <= PAGE_SIZE)
        .ok_or("Invalid BitMidi page")?;
    let total_pages = result["pageTotal"]
        .as_u64()
        .ok_or("Invalid BitMidi page count")?;
    let items = records
        .iter()
        .map(normalize)
        .collect::<Result<Vec<_>, _>>()?;
    let next =
        (!items.is_empty() && u64::from(page + 1) < total_pages).then(|| (page + 1).to_string());
    Ok(json!({"items":items,"nextCursor":next}))
}

pub(super) async fn catalog(
    s: &Source,
    query: &str,
    cursor: Option<&str>,
    id: Option<&str>,
    field: Option<&str>,
) -> Result<Vec<u8>, String> {
    let page = page_number(cursor)?;
    let url = if let Some(id) = id {
        if !valid_id(id) {
            return Err("Invalid BitMidi item ID".into());
        }
        Url::parse(&format!("{ORIGIN}/api/midi/get?id={id}")).unwrap()
    } else if !query.is_empty() && field.is_some() {
        // BitMidi indexes file names only.
        return Ok(br#"{"items":[],"nextCursor":null}"#.to_vec());
    } else {
        page_url(query.trim(), page)?
    };
    let bytes = cloudflare::get(s, url, MAX_BYTES, true).await?.success()?;
    let data = serde_json::from_slice(&bytes).map_err(|_| "Invalid BitMidi JSON")?;
    serde_json::to_vec(&normalize_result(&data, page, id)?).map_err(|e| e.to_string())
}

pub(super) async fn probe(s: &Source, interactive: bool) -> Value {
    let start = Instant::now();
    let result = cloudflare::probe(s, Url::parse(PROBE).unwrap(), MAX_BYTES, interactive).await;
    let mut report = json!({"mode":"device","origin":ORIGIN,"reachable":false,"latencyMs":start.elapsed().as_millis()});
    match result {
        Ok(reply) => {
            report["httpStatus"] = json!(reply.status.as_u16());
            if reply.challenge {
                report["verificationRequired"] = json!(true);
            } else if !reply.status.is_success() {
                report["error"] = json!(format!("BitMidi returned HTTP {}", reply.status));
            } else {
                let catalog = serde_json::from_slice::<Value>(&reply.bytes).ok();
                if let Some(data) = catalog.filter(|data| {
                    data["result"]["total"].is_u64() && normalize_result(data, 0, None).is_ok()
                }) {
                    report["reachable"] = json!(true);
                    report["catalogItems"] = data["result"]["total"].clone();
                } else {
                    report["error"] = json!("Invalid BitMidi catalog");
                }
            }
        }
        Err(error) => report["error"] = json!(error),
    }
    report
}

#[cfg(test)]
#[path = "bitmidi_tests.rs"]
mod tests;
