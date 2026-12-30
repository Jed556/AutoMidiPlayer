use super::*;

#[test]
fn only_explicit_upstream_challenges_enable_device_verification() {
    assert!(hosted_challenge(
        StatusCode::BAD_GATEWAY,
        Some("cloudflare")
    ));
    assert!(!hosted_challenge(StatusCode::OK, Some("cloudflare")));
    assert!(!hosted_challenge(StatusCode::BAD_GATEWAY, None));
    let mut health = json!({"service":{"upstream":{"reachable":false,"httpStatus":403}}});
    assert!(!needs_verification(&health));
    health["service"]["upstream"]["verificationRequired"] = json!(true);
    assert!(needs_verification(&health));
    health["service"]["upstream"]["httpStatus"] = json!(503);
    assert!(!needs_verification(&health));
}

#[test]
fn device_page_and_details_use_the_hosted_item_format_and_pinned_links() {
    let mut row = json!({"id":431,"name":"A - Song.MID","views":12,"plays":0,
        "createdAt":"2018-07-13 20:10:09","image":"/img/covers/zelda.jpg","downloadUrl":"/uploads/431.mid"});
    let data = json!({"result":{"results":[row],"pageTotal":10}});
    let page = normalize_result(&data, 0, None).unwrap();
    assert_eq!(page["nextCursor"], "1");
    let item = &page["items"][0];
    assert_eq!(item["artwork"], "https://bitmidi.com/img/covers/zelda.jpg");
    assert_eq!(item["title"], "A - Song");
    assert_eq!(item["details"][1]["value"], "0");
    assert_eq!(item["details"][2]["value"], "2018-07-13");
    assert_eq!(item["canPreview"], true);
    assert_eq!(
        normalize_result(&data, 9, None).unwrap()["nextCursor"],
        Value::Null
    );
    let details = json!({"result":{"result":row}});
    assert_eq!(&normalize_result(&details, 0, Some("431")).unwrap(), item);
    assert!(normalize_result(&details, 0, Some("432")).is_err());
    row["image"] = json!("/img/covers/../other.jpg");
    row["downloadUrl"] = json!("/uploads/432.mid");
    let invalid = normalize(&row).unwrap();
    assert_eq!(invalid["canDownload"], false);
    assert!(invalid.get("artwork").is_none());
}

#[test]
fn parameters_cannot_select_other_pages_hosts_or_media() {
    assert_eq!(page_url("", 0).unwrap().as_str(), PROBE);
    let url = page_url("A&B + C", 9).unwrap();
    assert_eq!(
        url.as_str(),
        "https://bitmidi.com/api/midi/search?page=9&pageSize=25&q=A%26B+%2B+C"
    );
    assert_eq!(page_url("", 0).unwrap().path(), "/api/midi/all");
    assert!(page_url(&"🗒".repeat(101), 0).is_err());
    for raw in ["-1", "1&x=2", "01", "123456789"] {
        assert!(page_number(Some(raw)).is_err());
    }
    for raw in ["0", "01", "../1", "12345678901", "1?other"] {
        assert!(!valid_id(raw));
    }
}
