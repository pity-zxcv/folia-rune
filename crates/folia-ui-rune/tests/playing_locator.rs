//! Replication of upstream `test/unit/playing-song-locator/resolveLocateStep.test.ts`
//! 1:1, plus kernel scenarios for playbackSourceOf / take-asked-queue /
//! navigation / toast visibility / chorus marker derived from the upstream
//! module contracts and `playingSongLocator.test.ts` scenarios.

use std::collections::HashSet;

use folia_ui_rune::playing_locator::*;

// --- resolveLocateStep.test.ts 1:1 ---

#[test]
fn answers_yes_when_song_among_cards_filter_or_not() {
    assert_eq!(resolve_locate_step(true, false, false, false, false), LocateStep::AnswerYes);
    assert_eq!(resolve_locate_step(true, true, true, true, false), LocateStep::AnswerYes);
}

#[test]
fn clears_filter_before_saying_no() {
    assert_eq!(resolve_locate_step(false, true, false, false, false), LocateStep::Unfilter);
    assert_eq!(resolve_locate_step(false, true, true, true, false), LocateStep::Unfilter);
}

#[test]
fn says_no_where_list_is_whole() {
    assert_eq!(resolve_locate_step(false, false, false, false, false), LocateStep::AnswerNo);
    assert_eq!(resolve_locate_step(false, false, true, false, false), LocateStep::AnswerNo);
}

#[test]
fn cannot_tell_where_list_not_whole() {
    assert_eq!(resolve_locate_step(false, false, false, true, false), LocateStep::AnswerUnread);
    assert_eq!(resolve_locate_step(false, false, false, false, true), LocateStep::AnswerUnread);
    assert_eq!(resolve_locate_step(false, false, true, false, true), LocateStep::AnswerUnread);
}

#[test]
fn waits_for_cards_still_to_come_when_request_waits() {
    assert_eq!(resolve_locate_step(false, false, true, true, false), LocateStep::Wait);
    assert_eq!(resolve_locate_step(false, false, true, true, true), LocateStep::Wait);
}

// --- playbackSourceOf scenarios from playingSongLocator.test.ts ---

fn source_keys() -> HashSet<&'static str> {
    ["online:ytm:a", "online:ytm:b", "online:ytm:c"].into_iter().collect()
}

#[test]
fn source_holds_while_every_song_is_of_the_collection() {
    let keys = source_keys();
    assert!(playback_source_holds(&keys, ["online:ytm:a", "online:ytm:b", "online:ytm:c"].into_iter(), Some("online:ytm:b"), true));
    // in another order, or with songs taken out
    assert!(playback_source_holds(&keys, ["online:ytm:c", "online:ytm:a"].into_iter(), Some("online:ytm:a"), true));
    assert!(playback_source_holds(&keys, [].into_iter(), Some("online:ytm:a"), true));
}

#[test]
fn source_drops_once_queue_took_in_elsewhere_or_nothing_plays() {
    let keys = source_keys();
    let other = "online:ytm:other";
    assert!(!playback_source_holds(&keys, ["online:ytm:a", other, "online:ytm:c"].into_iter(), Some("online:ytm:a"), true));
    assert!(!playback_source_holds(&keys, [other].into_iter(), Some(other), true));
    // the playing song counts too, where the queue does not list it
    assert!(!playback_source_holds(&keys, ["online:ytm:a", "online:ytm:b"].into_iter(), Some(other), true));
    assert!(!playback_source_holds(&keys, ["online:ytm:a", "online:ytm:b", "online:ytm:c"].into_iter(), None, true));
    assert!(!playback_source_holds(&keys, ["online:ytm:a"].into_iter(), Some("online:ytm:a"), false));
}

// --- take-asked-queue reducer ---

#[test]
fn asked_queue_adopted_only_once_playing_its_song_with_its_queue() {
    // still exactly the queue the player had when asked: pending
    assert_eq!(take_asked_queue_step(Some("a"), Some("x"), true, true, true), TakeAskedOutcome::Pending);
    // a song of it plays and the queue is all of it (but not the untouched old one): adopted
    assert_eq!(take_asked_queue_step(Some("a"), Some("x"), true, false, true), TakeAskedOutcome::Adopted);
    // playing a song of it, but the queue took in one from elsewhere: pending
    assert_eq!(take_asked_queue_step(Some("a"), Some("x"), true, false, false), TakeAskedOutcome::Pending);
    // another song than one of it begins: dropped (play refused or overtaken)
    assert_eq!(take_asked_queue_step(Some("z"), Some("x"), false, false, false), TakeAskedOutcome::Dropped);
    // not one of it but still the song that played when asked: keep waiting
    assert_eq!(take_asked_queue_step(Some("x"), Some("x"), false, false, false), TakeAskedOutcome::Pending);
    // nothing plays: no decision
    assert_eq!(take_asked_queue_step(None, Some("x"), false, false, false), TakeAskedOutcome::NoSong);
}

// --- navigation decision ---

#[test]
fn navigation_decision_matrix() {
    // no source or no navigator: the status line says so
    assert_eq!(locate_playing_song_navigation(false, true, "home", false, false), LocateNavigation::NoSource);
    assert_eq!(locate_playing_song_navigation(true, false, "home", false, false), LocateNavigation::NoSource);
    // the page is open already: showing home shows it (under player or wall)
    assert_eq!(locate_playing_song_navigation(true, true, "player", true, true), LocateNavigation::ShowOpenPage);
    assert_eq!(locate_playing_song_navigation(true, true, "lattice", true, true), LocateNavigation::ShowOpenPage);
    // home with another collection open: push
    assert_eq!(locate_playing_song_navigation(true, true, "home", false, true), LocateNavigation::PushCollection);
    // home with nothing open / player / lattice: navigate, replacing player or home
    assert_eq!(
        locate_playing_song_navigation(true, true, "player", false, false),
        LocateNavigation::NavigateToCollection { from_player: true }
    );
    assert_eq!(
        locate_playing_song_navigation(true, true, "home", false, false),
        LocateNavigation::NavigateToCollection { from_player: false }
    );
}

#[test]
fn answer_status_lines() {
    assert_eq!(locate_answer_status(false, true), LocateAnswerStatus::ListUnread);
    assert_eq!(locate_answer_status(false, false), LocateAnswerStatus::NotHere);
    assert_eq!(locate_answer_status(true, false), LocateAnswerStatus::None);
}

// --- toast visibility ---

#[test]
fn toast_shows_on_player_lattice_and_opt_in_home() {
    assert!(should_show_now_playing_toast("always", "player", false, false));
    assert!(should_show_now_playing_toast("always", "lattice", false, false));
    assert!(!should_show_now_playing_toast("always", "home", false, false));
    assert!(should_show_now_playing_toast("always", "home", true, false));
    // bravais home carries the card the way Lattice does
    assert!(should_show_now_playing_toast("always", "home", false, true));
    // mode never wins everywhere
    assert!(!should_show_now_playing_toast("never", "player", true, true));
    assert!(!should_show_now_playing_toast("never", "lattice", true, true));
}

// --- resolveNextUpTrack kernel ---

#[test]
fn next_up_index_short_circuits() {
    // no song / empty queue / stage / loop-one
    assert_eq!(resolve_next_up_index(3, false, false, false, false, 0, false, false, 1), None);
    assert_eq!(resolve_next_up_index(0, true, false, false, false, 0, false, false, 1), None);
    assert_eq!(resolve_next_up_index(3, true, true, false, false, 0, false, false, 1), None);
    assert_eq!(resolve_next_up_index(3, true, false, true, false, 0, false, false, 1), None);
    // fm tail unfetched
    assert_eq!(resolve_next_up_index(3, true, false, false, true, 2, true, false, -1), None);
    // fm not at tail previews fine
    assert_eq!(resolve_next_up_index(3, true, false, false, true, 1, false, false, 2), Some(2));
    // absent song without fallback
    assert_eq!(resolve_next_up_index(3, true, false, false, false, -1, false, false, 0), None);
    // absent song with fallback reaches the head
    assert_eq!(resolve_next_up_index(3, true, false, false, false, -1, false, true, 0), Some(0));
    // ordinary advance, and none when the index math says so
    assert_eq!(resolve_next_up_index(3, true, false, false, false, 0, false, false, 1), Some(1));
    assert_eq!(resolve_next_up_index(3, true, false, false, false, 2, false, false, -1), None);
}

// --- chorus marker ---

#[test]
fn chorus_marker_fraction_rules() {
    // lyric time runs offsetMs behind the audio: the audio position adds it back
    assert_eq!(chorus_marker_fraction(Some(60.0), 500.0, 180.0), Some((60.0 + 0.5) / 180.0));
    // no chorus, no duration
    assert_eq!(chorus_marker_fraction(None, 0.0, 180.0), None);
    assert_eq!(chorus_marker_fraction(Some(60.0), 0.0, 0.0), None);
    // too close to either end says nothing
    assert_eq!(chorus_marker_fraction(Some(0.5), 0.0, 180.0), None);
    assert_eq!(chorus_marker_fraction(Some(179.0), 0.0, 180.0), None);
    // non-finite inputs yield nothing
    assert_eq!(chorus_marker_fraction(Some(f64::NAN), 0.0, 180.0), None);
}
