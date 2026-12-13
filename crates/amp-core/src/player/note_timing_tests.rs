use super::*;
use std::time::Duration;

impl KeyReleases {
    fn begin_press(&mut self, key: Key, owner: usize, deadline: Option<Instant>, behavior: OverlapBehavior) -> KeyPressAction {
        self.begin_press_on_page(key, owner, deadline, behavior, None)
    }
}

#[test]
fn muting_cancels_taps_and_pending_attacks_without_releasing_other_owners() {
    let now = Instant::now();
    let stroke = KeyStroke::plain(Key::Unicode('a'));
    let mut releases = KeyReleases::default();
    releases.begin_stroke(stroke, 1, now, None, OverlapBehavior::Retrigger);
    releases.begin_stroke(stroke, 2, now, Some(now + Duration::from_secs(1)), OverlapBehavior::Retrigger);
    assert!(!releases.cancel_owner(Key::Unicode('a'), 2));
    // The older owner still needs the queued key-down after the retrigger's
    // key-up, even though the owner that requested the retrigger was muted.
    assert_eq!(releases.take_presses(now + default_repress_gap()), vec![(stroke, vec![])]);
    assert!(releases.note_off(Key::Unicode('a'), 1));
    assert!(releases.next_deadline().is_none());

    releases.begin_stroke(stroke, 3, now, None, OverlapBehavior::Retrigger);
    releases.begin_stroke(stroke, 4, now, Some(now + Duration::from_secs(1)), OverlapBehavior::Retrigger);
    assert!(!releases.cancel_owner(Key::Unicode('a'), 3));
    assert!(releases.cancel_owner(Key::Unicode('a'), 4));
    assert!(releases.take_presses(now + default_repress_gap()).is_empty());
    assert!(releases.take_due(now + Duration::from_secs(2)).is_empty());
    assert!(releases.next_deadline().is_none());
}

#[test]
fn a_muted_or_ignored_owner_cannot_release_a_newer_hold_on_the_same_key() {
    let mut releases = KeyReleases::default();
    releases.begin_press(Key::Unicode('a'), 1, None, OverlapBehavior::Hold);
    assert_eq!(releases.begin_press(Key::Unicode('a'), 2, None, OverlapBehavior::Hold), KeyPressAction::Ignore);
    assert!(!releases.cancel_owner(Key::Unicode('a'), 2));
    assert!(releases.cancel_owner(Key::Unicode('a'), 1));
    releases.begin_press(Key::Unicode('a'), 3, None, OverlapBehavior::Hold);
    assert!(!releases.note_off(Key::Unicode('a'), 1));
    assert!(!releases.cancel_owner(Key::Unicode('a'), 1));
    assert!(releases.note_off(Key::Unicode('a'), 3));
}

#[test]
fn configured_repress_gap_controls_output_and_preserves_the_original_hold() {
    let now = Instant::now();
    let stroke = KeyStroke::plain(Key::Unicode('a'));
    for (ms, expected) in [(0, 0), (1, 1), (65, 65), (1000, 1000), (2000, 1000)] {
        let mut releases = KeyReleases::default();
        releases.set_repress_gap_ms(ms);
        releases.begin_stroke(stroke, 1, now, None, OverlapBehavior::Retrigger);
        let (action, press_at) = releases.begin_stroke(stroke, 2, now, None, OverlapBehavior::Retrigger);
        assert_eq!(action, KeyPressAction::Retrigger);
        assert_eq!(press_at, now + Duration::from_millis(expected));
        if expected > 0 {
            assert!(releases.take_presses(press_at - Duration::from_micros(1)).is_empty());
        }
        assert_eq!(releases.take_presses(press_at), vec![(stroke, vec![2])]);
        assert!(!releases.note_off(Key::Unicode('a'), 2));
        assert!(releases.note_off(Key::Unicode('a'), 1));
        releases.clear();
        releases.begin_stroke(stroke, 3, now, None, OverlapBehavior::Retrigger);
        assert_eq!(releases.begin_stroke(stroke, 4, now, None, OverlapBehavior::Retrigger).1, press_at,
            "clearing playback state must preserve the configured gap");
    }
}

#[test]
fn seek_owners_keep_fifo_order_for_same_pitch_overlaps_and_separate_tracks() {
    let event = |time_us, track_index, channel, is_note_on| TimedNoteEvent {
        time_us, track_index, channel, note: 60, is_note_on,
        velocity: if is_note_on { 80 } else { 0 },
    };
    let events = [
        event(0, 0, 0, true), event(10, 0, 0, true),
        event(20, 1, 0, true), event(30, 0, 1, true),
        event(40, 0, 0, false), event(50, 0, 0, false),
        event(60, 1, 0, false), event(70, 0, 1, false),
    ];
    assert_eq!(pending_note_owners(&events, 0), Vec::<usize>::new());
    assert_eq!(pending_note_owners(&events, 4), vec![0, 1, 2, 3]);
    assert_eq!(pending_note_owners(&events, 5), vec![1, 2, 3]);
    assert_eq!(pending_note_owners(&events, 6), vec![2, 3]);
    assert!(pending_note_owners(&events, 8).is_empty());
}

#[test]
fn deferred_repress_keeps_chords_immediate_and_tap_duration_starts_at_key_down() {
    let mut releases = KeyReleases::default();
    let now = Instant::now();
    let stroke = KeyStroke::plain(Key::Unicode('a'));
    let tap = Duration::from_millis(35);
    releases.begin_stroke(stroke, 1, now, None, OverlapBehavior::Retrigger);
    let (action, press_at) = releases.begin_stroke(stroke, 2, now, Some(now + tap), OverlapBehavior::Retrigger);
    assert_eq!(action, KeyPressAction::Retrigger);
    assert!(!releases.note_off(Key::Unicode('a'), 1));
    let chord = KeyStroke::plain(Key::Unicode('b'));
    assert_eq!(releases.begin_stroke(chord, 3, now, None, OverlapBehavior::Retrigger),
        (KeyPressAction::Press, now));
    assert!(releases.take_due(press_at).is_empty());
    assert_eq!(releases.take_presses(press_at), vec![(stroke, vec![2])]);
    assert!(releases.take_due(now + tap).is_empty());
    assert_eq!(releases.next_deadline(), Some(press_at + tap));
    assert_eq!(releases.take_due(press_at + tap), vec![Key::Unicode('a')]);
    assert!(releases.note_off(Key::Unicode('b'), 3));
}

#[test]
fn simultaneous_overlaps_share_an_attack_without_extending_the_release_gap() {
    let mut releases = KeyReleases::default();
    let now = Instant::now();
    let stroke = KeyStroke::plain(Key::Unicode('a'));
    releases.begin_stroke(stroke, 1, now, None, OverlapBehavior::Retrigger);
    let (_, press_at) = releases.begin_stroke(stroke, 2, now, None, OverlapBehavior::Retrigger);
    let shifted = KeyStroke { shift: true, ..stroke };
    let later = now + Duration::from_millis(10);
    assert_eq!(releases.begin_stroke(shifted, 3, later, None, OverlapBehavior::Retrigger),
        (KeyPressAction::Deferred, press_at));
    assert_eq!(releases.next_deadline(), Some(press_at));
    assert_eq!(releases.take_presses(press_at), vec![(shifted, vec![2, 3])]);
    assert!(releases.take_presses(press_at).is_empty());
    assert!(!releases.note_off(Key::Unicode('a'), 1));
    assert!(!releases.note_off(Key::Unicode('a'), 3));
    assert!(releases.note_off(Key::Unicode('a'), 2));
}

#[test]
fn stopped_or_finished_owners_cancel_pending_attacks_and_hold_mode_still_ignores_overlaps() {
    let now = Instant::now();
    let stroke = KeyStroke::plain(Key::Unicode('a'));
    for cleanup in [0, 1, 2] {
        let mut releases = KeyReleases::default();
        releases.begin_stroke(stroke, 1, now, None, OverlapBehavior::Retrigger);
        releases.begin_stroke(stroke, 2, now, None, OverlapBehavior::Retrigger);
        match cleanup {
            0 => releases.clear(), // stop, pause, seek, panic, output or layout change
            1 => {
                assert!(!releases.note_off(Key::Unicode('a'), 1));
                assert!(releases.note_off(Key::Unicode('a'), 2));
            }
            _ => {
                releases.retime(Key::Unicode('a'), 1, now);
                releases.retime(Key::Unicode('a'), 2, now);
                assert_eq!(releases.take_due(now), vec![Key::Unicode('a')]);
            }
        }
        assert!(releases.next_deadline().is_none());
        assert!(releases.take_presses(now + default_repress_gap()).is_empty());
    }
    let mut releases = KeyReleases::default();
    releases.begin_stroke(stroke, 1, now, None, OverlapBehavior::Hold);
    assert_eq!(releases.begin_stroke(stroke, 2, now, None, OverlapBehavior::Hold).0, KeyPressAction::Ignore);
    assert!(releases.next_deadline().is_none());
    assert!(releases.take_presses(now + default_repress_gap()).is_empty());
    assert!(releases.note_off(Key::Unicode('a'), 1));
}

#[test]
fn late_worker_wakeup_preserves_a_repressed_taps_full_hold_time() {
    let mut releases = KeyReleases::default();
    let now = Instant::now();
    let stroke = KeyStroke::plain(Key::Unicode('a'));
    let tap = Duration::from_millis(20);
    releases.begin_stroke(stroke, 1, now, None, OverlapBehavior::Retrigger);
    releases.begin_stroke(stroke, 2, now, Some(now + tap), OverlapBehavior::Retrigger);
    assert!(!releases.note_off(Key::Unicode('a'), 1));
    let late = now + Duration::from_millis(100);
    assert_eq!(releases.take_presses(late), vec![(stroke, vec![2])]);
    assert!(releases.take_due(late).is_empty());
    assert_eq!(releases.next_deadline(), Some(late + tap));
    assert_eq!(releases.take_due(late + tap), vec![Key::Unicode('a')]);
}

#[test]
fn keep_held_ignores_overlaps_without_changing_owner_or_deadline() {
    let mut releases = KeyReleases::default();
    let key = Key::Unicode('a');
    let now = Instant::now();
    assert_eq!(releases.begin_press(key, 1, None, OverlapBehavior::Hold), KeyPressAction::Press);
    assert_eq!(releases.begin_press(key, 2, Some(now), OverlapBehavior::Hold), KeyPressAction::Ignore);
    assert!(releases.take_due(now).is_empty());
    assert!(!releases.note_off(key, 2));
    assert!(releases.note_off(key, 1));
    // An ignored note still sounding must not prevent the next real press.
    assert_eq!(releases.begin_press(key, 3, None, OverlapBehavior::Hold), KeyPressAction::Press);
    assert!(!releases.note_off(key, 2));
    assert!(releases.note_off(key, 3));
}

#[test]
fn retrigger_keeps_key_held_until_all_overlaps_end_in_any_order() {
    for order in [[1, 2, 3], [1, 3, 2], [2, 1, 3], [2, 3, 1], [3, 1, 2], [3, 2, 1]] {
        let mut releases = KeyReleases::default();
        assert_eq!(releases.begin_press(Key::Unicode('a'), 1, None, OverlapBehavior::Retrigger), KeyPressAction::Press);
        assert_eq!(releases.begin_press(Key::Unicode('a'), 2, None, OverlapBehavior::Retrigger), KeyPressAction::Retrigger);
        assert_eq!(releases.begin_press(Key::Unicode('a'), 3, None, OverlapBehavior::Retrigger), KeyPressAction::Retrigger);
        for (index, owner) in order.into_iter().enumerate() {
            assert_eq!(releases.note_off(Key::Unicode('a'), owner), index == 2, "release order {order:?}");
            assert!(!releases.note_off(Key::Unicode('a'), owner), "duplicate NoteOff must not release another owner");
        }
    }
}

#[test]
fn changing_overlap_behavior_applies_to_next_press_and_preserves_other_chord_keys() {
    let mut releases = KeyReleases::default();
    let now = Instant::now();
    releases.begin_press(Key::Unicode('a'), 1, Some(now), OverlapBehavior::Hold);
    releases.begin_press(Key::Unicode('b'), 2, None, OverlapBehavior::Hold);
    assert_eq!(releases.begin_press(Key::Unicode('a'), 3, None, OverlapBehavior::Retrigger), KeyPressAction::Retrigger);
    assert_eq!(releases.begin_press(Key::Unicode('a'), 4, None, OverlapBehavior::Hold), KeyPressAction::Ignore);
    assert!(releases.take_due(now).is_empty());
    assert!(releases.note_off(Key::Unicode('b'), 2));
    assert!(releases.note_off(Key::Unicode('a'), 3));
    releases.clear();
    assert_eq!(releases.begin_press(Key::Unicode('a'), 5, None, OverlapBehavior::Hold), KeyPressAction::Press);
}

#[test]
fn threshold_includes_boundary_and_uses_playback_speed() {
    assert!(is_tap(false, 0, Some(5_000_000), 1.0));
    assert!(is_tap(true, 100, Some(100_000), 1.0));
    assert!(is_tap(true, 100, Some(100_001), 1.0));
    assert!(is_tap(true, 100, Some(200_000), 2.0));
    assert!(is_tap(true, 0, Some(1), 1.0));
    assert!(!is_tap(true, 0, Some(500), 1.0));
    assert!(!is_tap(true, 100, None, 1.0));
    assert!(is_tap(true, 200, None, 1.0));
}

#[test]
fn threshold_rounds_to_nearest_millisecond_after_applying_speed() {
    assert!(is_tap(true, 460, Some(460_000), 1.0));
    assert!(is_tap(true, 460, Some(460_400), 1.0));
    assert!(is_tap(true, 460, Some(460_499), 1.0));
    assert!(!is_tap(true, 460, Some(460_500), 1.0));
    assert!(is_tap(true, 461, Some(460_500), 1.0));
    assert!(is_tap(true, 460, Some(920_998), 2.0));
    assert!(!is_tap(true, 460, Some(921_000), 2.0));
    assert!(is_tap(true, 460, Some(230_200), 0.5));
    assert!(!is_tap(true, 460, Some(230_250), 0.5));
}

#[test]
fn taps_ignore_note_off_and_expire_in_wall_clock_time() {
    let mut releases = KeyReleases::default();
    let key = Key::Unicode('a');
    let now = Instant::now();
    releases.press(key, 1, Some(now + Duration::from_millis(35)));
    assert!(!releases.note_off(key, 1));
    assert!(releases.take_due(now + Duration::from_millis(34)).is_empty());
    assert_eq!(releases.take_due(now + Duration::from_millis(35)), vec![key]);
    assert!(releases.next_deadline().is_none());
}

#[test]
fn expired_tap_and_stale_note_off_do_not_release_a_remaining_hold() {
    let mut releases = KeyReleases::default();
    let key = Key::Unicode('a');
    let now = Instant::now();
    assert!(!releases.press(key, 1, Some(now)));
    assert!(releases.press(key, 2, None));
    assert!(releases.take_due(now + Duration::from_secs(1)).is_empty());
    assert!(!releases.note_off(key, 1));
    assert!(releases.note_off(key, 2));
    releases.press(key, 3, Some(now));
    releases.clear();
    assert!(releases.take_due(now).is_empty());
}

#[test]
fn chord_keys_release_independently_and_zero_delay_is_immediate() {
    let mut releases = KeyReleases::default();
    let now = Instant::now();
    let tap = Key::Unicode('a');
    let hold = Key::Unicode('b');
    releases.press(tap, 1, Some(now));
    releases.press(hold, 2, None);
    assert_eq!(releases.take_due(now), vec![tap]);
    assert!(!releases.note_off(hold, 1));
    assert!(releases.note_off(hold, 2));
}

#[test]
fn live_threshold_changes_retime_each_overlapping_note_independently() {
    let mut releases = KeyReleases::default();
    let now = Instant::now();
    releases.press(Key::Unicode('q'), 1, None);
    releases.press(Key::Unicode('q'), 2, None);
    releases.retime(Key::Unicode('q'), 1, now);
    assert!(releases.take_due(now).is_empty());
    assert!(!releases.note_off(Key::Unicode('q'), 1));
    releases.retime(Key::Unicode('q'), 2, now);
    assert_eq!(releases.take_due(now), vec![Key::Unicode('q')]);
}

#[test]
fn overlapping_taps_release_only_after_the_last_deadline() {
    let mut releases = KeyReleases::default();
    let now = Instant::now();
    let early = now + Duration::from_millis(20);
    let late = now + Duration::from_millis(80);
    releases.begin_press(Key::Unicode('a'), 1, Some(late), OverlapBehavior::Retrigger);
    releases.begin_press(Key::Unicode('a'), 2, Some(early), OverlapBehavior::Retrigger);
    assert_eq!(releases.next_deadline(), Some(early));
    assert!(!releases.note_off(Key::Unicode('a'), 2));
    assert!(releases.take_due(early).is_empty());
    assert_eq!(releases.next_deadline(), Some(late));
    assert_eq!(releases.take_due(late), vec![Key::Unicode('a')]);
    assert!(releases.next_deadline().is_none());
}

#[test]
fn short_retrigger_tap_does_not_cut_off_an_older_hold() {
    let mut releases = KeyReleases::default();
    let now = Instant::now();
    releases.begin_press(Key::Unicode('a'), 1, None, OverlapBehavior::Retrigger);
    releases.begin_press(Key::Unicode('a'), 2, Some(now), OverlapBehavior::Retrigger);
    assert!(releases.take_due(now).is_empty());
    assert!(!releases.note_off(Key::Unicode('a'), 2));
    assert!(releases.note_off(Key::Unicode('a'), 1));
}

#[test]
fn durations_pair_overlapping_notes_by_track_channel_and_pitch() {
    let event = |time_us, track_index, channel, is_note_on, velocity| TimedNoteEvent {
        time_us, track_index, channel, note: 60, is_note_on, velocity,
    };
    let durations = note_durations(&[
        event(0, 0, 0, true, 80), event(10, 0, 0, true, 80),
        event(20, 1, 0, true, 80), event(30, 0, 1, true, 80),
        event(40, 0, 0, false, 0), event(60, 0, 0, true, 0),
        event(90, 1, 0, false, 0), event(100, 0, 1, false, 0),
    ]);
    assert_eq!(&durations[..4], &[Some(40), Some(50), Some(70), Some(70)]);
}
