use super::*;
#[test]
fn authorization_denial_is_distinct_from_unavailable_portal() {
    assert_eq!(portal_failure(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)).0.state, ServiceState::PermissionRequired);
    assert_eq!(portal_failure(ashpd::Error::Portal(ashpd::PortalError::NotAllowed("Denied".into()))).0.state, ServiceState::PermissionRequired);
    assert_eq!(portal_failure(ashpd::Error::RequiresVersion(2, 1)).0.state, ServiceState::Unavailable);
}
