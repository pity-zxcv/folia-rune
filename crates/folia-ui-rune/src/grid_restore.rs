//! Pure grid navigation restore rules from Electron
//! `library/suites/grid/shared/gridViewRestore.ts`.
//!
//! Storage itself remains host-owned; these functions accept and return the
//! parsed record so the browser/session-storage boundary does not leak into
//! grid semantics.

pub const GRID_VIEW_STATE_STORAGE_PREFIX: &str = "folia_gridview_state:v2:";

/// The partial shape upstream accepts from storage. Fields stay optional
/// because `readStoredGridViewState` returns the parsed object without
/// filling missing members.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StoredGridViewNavigationState {
    #[serde(rename = "focusedEntryKey", skip_serializing_if = "Option::is_none")]
    pub focused_entry_key: Option<String>,
    #[serde(rename = "focusedIndex", skip_serializing_if = "Option::is_none")]
    pub focused_index: Option<f64>,
    #[serde(rename = "dragX", skip_serializing_if = "Option::is_none")]
    pub drag_x: Option<f64>,
    #[serde(rename = "dragY", skip_serializing_if = "Option::is_none")]
    pub drag_y: Option<f64>,
}

/// The restore target fixed when the grid mounts.
#[derive(Debug, Clone, PartialEq)]
pub struct GridRestoreTarget {
    pub entry_key: Option<String>,
    pub fallback_index: f64,
    pub had_query: bool,
}

pub fn grid_view_state_storage_key(collection_identity: &str) -> String {
    format!("{GRID_VIEW_STATE_STORAGE_PREFIX}{collection_identity}")
}

/// `JSON.parse` plus upstream's object check. A malformed record returns
/// `None`; the host removes that malformed storage row at its boundary.
pub fn parse_stored_grid_view_state(raw: Option<&str>) -> Option<StoredGridViewNavigationState> {
    let raw = raw?;
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    if !value.is_object() {
        return None;
    }
    serde_json::from_value(value).ok()
}

/// Upstream `resolveGridRestoreTarget`: session focus wins over the grid
/// blob; nothing to restore yields `None`.
pub fn resolve_grid_restore_target(
    stored: Option<&StoredGridViewNavigationState>,
    session_focused_entry_key: Option<&str>,
    session_query: &str,
) -> Option<GridRestoreTarget> {
    let entry_key = session_focused_entry_key
        .map(str::to_owned)
        .or_else(|| stored.and_then(|stored| stored.focused_entry_key.clone()));
    let had_query = !session_query.trim().is_empty();
    if entry_key.is_none() && stored.is_none() && !had_query {
        return None;
    }
    let fallback_index = stored
        .and_then(|stored| stored.focused_index)
        .filter(|index| index.is_finite())
        .unwrap_or(0.0);
    Some(GridRestoreTarget { entry_key, fallback_index, had_query })
}

/// Upstream `resolveGridRestoreIndex`. `find_entry_index` returns the
/// unfiltered display index for an entry key, or -1; `match_indexes` is the
/// filtered-index mapping when a query is active.
pub fn resolve_grid_restore_index(
    target: Option<&GridRestoreTarget>,
    item_count: usize,
    find_entry_index: impl Fn(&str) -> isize,
    match_indexes: Option<&[usize]>,
) -> isize {
    let Some(target) = target else { return -1 };
    if item_count == 0 {
        return -1;
    }
    let mut index: isize = -1;
    if let Some(entry_key) = target.entry_key.as_deref().filter(|key| !key.is_empty()) {
        let display_index = find_entry_index(entry_key);
        if display_index >= 0 {
            let display_index = display_index as usize;
            index = match_indexes.map_or(display_index as isize, |indexes| {
                indexes.iter().position(|index| *index == display_index).map_or(-1, |position| position as isize)
            });
        }
    }
    if index < 0 {
        index = target.fallback_index as isize;
    }
    index.clamp(0, item_count.saturating_sub(1) as isize)
}

/// Upstream `shouldApplyInitialGridFocus` verbatim.
pub fn should_apply_initial_grid_focus(
    item_count: usize,
    has_applied_initial_focus: bool,
    restore_applied: bool,
    restore_pending: bool,
) -> bool {
    item_count > 0 && !has_applied_initial_focus && !restore_applied && !restore_pending
}
