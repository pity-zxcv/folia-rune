use folia_ui_rune::bravais::DirectorySelectionState;
use folia_ui_rune::bravais_directory_panel::*;

#[test]
fn create_playlist_validates_and_closes_on_success() {
    let (state, _) = directory_form_reduce(None, &DirectoryFormEvent::Open(DirectoryForm::CreatePlaylist));
    // Empty / whitespace input does nothing.
    let (s, effect) = directory_form_reduce(state.clone(), &DirectoryFormEvent::SubmitCreatePlaylist("   ".to_string()));
    assert!(s.is_some() && effect == DirectoryFormEffect::Nothing);
    // A real name runs the action trimmed.
    let (_, effect) = directory_form_reduce(state.clone(), &DirectoryFormEvent::SubmitCreatePlaylist("  Mix  ".to_string()));
    assert_eq!(effect, DirectoryFormEffect::RunCreatePlaylist("Mix".to_string()));
    // Success closes.
    let (s, _) = directory_form_reduce(state.clone(), &DirectoryFormEvent::CreatePlaylistResult { ok: true, busy: false, error: None });
    assert!(s.is_none());
    // Failure keeps the form with the reason.
    let (s, _) = directory_form_reduce(state.clone(), &DirectoryFormEvent::CreatePlaylistResult { ok: false, busy: false, error: Some("denied".to_string()) });
    assert_eq!(s.unwrap().error.as_deref(), Some("denied"));
    // Busy keeps the form without an error.
    let (s, _) = directory_form_reduce(state, &DirectoryFormEvent::CreatePlaylistResult { ok: false, busy: true, error: Some("x".to_string()) });
    assert!(s.unwrap().error.is_none());
}

#[test]
fn confirm_forms_close_and_fire() {
    let (state, _) = directory_form_reduce(None, &DirectoryFormEvent::Open(DirectoryForm::Remove));
    let (s, effect) = directory_form_reduce(state, &DirectoryFormEvent::Confirm);
    assert!(s.is_none() && effect == DirectoryFormEffect::RunRemove);
    let (state, _) = directory_form_reduce(None, &DirectoryFormEvent::Open(DirectoryForm::RemoveRoot { path: "/music".to_string() }));
    let (s, effect) = directory_form_reduce(state, &DirectoryFormEvent::Confirm);
    assert!(s.is_none() && effect == DirectoryFormEffect::RunRemoveRoot("/music".to_string()));
    // Cancel and dismiss close without firing.
    let (state, _) = directory_form_reduce(None, &DirectoryFormEvent::Open(DirectoryForm::Remove));
    let (s, effect) = directory_form_reduce(state, &DirectoryFormEvent::Cancel);
    assert!(s.is_none() && effect == DirectoryFormEffect::Nothing);
}

#[test]
fn collapsed_set_resets_per_directory() {
    let collapsed = DirectoryCollapsed::default().toggle("local", "node1");
    assert!(collapsed.ids_for("local").contains("node1"));
    // Another directory starts fully expanded.
    assert!(collapsed.ids_for("other").is_empty());
    // Toggling off removes.
    let off = collapsed.toggle("local", "node1");
    assert!(!off.ids_for("local").contains("node1"));
    // Toggling in a new directory drops the old key.
    let moved = collapsed.toggle("other", "nodeX");
    assert!(moved.ids_for("local").is_empty());
    assert!(moved.ids_for("other").contains("nodeX"));
}

#[test]
fn select_all_toggle_selects_or_clears() {
    let shown = vec!["a".to_string(), "b".to_string()];
    // Partially selected: select everything shown.
    assert_eq!(select_all_toggle(&shown, 1), shown);
    // All selected: clear.
    assert!(select_all_toggle(&shown, 2).is_empty());
    // Nothing shown: stays empty.
    assert!(select_all_toggle(&[], 0).is_empty());
    assert_eq!(select_all_state(0, 5), DirectorySelectionState::None);
    assert_eq!(select_all_state(5, 5), DirectorySelectionState::All);
    assert_eq!(select_all_state(2, 5), DirectorySelectionState::Partial);
}

#[test]
fn action_row_follows_capabilities_and_selection() {
    let actions = directory_panel_actions(true, true, false, Some(true), true);
    let ids: Vec<_> = actions.iter().map(|a| a.id).collect();
    assert_eq!(ids, vec!["play", "enqueue", "create-playlist", "remove", "clear"]);
    assert!(actions[2].disabled);
    assert!(actions[3].danger);
    // No remove capability, empty selection.
    let actions = directory_panel_actions(true, true, true, None, false);
    let ids: Vec<_> = actions.iter().map(|a| a.id).collect();
    assert_eq!(ids, vec!["play", "enqueue", "create-playlist"]);
}

#[test]
fn batch_play_respects_capabilities() {
    assert_eq!(batch_play_action(false, true, false), Some("play"));
    assert_eq!(batch_play_action(true, true, true), Some("enqueue"));
    assert_eq!(batch_play_action(false, false, true), None);
    assert_eq!(batch_play_action(true, true, false), None);
}
