//! Source-owned app sessions. Only the native client can read the OS credential store.
use super::{custom, digest, locked_url, read_limited, source, Source};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{header, Response, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::Duration,
};
use tokio::sync::oneshot;
use zeroize::{Zeroize, Zeroizing};

const RETURN_URI: &str = "automidiplayer://source-auth/callback";
const CLIENT_ID: &str = "automidiplayer";
const VAULT_ERROR: &str = "Could not access the operating system credential store.";
const CANCELLED: &str = "Sign-in was cancelled or expired.";

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthConfig {
    cookie_name: String,
    status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authorize: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exchange: Option<String>,
}

impl AuthConfig {
    pub(super) fn validate(&self, origin: &str) -> Result<(), String> {
        if !self.cookie_name.starts_with("__Host-")
            || self.cookie_name.len() <= 7
            || self.cookie_name.len() > 100
            || !self
                .cookie_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            || self.authorize.is_some() != self.exchange.is_some()
        {
            return Err("Invalid source account configuration".into());
        }
        for path in [
            Some(&self.status),
            self.authorize.as_ref(),
            self.exchange.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if !path.starts_with('/')
                || path.starts_with("//")
                || path.contains(['\\', '?', '#'])
                || path.len() > 2048
            {
                return Err("Account endpoints must be paths on the source's HTTPS origin".into());
            }
            locked_url(origin, path, &[origin.to_owned()])?;
        }
        Ok(())
    }
}

fn config(s: &Source) -> Result<&AuthConfig, String> {
    let auth = s.auth.as_ref().ok_or("This source does not use accounts")?;
    auth.validate(&s.origin)?;
    Ok(auth)
}

#[derive(Serialize, Deserialize)]
struct Session {
    value: String,
    expires: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    username: Option<String>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.value.zeroize();
    }
}

fn valid_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 2048
        && value
            .bytes()
            .all(|b| matches!(b, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e))
}

fn cookie_header(auth: &AuthConfig, value: &str) -> Result<header::HeaderValue, String> {
    if !valid_value(value) {
        return Err("Enter only the session cookie issued by this source.".into());
    }
    let text = Zeroizing::new(format!("{}={value}", auth.cookie_name));
    let mut header = header::HeaderValue::from_str(&text).map_err(|_| "Invalid session cookie")?;
    header.set_sensitive(true);
    Ok(header)
}

fn pasted_session(auth: &AuthConfig, input: &str) -> Result<Session, String> {
    let (name, value) = input
        .trim()
        .split_once('=')
        .ok_or("Expected the named source session cookie")?;
    if name != auth.cookie_name || !valid_value(value) {
        return Err("Enter only the named session cookie issued by this source.".into());
    }
    Ok(Session {
        value: value.to_owned(),
        expires: None,
        username: None,
    })
}

fn vault_id(s: &Source) -> Result<String, String> {
    let scope = (
        amp_core::paths::app_data_dir(),
        &s.id,
        &s.origin,
        config(s)?,
    );
    Ok(digest(
        &serde_json::to_string(&scope).map_err(|_| VAULT_ERROR)?,
    ))
}
fn entry(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("com.jed556.automidiplayer.discovery", id).map_err(|_| VAULT_ERROR.into())
}
fn erase(id: &str) -> Result<(), String> {
    match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(VAULT_ERROR.into()),
    }
}

struct Attempt {
    source_id: String,
    state: String,
    callback: Option<oneshot::Sender<Result<String, String>>>,
}
// Serializes vault reads, saves and deletion. Invalidating an attempt also closes its callback.
static ATTEMPT: Mutex<Option<Attempt>> = Mutex::new(None);
static LIMITS: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Default::default);

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
fn limited(origin: &str) -> bool {
    LIMITS
        .lock()
        .unwrap()
        .get(origin)
        .is_some_and(|end| *end > now())
}
fn note_limit(origin: &str, response: &Response) {
    let until = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| {
            v.parse::<u64>()
                .ok()
                .map(|n| now().saturating_add(i64::try_from(n).unwrap_or(i64::MAX)))
                .or_else(|| {
                    chrono::DateTime::parse_from_rfc2822(v)
                        .ok()
                        .map(|d| d.timestamp())
                })
        })
        .unwrap_or_else(|| now() + 60);
    let mut limits = LIMITS.lock().unwrap();
    limits.retain(|_, end| *end > now());
    let end = limits.entry(origin.to_owned()).or_default();
    *end = (*end).max(until);
}

async fn stored(s: &Source) -> Result<Option<Session>, String> {
    let id = vault_id(s)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lock = ATTEMPT.lock().unwrap();
        match entry(&id)?.get_secret() {
            Ok(bytes) => serde_json::from_slice(&Zeroizing::new(bytes))
                .map(Some)
                .map_err(|_| VAULT_ERROR.into()),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(VAULT_ERROR.into()),
        }
    })
    .await
    .map_err(|_| VAULT_ERROR)?
}

fn scoped_request(
    s: &Source,
    url: Url,
    session: Option<&Session>,
) -> Result<reqwest::RequestBuilder, String> {
    if url.origin().ascii_serialization() != s.origin {
        return Err("Account request origin mismatch".into());
    }
    let mut request = custom::client_for(&url)?.get(url);
    if let Some(secret) = session {
        if secret.expires.is_some_and(|t| t <= now()) {
            return Err("Source session has expired".into());
        }
        request = request.header(header::COOKIE, cookie_header(config(s)?, &secret.value)?);
    }
    Ok(request)
}

async fn send(s: &Source, request: reqwest::RequestBuilder) -> Result<Response, String> {
    if limited(&s.origin) {
        return Err("Source rate limit is active".into());
    }
    let response = request
        .send()
        .await
        .map_err(|_| "Could not reach the source")?;
    if response.status().as_u16() == 429 {
        note_limit(&s.origin, &response);
    }
    Ok(response)
}

/// Only declared API endpoints call this. Linked images and media use the anonymous client.
pub(super) async fn fetch_api(s: &Source, url: Url, limit: usize) -> Result<Vec<u8>, String> {
    let session = stored(s).await?;
    let response = send(s, scoped_request(s, url, session.as_ref())?).await?;
    if !response.status().is_success() {
        return Err(match response.status().as_u16() {
            401 => "Sign in to this MIDI source in Settings.".into(),
            403 => "The MIDI source denied access to this item.".into(),
            429 => "The MIDI source has rate-limited requests.".into(),
            _ => format!("Source returned HTTP {}", response.status()),
        });
    }
    read_limited(response, limit).await
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "camelCase")]
enum AccountState {
    SignedOut,
    Active,
    Unverified,
    Expired,
    Restricted,
    Banned,
    RateLimited,
    Unavailable,
}

#[derive(Serialize)]
pub struct Account {
    state: AccountState,
    saved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    username: Option<String>,
}
impl Account {
    fn new(state: AccountState, saved: bool) -> Self {
        Self {
            state,
            saved,
            username: None,
        }
    }
}

async fn inspect(s: &Source, session: &Session, saved: bool) -> Result<Account, String> {
    if session.expires.is_some_and(|t| t <= now()) {
        return Ok(Account::new(AccountState::Expired, saved));
    }
    if limited(&s.origin) {
        return Ok(Account::new(AccountState::RateLimited, saved));
    }
    let url = locked_url(
        &s.origin,
        &config(s)?.status,
        std::slice::from_ref(&s.origin),
    )?;
    let request = scoped_request(s, url, Some(session))?;
    let Ok(response) = send(s, request).await else {
        return Ok(Account::new(
            if limited(&s.origin) {
                AccountState::RateLimited
            } else {
                AccountState::Unavailable
            },
            saved,
        ));
    };
    let state = match response.status().as_u16() {
        200 => {
            #[derive(Deserialize)]
            struct Profile {
                username: String,
                status: AccountState,
            }
            let bytes = read_limited(response, 16 * 1024).await?;
            let profile: Profile =
                serde_json::from_slice(&bytes).map_err(|_| "Invalid source account status")?;
            if !profile.username.trim().is_empty()
                && profile.username.len() <= 160
                && !profile.username.chars().any(char::is_control)
                && matches!(
                    profile.status,
                    AccountState::Active
                        | AccountState::Unverified
                        | AccountState::Banned
                        | AccountState::Restricted
                )
            {
                return Ok(Account {
                    state: profile.status,
                    username: Some(profile.username),
                    saved,
                });
            }
            AccountState::Unavailable
        }
        401 => AccountState::Expired,
        403 => AccountState::Restricted,
        429 => AccountState::RateLimited,
        _ => AccountState::Unavailable,
    };
    Ok(Account::new(state, saved))
}

async fn installed(
    settings: &amp_core::settings::SettingsStore,
    id: &str,
) -> Result<Source, String> {
    let s = source(settings, id)?;
    config(&s)?;
    if !s.current_manifest(false).await?.use_credentials {
        return Err("This app cannot use the sign-in contract published by this source.".into());
    }
    Ok(s)
}

#[tauri::command]
pub async fn discovery_account(
    state: tauri::State<'_, crate::AppState>,
    source_id: String,
) -> Result<Account, String> {
    let s = source(&state.settings, &source_id)?;
    let Some(session) = stored(&s).await? else {
        return Ok(Account::new(AccountState::SignedOut, false));
    };
    let mut account = if s
        .current_manifest(false)
        .await
        .is_ok_and(|m| m.use_credentials)
    {
        inspect(&s, &session, true)
            .await
            .unwrap_or_else(|_| Account::new(AccountState::Unavailable, true))
    } else {
        Account::new(AccountState::Unavailable, true)
    };
    if account.username.is_none() {
        account.username.clone_from(&session.username);
    }
    Ok(account)
}

fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Secure randomness unavailable")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

struct Login {
    nonce: String,
}
impl Login {
    fn begin(
        id: &str,
        callback: Option<oneshot::Sender<Result<String, String>>>,
    ) -> Result<Self, String> {
        let nonce = random_token()?;
        *ATTEMPT.lock().unwrap() = Some(Attempt {
            source_id: id.to_owned(),
            state: nonce.clone(),
            callback,
        });
        Ok(Self { nonce })
    }
    fn check(&self) -> Result<(), String> {
        if ATTEMPT
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|p| p.state == self.nonce)
        {
            Ok(())
        } else {
            Err(CANCELLED.to_owned())
        }
    }
}
impl Drop for Login {
    fn drop(&mut self) {
        let mut pending = ATTEMPT.lock().unwrap();
        if pending.as_ref().is_some_and(|p| p.state == self.nonce) {
            *pending = None;
        }
    }
}

async fn save(s: &Source, mut session: Session, login: &Login) -> Result<Account, String> {
    let mut status = inspect(s, &session, false).await?;
    if !matches!(
        status.state,
        AccountState::Active | AccountState::Unverified
    ) {
        return Ok(status);
    }
    session.username.clone_from(&status.username);
    let id = vault_id(s)?;
    let nonce = login.nonce.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let attempt = ATTEMPT.lock().unwrap();
        if !attempt.as_ref().is_some_and(|p| p.state == nonce) {
            return Err(CANCELLED.to_owned());
        }
        let bytes = Zeroizing::new(serde_json::to_vec(&session).map_err(|_| VAULT_ERROR)?);
        entry(&id)?
            .set_secret(&bytes)
            .map_err(|_| VAULT_ERROR.to_owned())
    })
    .await
    .map_err(|_| VAULT_ERROR)??;
    status.saved = true;
    Ok(status)
}

#[tauri::command]
pub async fn discovery_save_cookie(
    state: tauri::State<'_, crate::AppState>,
    source_id: String,
    cookie: String,
) -> Result<Account, String> {
    let cookie = Zeroizing::new(cookie);
    let login = Login::begin(&source_id, None)?;
    let s = installed(&state.settings, &source_id).await?;
    let auth = config(&s)?;
    login.check()?;
    save(&s, pasted_session(auth, &cookie)?, &login).await
}

fn exchange_cookie(auth: &AuthConfig, headers: &header::HeaderMap) -> Result<Session, String> {
    let mut session = None;
    for value in headers.get_all(header::SET_COOKIE) {
        let Some(cookie) = value
            .to_str()
            .ok()
            .and_then(|v| cookie::Cookie::parse(v).ok())
        else {
            continue;
        };
        if cookie.name() != auth.cookie_name {
            continue;
        }
        if session.is_some()
            || cookie.secure() != Some(true)
            || cookie.http_only() != Some(true)
            || cookie.domain().is_some()
            || cookie.path() != Some("/")
            || !valid_value(cookie.value())
        {
            return Err("Invalid source session cookie".into());
        }
        let expires = cookie
            .max_age()
            .map(|age| now().saturating_add(age.whole_seconds()))
            .or_else(|| cookie.expires_datetime().map(|date| date.unix_timestamp()));
        session = Some(Session {
            value: cookie.value().to_owned(),
            expires,
            username: None,
        });
    }
    session.ok_or_else(|| "The source did not issue an app session cookie".into())
}

#[tauri::command]
pub async fn discovery_browser_sign_in(
    state: tauri::State<'_, crate::AppState>,
    source_id: String,
) -> Result<Account, String> {
    let (sender, receiver) = oneshot::channel();
    let login = Login::begin(&source_id, Some(sender))?;
    let s = installed(&state.settings, &source_id).await?;
    let auth = config(&s)?;
    if limited(&s.origin) {
        return Ok(Account::new(AccountState::RateLimited, false));
    }
    let urls = std::slice::from_ref(&s.origin);
    let mut url = locked_url(
        &s.origin,
        auth.authorize
            .as_deref()
            .ok_or("Browser sign-in unavailable")?,
        urls,
    )?;
    let exchange = locked_url(
        &s.origin,
        auth.exchange
            .as_deref()
            .ok_or("Browser sign-in unavailable")?,
        urls,
    )?;
    let verifier = Zeroizing::new(random_token()?);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    url.query_pairs_mut().extend_pairs([
        ("response_type", "code"),
        ("client_id", CLIENT_ID),
        ("redirect_uri", RETURN_URI),
        ("state", &login.nonce),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ]);
    login.check()?;
    crate::open_url(url.to_string())?;
    let code = tokio::time::timeout(Duration::from_secs(300), receiver)
        .await
        .map_err(|_| CANCELLED)?
        .map_err(|_| CANCELLED)??;
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("grant_type", "authorization_code"),
            ("client_id", CLIENT_ID),
            ("redirect_uri", RETURN_URI),
            ("code", code.as_str()),
            ("code_verifier", verifier.as_str()),
        ])
        .finish();
    let request = custom::client_for(&exchange)?
        .post(exchange)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body);
    login.check()?;
    let response = send(&s, request).await?;
    if !response.status().is_success() {
        let status = match response.status().as_u16() {
            401 => AccountState::Expired,
            403 => AccountState::Restricted,
            429 => AccountState::RateLimited,
            _ => return Err("The source declined the sign-in exchange".into()),
        };
        return Ok(Account::new(status, false));
    }
    login.check()?;
    save(&s, exchange_cookie(auth, response.headers())?, &login).await
}

pub(crate) fn receive_callback(raw: &str) {
    if raw.len() > 8192 {
        return;
    }
    let Ok(url) = Url::parse(raw) else {
        return;
    };
    if url.scheme() != "automidiplayer"
        || url.host_str() != Some("source-auth")
        || url.path() != "/callback"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return;
    }
    let mut fields = HashMap::new();
    for (key, value) in url.query_pairs() {
        if fields.insert(key, value).is_some() {
            return;
        }
    }
    let mut guard = ATTEMPT.lock().unwrap();
    let Some(pending) = guard.as_mut() else {
        return;
    };
    if fields.get("state").map(|s| s.as_ref()) != Some(pending.state.as_str()) {
        return;
    }
    let result = match (fields.get("code"), fields.get("error")) {
        (Some(code), None) if !code.is_empty() && code.len() <= 2048 => Ok(code.to_string()),
        (None, Some(_)) => Err(CANCELLED.to_owned()),
        _ => return,
    };
    if let Some(tx) = pending.callback.take() {
        let _ = tx.send(result);
    }
}

#[tauri::command]
pub async fn discovery_cancel_sign_in(source_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || cancel(&mut ATTEMPT.lock().unwrap(), &source_id))
        .await
        .map_err(|_| CANCELLED.to_owned())
}
fn cancel(pending: &mut Option<Attempt>, id: &str) {
    if pending.as_ref().is_some_and(|p| p.source_id == id) {
        *pending = None;
    }
}

fn forget(pending: &mut Option<Attempt>, s: &Source) -> Result<(), String> {
    cancel(pending, &s.id);
    erase(&vault_id(s)?)
}

#[tauri::command]
pub async fn discovery_forget_account(
    state: tauri::State<'_, crate::AppState>,
    source_id: String,
) -> Result<(), String> {
    let s = super::installed_or_directory_source(&state.settings, &source_id)?;
    tauri::async_runtime::spawn_blocking(move || forget(&mut ATTEMPT.lock().unwrap(), &s))
        .await
        .map_err(|_| VAULT_ERROR)?
}

/// Hold the same lock as login commits until the source list is persisted. A late callback
/// cannot recreate a session while its source is being removed or disabled.
pub(crate) fn change_sources(
    settings: &amp_core::settings::SettingsStore,
    new_sources: &serde_json::Value,
    persist: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut pending = ATTEMPT.lock().unwrap();
    let old = settings.get()?;
    for item in old["midiSources"].as_array().into_iter().flatten() {
        let Some(id) = item["id"].as_str() else {
            continue;
        };
        let Ok(s) = super::installed_or_directory_source_from(super::sources(), &old, id) else {
            continue;
        };
        if s.auth.is_none() {
            continue;
        }
        let next = new_sources
            .as_array()
            .into_iter()
            .flatten()
            .find(|i| i["id"] == id);
        match next {
            None => forget(&mut pending, &s)?,
            Some(n) if n["custom"] != item["custom"] => forget(&mut pending, &s)?,
            Some(n) if n["enabled"] != true => cancel(&mut pending, id),
            _ => {}
        }
    }
    persist()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn source_fixture() -> Source {
        serde_json::from_value(json!({
            "id":"protected", "name":"Test source", "origin":"https://catalog.example",
            "protocolVersion":1, "endpoints":{"browse":"/browse"}, "mediaOrigins":[],
            "auth":{"cookieName":"__Host-amp_session","status":"/account","authorize":"/authorize","exchange":"/exchange"}
        })).unwrap()
    }

    #[test]
    fn source_account_manifest_pins_https_origin_and_complete_browser_flow() {
        let mut s = source_fixture();
        assert!(config(&s).is_ok());
        let origin = s.origin.clone();
        let auth = s.auth.as_mut().unwrap();
        auth.exchange = None;
        assert!(auth.validate(&origin).is_err());
        auth.authorize = None;
        assert!(auth.validate(&origin).is_ok(), "cookie-only sources");
        auth.status = "https://another.example/account".into();
        assert!(auth.validate(&origin).is_err());
        auth.status = "/account".into();
        assert!(auth.validate("http://catalog.example").is_err());
        auth.cookie_name = "session".into();
        assert!(auth.validate(&origin).is_err());
    }

    #[test]
    fn only_a_single_named_cookie_reaches_its_own_origin() {
        let s = source_fixture();
        let auth = config(&s).unwrap();
        let session = pasted_session(auth, "__Host-amp_session=fixture==").unwrap();
        for input in [
            "other=fixture",
            "__Host-amp_session=x; second=y",
            "__Host-amp_session=",
            "__Host-amp_session=x\ny",
        ] {
            assert!(pasted_session(auth, input).is_err());
        }
        let url = Url::parse("https://catalog.example/browse").unwrap();
        let request = scoped_request(&s, url.clone(), Some(&session))
            .unwrap()
            .build()
            .unwrap();
        assert!(request.headers()[header::COOKIE].is_sensitive());
        assert!(request.headers()[header::COOKIE] == "__Host-amp_session=fixture==");
        let anonymous = scoped_request(&s, url.clone(), None)
            .unwrap()
            .build()
            .unwrap();
        assert!(anonymous.headers().get(header::COOKIE).is_none());
        assert!(scoped_request(
            &s,
            Url::parse("https://media.example/song").unwrap(),
            Some(&session)
        )
        .is_err());
        let expired = Session {
            value: "test".into(),
            expires: Some(now() - 1),
            username: None,
        };
        assert!(scoped_request(&s, url, Some(&expired)).is_err());
    }

    #[test]
    fn exchange_accepts_one_secure_host_only_cookie_and_honors_expiry() {
        let s = source_fixture();
        let auth = config(&s).unwrap();
        let mut headers = header::HeaderMap::new();
        let good = "__Host-amp_session=test; Path=/; Secure; HttpOnly; Max-Age=60";
        headers.append(header::SET_COOKIE, good.parse().unwrap());
        headers.append(header::SET_COOKIE, "website_cookie=unused".parse().unwrap());
        let result = exchange_cookie(auth, &headers).unwrap();
        assert!(result.value == "test" && result.expires.unwrap() >= now() + 58);
        headers.append(header::SET_COOKIE, good.parse().unwrap());
        assert!(exchange_cookie(auth, &headers).is_err());
        for attrs in [
            "Path=/; Secure",
            "Path=/; HttpOnly",
            "Path=/private; Secure; HttpOnly",
            "Domain=catalog.example; Path=/; Secure; HttpOnly",
        ] {
            headers.clear();
            headers.append(
                header::SET_COOKIE,
                format!("__Host-amp_session=test; {attrs}").parse().unwrap(),
            );
            assert!(exchange_cookie(auth, &headers).is_err());
        }
    }

    #[test]
    fn browser_callback_is_bound_to_one_pending_attempt_and_source() {
        let (tx, mut rx) = oneshot::channel();
        let login = Login::begin("test", Some(tx)).unwrap();
        receive_callback(&format!("{RETURN_URI}?state=other&code=ignored"));
        receive_callback(&format!("{RETURN_URI}?state={}&code=a&code=b", login.nonce));
        assert!(matches!(
            rx.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        receive_callback(&format!("{RETURN_URI}?state={}&code=accepted", login.nonce));
        receive_callback(&format!("{RETURN_URI}?state={}&code=unused", login.nonce));
        assert_eq!(rx.try_recv().unwrap().unwrap(), "accepted");
        cancel(&mut ATTEMPT.lock().unwrap(), "other");
        assert!(login.check().is_ok());
        cancel(&mut ATTEMPT.lock().unwrap(), "test");
        assert!(login.check().is_err());
    }

    #[test]
    fn rate_limit_covers_requests_for_the_source_until_retry_after() {
        let mut s = source_fixture();
        s.origin = "https://limited.example".into();
        let response = tauri::http::Response::builder()
            .status(429)
            .header(header::RETRY_AFTER, "120")
            .body(Vec::<u8>::new())
            .unwrap();
        note_limit(&s.origin, &Response::from(response));
        assert!(limited(&s.origin));
        assert!(!limited("https://another.example"));
        let session = Session {
            value: "test".into(),
            expires: None,
            username: None,
        };
        let status = tauri::async_runtime::block_on(inspect(&s, &session, true)).unwrap();
        assert!(status.saved && status.state == AccountState::RateLimited);
        LIMITS.lock().unwrap().remove(&s.origin);
    }

    #[test]
    #[ignore = "requires an unlocked operating-system credential store"]
    fn temporary_vault_entry_round_trips() {
        let temp = tempfile::tempdir().unwrap();
        let db = amp_core::LibraryDatabase::new(Some(temp.path().join("library.db"))).unwrap();
        let settings = amp_core::settings::SettingsStore::open(
            temp.path().join("settings.json"),
            &db,
            &[],
            &HashMap::new(),
        )
        .unwrap();
        let custom = json!({
            "manifestUrl": format!("https://catalog.example/{}/manifest.json", random_token().unwrap()),
            "manifest": {"protocolVersion":1, "id":"fixture", "name":"Fixture", "endpoints":{"browse":"/browse"},
                "auth":{"cookieName":"__Host-amp_session","status":"/account"}}
        });
        let s = serde_json::from_value::<custom::CustomSource>(custom.clone())
            .unwrap()
            .descriptor()
            .unwrap();
        let mut sources = json!([{"id":s.id,"enabled":true,"custom":custom}]);
        settings.update(&json!({"midiSources":sources})).unwrap();
        let vault = entry(&vault_id(&s).unwrap()).unwrap();
        let fixture =
            pasted_session(config(&s).unwrap(), "__Host-amp_session=fixture-only").unwrap();
        vault
            .set_secret(&serde_json::to_vec(&fixture).unwrap())
            .unwrap();
        sources[0]["enabled"] = json!(false);
        change_sources(&settings, &sources, || {
            settings.update(&json!({"midiSources":sources}))
        })
        .unwrap();
        let saved = tauri::async_runtime::block_on(stored(&s)).unwrap();
        change_sources(&settings, &json!([]), || {
            settings.update(&json!({"midiSources":[]}))
        })
        .unwrap();
        assert!(saved.is_some_and(|session| session.value == "fixture-only"));
        assert!(matches!(vault.get_secret(), Err(keyring::Error::NoEntry)));
        assert!(!std::fs::read_to_string(temp.path().join("settings.json"))
            .unwrap()
            .contains("fixture-only"));
    }
}
