//! Port of folia-major `src/library/core/directory/` pure rules: the directory
//! item/node contract, search matching (`directorySearch.ts`), hidden-item
//! visibility (`directoryVisibility.ts`), batch scope/tree/actions
//! (`directoryBatch.ts`), home-card mapping (`directoryItems.ts`), tree rows
//! (`directoryTree.ts`), command surface actions (`directorySurface.ts`) and
//! session transforms (`directorySession.ts`). Controllers, stores and async
//! dispatch stay host wiring; `runDirectoryBatchAction`'s decision of which
//! controller method an action id targets is `directory_batch_dispatch`.

use std::collections::{HashMap, HashSet};

// ---------- contract types (directory.contract.ts) ----------

/// A directory entry (playlist, album, artist, folder, radio...). `id` is
/// unique within one directory; hiding, batch selection and focus key on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectoryItem {
    pub id: String,
    pub name: String,
    /// playlist / album / artist / folder / cloud / radio /
    /// daily_recommendations / personal_fm ...
    pub type_: Option<String>,
    /// Relative path of a real local folder; virtual items have none.
    pub path: Option<String>,
    pub description: Option<String>,
    pub summary: Option<String>,
    pub track_count: Option<f64>,
    /// Song ids this item contains, batch scope de-duplicates by them.
    pub track_ids: Option<Vec<String>>,
    pub cover_url: Option<String>,
    /// Not backed by a real source object (「全部歌曲」「我喜欢」, unknown
    /// album/artist, Navidrome virtual playlists).
    pub is_virtual: bool,
    /// Explicit hideable override; inferred from type when absent.
    pub hideable: Option<bool>,
}

impl DirectoryItem {
    pub fn new(id: &str, name: &str) -> Self {
        DirectoryItem { id: id.to_string(), name: name.to_string(), ..Default::default() }
    }
}

/// One node of a local folder tree (folders only, no tracks).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectoryNode {
    pub id: String,
    pub name: String,
    pub path: String,
    pub root_path: String,
    pub depth: usize,
    pub ignored: bool,
    pub direct_track_count: usize,
    pub total_track_count: usize,
    pub children: Vec<DirectoryNode>,
}

/// Sections that support batching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectorySelectionType {
    Folders,
    Albums,
    Artists,
}

/// Batch action ids. Hiding is not a batch action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectoryBatchAction {
    Play,
    Enqueue,
    CreatePlaylist,
    Remove,
    RescanRoot,
    RemoveRoot,
    ClearIgnore,
}

impl DirectoryBatchAction {
    pub fn id(self) -> &'static str {
        match self {
            DirectoryBatchAction::Play => "play",
            DirectoryBatchAction::Enqueue => "enqueue",
            DirectoryBatchAction::CreatePlaylist => "create-playlist",
            DirectoryBatchAction::Remove => "remove",
            DirectoryBatchAction::RescanRoot => "rescan-root",
            DirectoryBatchAction::RemoveRoot => "remove-root",
            DirectoryBatchAction::ClearIgnore => "clear-ignore",
        }
    }
}

/// The batch context: selected items in directory order and their
/// de-duplicated, first-occurrence-ordered track ids.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectoryBatchContext {
    pub items: Vec<DirectoryItem>,
    pub track_ids: Vec<String>,
}

/// The batch action currently running (at most one at a time).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryBatchPending {
    pub action: DirectoryBatchAction,
    pub root_path: Option<String>,
}

/// A directory node's tri-state selection against the filtered items.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectoryNodeSelection {
    pub item_ids: Vec<String>,
    pub direct_item_ids: Vec<String>,
    pub selected_count: usize,
    pub state: DirectoryNodeSelectionState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DirectoryNodeSelectionState {
    #[default]
    None,
    Partial,
    Direct,
    All,
}

/// What one click on a node checkbox turns the selection into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectoryNodeSelectionTarget {
    None,
    Direct,
    All,
}

/// The hidden-items view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DirectoryVisibilityMode {
    #[default]
    Browse,
    Manage,
    ManageHiddenOnly,
}

/// Hidden table: scope → hidden item ids in hiding order. Exactly the
/// localStorage `hidden_grid_playlists` format; scopes keep their (possibly
/// empty) array after unhiding.
pub type HiddenCollections = HashMap<String, Vec<String>>;

/// Batch capabilities: which actions the section supports, what is pending,
/// whether track-scope actions can run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectoryBatchCapabilities {
    pub actions: Vec<DirectoryBatchAction>,
    pub pending: Option<DirectoryBatchPending>,
    pub can_use_tracks: bool,
}

// ---------- directorySearch.ts ----------

/// Whitespace-split terms must each appear in name/path/description/summary
/// (case-insensitive); empty query passes everything.
pub fn matches_directory_search(item: &DirectoryItem, query: &str) -> bool {
    let binding = query.trim().to_lowercase();
    let terms: Vec<&str> = binding.split_whitespace().collect();
    if terms.is_empty() {
        return true;
    }
    let searchable = [
        Some(item.name.as_str()),
        item.path.as_deref(),
        item.description.as_deref(),
        item.summary.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
    .to_lowercase();
    terms.iter().all(|term| searchable.contains(term))
}

/// Overload of the same rule for tree nodes (name/path only).
pub fn matches_node_search(name: &str, path: &str, query: &str) -> bool {
    let binding = query.trim().to_lowercase();
    let terms: Vec<&str> = binding.split_whitespace().collect();
    if terms.is_empty() {
        return true;
    }
    let searchable = format!("{name} {path}").to_lowercase();
    terms.iter().all(|term| searchable.contains(term))
}

// ---------- directoryVisibility.ts ----------

const HIDEABLE_TYPES: [&str; 5] = ["playlist", "cloud", "listening_rank", "radio", "daily_recommendations"];

/// Only playlist-kind items are hideable; an explicit `hideable` wins.
pub fn is_hideable_directory_item(type_: Option<&str>, hideable: Option<bool>) -> bool {
    if let Some(hideable) = hideable {
        return hideable;
    }
    matches!(type_, Some(t) if HIDEABLE_TYPES.contains(&t))
}

/// Whether the item is hidden right now: hideable and its id is in the
/// scope's hidden set.
pub fn is_directory_item_hidden(item: &DirectoryItem, hidden_ids: &HashSet<String>) -> bool {
    is_hideable_directory_item(item.type_.as_deref(), item.hideable) && hidden_ids.contains(&item.id)
}

/// Filter by the visibility view, order preserved. `browse` drops hidden;
/// `manage` keeps all; `manage-hidden-only` keeps only hidden.
pub fn filter_directory_by_visibility(
    items: &[DirectoryItem],
    hidden_ids: &HashSet<String>,
    mode: DirectoryVisibilityMode,
) -> Vec<DirectoryItem> {
    match mode {
        DirectoryVisibilityMode::Manage => items.to_vec(),
        DirectoryVisibilityMode::ManageHiddenOnly => {
            items.iter().filter(|item| is_directory_item_hidden(item, hidden_ids)).cloned().collect()
        }
        DirectoryVisibilityMode::Browse => {
            items.iter().filter(|item| !is_directory_item_hidden(item, hidden_ids)).cloned().collect()
        }
    }
}

/// The focused source index's position in the visible list; falls back to 0
/// when the focused item is hidden or out of range. Matches by identity —
/// here, by index equality after filtering with `filter_directory_by_visibility`
/// over the same items.
pub fn resolve_visible_directory_index(
    source_items: &[DirectoryItem],
    visible_items: &[DirectoryItem],
    source_index: usize,
) -> usize {
    let Some(focused) = source_items.get(source_index) else { return 0 };
    // Items are compared by value; upstream compares object identity, which
    // for a filtered copy of the same objects is the same entry.
    match visible_items.iter().position(|item| item == focused) {
        Some(index) => index,
        None => 0,
    }
}

/// Visible index → source index, or None when not found.
pub fn resolve_source_directory_index(
    source_items: &[DirectoryItem],
    visible_items: &[DirectoryItem],
    visible_index: usize,
) -> Option<usize> {
    let item = visible_items.get(visible_index)?;
    source_items.iter().position(|candidate| candidate == item)
}

/// The hidden scope of an online provider.
pub fn online_hidden_scope(provider_id: &str) -> String {
    format!("online:{provider_id}")
}

/// The hidden id set of one scope (empty when the scope has no record).
pub fn hidden_ids_of(table: &HiddenCollections, scope: &str) -> HashSet<String> {
    table.get(scope).cloned().unwrap_or_default().into_iter().collect()
}

/// Normalize stored JSON into the hidden table: not an object (or an array)
/// reads as empty; each scope keeps only string ids.
pub fn parse_hidden_collections(raw: &serde_json::Value) -> HiddenCollections {
    let Some(object) = raw.as_object() else { return HashMap::new() };
    object
        .iter()
        .map(|(scope, ids)| {
            let ids = ids
                .as_array()
                .map(|arr| arr.iter().filter_map(|id| id.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            (scope.clone(), ids)
        })
        .collect()
}

/// Set one id's hidden state in a scope, returning the new table. Returns
/// the input unchanged (the caller skips the write) when the state already
/// matches. Unhiding removes the id but keeps the scope's array.
pub fn set_hidden_collection(
    table: &HiddenCollections,
    scope: &str,
    id: &str,
    hidden: bool,
) -> HiddenCollections {
    let current: Vec<String> = table.get(scope).cloned().unwrap_or_default();
    let contains = current.iter().any(|candidate| candidate == id);
    if contains == hidden {
        return table.clone();
    }
    let mut next = table.clone();
    if hidden {
        let mut entry = current;
        entry.push(id.to_string());
        next.insert(scope.to_string(), entry);
    } else {
        next.insert(
            scope.to_string(),
            current.into_iter().filter(|candidate| candidate != id).collect(),
        );
    }
    next
}

/// Toggle one id's hidden state in a scope.
pub fn toggle_hidden_collection(table: &HiddenCollections, scope: &str, id: &str) -> HiddenCollections {
    let hidden = !table.get(scope).map(|ids| ids.iter().any(|c| c == id)).unwrap_or(false);
    set_hidden_collection(table, scope, id, hidden)
}

// ---------- directoryBatch.ts ----------

fn normalize_item_path(item: &DirectoryItem) -> String {
    normalize_node_path(item.path.as_deref().unwrap_or(&item.name))
}

fn normalize_node_path(path: &str) -> String {
    path.replace('\\', "/").trim_matches('/').to_lowercase()
}

/// Selected items in display order with de-duplicated track ids.
pub fn resolve_directory_batch_context(
    display_items: &[DirectoryItem],
    selected_item_ids: &HashSet<String>,
) -> DirectoryBatchContext {
    let items: Vec<DirectoryItem> = display_items
        .iter()
        .filter(|item| selected_item_ids.contains(&item.id))
        .cloned()
        .collect();
    let mut seen = HashSet::new();
    let mut track_ids = Vec::new();
    for item in &items {
        for track_id in item.track_ids.as_deref().unwrap_or(&[]) {
            if seen.insert(track_id.clone()) {
                track_ids.push(track_id.clone());
            }
        }
    }
    DirectoryBatchContext { items, track_ids }
}

/// The full batch scope: drop hidden → filter by query → take selected.
pub struct DirectoryBatchScope {
    pub visible_items: Vec<DirectoryItem>,
    pub display_items: Vec<DirectoryItem>,
    pub context: DirectoryBatchContext,
}

pub fn resolve_directory_batch_scope(
    items: &[DirectoryItem],
    hidden_ids: &HashSet<String>,
    visibility_mode: DirectoryVisibilityMode,
    query: &str,
    selected_ids: &HashSet<String>,
) -> DirectoryBatchScope {
    let visible_items = filter_directory_by_visibility(items, hidden_ids, visibility_mode);
    let display_items = if query.trim().is_empty() {
        visible_items.clone()
    } else {
        visible_items.iter().filter(|item| matches_directory_search(item, query)).cloned().collect()
    };
    let context = resolve_directory_batch_context(&display_items, selected_ids);
    DirectoryBatchScope { visible_items, display_items, context }
}

/// Flatten the tree, exposing only descendants of expanded nodes.
pub fn flatten_expanded_directory_nodes(
    roots: &[DirectoryNode],
    expanded_ids: &HashSet<String>,
) -> Vec<DirectoryNode> {
    fn visit(node: &DirectoryNode, expanded_ids: &HashSet<String>, out: &mut Vec<DirectoryNode>) {
        out.push(node.clone());
        if !expanded_ids.contains(&node.id) {
            return;
        }
        for child in &node.children {
            visit(child, expanded_ids, out);
        }
    }
    let mut out = Vec::new();
    for root in roots {
        visit(root, expanded_ids, &mut out);
    }
    out
}

/// Compact single-child folder chains VS Code-style while preserving
/// actionable path identity: roots never merge into their child.
pub fn compact_directory_trees(roots: &[DirectoryNode]) -> Vec<DirectoryNode> {
    fn compact_node(source: &DirectoryNode, visual_depth: usize, preserve_node: bool) -> DirectoryNode {
        let mut terminal = source.clone();
        let mut names = vec![source.name.clone()];
        if !preserve_node {
            loop {
                let [only] = terminal.children.as_slice() else { break };
                if terminal.ignored || terminal.direct_track_count != 0 || only.ignored {
                    break;
                }
                terminal = only.clone();
                names.push(terminal.name.clone());
            }
        }
        let children = terminal
            .children
            .iter()
            .map(|child| compact_node(child, visual_depth + 1, false))
            .collect();
        DirectoryNode {
            name: names.join(" / "),
            depth: visual_depth,
            children,
            ..terminal
        }
    }
    roots.iter().map(|root| compact_node(root, 0, true)).collect()
}

/// Keep search-matching folders and their ancestors so tree context is never
/// lost.
pub fn filter_directory_trees_by_items(
    roots: &[DirectoryNode],
    items: &[DirectoryItem],
    query: &str,
) -> Vec<DirectoryNode> {
    let item_paths: Vec<String> = items.iter().map(normalize_item_path).collect();
    fn filter_node(
        node: &DirectoryNode,
        item_paths: &[String],
        query: &str,
    ) -> Option<DirectoryNode> {
        let node_path = normalize_node_path(&node.path);
        let children: Vec<DirectoryNode> = node
            .children
            .iter()
            .filter_map(|child| filter_node(child, item_paths, query))
            .collect();
        let is_context_or_match = item_paths
            .iter()
            .any(|path| *path == node_path || path.starts_with(&format!("{node_path}/")));
        let matches_ignored_folder =
            node.ignored && !query.trim().is_empty() && matches_node_search(&node.name, &node.path, query);
        if is_context_or_match || matches_ignored_folder || !children.is_empty() {
            let mut kept = node.clone();
            kept.children = children;
            Some(kept)
        } else {
            None
        }
    }
    roots.iter().filter_map(|root| filter_node(root, &item_paths, query)).collect()
}

/// Resolve one tree node against the filtered items and the selected ids.
pub fn resolve_directory_node_selection(
    node_path: &str,
    display_items: &[DirectoryItem],
    selected_item_ids: &HashSet<String>,
) -> DirectoryNodeSelection {
    let normalized = normalize_node_path(node_path);
    let item_ids: Vec<String> = display_items
        .iter()
        .filter(|item| {
            let path = normalize_item_path(item);
            path == normalized || path.starts_with(&format!("{normalized}/"))
        })
        .map(|item| item.id.clone())
        .collect();
    let direct_item_ids: Vec<String> = display_items
        .iter()
        .filter(|item| normalize_item_path(item) == normalized)
        .map(|item| item.id.clone())
        .collect();
    let selected_count = item_ids.iter().filter(|id| selected_item_ids.contains(*id)).count();
    let direct_selected_count =
        direct_item_ids.iter().filter(|id| selected_item_ids.contains(*id)).count();
    let has_only_direct_items_selected = !direct_item_ids.is_empty()
        && direct_selected_count == direct_item_ids.len()
        && selected_count == direct_selected_count;
    let state = if selected_count == 0 {
        DirectoryNodeSelectionState::None
    } else if selected_count == item_ids.len() {
        DirectoryNodeSelectionState::All
    } else if has_only_direct_items_selected {
        DirectoryNodeSelectionState::Direct
    } else {
        DirectoryNodeSelectionState::Partial
    };
    DirectoryNodeSelection { item_ids, direct_item_ids, selected_count, state }
}

/// Cycle: subtree selection → none → direct-tracks-only → all.
pub fn resolve_next_directory_node_selection_target(
    selection: &DirectoryNodeSelection,
) -> DirectoryNodeSelectionTarget {
    if selection.state == DirectoryNodeSelectionState::All {
        return DirectoryNodeSelectionTarget::None;
    }
    if selection.state == DirectoryNodeSelectionState::None
        && !selection.direct_item_ids.is_empty()
        && selection.direct_item_ids.len() < selection.item_ids.len()
    {
        return DirectoryNodeSelectionTarget::Direct;
    }
    DirectoryNodeSelectionTarget::All
}

/// The batch actions of a section in fixed order. Local folders get all
/// seven; albums and artists only play/enqueue/create-playlist.
pub fn resolve_directory_batch_actions(selection_type: DirectorySelectionType) -> Vec<DirectoryBatchAction> {
    use DirectoryBatchAction::*;
    match selection_type {
        DirectorySelectionType::Folders => {
            vec![Play, Enqueue, CreatePlaylist, Remove, RescanRoot, RemoveRoot, ClearIgnore]
        }
        _ => vec![Play, Enqueue, CreatePlaylist],
    }
}

fn is_track_scope_action(action: DirectoryBatchAction) -> bool {
    matches!(
        action,
        DirectoryBatchAction::Play
            | DirectoryBatchAction::Enqueue
            | DirectoryBatchAction::CreatePlaylist
            | DirectoryBatchAction::Remove
    )
}

/// Batch capabilities: the single source for both the panel buttons and the
/// directory command palette.
pub fn resolve_directory_batch_capabilities(
    selection_type: DirectorySelectionType,
    context_track_count: usize,
    pending: Option<DirectoryBatchPending>,
) -> DirectoryBatchCapabilities {
    DirectoryBatchCapabilities {
        actions: resolve_directory_batch_actions(selection_type),
        can_use_tracks: context_track_count > 0 && pending.is_none(),
        pending,
    }
}

/// Whether a track-scope action can run on the selection right now. Root
/// actions are judged by the tree row itself.
pub fn can_run_directory_batch_action(
    capabilities: &DirectoryBatchCapabilities,
    action: DirectoryBatchAction,
) -> bool {
    capabilities.actions.contains(&action)
        && (!is_track_scope_action(action) || capabilities.can_use_tracks)
}

/// The dispatch decision of `runDirectoryBatchAction`: which controller call
/// an action id targets, or `Unsupported` without a controller round-trip
/// (action not in the section, or a root/arg action missing its argument).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectoryBatchDispatch {
    Play,
    Enqueue,
    CreatePlaylist,
    Remove,
    RescanRoot,
    RemoveRoot,
    ClearIgnore,
    Unsupported,
}

pub fn directory_batch_dispatch(
    selection_type: DirectorySelectionType,
    action: DirectoryBatchAction,
    arg: Option<&str>,
) -> DirectoryBatchDispatch {
    if !resolve_directory_batch_actions(selection_type).contains(&action) {
        return DirectoryBatchDispatch::Unsupported;
    }
    use DirectoryBatchAction::*;
    match action {
        Play => DirectoryBatchDispatch::Play,
        Enqueue => DirectoryBatchDispatch::Enqueue,
        CreatePlaylist => match arg {
            Some(name) if !name.trim().is_empty() => DirectoryBatchDispatch::CreatePlaylist,
            _ => DirectoryBatchDispatch::Unsupported,
        },
        Remove => DirectoryBatchDispatch::Remove,
        RescanRoot => {
            if arg.is_some() { DirectoryBatchDispatch::RescanRoot } else { DirectoryBatchDispatch::Unsupported }
        }
        RemoveRoot => {
            if arg.is_some() { DirectoryBatchDispatch::RemoveRoot } else { DirectoryBatchDispatch::Unsupported }
        }
        ClearIgnore => {
            if arg.is_some() { DirectoryBatchDispatch::ClearIgnore } else { DirectoryBatchDispatch::Unsupported }
        }
    }
}

// ---------- directoryItems.ts ----------

/// A home card as a directory item: folder cards carry their name as both
/// description and (for real folders) path; virtual folders have no path.
pub fn home_card_to_directory_item(
    id: &str,
    name: &str,
    type_: Option<&str>,
    cover_url: Option<String>,
    description: Option<String>,
    summary: Option<String>,
    track_count: Option<f64>,
    track_ids: Option<Vec<String>>,
    is_virtual: bool,
) -> DirectoryItem {
    let is_folder = type_ == Some("folder");
    DirectoryItem {
        id: id.to_string(),
        name: name.to_string(),
        type_: type_.map(str::to_string),
        path: if is_folder && !is_virtual { Some(name.to_string()) } else { None },
        description: if is_folder { Some(name.to_string()) } else { description },
        summary,
        track_count,
        track_ids,
        cover_url,
        is_virtual,
        hideable: None,
    }
}

/// What a folder item shows in the path position: real folders their path,
/// virtual folders their name, non-folders nothing.
pub fn resolve_directory_folder_label(item: &DirectoryItem) -> String {
    if item.type_.as_deref() != Some("folder") {
        return String::new();
    }
    if let Some(path) = &item.path {
        return path.clone();
    }
    if item.is_virtual {
        return item.name.clone();
    }
    String::new()
}

// ---------- localLibraryDirectoryTree.ts ----------

/// Upstream-exact tree building now that scan snapshots persist: the folder structure comes
/// from each root's persisted snapshot tree — every scanned folder, empty ones included, with
/// ignored nodes carrying their marker — and track counts overlay from the scan rows. Ignored
/// nodes keep zero counts and no children, upstream's convertNode rule; the scan already
/// excludes their songs, so the zeroing only matters for the window between ignore and rescan.
/// Roots without a snapshot yet (added since the last scan) degrade to a bare root node, a
/// documented adaptation: upstream's panel renders nothing for them until hydration.
pub fn build_directory_trees_from_snapshots(
    snapshots: &std::collections::HashMap<String, crate::snapshot::RootSnapshot>,
    roots: &[String],
    tracks: &[(String, String)],
) -> Vec<DirectoryNode> {
    fn normalize(value: &str) -> String {
        value.replace('\\', "/").trim_matches('/').to_string()
    }

    fn convert(node: &crate::snapshot::SnapshotNode, root_name: &str, depth: usize) -> DirectoryNode {
        let mut out = DirectoryNode {
            id: format!("{root_name}:{path}", path = node.relative_path),
            name: node.name.clone(),
            path: node.relative_path.clone(),
            root_path: root_name.to_string(),
            depth,
            ignored: node.ignored,
            direct_track_count: 0,
            total_track_count: 0,
            children: Vec::new(),
        };
        if !node.ignored {
            out.children = node.children.iter().map(|child| convert(child, root_name, depth + 1)).collect();
        }
        out
    }

    let mut root_nodes: Vec<DirectoryNode> = Vec::new();
    for root in roots {
        let root_norm = normalize(root);
        let root_name = std::path::Path::new(&root_norm)
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| root_norm.clone());
        let node = match snapshots.get(root) {
            Some(snapshot) => convert(&snapshot.tree, &root_name, 0),
            None => DirectoryNode {
                id: format!("{root_name}:{root_name}"),
                name: root_name.clone(),
                path: root_name.clone(),
                root_path: root_name.clone(),
                depth: 0,
                ignored: false,
                direct_track_count: 0,
                total_track_count: 0,
                children: Vec::new(),
            },
        };
        root_nodes.push(node);
    }

    // Overlay direct counts: each track increments the node at its own folder, keyed by the
    // root-name-prefixed relative path — the same key upstream's scan stamps on its songs.
    for (_, file_path) in tracks {
        let file_norm = normalize(file_path);
        let Some((root_index, root)) = roots
            .iter()
            .enumerate()
            .map(|(index, root)| (index, normalize(root)))
            .filter(|(_, root)| file_norm == *root || file_norm.starts_with(&format!("{root}/")))
            .max_by_key(|(_, root)| root.len())
        else { continue };
        let relative = file_norm[root.len()..].trim_matches('/').to_string();
        let mut segments: Vec<&str> = relative.split('/').collect();
        segments.pop();
        let root_name = root_nodes[root_index].root_path.clone();
        let mut folder_path = root_name.clone();
        let mut node = &mut root_nodes[root_index];
        let mut missing = false;
        for segment in segments {
            if segment.is_empty() { continue; }
            folder_path = format!("{folder_path}/{segment}");
            // Descend only — the snapshot is the structure of record; a folder absent from it
            // (scan not yet refreshed) cannot take counts, matching upstream exactly.
            let Some(position) = node.children.iter().position(|child| child.path == folder_path) else {
                missing = true;
                break;
            };
            node = &mut node.children[position];
        }
        if !missing {
            node.direct_track_count += 1;
        }
    }

    fn finalize(node: &mut DirectoryNode) -> usize {
        node.children.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.name.cmp(&b.name)));
        let mut total = node.direct_track_count;
        for child in &mut node.children {
            total += finalize(child);
        }
        node.total_track_count = total;
        total
    }
    for root in &mut root_nodes {
        finalize(root);
    }
    root_nodes.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.name.cmp(&b.name)));
    root_nodes
}

// ---------- directoryTree.ts ----------

pub fn directory_item_row_key(id: &str) -> String {
    format!("item:{id}")
}

pub fn directory_node_row_key(id: &str) -> String {
    format!("node:{id}")
}

/// One row of the directory list: an item backed by a tree node (or loose),
/// or a structural node without a matching item.
#[derive(Clone, Debug, PartialEq)]
pub enum DirectoryRow {
    Item {
        key: String,
        item: DirectoryItem,
        depth: usize,
        node: Option<DirectoryNode>,
        expandable: bool,
        expanded: bool,
        parent_key: Option<String>,
    },
    Node {
        key: String,
        node: DirectoryNode,
        depth: usize,
        expandable: bool,
        expanded: bool,
        parent_key: Option<String>,
    },
}

impl DirectoryRow {
    pub fn key(&self) -> &str {
        match self {
            DirectoryRow::Item { key, .. } => key,
            DirectoryRow::Node { key, .. } => key,
        }
    }
}

fn collect_node_ids(nodes: &[DirectoryNode], into: &mut Vec<String>) {
    for node in nodes {
        into.push(node.id.clone());
        collect_node_ids(&node.children, into);
    }
}

/// The directory's current rows. With trees (local folders) rows are the
/// tree: query filters to matching folders and their ancestors, single-child
/// chains compact, `collapsed_ids` stay folded (default all expanded). Items
/// without a tree position — virtual entries, tree-missing entries — sort in
/// front of the tree.
pub fn resolve_directory_rows(
    display_items: &[DirectoryItem],
    trees: Option<&[DirectoryNode]>,
    query: &str,
    collapsed_ids: Option<&HashSet<String>>,
) -> Vec<DirectoryRow> {
    let flat_row = |item: &DirectoryItem| DirectoryRow::Item {
        key: directory_item_row_key(&item.id),
        item: item.clone(),
        depth: 0,
        node: None,
        expandable: false,
        expanded: false,
        parent_key: None,
    };
    let trees = match trees {
        Some(trees) if !trees.is_empty() => trees,
        _ => return display_items.iter().map(flat_row).collect(),
    };

    let visible_trees: Vec<DirectoryNode> = if query.trim().is_empty() {
        trees.to_vec()
    } else {
        filter_directory_trees_by_items(trees, display_items, query)
    };
    let compacted = compact_directory_trees(&visible_trees);
    let mut all_ids = Vec::new();
    collect_node_ids(&compacted, &mut all_ids);
    let empty = HashSet::new();
    let collapsed = collapsed_ids.unwrap_or(&empty);
    let expanded: HashSet<String> =
        all_ids.iter().filter(|id| !collapsed.contains(*id)).cloned().collect();
    let nodes = flatten_expanded_directory_nodes(&compacted, &expanded);

    // Node → item: real folders only (with path, not virtual), by normalized
    // path.
    let mut items_by_path: HashMap<String, &DirectoryItem> = HashMap::new();
    for item in display_items {
        if let Some(path) = &item.path {
            if !item.is_virtual {
                items_by_path.insert(normalize_node_path(path), item);
            }
        }
    }

    // Items with a tree position (even collapsed away) are not loose.
    let full_expansion: HashSet<String> = all_ids.iter().cloned().collect();
    let mut matched: HashSet<String> = HashSet::new();
    for node in flatten_expanded_directory_nodes(&compacted, &full_expansion) {
        if let Some(item) = items_by_path.get(&normalize_node_path(&node.path)) {
            matched.insert(item.id.clone());
        }
    }

    // Parents precede children in the flattened order: remember each parent's
    // row key so children know their level above.
    let mut parent_key_of: HashMap<String, String> = HashMap::new();
    let mut tree_rows = Vec::new();
    for node in &nodes {
        let item = items_by_path.get(&normalize_node_path(&node.path)).copied();
        let key = match item {
            Some(item) => directory_item_row_key(&item.id),
            None => directory_node_row_key(&node.id),
        };
        let parent_key = parent_key_of.get(&node.id).cloned();
        let expandable = !node.children.is_empty();
        let is_expanded = expandable && expanded.contains(&node.id);
        tree_rows.push(match item {
            Some(item) => DirectoryRow::Item {
                key: key.clone(),
                item: item.clone(),
                depth: node.depth,
                node: Some(node.clone()),
                expandable,
                expanded: is_expanded,
                parent_key,
            },
            None => DirectoryRow::Node {
                key: key.clone(),
                node: node.clone(),
                depth: node.depth,
                expandable,
                expanded: is_expanded,
                parent_key,
            },
        });
        for child in &node.children {
            parent_key_of.insert(child.id.clone(), key.clone());
        }
    }

    let mut rows: Vec<DirectoryRow> = display_items
        .iter()
        .filter(|item| !matched.contains(&item.id))
        .map(flat_row)
        .collect();
    rows.extend(tree_rows);
    rows
}

// ---------- directorySurface.ts ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectorySurfaceAction {
    PlaySelection,
    EnqueueSelection,
    CreatePlaylist,
    RemoveSelection,
    SelectAll,
    ClearSelection,
    ManageHidden,
    ToggleHidden,
    RescanRoot,
    RemoveRoot,
    ClearIgnore,
}

impl DirectorySurfaceAction {
    pub fn id(self) -> &'static str {
        match self {
            DirectorySurfaceAction::PlaySelection => "play-selection",
            DirectorySurfaceAction::EnqueueSelection => "enqueue-selection",
            DirectorySurfaceAction::CreatePlaylist => "create-playlist",
            DirectorySurfaceAction::RemoveSelection => "remove-selection",
            DirectorySurfaceAction::SelectAll => "select-all",
            DirectorySurfaceAction::ClearSelection => "clear-selection",
            DirectorySurfaceAction::ManageHidden => "manage-hidden",
            DirectorySurfaceAction::ToggleHidden => "toggle-hidden",
            DirectorySurfaceAction::RescanRoot => "rescan-root",
            DirectorySurfaceAction::RemoveRoot => "remove-root",
            DirectorySurfaceAction::ClearIgnore => "clear-ignore",
        }
    }

    /// `DIRECTORY_SURFACE_ACTION_SOURCES`: the home surface semantic action
    /// this command maps to.
    pub fn source_action(self) -> &'static str {
        match self {
            DirectorySurfaceAction::PlaySelection => "directory-play-selection",
            DirectorySurfaceAction::EnqueueSelection => "directory-enqueue-selection",
            DirectorySurfaceAction::CreatePlaylist => "directory-create-playlist",
            DirectorySurfaceAction::RemoveSelection => "directory-remove-selection",
            DirectorySurfaceAction::SelectAll | DirectorySurfaceAction::ClearSelection => "directory-select",
            DirectorySurfaceAction::ManageHidden => "directory-manage-hidden",
            DirectorySurfaceAction::ToggleHidden => "directory-toggle-hidden",
            DirectorySurfaceAction::RescanRoot => "directory-rescan-root",
            DirectorySurfaceAction::RemoveRoot => "directory-remove-root",
            DirectorySurfaceAction::ClearIgnore => "directory-clear-ignore",
        }
    }
}

/// What the focused entry can do (only directories with a focus concept
/// publish it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectoryFocusedTarget {
    pub hideable: bool,
    pub root_path: Option<String>,
    pub ignored_path: Option<String>,
}

/// The surface's available actions in fixed order. No batching (online,
/// Navidrome, local playlists): only hidden-management. Scope commands mirror
/// panel buttons exactly; root actions need a focus and no pending action.
pub fn resolve_directory_surface_actions(
    capabilities: Option<&DirectoryBatchCapabilities>,
    context_item_count: usize,
    display_item_count: usize,
    selected_item_count: usize,
    has_hideable_items: bool,
    focused: Option<&DirectoryFocusedTarget>,
) -> Vec<DirectorySurfaceAction> {
    use DirectorySurfaceAction::*;
    let Some(capabilities) = capabilities else {
        if !has_hideable_items {
            return Vec::new();
        }
        return if focused.map(|f| f.hideable).unwrap_or(false) {
            vec![ManageHidden, ToggleHidden]
        } else {
            vec![ManageHidden]
        };
    };
    let scope_pairs = [
        (PlaySelection, DirectoryBatchAction::Play),
        (EnqueueSelection, DirectoryBatchAction::Enqueue),
        (CreatePlaylist, DirectoryBatchAction::CreatePlaylist),
        (RemoveSelection, DirectoryBatchAction::Remove),
    ];
    let mut actions: Vec<DirectorySurfaceAction> = scope_pairs
        .into_iter()
        .filter(|(_, batch)| can_run_directory_batch_action(capabilities, *batch))
        .map(|(command, _)| command)
        .collect();
    if display_item_count > 0 && context_item_count < display_item_count {
        actions.push(SelectAll);
    }
    if selected_item_count > 0 {
        actions.push(ClearSelection);
    }
    if capabilities.pending.is_none() {
        if let Some(focused) = focused {
            if focused.root_path.is_some() && capabilities.actions.contains(&DirectoryBatchAction::RescanRoot) {
                actions.push(RescanRoot);
            }
            if focused.root_path.is_some() && capabilities.actions.contains(&DirectoryBatchAction::RemoveRoot) {
                actions.push(RemoveRoot);
            }
            if focused.ignored_path.is_some() && capabilities.actions.contains(&DirectoryBatchAction::ClearIgnore) {
                actions.push(ClearIgnore);
            }
        }
    }
    actions
}

/// Declared ∩ core judgement, ordered by `actions`. `declared` is the home
/// surface's declared semantic action ids.
pub fn filter_declared_directory_surface_actions(
    actions: &[DirectorySurfaceAction],
    declared: &HashSet<String>,
) -> Vec<DirectorySurfaceAction> {
    actions
        .iter()
        .copied()
        .filter(|action| declared.contains(action.source_action()))
        .collect()
}

// ---------- directorySession.ts ----------

/// One home directory reference: source + section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectoryRef {
    Local { section: String },
    Online { provider_id: String, section: String },
    Navidrome { section: String },
}

/// `home:local:folders` / `home:online:${providerId}:playlists` /
/// `home:navidrome:${section}`.
pub fn directory_key(reference: &DirectoryRef) -> String {
    match reference {
        DirectoryRef::Local { section } => format!("home:local:{section}"),
        DirectoryRef::Online { provider_id, section } => format!("home:online:{provider_id}:{section}"),
        DirectoryRef::Navidrome { section } => format!("home:navidrome:{section}"),
    }
}

pub const DEFAULT_DIRECTORY_SESSION_ID: &str = "home:default";

/// The browsing session of one directory: filter query, batch selection (in
/// click order), visibility mode.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectorySession {
    pub query: String,
    pub selected_ids: Vec<String>,
    pub visibility_mode: DirectoryVisibilityMode,
}

/// Whether the session carries anything another suite should see.
pub fn has_directory_session_state(session: &DirectorySession) -> bool {
    !session.query.is_empty()
        || !session.selected_ids.is_empty()
        || session.visibility_mode != DirectoryVisibilityMode::Browse
}

/// Select or deselect a batch of items: selecting appends new ids in order
/// (already-selected keep their place), deselecting removes. No change
/// returns the session unchanged.
pub fn set_directory_selection(
    session: &DirectorySession,
    item_ids: &[String],
    selected: bool,
) -> DirectorySession {
    let current: HashSet<&str> = session.selected_ids.iter().map(String::as_str).collect();
    if selected {
        let mut seen = HashSet::new();
        let added: Vec<String> = item_ids
            .iter()
            .filter(|id| !current.contains(id.as_str()) && seen.insert(id.as_str()))
            .cloned()
            .collect();
        if added.is_empty() {
            return session.clone();
        }
        let mut selected_ids = session.selected_ids.clone();
        selected_ids.extend(added);
        return DirectorySession { selected_ids, ..session.clone() };
    }
    let removing: HashSet<&str> = item_ids.iter().map(String::as_str).collect();
    let next: Vec<String> =
        session.selected_ids.iter().filter(|id| !removing.contains(id.as_str())).cloned().collect();
    if next.len() == session.selected_ids.len() {
        return session.clone();
    }
    DirectorySession { selected_ids: next, ..session.clone() }
}

/// Toggle one item's selection.
pub fn toggle_directory_selection(session: &DirectorySession, item_id: &str) -> DirectorySession {
    let selected = !session.selected_ids.iter().any(|id| id == item_id);
    set_directory_selection(session, &[item_id.to_string()], selected)
}

/// Replace the whole selection (de-duplicated, given order). No-op when
/// identical.
pub fn replace_directory_selection(session: &DirectorySession, item_ids: &[String]) -> DirectorySession {
    let mut seen = HashSet::new();
    let next: Vec<String> = item_ids.iter().filter(|id| seen.insert(id.as_str())).cloned().collect();
    let same = next.len() == session.selected_ids.len()
        && next.iter().zip(&session.selected_ids).all(|(a, b)| a == b);
    if same {
        session.clone()
    } else {
        DirectorySession { selected_ids: next, ..session.clone() }
    }
}

/// 「管理隐藏」 toggle: browse ↔ manage; leaving manage-hidden-only also
/// lands back on browse.
pub fn toggle_manage_hidden_mode(mode: DirectoryVisibilityMode) -> DirectoryVisibilityMode {
    match mode {
        DirectoryVisibilityMode::Browse => DirectoryVisibilityMode::Manage,
        _ => DirectoryVisibilityMode::Browse,
    }
}

/// The hidden-only toggle inside manage view; unchanged outside it.
pub fn toggle_hidden_only_mode(mode: DirectoryVisibilityMode) -> DirectoryVisibilityMode {
    match mode {
        DirectoryVisibilityMode::Manage => DirectoryVisibilityMode::ManageHiddenOnly,
        DirectoryVisibilityMode::ManageHiddenOnly => DirectoryVisibilityMode::Manage,
        other => other,
    }
}


#[cfg(test)]
mod tree_builder_tests {
    use super::build_directory_trees_from_snapshots;

    fn snap_node(name: &str, rel: &str, ignored: bool, children: Vec<crate::snapshot::SnapshotNode>) -> crate::snapshot::SnapshotNode {
        crate::snapshot::SnapshotNode { name: name.into(), relative_path: rel.into(), ignored, children }
    }

    /// Upstream parity the path-derived builder could not express: empty folders appear, and
    /// ignored nodes keep their marker with zeroed counts and no children.
    #[test]
    fn snapshot_trees_include_empty_folders_and_ignore_markers() {
        let tree = snap_node("Music", "Music", false, vec![
            snap_node("rock", "Music/rock", true, vec![]),
            snap_node("empty", "Music/empty", false, vec![]),
            snap_node("jazz", "Music/jazz", false, vec![
                snap_node("live", "Music/jazz/live", false, vec![]),
            ]),
        ]);
        let snapshots = std::collections::HashMap::from([(
            "D:/Music".to_string(),
            crate::snapshot::RootSnapshot { scanned_at: 1, ignored_paths: vec!["Music/rock".into()], tree },
        )]);
        let roots = vec!["D:/Music".to_string()];
        let tracks = vec![
            ("1".to_string(), "D:/Music/top.mp3".to_string()),
            ("2".to_string(), "D:/Music/jazz/live/c.mp3".to_string()),
        ];
        let trees = build_directory_trees_from_snapshots(&snapshots, &roots, &tracks);
        let root = &trees[0];
        assert_eq!(root.direct_track_count, 1);
        assert_eq!(root.total_track_count, 2);
        let names: Vec<&str> = root.children.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, vec!["empty", "jazz", "rock"], "sorted, empty folder present");
        let rock = root.children.iter().find(|n| n.name == "rock").unwrap();
        assert!(rock.ignored && rock.children.is_empty() && rock.total_track_count == 0);
        let jazz = root.children.iter().find(|n| n.name == "jazz").unwrap();
        assert_eq!(jazz.total_track_count, 1, "count aggregates up from live/");
        assert_eq!(jazz.children[0].direct_track_count, 1);
    }

    #[test]
    fn snapshot_trees_count_only_folders_the_scan_saw() {
        // A track in a folder the snapshot has not refreshed yet cannot invent nodes,
        // matching upstream where the snapshot is the structure of record.
        let tree = snap_node("Music", "Music", false, vec![]);
        let snapshots = std::collections::HashMap::from([(
            "D:/Music".to_string(),
            crate::snapshot::RootSnapshot { scanned_at: 1, ignored_paths: vec![], tree },
        )]);
        let roots = vec!["D:/Music".to_string()];
        let tracks = vec![("1".to_string(), "D:/Music/unseen/a.mp3".to_string())];
        let trees = build_directory_trees_from_snapshots(&snapshots, &roots, &tracks);
        assert!(trees[0].children.is_empty());
        assert_eq!(trees[0].total_track_count, 0);
    }


    #[test]
    fn longest_root_prefix_wins_and_tracks_outside_roots_skip() {
        // The count overlay keeps the longest-prefix root matching: a track under a nested
        // import root counts there, and tracks outside every root skip.
        let leaf = |name: &str, rel: &str| crate::snapshot::SnapshotNode {
            name: name.into(), relative_path: rel.into(), ignored: false, children: vec![],
        };
        let snapshots = std::collections::HashMap::from([
            ("D:/Music".to_owned(), crate::snapshot::RootSnapshot {
                scanned_at: 1, ignored_paths: vec![],
                tree: crate::snapshot::SnapshotNode {
                    name: "Music".into(), relative_path: "Music".into(), ignored: false, children: vec![],
                },
            }),
            ("D:/Music/live".to_owned(), crate::snapshot::RootSnapshot {
                scanned_at: 1, ignored_paths: vec![],
                tree: crate::snapshot::SnapshotNode {
                    name: "live".into(), relative_path: "live".into(), ignored: false,
                    children: vec![leaf("show", "live/show")],
                },
            }),
        ]);
        let roots = vec!["D:/Music".to_owned(), "D:/Music/live".to_owned()];
        let tracks = vec![
            ("t1".to_owned(), "D:/Music/live/show/a.mp3".to_owned()),
            ("t2".to_owned(), "E:/elsewhere/b.mp3".to_owned()),
        ];
        let trees = build_directory_trees_from_snapshots(&snapshots, &roots, &tracks);
        let live = trees.iter().find(|node| node.name == "live").expect("live root");
        assert_eq!(live.total_track_count, 1);
        assert_eq!(live.children[0].direct_track_count, 1);
        let music = trees.iter().find(|node| node.name == "Music").expect("music root");
        assert_eq!(music.total_track_count, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, name: &str, type_: &str, track_ids: &[&str]) -> DirectoryItem {
        DirectoryItem {
            id: id.to_string(),
            name: name.to_string(),
            type_: Some(type_.to_string()),
            track_ids: Some(track_ids.iter().map(|s| s.to_string()).collect()),
            ..Default::default()
        }
    }

    fn folder_item(id: &str, name: &str, path: &str, track_ids: &[&str]) -> DirectoryItem {
        DirectoryItem { path: Some(path.to_string()), ..item(id, name, "folder", track_ids) }
    }

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    // --- batch scope (directoryBatch.test.ts) ---

    fn abc_items() -> Vec<DirectoryItem> {
        vec![
            item("a", "Alpha", "folder", &["1", "2"]),
            item("b", "Beta", "folder", &["2", "3"]),
            item("c", "Alpha Live", "folder", &["4"]),
        ]
    }

    #[test]
    fn batch_context_starts_empty() {
        let context = resolve_directory_batch_context(&abc_items(), &HashSet::new());
        assert!(context.items.is_empty() && context.track_ids.is_empty());
    }

    #[test]
    fn batch_context_orders_by_card_order_not_click_order() {
        let context = resolve_directory_batch_context(&abc_items(), &set(&["c", "a"]));
        let ids: Vec<_> = context.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "c"]);
    }

    #[test]
    fn batch_context_dedupes_tracks_keeping_first_occurrence() {
        let context = resolve_directory_batch_context(&abc_items(), &set(&["b", "a"]));
        assert_eq!(context.track_ids, vec!["1", "2", "3"]);
    }

    #[test]
    fn batch_scope_filters_and_restores() {
        let items = abc_items();
        let selected = set(&["a", "b"]);
        let filtered = resolve_directory_batch_scope(
            &items, &HashSet::new(), DirectoryVisibilityMode::Browse, "alpha", &selected,
        );
        let display: Vec<_> = filtered.display_items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(display, vec!["a", "c"]);
        assert_eq!(filtered.context.items.len(), 1);
        assert_eq!(filtered.context.track_ids, vec!["1", "2"]);
        let cleared = resolve_directory_batch_scope(
            &items, &HashSet::new(), DirectoryVisibilityMode::Browse, "", &selected,
        );
        let ids: Vec<_> = cleared.context.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b"]);
    }

    #[test]
    fn hidden_items_never_enter_browse_scope() {
        let playlists = vec![
            item("p1", "One", "playlist", &["1"]),
            item("p2", "Two", "playlist", &["2"]),
        ];
        let scope = resolve_directory_batch_scope(
            &playlists, &set(&["p1"]), DirectoryVisibilityMode::Browse, "", &set(&["p1", "p2"]),
        );
        let visible: Vec<_> = scope.visible_items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(visible, vec!["p2"]);
        assert_eq!(scope.context.track_ids, vec!["2"]);
        let manage = resolve_directory_batch_scope(
            &playlists, &set(&["p1"]), DirectoryVisibilityMode::ManageHiddenOnly, "", &HashSet::new(),
        );
        let display: Vec<_> = manage.display_items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(display, vec!["p1"]);
    }

    // --- directory tree ---

    fn root_with_child() -> DirectoryNode {
        let child = DirectoryNode {
            id: "root:root/child".into(),
            name: "child".into(),
            path: "root/child".into(),
            root_path: "root".into(),
            depth: 1,
            direct_track_count: 1,
            total_track_count: 1,
            children: vec![],
            ignored: false,
        };
        DirectoryNode {
            id: "root:root".into(),
            name: "root".into(),
            path: "root".into(),
            root_path: "root".into(),
            depth: 0,
            direct_track_count: 0,
            total_track_count: 1,
            children: vec![child],
            ignored: false,
        }
    }

    #[test]
    fn flatten_exposes_only_expanded_descendants() {
        let root = root_with_child();
        let flat = flatten_expanded_directory_nodes(&[root.clone()], &HashSet::new());
        assert_eq!(flat.iter().map(|n| n.path.as_str()).collect::<Vec<_>>(), vec!["root"]);
        let flat = flatten_expanded_directory_nodes(&[root.clone()], &set(&["root:root"]));
        assert_eq!(flat.iter().map(|n| n.path.as_str()).collect::<Vec<_>>(), vec!["root", "root/child"]);
    }

    #[test]
    fn node_selection_tri_state() {
        let items = vec![
            folder_item("root", "root", "root", &["1"]),
            folder_item("child", "child", "root/child", &["2"]),
            folder_item("other", "other", "other", &["3"]),
        ];
        let selection = resolve_directory_node_selection("root", &items, &set(&["root", "other"]));
        assert_eq!(selection.item_ids, vec!["root", "child"]);
        assert_eq!(selection.direct_item_ids, vec!["root"]);
        assert_eq!(selection.selected_count, 1);
        assert_eq!(selection.state, DirectoryNodeSelectionState::Direct);
        let partial = resolve_directory_node_selection("root", &items, &set(&["child"]));
        assert_eq!(partial.state, DirectoryNodeSelectionState::Partial);
        let none = resolve_directory_node_selection("root", &items, &HashSet::new());
        assert_eq!(none.state, DirectoryNodeSelectionState::None);
        let all = resolve_directory_node_selection("root/child", &items, &set(&["child"]));
        assert_eq!(all.state, DirectoryNodeSelectionState::All);
    }

    #[test]
    fn node_selection_cycles() {
        let items = vec![
            folder_item("root", "root", "root", &["1"]),
            folder_item("child", "child", "root/child", &["2"]),
        ];
        let all = resolve_directory_node_selection("root", &items, &set(&["root", "child"]));
        let none = resolve_directory_node_selection("root", &items, &HashSet::new());
        let direct = resolve_directory_node_selection("root", &items, &set(&["root"]));
        assert_eq!(resolve_next_directory_node_selection_target(&all), DirectoryNodeSelectionTarget::None);
        assert_eq!(resolve_next_directory_node_selection_target(&none), DirectoryNodeSelectionTarget::Direct);
        assert_eq!(resolve_next_directory_node_selection_target(&direct), DirectoryNodeSelectionTarget::All);
        // Leaf folders cycle two-state.
        let leaf = vec![folder_item("leaf", "leaf", "root/leaf", &["1"])];
        let none = resolve_directory_node_selection("root/leaf", &leaf, &HashSet::new());
        assert_eq!(resolve_next_directory_node_selection_target(&none), DirectoryNodeSelectionTarget::All);
    }

    #[test]
    fn compact_collapses_single_child_chains_not_roots() {
        let leaf = DirectoryNode {
            id: "root:a/b/c".into(), name: "c".into(), path: "root/a/b/c".into(),
            root_path: "root".into(), depth: 3, direct_track_count: 1, total_track_count: 1,
            children: vec![], ignored: false,
        };
        let middle_b = DirectoryNode {
            id: "root:a/b".into(), name: "b".into(), path: "root/a/b".into(), depth: 2,
            direct_track_count: 0, children: vec![leaf], ..leaf_shim()
        };
        let middle_a = DirectoryNode {
            id: "root:a".into(), name: "a".into(), path: "root/a".into(), depth: 1,
            children: vec![middle_b], ..leaf_shim()
        };
        let deep_root = DirectoryNode {
            id: "root:root".into(), name: "root".into(), path: "root".into(), depth: 0,
            children: vec![middle_a], ..leaf_shim()
        };
        let compacted = compact_directory_trees(&[deep_root]);
        assert_eq!(compacted.len(), 1);
        // Root preserved as its own node; the chain a/b/c compacts into one
        // child named "a / b / c" with c's path.
        let root = &compacted[0];
        assert_eq!(root.name, "root");
        assert_eq!(root.children.len(), 1);
        let chain = &root.children[0];
        assert_eq!(chain.name, "a / b / c");
        assert_eq!(chain.path, "root/a/b/c");
        assert_eq!(chain.depth, 1);
    }

    fn leaf_shim() -> DirectoryNode {
        DirectoryNode {
            id: String::new(), name: String::new(), path: String::new(),
            root_path: "root".into(), depth: 0, ignored: false,
            direct_track_count: 0, total_track_count: 1, children: vec![],
        }
    }

    // --- actions / capabilities / dispatch ---

    #[test]
    fn batch_actions_by_section() {
        use DirectoryBatchAction::*;
        assert_eq!(
            resolve_directory_batch_actions(DirectorySelectionType::Folders),
            vec![Play, Enqueue, CreatePlaylist, Remove, RescanRoot, RemoveRoot, ClearIgnore]
        );
        assert_eq!(
            resolve_directory_batch_actions(DirectorySelectionType::Albums),
            vec![Play, Enqueue, CreatePlaylist]
        );
        assert_eq!(
            resolve_directory_batch_actions(DirectorySelectionType::Artists),
            vec![Play, Enqueue, CreatePlaylist]
        );
    }

    #[test]
    fn capabilities_and_can_run() {
        use DirectoryBatchAction::*;
        let caps = resolve_directory_batch_capabilities(DirectorySelectionType::Folders, 3, None);
        assert!(caps.can_use_tracks);
        assert!(can_run_directory_batch_action(&caps, Play));
        assert!(can_run_directory_batch_action(&caps, Remove));
        // Root actions pass the pure gate (the row decides by pending/args).
        assert!(can_run_directory_batch_action(&caps, RescanRoot));
        let empty = resolve_directory_batch_capabilities(DirectorySelectionType::Folders, 0, None);
        assert!(!can_run_directory_batch_action(&empty, Play));
        assert!(!can_run_directory_batch_action(&empty, CreatePlaylist));
        let pending = resolve_directory_batch_capabilities(
            DirectorySelectionType::Folders,
            3,
            Some(DirectoryBatchPending { action: Remove, root_path: None }),
        );
        assert!(!pending.can_use_tracks);
        assert!(!can_run_directory_batch_action(&pending, Enqueue));
        // Albums never expose folder actions.
        let albums = resolve_directory_batch_capabilities(DirectorySelectionType::Albums, 3, None);
        assert!(!can_run_directory_batch_action(&albums, Remove));
    }

    #[test]
    fn dispatch_decision() {
        use DirectoryBatchAction::*;
        use DirectoryBatchDispatch as D;
        assert_eq!(directory_batch_dispatch(DirectorySelectionType::Folders, Play, None), D::Play);
        assert_eq!(
            directory_batch_dispatch(DirectorySelectionType::Folders, CreatePlaylist, Some("  ")),
            D::Unsupported
        );
        assert_eq!(
            directory_batch_dispatch(DirectorySelectionType::Folders, CreatePlaylist, Some("mix")),
            D::CreatePlaylist
        );
        assert_eq!(directory_batch_dispatch(DirectorySelectionType::Folders, RescanRoot, None), D::Unsupported);
        assert_eq!(
            directory_batch_dispatch(DirectorySelectionType::Folders, RescanRoot, Some("root")),
            D::RescanRoot
        );
        // Unsupported on the section: no controller round-trip.
        assert_eq!(directory_batch_dispatch(DirectorySelectionType::Albums, Remove, None), D::Unsupported);
        assert_eq!(directory_batch_dispatch(DirectorySelectionType::Artists, ClearIgnore, Some("x")), D::Unsupported);
    }

    // --- search / visibility ---

    #[test]
    fn search_matches_all_terms_in_any_field() {
        let mut it = item("x", "Alpha Live", "folder", &[]);
        it.description = Some("recorded at budokan".into());
        assert!(matches_directory_search(&it, "alpha budokan"));
        assert!(matches_directory_search(&it, "LIVE"));
        assert!(!matches_directory_search(&it, "alpha omega"));
        assert!(matches_directory_search(&it, ""));
        assert!(matches_directory_search(&it, "   "));
    }

    #[test]
    fn visibility_rules() {
        let playlist = item("p", "pl", "playlist", &[]);
        let folder = item("f", "fold", "folder", &[]);
        // Folders are not hideable.
        assert!(!is_hideable_directory_item(folder.type_.as_deref(), folder.hideable));
        assert!(is_hideable_directory_item(playlist.type_.as_deref(), playlist.hideable));
        // Explicit override wins.
        assert!(is_hideable_directory_item(Some("folder"), Some(true)));
        assert!(!is_hideable_directory_item(Some("playlist"), Some(false)));
        let hidden = set(&["p"]);
        assert!(is_directory_item_hidden(&playlist, &hidden));
        // Even with the id hidden, a non-hideable item does not count hidden.
        let hidden_f = set(&["f"]);
        assert!(!is_directory_item_hidden(&folder, &hidden_f));
        let items = vec![playlist.clone(), folder.clone()];
        assert_eq!(filter_directory_by_visibility(&items, &hidden, DirectoryVisibilityMode::Manage).len(), 2);
        assert_eq!(
            filter_directory_by_visibility(&items, &hidden, DirectoryVisibilityMode::Browse)
                .iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            vec!["f"]
        );
        assert_eq!(
            filter_directory_by_visibility(&items, &hidden, DirectoryVisibilityMode::ManageHiddenOnly)
                .iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            vec!["p"]
        );
    }

    #[test]
    fn index_mapping_falls_back() {
        let items: Vec<DirectoryItem> = (0..4).map(|i| item(&format!("i{i}"), "n", "playlist", &[])).collect();
        let visible = vec![items[0].clone(), items[2].clone()];
        assert_eq!(resolve_visible_directory_index(&items, &visible, 2), 1);
        assert_eq!(resolve_visible_directory_index(&items, &visible, 1), 0);
        assert_eq!(resolve_source_directory_index(&items, &visible, 1), Some(2));
        assert_eq!(resolve_source_directory_index(&items, &visible, 5), None);
    }

    #[test]
    fn hidden_collections_roundtrip() {
        let raw = serde_json::json!({
            "local": ["a", "b", 3, null],
            "online:netease": "not-an-array",
        });
        let table = parse_hidden_collections(&raw);
        assert_eq!(table.get("local").unwrap(), &vec!["a".to_string(), "b".to_string()]);
        assert_eq!(table.get("online:netease").unwrap(), &Vec::<String>::new());
        assert!(parse_hidden_collections(&serde_json::json!([1, 2])).is_empty());
        assert!(parse_hidden_collections(&serde_json::Value::Null).is_empty());

        let table = set_hidden_collection(&table, "local", "c", true);
        assert_eq!(table.get("local").unwrap().last().unwrap(), "c");
        // Same state: table unchanged (same content).
        let same = set_hidden_collection(&table, "local", "c", true);
        assert_eq!(same, table);
        // Unhide keeps the scope array.
        let unhidden = set_hidden_collection(&table, "local", "a", false);
        assert_eq!(unhidden.get("local").unwrap(), &vec!["b".to_string(), "c".to_string()]);
        let toggled = toggle_hidden_collection(&unhidden, "local", "b");
        assert!(!toggled.get("local").unwrap().contains(&"b".to_string()));
        assert_eq!(online_hidden_scope("netease"), "online:netease");
    }

    // --- directory items ---

    #[test]
    fn home_card_mapping_and_folder_label() {
        let real = home_card_to_directory_item(
            "1", "rock", Some("folder"), None, None, None, None, None, false,
        );
        assert_eq!(real.path.as_deref(), Some("rock"));
        assert_eq!(real.description.as_deref(), Some("rock"));
        assert_eq!(resolve_directory_folder_label(&real), "rock");
        let virtual_ = home_card_to_directory_item(
            "2", "全部歌曲", Some("folder"), None, None, None, None, None, true,
        );
        assert_eq!(virtual_.path, None);
        assert_eq!(resolve_directory_folder_label(&virtual_), "全部歌曲");
        let album = home_card_to_directory_item(
            "3", "alb", Some("album"), None, Some("desc".into()), None, None, None, false,
        );
        assert_eq!(album.description.as_deref(), Some("desc"));
        assert_eq!(resolve_directory_folder_label(&album), "");
    }

    // --- tree rows ---

    #[test]
    fn rows_flat_without_trees() {
        let items = vec![item("a", "A", "playlist", &[])];
        let rows = resolve_directory_rows(&items, None, "", None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key(), "item:a");
    }

    #[test]
    fn rows_tree_places_items_and_loose_first() {
        let root = root_with_child();
        let items = vec![
            folder_item("vroot", "全部歌曲", "", &[]),
            folder_item("root", "root", "root", &["1"]),
            folder_item("child", "child", "root/child", &["2"]),
        ];
        let mut items = items;
        items[0].is_virtual = true;
        items[0].path = None;
        let rows = resolve_directory_rows(&items, Some(&[root]), "", None);
        // Loose virtual item first, then the tree: root (item) then child.
        assert_eq!(rows[0].key(), "item:vroot");
        assert_eq!(rows[1].key(), "item:root");
        assert_eq!(rows[2].key(), "item:child");
        // Child's parent key is the root row key.
        match &rows[2] {
            DirectoryRow::Item { parent_key, depth, .. } => {
                assert_eq!(parent_key.as_deref(), Some("item:root"));
                assert_eq!(*depth, 1);
            }
            _ => panic!("expected item row"),
        }
        // Collapsing the root hides the child but does not make it loose.
        let collapsed = set(&["root:root"]);
        let rows = resolve_directory_rows(&items, Some(&[root_with_child()]), "", Some(&collapsed));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].key(), "item:vroot");
        assert_eq!(rows[1].key(), "item:root");
    }

    // --- surface actions ---

    #[test]
    fn surface_actions_mirror_panel() {
        use DirectorySurfaceAction::*;
        let caps = resolve_directory_batch_capabilities(DirectorySelectionType::Folders, 3, None);
        let actions = resolve_directory_surface_actions(Some(&caps), 1, 4, 2, false, None);
        assert_eq!(
            actions,
            vec![PlaySelection, EnqueueSelection, CreatePlaylist, RemoveSelection, SelectAll, ClearSelection]
        );
        // Everything selected: no select-all.
        let actions = resolve_directory_surface_actions(Some(&caps), 4, 4, 4, false, None);
        assert!(!actions.contains(&SelectAll));
        assert!(actions.contains(&ClearSelection));
        // No batching: hidden management only.
        let actions = resolve_directory_surface_actions(None, 0, 0, 0, true, None);
        assert_eq!(actions, vec![ManageHidden]);
        let focused = DirectoryFocusedTarget { hideable: true, ..Default::default() };
        let actions = resolve_directory_surface_actions(None, 0, 0, 0, true, Some(&focused));
        assert_eq!(actions, vec![ManageHidden, ToggleHidden]);
        let actions = resolve_directory_surface_actions(None, 0, 0, 0, false, Some(&focused));
        assert!(actions.is_empty());
        // Root actions need focus and no pending.
        let focused = DirectoryFocusedTarget {
            hideable: false,
            root_path: Some("root".into()),
            ignored_path: Some("root/ign".into()),
        };
        let actions = resolve_directory_surface_actions(Some(&caps), 1, 4, 2, false, Some(&focused));
        assert!(actions.contains(&RescanRoot) && actions.contains(&RemoveRoot) && actions.contains(&ClearIgnore));
        let pending = resolve_directory_batch_capabilities(
            DirectorySelectionType::Folders,
            3,
            Some(DirectoryBatchPending { action: DirectoryBatchAction::RescanRoot, root_path: Some("root".into()) }),
        );
        let actions = resolve_directory_surface_actions(Some(&pending), 1, 4, 2, false, Some(&focused));
        assert!(!actions.contains(&RescanRoot));
        // Declared filtering.
        let declared: HashSet<String> = ["directory-play-selection", "directory-select"]
            .iter().map(|s| s.to_string()).collect();
        let filtered = filter_declared_directory_surface_actions(&actions, &declared);
        assert!(filtered.iter().all(|a| matches!(a, PlaySelection | SelectAll | ClearSelection)));
    }

    // --- session ---

    #[test]
    fn directory_keys() {
        assert_eq!(
            directory_key(&DirectoryRef::Local { section: "folders".into() }),
            "home:local:folders"
        );
        assert_eq!(
            directory_key(&DirectoryRef::Online { provider_id: "netease".into(), section: "playlists".into() }),
            "home:online:netease:playlists"
        );
        assert_eq!(
            directory_key(&DirectoryRef::Navidrome { section: "albums".into() }),
            "home:navidrome:albums"
        );
    }

    #[test]
    fn session_selection_transforms() {
        let session = DirectorySession::default();
        let session = set_directory_selection(&session, &["a".into(), "b".into()], true);
        assert_eq!(session.selected_ids, vec!["a", "b"]);
        // Selecting again is a no-op preserving positions.
        let same = set_directory_selection(&session, &["a".into()], true);
        assert_eq!(same.selected_ids, vec!["a", "b"]);
        // New ids append, duplicates in input dedupe.
        let more = set_directory_selection(&session, &["c".into(), "c".into(), "a".into()], true);
        assert_eq!(more.selected_ids, vec!["a", "b", "c"]);
        // Toggle off then on.
        let toggled = toggle_directory_selection(&more, "b");
        assert_eq!(toggled.selected_ids, vec!["a", "c"]);
        let retoggled = toggle_directory_selection(&toggled, "b");
        assert_eq!(retoggled.selected_ids, vec!["a", "c", "b"]);
        // Replace dedupes and keeps order; identical is unchanged.
        let replaced = replace_directory_selection(&more, &["x".into(), "x".into(), "y".into()]);
        assert_eq!(replaced.selected_ids, vec!["x", "y"]);
        // Deselect a batch.
        let deselected = set_directory_selection(&replaced, &["x".into()], false);
        assert_eq!(deselected.selected_ids, vec!["y"]);
        assert!(!has_directory_session_state(&DirectorySession::default()));
        assert!(has_directory_session_state(&deselected));
    }

    #[test]
    fn visibility_mode_toggles() {
        assert_eq!(toggle_manage_hidden_mode(DirectoryVisibilityMode::Browse), DirectoryVisibilityMode::Manage);
        assert_eq!(toggle_manage_hidden_mode(DirectoryVisibilityMode::Manage), DirectoryVisibilityMode::Browse);
        assert_eq!(
            toggle_manage_hidden_mode(DirectoryVisibilityMode::ManageHiddenOnly),
            DirectoryVisibilityMode::Browse
        );
        assert_eq!(
            toggle_hidden_only_mode(DirectoryVisibilityMode::Manage),
            DirectoryVisibilityMode::ManageHiddenOnly
        );
        assert_eq!(
            toggle_hidden_only_mode(DirectoryVisibilityMode::ManageHiddenOnly),
            DirectoryVisibilityMode::Manage
        );
        assert_eq!(toggle_hidden_only_mode(DirectoryVisibilityMode::Browse), DirectoryVisibilityMode::Browse);
    }
}
