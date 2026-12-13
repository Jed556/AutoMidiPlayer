use super::*;

#[test]
fn concurrent_output_requests_share_one_permission_dialog() {
    let mut authorization = KeyboardAuthorization::default();
    let (epoch, cancel) = authorization.begin().unwrap();
    assert!(authorization.begin().is_none());
    assert!(!cancel.load(Ordering::Acquire));
    assert!(authorization.complete(epoch));
    assert!(!authorization.is_pending());
    // A duplicate completion cannot install another backend.
    assert!(!authorization.complete(epoch));
}

#[test]
fn stopped_authorization_cannot_replace_a_new_keyboard_session() {
    let mut authorization = KeyboardAuthorization::default();
    let (old_epoch, old_cancel) = authorization.begin().unwrap();
    authorization.cancel();
    assert!(old_cancel.load(Ordering::Acquire));
    let (new_epoch, new_cancel) = authorization.begin().unwrap();
    assert!(!authorization.complete(old_epoch));
    assert!(authorization.is_pending());
    assert!(!new_cancel.load(Ordering::Acquire));
    assert!(authorization.complete(new_epoch));
}
