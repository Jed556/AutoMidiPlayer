//! Only reviewed, anonymous presets can switch from a hosted API to its upstream.
use super::{
    bitmidi, musescore, public_client, read_success, request, EndpointKind, ManifestAccess, Source,
};
use reqwest::{StatusCode, Url};
use serde_json::Value;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Provider {
    BitMidi,
    MuseScore,
}

fn provider(s: &Source, origin: &str) -> Option<Provider> {
    if !s.verified
        || s.auth.is_some()
        || s.unsupported_auth
        || !s.media_origins.iter().any(|allowed| allowed == origin)
    {
        return None;
    }
    match (s.id.as_str(), s.origin.as_str(), origin) {
        ("bitmidi", "https://amp-source-bitmidi.vercel.app", bitmidi::ORIGIN) => {
            Some(Provider::BitMidi)
        }
        ("musescore", "https://amp-source-musescore.vercel.app", musescore::ORIGIN) => {
            Some(Provider::MuseScore)
        }
        _ => None,
    }
}

pub(super) fn approved(s: &Source, origin: &str) -> bool {
    provider(s, origin).is_some()
}

pub(super) fn active(s: &Source, access: &ManifestAccess) -> Option<Provider> {
    if !access.cloudflare || access.use_credentials {
        return None;
    }
    provider(s, s.challenge_origin()?)
}

impl Provider {
    pub(super) async fn catalog(
        self,
        s: &Source,
        query: &str,
        cursor: Option<&str>,
        id: Option<&str>,
        field: Option<&str>,
    ) -> Result<Vec<u8>, String> {
        match self {
            Self::BitMidi => bitmidi::catalog(s, query, cursor, id, field).await,
            Self::MuseScore => musescore::catalog(s, query, cursor, id, field).await,
        }
    }

    pub(super) async fn media_url(self, s: &Source, id: &str) -> Result<Url, String> {
        match self {
            Self::BitMidi => bitmidi::media_url(s, id).await,
            Self::MuseScore => musescore::media_url(s, id).await,
        }
    }

    pub(super) async fn probe(self, s: &Source, interactive: bool) -> Value {
        match self {
            Self::BitMidi => bitmidi::probe(s, interactive).await,
            Self::MuseScore => musescore::probe(s, interactive).await,
        }
    }
}

pub(super) enum Route {
    Hosted(Vec<u8>),
    VerifyOnDevice(Provider),
}

fn hosted_challenge(status: StatusCode, marker: Option<&str>) -> bool {
    status == StatusCode::BAD_GATEWAY && marker == Some("cloudflare")
}

// Use the add-on's API until it reports an explicit challenge. Reuse the
// private session for subsequent requests while the verification window lives.
pub(super) async fn route(
    s: &Source,
    access: &ManifestAccess,
    url: Url,
    limit: usize,
) -> Result<Route, String> {
    let Some(provider) = active(s, access) else {
        return access.fetch_api(s, url, limit).await.map(Route::Hosted);
    };
    if s.browser.active(s) {
        return Ok(Route::VerifyOnDevice(provider));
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
        return Ok(Route::VerifyOnDevice(provider));
    }
    read_success(response, limit).await.map(Route::Hosted)
}

pub(super) fn needs_verification(health: &Value) -> bool {
    let upstream = &health["service"]["upstream"];
    upstream["httpStatus"] == 403
        && upstream["verificationRequired"] == true
        && upstream["reachable"] == false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_explicit_upstream_challenges_enable_device_verification() {
        assert!(hosted_challenge(
            StatusCode::BAD_GATEWAY,
            Some("cloudflare")
        ));
        assert!(!hosted_challenge(StatusCode::OK, Some("cloudflare")));
        assert!(!hosted_challenge(StatusCode::FORBIDDEN, Some("cloudflare")));
        assert!(!hosted_challenge(StatusCode::BAD_GATEWAY, None));
        assert!(!hosted_challenge(StatusCode::BAD_GATEWAY, Some("other")));
        let mut health = json!({"service":{"upstream":{"reachable":false,"httpStatus":403}}});
        assert!(!needs_verification(&health));
        health["service"]["upstream"]["verificationRequired"] = json!(true);
        assert!(needs_verification(&health));
        health["service"]["upstream"]["reachable"] = json!(true);
        assert!(!needs_verification(&health));
        health["service"]["upstream"]["reachable"] = json!(false);
        health["service"]["upstream"]["httpStatus"] = json!(503);
        assert!(!needs_verification(&health));
    }
}
