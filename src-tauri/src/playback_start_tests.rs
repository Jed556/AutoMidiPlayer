use super::*;
use std::time::Duration;

#[test]
fn cancellation_wins_even_if_focus_has_already_left_amp() {
    assert!(wait_for_handoff(|| false, || true, Duration::ZERO).unwrap_err().contains("cancelled"));
}

#[test]
fn playback_can_start_only_after_the_focus_handoff() {
    assert!(wait_for_handoff(|| false, || false, Duration::from_secs(1)).is_ok());
    assert!(wait_for_handoff(|| true, || false, Duration::ZERO).unwrap_err().contains("Switch to the game"));
}
