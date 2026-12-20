use super::*;

fn session() -> (Picker, oneshot::Receiver<Selection>) {
    let picker = Picker::default();
    let (result, rx) = oneshot::channel();
    *picker.session.lock().unwrap() = Some(Session {
        active_display: None,
        #[cfg(any(windows, target_os = "linux"))]
        live: None,
        ready: mpsc::channel(2).0,
        frames: HashMap::from([
            ("eyedropper-2-0".into(), Some(vec![1])),
            ("eyedropper-2-1".into(), Some(vec![2])),
        ]),
        result,
    });
    (picker, rx)
}

#[test]
fn a_shared_edge_has_one_owner_even_when_the_left_display_uses_negative_coordinates() {
    for x in [-1920.0, -0.5, 0.0, 1.0, 2559.99] {
        let left = relative_pointer(x + 1920.0, 80.0, 1920, 1080);
        let right = relative_pointer(x, 80.0, 2560, 1440);
        assert_eq!(left.is_some(), x < 0.0);
        assert_eq!(right.is_some(), x >= 0.0);
    }
    assert_eq!(relative_pointer(1280., 720., 2560, 1440), Some([0.5, 0.5]));
    assert!(relative_pointer(100., 1080., 1920, 1080).is_none());
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn live_pixels_are_scoped_to_their_display_in_physical_coordinates() {
    assert_eq!(desktop_coordinate(-1920, 1920, 0).unwrap(), -1920);
    assert_eq!(desktop_coordinate(-1920, 1920, 1919).unwrap(), -1);
    assert_eq!(desktop_coordinate(1440, 2160, 160).unwrap(), 1600);
    assert!(desktop_coordinate(0, 1920, 1920).is_err());
    assert!(desktop_coordinate(i32::MAX, 4, 1).is_err());
}

#[test]
fn system_sampler_normalizes_srgb_and_distinguishes_cancellation_from_failure() {
    assert_eq!(
        system_result(Some([0.0, 0.5, 1.0])).unwrap(),
        PickResult::Color(Some("#0080FF".into()))
    );
    assert_eq!(system_result(None).unwrap(), PickResult::Color(None));
    assert!(system_result(Some([0.0, f64::NAN, 1.0])).is_err());
}

#[test]
fn each_overlay_can_only_read_its_own_frame_once() {
    let (picker, _) = session();
    assert!(picker.take_frame("main").is_none());
    assert!(picker.take_frame("eyedropper-1-0").is_none());
    assert_eq!(picker.take_frame("eyedropper-2-1"), Some(vec![2]));
    assert!(picker.take_frame("eyedropper-2-1").is_none());
    assert_eq!(picker.take_frame("eyedropper-2-0"), Some(vec![1]));
}

#[test]
fn first_pick_wins_and_drops_other_frames_even_after_stale_window_events() {
    let (picker, mut rx) = session();
    picker.finish("eyedropper-1-0", Ok(None));
    picker.finish("eyedropper-2-1", Ok(Some("#123456".into())));
    picker.finish("eyedropper-2-0", Ok(None));
    assert_eq!(rx.try_recv().unwrap().unwrap().as_deref(), Some("#123456"));
    assert!(picker.take_frame("eyedropper-2-0").is_none());
}

#[test]
fn closing_the_main_window_or_an_overlay_cancels_the_whole_session() {
    for label in ["main", "eyedropper-2-0"] {
        let (picker, mut rx) = session();
        picker.finish(label, Ok(None));
        assert_eq!(rx.try_recv().unwrap(), Ok(None));
        assert!(picker.take_frame("eyedropper-2-1").is_none());
    }
}

#[test]
fn app_toast_fallback_is_distinct_from_escape_or_a_selected_color() {
    let fallback = PickResult::AppToast { in_app_toast: true };
    assert_eq!(
        serde_json::to_value(fallback).unwrap(),
        serde_json::json!({ "inAppToast": true })
    );
    assert_eq!(
        serde_json::to_value(PickResult::Color(None)).unwrap(),
        serde_json::Value::Null
    );
    assert_eq!(
        serde_json::to_value(PickResult::Color(Some("#123456".into()))).unwrap(),
        "#123456"
    );
}

#[test]
fn cancelling_during_display_setup_releases_the_preflight_waiter() {
    let (picker, mut result) = session();
    let (ready, mut displays) = mpsc::channel(2);
    picker.session.lock().unwrap().as_mut().unwrap().ready = ready;
    picker.finish("main", Ok(None));
    assert_eq!(result.try_recv().unwrap(), Ok(None));
    assert!(matches!(
        displays.try_recv(),
        Err(mpsc::error::TryRecvError::Disconnected)
    ));
}
