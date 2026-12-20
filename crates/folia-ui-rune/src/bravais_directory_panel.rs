//! Port of the model half of `useBravaisDirectoryPanel.ts` — the panel's
//! own state machines: the bottom-form flip (create-playlist input,
//! remove/remove-root confirm), the collapsed-node set keyed by directory,
//! the select-all toggle and the action list assembly. Tree projection
//! (`projectDirectoryRows`) and capability rules are already ported or are
//! core inputs; async batch execution is the host's.

use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirectoryForm {
    CreatePlaylist,
    Remove,
    RemoveRoot { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryFormState {
    pub form: DirectoryForm,
    pub error: Option<String>,
}

/// The form machine's transitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirectoryFormEvent {
    /// Open a form (opens the panel first when closed — the host's part).
    Open(DirectoryForm),
    Cancel,
    /// The create-playlist input was submitted with this raw value.
    SubmitCreatePlaylist(String),
    /// A confirm form was confirmed.
    Confirm,
    /// The create-playlist mutation came back.
    CreatePlaylistResult { ok: bool, busy: bool, error: Option<String> },
    /// The panel closed or the directory changed: the form collapses.
    Dismiss,
}

/// What the host must do besides updating the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirectoryFormEffect {
    /// Run the create-playlist batch action with the trimmed name.
    RunCreatePlaylist(String),
    /// Run the remove batch action.
    RunRemove,
    /// Run the remove-root batch action with this path.
    RunRemoveRoot(String),
    Nothing,
}

/// The form state machine. Create-playlist validates a non-empty trimmed
/// name, stays open on failure with the reason (except busy), closes on
/// success; the confirms close immediately and fire their action.
pub fn directory_form_reduce(
    state: Option<DirectoryFormState>,
    event: &DirectoryFormEvent,
) -> (Option<DirectoryFormState>, DirectoryFormEffect) {
    match event {
        DirectoryFormEvent::Open(form) => (
            Some(DirectoryFormState { form: form.clone(), error: None }),
            DirectoryFormEffect::Nothing,
        ),
        DirectoryFormEvent::Cancel | DirectoryFormEvent::Dismiss => (None, DirectoryFormEffect::Nothing),
        DirectoryFormEvent::SubmitCreatePlaylist(value) => {
            let Some(current) = state else {
                return (None, DirectoryFormEffect::Nothing);
            };
            if current.form != DirectoryForm::CreatePlaylist {
                return (Some(current), DirectoryFormEffect::Nothing);
            }
            let name = value.trim();
            if name.is_empty() {
                return (Some(current), DirectoryFormEffect::Nothing);
            }
            (
                Some(current),
                DirectoryFormEffect::RunCreatePlaylist(name.to_string()),
            )
        }
        DirectoryFormEvent::Confirm => {
            let Some(current) = state else {
                return (None, DirectoryFormEffect::Nothing);
            };
            let effect = match &current.form {
                DirectoryForm::CreatePlaylist => return (Some(current), DirectoryFormEffect::Nothing),
                DirectoryForm::Remove => DirectoryFormEffect::RunRemove,
                DirectoryForm::RemoveRoot { path } => DirectoryFormEffect::RunRemoveRoot(path.clone()),
            };
            (None, effect)
        }
        DirectoryFormEvent::CreatePlaylistResult { ok, busy, error } => {
            let Some(current) = state else {
                return (None, DirectoryFormEffect::Nothing);
            };
            if current.form != DirectoryForm::CreatePlaylist {
                return (Some(current), DirectoryFormEffect::Nothing);
            }
            if *ok {
                return (None, DirectoryFormEffect::Nothing);
            }
            if *busy {
                return (Some(current), DirectoryFormEffect::Nothing);
            }
            (
                Some(DirectoryFormState { error: error.clone(), ..current }),
                DirectoryFormEffect::Nothing,
            )
        }
    }
}

/// The collapsed-node set: remembered per directory by node id, reset when
/// the directory changes (a new directory starts fully expanded).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DirectoryCollapsed {
    pub key: String,
    pub ids: HashSet<String>,
}

impl DirectoryCollapsed {
    /// The collapsed ids in effect for a directory — empty when the key
    /// does not match.
    pub fn ids_for(&self, directory_key: &str) -> HashSet<String> {
        if self.key == directory_key {
            self.ids.clone()
        } else {
            HashSet::new()
        }
    }

    /// onToggleExpanded — flip one node's membership, re-keyed to the
    /// current directory.
    pub fn toggle(&self, directory_key: &str, node_id: &str) -> DirectoryCollapsed {
        let mut ids = self.ids_for(directory_key);
        if !ids.remove(node_id) {
            ids.insert(node_id.to_string());
        }
        DirectoryCollapsed {
            key: directory_key.to_string(),
            ids,
        }
    }
}

/// The select-all toggle: everything shown already selected clears the
/// selection, otherwise it becomes exactly the shown entries.
pub fn select_all_toggle(shown_ids: &[String], selected_count: usize) -> Vec<String> {
    let all = !shown_ids.is_empty() && selected_count >= shown_ids.len();
    if all {
        Vec::new()
    } else {
        shown_ids.to_vec()
    }
}

/// resolveSelectAllState's input companion: three states of the box.
pub fn select_all_state(selected: usize, total: usize) -> crate::bravais::DirectorySelectionState {
    crate::bravais::resolve_select_all_state(selected, total)
}

/// One bottom action of the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryPanelAction {
    pub id: &'static str,
    pub danger: bool,
    pub disabled: bool,
}

/// The bottom action row: play/enqueue/create-playlist always, remove only
/// when the capabilities declare it, clear only with a non-empty selection.
/// Disabled flags come from the host's capability check.
pub fn directory_panel_actions(
    can_play: bool,
    can_enqueue: bool,
    can_create_playlist: bool,
    remove: Option<bool>,
    selection_non_empty: bool,
) -> Vec<DirectoryPanelAction> {
    let mut actions = vec![
        DirectoryPanelAction { id: "play", danger: false, disabled: !can_play },
        DirectoryPanelAction { id: "enqueue", danger: false, disabled: !can_enqueue },
        DirectoryPanelAction { id: "create-playlist", danger: false, disabled: !can_create_playlist },
    ];
    if let Some(can_remove) = remove {
        actions.push(DirectoryPanelAction { id: "remove", danger: true, disabled: !can_remove });
    }
    if selection_non_empty {
        actions.push(DirectoryPanelAction { id: "clear", danger: false, disabled: false });
    }
    actions
}

/// The batch surface's wall actions (the hook's `batch`): which batch
/// action a wall gesture maps to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectoryBatchGesture {
    /// Click a card: toggle its entry's selection.
    Toggle,
    /// Ctrl+A: select everything shown.
    SelectAll,
    /// Ctrl+Enter / the play button: play when capable.
    Play,
    /// Enqueue variant.
    Enqueue,
    /// Delete: the remove confirm form, when capable.
    RequestRemove,
}

/// play(enqueue) — the button fires only when the capability allows.
pub fn batch_play_action(enqueue: bool, can_play: bool, can_enqueue: bool) -> Option<&'static str> {
    if enqueue {
        if can_enqueue { Some("enqueue") } else { None }
    } else if can_play {
        Some("play")
    } else {
        None
    }
}
