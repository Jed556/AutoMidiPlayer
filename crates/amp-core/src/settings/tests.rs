use super::*;

#[test]
fn scroll_snapshots_replace_evicted_entries_without_losing_other_preferences() {
    let mut current = json!({ "ui": { "scrollPositions": { "old": {"x": 1, "y": 20} }, "locale": "en-US", "studio": {"zoomX": 80} } });
    merge(&mut current, &json!({ "ui": { "scrollPositions": { "new": {"x": 2, "y": 30} }, "studio": {"zoomY": 16} } }));
    assert!(current["ui"]["scrollPositions"].get("old").is_none());
    assert_eq!(current["ui"]["scrollPositions"]["new"]["y"], 30);
    assert_eq!(current["ui"]["locale"], "en-US");
    assert_eq!(current["ui"]["studio"], json!({"zoomX": 80, "zoomY": 16}));
}
