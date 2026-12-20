use folia_ui_rune::dialogs::*;

#[test]
fn lyric_match_kind_chain() {
    assert_eq!(lyric_match_kind(false, true, true, true, false, false), LyricMatchKind::None);
    assert_eq!(lyric_match_kind(true, false, true, true, false, false), LyricMatchKind::None);
    assert_eq!(lyric_match_kind(true, true, true, true, false, false), LyricMatchKind::Local);
    // a local song no longer in the library shows no window
    assert_eq!(lyric_match_kind(true, true, true, false, false, false), LyricMatchKind::None);
    assert_eq!(lyric_match_kind(true, true, false, false, true, false), LyricMatchKind::Navidrome);
    assert_eq!(lyric_match_kind(true, true, false, false, false, false), LyricMatchKind::Online);
    // a stage song is none of them
    assert_eq!(lyric_match_kind(true, true, false, false, false, true), LyricMatchKind::None);
}

#[test]
fn sign_out_description() {
    assert_eq!(sign_out_confirm_description(Some("Me"), true, "removes"), Some("Me\nremoves".to_owned()));
    assert_eq!(sign_out_confirm_description(Some("Me"), false, "removes"), Some("Me".to_owned()));
    assert_eq!(sign_out_confirm_description(None, true, "removes"), Some("removes".to_owned()));
    assert_eq!(sign_out_confirm_description(None, false, "removes"), None);
}

#[test]
fn ring_path_matches_upstream_computation() {
    // ringPath(48, 15, 1) by hand: r=14, a=1, b=47, m=24
    assert_eq!(
        ring_path(48.0, 15.0, 1.0),
        "M24 1H33A14 14 0 0 1 47 15V33A14 14 0 0 1 33 47H15A14 14 0 0 1 1 33V15A14 14 0 0 1 15 1Z"
    );
    // RING_PATH: box 48 (40+2*4), radius 15 (11+4), inset 1
    assert_eq!(status_toast_ring_path(), ring_path(48.0, 15.0, 1.0));
}

#[test]
fn toast_clock_pause_resume_banks_time() {
    let mut clock = ToastClock::new(4000.0);
    clock.resume(1000.0);
    assert!(clock.is_running());
    assert_eq!(clock.remaining(2000.0), Some(3000.0));
    // resting at 2500: 4000 - 1500 elapsed = 2500 left
    clock.pause(2500.0);
    assert!(!clock.is_running());
    assert_eq!(clock.remaining(5000.0), None);
    // resumed later, the time left is what was banked
    clock.resume(10000.0);
    assert_eq!(clock.remaining(11000.0), Some(1500.0));
    // pausing a paused clock does nothing; resuming a running one does not restart it
    clock.pause(11000.0);
    clock.pause(12000.0);
    clock.resume(13000.0);
    assert_eq!(clock.remaining(13000.0), Some(1500.0));
}

#[test]
fn toast_clock_spent_stays_spent() {
    let mut clock = ToastClock::new(1000.0);
    clock.resume(0.0);
    clock.pause(1500.0);
    clock.resume(2000.0);
    assert!(!clock.is_running());
    assert_eq!(clock.remaining(3000.0), None);
}
