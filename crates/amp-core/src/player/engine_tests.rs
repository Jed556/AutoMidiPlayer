use super::{schedule_step_for, WaitPlan, WaitProfile};

#[test]
fn queued_midi_commands_do_not_reserve_space_for_a_whole_song_or_mapping() {
    let bytes = size_of::<super::Command>();
    assert!(bytes < size_of::<super::ParsedMidi>(), "command grew to {bytes} bytes");
    assert!(bytes < size_of::<super::NoteKeyMapping>(), "command grew to {bytes} bytes");
}

#[test]
fn schedule_step_uses_coarse_waits_until_final_deadline_window() {
    for (boundary_us, expected_windows, expected_macos, expected_other) in [
        (0, WaitPlan::Precise(0), WaitPlan::Precise(0), WaitPlan::Precise(0)),
        (500, WaitPlan::Precise(500), WaitPlan::Precise(500), WaitPlan::Precise(500)),
        (1_000, WaitPlan::Precise(1_000), WaitPlan::Precise(1_000), WaitPlan::Precise(1_000)),
        (5_000, WaitPlan::Precise(5_000), WaitPlan::Precise(1_000), WaitPlan::Precise(5_000)),
        (10_000, WaitPlan::Precise(10_000), WaitPlan::Precise(1_000), WaitPlan::Precise(10_000)),
        (10_500, WaitPlan::Precise(10_000), WaitPlan::Precise(1_000), WaitPlan::Channel(1_000)),
        (15_000, WaitPlan::Precise(10_000), WaitPlan::Precise(1_000), WaitPlan::Channel(5_000)),
        (15_001, WaitPlan::Precise(10_000), WaitPlan::Sleep(1_000), WaitPlan::Channel(5_001)),
        (25_000, WaitPlan::Precise(10_000), WaitPlan::Sleep(1_000), WaitPlan::Channel(10_000)),
        (25_001, WaitPlan::Channel(10_000), WaitPlan::Sleep(1_000), WaitPlan::Channel(10_000)),
        (145_000, WaitPlan::Channel(10_000), WaitPlan::Sleep(1_000), WaitPlan::Channel(10_000)),
    ] {
        assert_eq!(schedule_step_for(boundary_us, WaitProfile::Windows), expected_windows);
        assert_eq!(schedule_step_for(boundary_us, WaitProfile::MacOs), expected_macos);
        assert_eq!(schedule_step_for(boundary_us, WaitProfile::Other), expected_other);
    }
}
