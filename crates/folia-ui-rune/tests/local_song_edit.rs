use folia_ui_rune::local_song_edit::*;

#[test]
fn editable_id_only_for_local_playback_songs() {
    assert_eq!(editable_local_song_id(true, Some("id-1")).as_deref(), Some("id-1"));
    // marked local but no localRef: no id instead of throwing
    assert_eq!(editable_local_song_id(true, None), None);
    assert_eq!(editable_local_song_id(false, Some("id-1")), None);
}

#[test]
fn store_answer_counts_only_for_its_own_song() {
    assert!(can_restore_local_song(Some("a"), Some(true), "a"));
    assert!(!can_restore_local_song(Some("a"), Some(true), "b"));
    assert!(!can_restore_local_song(Some("a"), None, "a"));
    assert!(!can_restore_local_song(Some("a"), Some(false), "a"));
    assert!(!can_restore_local_song(None, Some(true), "a"));
}

#[test]
fn only_the_latest_check_writes() {
    let mut check = RestorableCheck::default();
    let first = check.begin(Some("a".to_owned()));
    let second = check.begin(Some("a".to_owned()));
    assert_ne!(first, second);
    // the superseded read completes first: writes nothing
    assert!(!check.complete(first, true));
    assert_eq!(check.can_restore, None);
    assert!(check.complete(second, true));
    assert!(check.can_restore("a"));
}

#[test]
fn another_song_drops_the_answer_at_once() {
    let mut check = RestorableCheck::default();
    let token = check.begin(Some("a".to_owned()));
    check.complete(token, true);
    assert!(check.can_restore("a"));
    check.begin(Some("b".to_owned()));
    assert!(!check.can_restore("a"));
    assert!(!check.can_restore("b"));
    assert_eq!(check.song_id.as_deref(), Some("b"));
    assert_eq!(check.can_restore, None);
}

#[test]
fn same_song_recheck_keeps_the_old_answer_while_reading() {
    let mut check = RestorableCheck::default();
    let token = check.begin(Some("a".to_owned()));
    check.complete(token, true);
    check.begin(Some("a".to_owned()));
    // same song: the answer is not dropped — upstream only resets on change
    assert!(check.can_restore("a"));
}

#[test]
fn restore_outcome_matrix() {
    assert_eq!(decide_restore_outcome(Ok(0)), (RestoreOutcome::Nothing, "localMusic.restoreToFileMetadataNothing"));
    assert_eq!(decide_restore_outcome(Ok(2)), (RestoreOutcome::Restored, "localMusic.restoreToFileMetadataDone"));
    assert_eq!(decide_restore_outcome(Err(())), (RestoreOutcome::Failed, "localMusic.restoreToFileMetadataFailed"));
}
