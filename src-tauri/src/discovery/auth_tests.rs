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
