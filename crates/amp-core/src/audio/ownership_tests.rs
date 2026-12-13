use super::*;
#[test]
fn song_release_cannot_release_live_or_preview_voice() {
    let mut o = AudioOwnership::default();
    for source in 0..3 {
        o.on(source, 0, 60);
    }
    assert!(!o.off(0, 0, 60));
    assert!(!o.off(2, 0, 60));
    assert!(o.off(1, 0, 60));
    assert!(!o.off(1, 0, 60));
}
#[test]
fn pedals_combine_sources_without_cross_releasing_channels() {
    let mut o = AudioOwnership::default();
    assert_eq!(o.pedal(0, 0, 64, 127), 127);
    assert_eq!(o.pedal(1, 0, 64, 100), 127);
    assert_eq!(o.pedal(0, 0, 64, 0), 100);
    assert_eq!(o.pedal(1, 1, 64, 0), 0);
    assert_eq!(o.pedal(1, 0, 64, 0), 0);
}
