//! The local directory tree panel's host inputs and session state, assembling the pieces
//! upstream spreads across `useLibraryHomeLocal` / `useLocalDirectoryTrees` /
//! `directorySession.ts`: the folders directory's display items and trees derive from the
//! same scan rows the wall groups from, and the session holds the selection / collapsed /
//! panel-open state the rows and batch actions read.
//!
//! Upstream keys folder items by the scan's `folderName` (a root-name-prefixed path); the
//! port derives the same identity from the track's file path below its longest-prefix import
//! root, `<root-name>/<subfolders>` — exactly the path shape the snapshot-backed
//! `build_directory_trees_from_snapshots` gives its nodes, so items and nodes match on
//! upstream's normalized-path rule.

use std::collections::HashSet;

use folia_library::directory::{DirectoryItem, DirectoryNode, build_directory_trees_from_snapshots};
use folia_ui_rune::collection::CollectionTrack;

use crate::directory_batch_host::LocalDirectoryBatchHost;

/// Upstream `LOCAL_ALL_SONGS_ID` — the virtual all-songs entry of the folders directory.
pub const LOCAL_ALL_SONGS_DIRECTORY_ID: &str = "folder-__all-songs__";

/// A track's folder path in the tree's shape: the import root's folder name followed by
/// the subfolder chain below the root. Tracks outside every root have no directory path.
pub fn track_folder_path(file_path: &str, roots: &[String]) -> Option<String> {
    let normalized_file = file_path.replace('\\', "/").trim_matches('/').to_string();
    let root = roots
        .iter()
        .map(|root| root.replace('\\', "/").trim_matches('/').to_string())
        .filter(|root| normalized_file == *root || normalized_file.starts_with(&format!("{root}/")))
        .max_by_key(|root| root.len())?;
    let root_name = std::path::Path::new(&root)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| root.clone());
    let relative = normalized_file[root.len()..].trim_matches('/').to_string();
    let mut segments: Vec<&str> = relative.split('/').collect();
    segments.pop();
    let mut path = root_name;
    for segment in segments.into_iter().filter(|segment| !segment.is_empty()) {
        path = format!("{path}/{segment}");
    }
    Some(path)
}

/// The folders directory's inputs: one item per folder that directly holds tracks (plus
/// the virtual all-songs entry, upstream's leading card), and the folder trees.
/// `rows` are the collection rows the wall groups from; `file_path` must be the scan's
/// absolute path for the derivation to line up with the roots.
pub fn build_local_directory_inputs(
    rows: &[CollectionTrack],
    roots: &[String],
    snapshots: &std::collections::HashMap<String, folia_library::snapshot::RootSnapshot>,
    all_songs_name: &str,
) -> (Vec<DirectoryItem>, Vec<DirectoryNode>) {
    let tracks: Vec<(String, String)> = rows
        .iter()
        .filter_map(|row| row.file_path.clone().map(|path| (row.id.to_string(), path)))
        .collect();
    let trees = build_directory_trees_from_snapshots(snapshots, roots, &tracks);

    // Group the tracks by their tree-path folder, in first-seen order — the batch scope
    // re-sorts by display order anyway, so stable grouping is all that matters here.
    let mut order: Vec<String> = Vec::new();
    let mut by_folder: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let mut all_ids: Vec<String> = Vec::new();
    for row in rows {
        let id = row.id.to_string();
        let Some(file_path) = row.file_path.as_deref() else { continue };
        all_ids.push(id.clone());
        let Some(folder) = track_folder_path(file_path, roots) else { continue };
        if !by_folder.contains_key(&folder) {
            order.push(folder.clone());
        }
        by_folder.entry(folder).or_default().push(id);
    }

    let mut items: Vec<DirectoryItem> = Vec::new();
    // Upstream's virtual all-songs card leads the folders directory; it never carries a
    // path, so tree matching skips it and it rows before the tree exactly as upstream's
    // loose items do.
    if !all_ids.is_empty() {
        items.push(DirectoryItem {
            id: LOCAL_ALL_SONGS_DIRECTORY_ID.to_owned(),
            name: all_songs_name.to_owned(),
            type_: Some("folder".to_owned()),
            path: None,
            description: Some(all_songs_name.to_owned()),
            summary: None,
            track_count: Some(all_ids.len() as f64),
            track_ids: Some(all_ids),
            cover_url: None,
            is_virtual: true,
            hideable: None,
        });
    }
    for folder in order {
        let ids = by_folder.get(&folder).cloned().unwrap_or_default();
        let leaf = folder.rsplit('/').next().unwrap_or(&folder).to_owned();
        items.push(DirectoryItem {
            id: format!("folder-{folder}"),
            name: leaf,
            type_: Some("folder".to_owned()),
            path: Some(folder.clone()),
            description: Some(folder),
            summary: None,
            track_count: Some(ids.len() as f64),
            track_ids: Some(ids),
            cover_url: None,
            is_virtual: false,
            hideable: None,
        });
    }
    (items, trees)
}

/// The directory panel's session: upstream `directorySession` — selection lives by stable
/// item id, collapsed ids reset when the directory changes, and the batch host carries the
/// pending action the rows and actions read. One panel instance exists per local folders
/// directory; the port keeps exactly one local library, so a single session suffices.
#[derive(Default)]
pub struct DirectoryPanelState {
    pub open: bool,
    pub selected_ids: HashSet<String>,
    pub collapsed_ids: HashSet<String>,
    pub host: LocalDirectoryBatchHost,
}

impl DirectoryPanelState {
    /// Upstream toggleDirectorySelection: one item in or out of the selection.
    pub fn toggle_selected(&mut self, item_id: &str) {
        if !self.selected_ids.insert(item_id.to_owned()) {
            self.selected_ids.remove(item_id);
        }
    }

    /// Upstream setDirectorySelection: a target row's ids join or leave together —
    /// the tri-state cycle lands here from the row targets.
    pub fn set_selected(&mut self, ids: &[String], selected: bool) {
        for id in ids {
            if selected {
                self.selected_ids.insert(id.clone());
            } else {
                self.selected_ids.remove(id);
            }
        }
    }

    /// Upstream replaceSelection (select-all): the selection becomes exactly these ids.
    pub fn replace_selection(&mut self, ids: &[String]) {
        self.selected_ids = ids.iter().cloned().collect();
    }

    pub fn clear_selection(&mut self) {
        self.selected_ids.clear();
    }

    /// Upstream's collapsed-toggle: expanded by default, so the first toggle collapses.
    pub fn toggle_collapsed(&mut self, node_id: &str) {
        if !self.collapsed_ids.insert(node_id.to_owned()) {
            self.collapsed_ids.remove(node_id);
        }
    }

    /// Closing the panel (leaving batch mode) drops the forms and the selection with it —
    /// upstream's panel close effect.
    pub fn close(&mut self) {
        self.open = false;
        self.clear_selection();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, file_path: &str) -> CollectionTrack {
        CollectionTrack {
            id,
            title: String::new(),
            artist: None,
            album: None,
            duration: 0.0,
            cover: None,
            file_name: None,
            file_path: Some(file_path.to_owned()),
            file_last_modified: None,
            disc_number: None,
            track_number: None,
            aliases: Vec::new(),
            translated_names: Vec::new(),
            liked: false,
            online: None,
            artists: Vec::new(),
            cover_url: None,
            listen_count: None,
        }
    }

    #[test]
    fn folder_paths_follow_the_tree_shape() {
        let roots = vec!["D:/Music".to_owned()];
        assert_eq!(
            track_folder_path("D:/Music/rock/a.mp3", &roots).as_deref(),
            Some("Music/rock")
        );
        assert_eq!(track_folder_path("D:/Music/top.mp3", &roots).as_deref(), Some("Music"));
        assert_eq!(track_folder_path("E:/elsewhere/b.mp3", &roots), None);
    }

    #[test]
    fn items_key_by_tree_path_and_match_nodes() {
        let roots = vec!["D:/Music".to_owned()];
        let rows = vec![
            row(1, "D:/Music/rock/a.mp3"),
            row(2, "D:/Music/rock/b.mp3"),
            row(3, "D:/Music/jazz/c.mp3"),
        ];
        let snap = |name: &str, rel: &str| folia_library::snapshot::SnapshotNode {
            name: name.to_owned(), relative_path: rel.to_owned(), ignored: false, children: vec![],
        };
        let mut rock = snap("rock", "Music/rock");
        rock.children = vec![];
        let tree = folia_library::snapshot::SnapshotNode {
            name: "Music".to_owned(), relative_path: "Music".to_owned(), ignored: false,
            children: vec![snap("jazz", "Music/jazz"), rock],
        };
        let snapshots = std::collections::HashMap::from([(
            "D:/Music".to_owned(),
            folia_library::snapshot::RootSnapshot { scanned_at: 1, ignored_paths: vec![], tree },
        )]);
        let (items, trees) = build_local_directory_inputs(&rows, &roots, &snapshots, "All songs");
        // Virtual all-songs leads, then one item per folder with direct tracks.
        assert_eq!(items[0].id, LOCAL_ALL_SONGS_DIRECTORY_ID);
        assert!(items[0].is_virtual);
        assert_eq!(items[0].track_ids.as_ref().unwrap().len(), 3);
        let rock = items.iter().find(|item| item.path.as_deref() == Some("Music/rock")).expect("rock item");
        assert_eq!(rock.track_ids.as_ref().unwrap().len(), 2);
        // The item path normalizes onto the tree node's path exactly as upstream's matching.
        let rock_node = trees[0].children.iter().find(|node| node.name == "rock").expect("rock node");
        assert_eq!(rock_node.path, "Music/rock");
    }

    #[test]
    fn session_cycles_selection_and_collapse() {
        let mut session = DirectoryPanelState::default();
        session.toggle_selected("folder-Music/rock");
        assert!(session.selected_ids.contains("folder-Music/rock"));
        session.toggle_selected("folder-Music/rock");
        assert!(session.selected_ids.is_empty());
        session.set_selected(&["a".to_owned(), "b".to_owned()], true);
        session.set_selected(&["a".to_owned()], false);
        assert_eq!(session.selected_ids.len(), 1);
        session.replace_selection(&["z".to_owned()]);
        assert_eq!(session.selected_ids.len(), 1);
        session.toggle_collapsed("node-1");
        assert!(session.collapsed_ids.contains("node-1"));
        session.close();
        assert!(!session.open);
        assert!(session.selected_ids.is_empty());
    }
    #[test]
    fn panel_instance_projects_rows_and_runs_selection() {
        use folia_shell_rune::shared::ShellShared;
        let mut state = crate::state::AppState::new(ShellShared::new());
        // A temp library database whose import root is a real scanned folder tree, so the
        // scan snapshot driving the panel is the genuine article.
        let dir = std::env::temp_dir().join(format!("folia-panel-test-{}", std::process::id()));
        let root = dir.join("Music");
        std::fs::create_dir_all(root.join("rock")).unwrap();
        std::fs::create_dir_all(root.join("jazz")).unwrap();
        std::fs::write(root.join("rock").join("a.mp3"), b"x").unwrap();
        std::fs::write(root.join("rock").join("b.mp3"), b"x").unwrap();
        std::fs::write(root.join("jazz").join("c.mp3"), b"x").unwrap();
        let db = dir.join("test.db");
        let mut library = folia_library::Library::open(&db).unwrap();
        library.add_folder(&root).unwrap();
        library.scan().unwrap();
        drop(library);
        state.library_db = Some(db.clone());
        let root_key = root.to_string_lossy().replace('\\', "/");
        state.library_rows = vec![
            row(1, &format!("{root_key}/rock/a.mp3")),
            row(2, &format!("{root_key}/rock/b.mp3")),
            row(3, &format!("{root_key}/jazz/c.mp3")),
        ];

        // Closed panel projects nothing; opening it does.
        assert!(state.directory_panel_rows().is_none());
        state.directory_panel_open();
        let (rows, targets) = state.directory_panel_rows().expect("rows when open");
        assert!(!rows.is_empty());
        // The all-songs virtual row leads; folder rows carry their tree depth.
        assert!(rows.iter().any(|row| row.key == "item:folder-__all-songs__"), "virtual all-songs row present: {:?}", rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>());
        let rock_key = format!("item:folder-Music/rock");
        assert!(targets.contains_key(&rock_key), "rock row target exists: {:?}", targets.keys().collect::<Vec<_>>());

        // Selecting a row target joins its ids; batch capabilities answer the scope.
        state.directory_row_select(&rock_key);
        assert!(state.directory_panel.selected_ids.contains("folder-Music/rock"));
        let capabilities = state.directory_batch_capabilities();
        assert!(capabilities.can_use_tracks);
        assert_eq!(capabilities.actions.len(), 7);
        let context = state.directory_batch_context();
        assert_eq!(context.track_ids.len(), 2);

        // Select-all covers the folder items too.
        state.directory_select_all();
        let context = state.directory_batch_context();
        assert_eq!(context.track_ids.len(), 3);
        state.directory_panel_close();
        assert!(state.directory_panel.selected_ids.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

}

// ---------- The panel instance on AppState ----------

use crate::state::AppState;
use folia_library::directory::{
    DirectoryBatchCapabilities, DirectoryBatchContext, DirectorySelectionType,
    resolve_directory_batch_context, resolve_directory_batch_actions,
};
use folia_ui_rune::bravais::{
    BravaisDirectoryRow, BravaisDirectoryRowTarget, LibraryDirectoryItemInput, LibraryDirectoryNode as UiDirectoryNode,
    project_directory_rows,
};

/// Convert the library crate's node into the ui crate's projection input — the two crates
/// carry parallel contract types exactly as upstream's core and suite layers do.
fn ui_node(node: &DirectoryNode) -> UiDirectoryNode {
    UiDirectoryNode {
        id: node.id.clone(),
        name: node.name.clone(),
        path: node.path.clone(),
        root_path: if node.root_path.is_empty() { None } else { Some(node.root_path.clone()) },
        depth: node.depth,
        direct_track_count: node.direct_track_count as u64,
        total_track_count: node.total_track_count as u64,
        ignored: node.ignored,
        children: node.children.iter().map(ui_node).collect(),
    }
}

fn ui_item(item: &DirectoryItem) -> LibraryDirectoryItemInput {
    LibraryDirectoryItemInput {
        id: item.id.clone(),
        name: item.name.clone(),
        path: item.path.clone(),
        description: item.description.clone(),
        summary: item.summary.clone(),
        track_count: item.track_count.map(|count| count as u64),
        is_virtual: item.is_virtual,
    }
}

impl AppState {
    /// The folders directory's live inputs, rebuilt from the scan rows — cheap enough at
    /// library sizes and always consistent with what the wall groups.
    pub fn directory_panel_inputs(&self) -> (Vec<DirectoryItem>, Vec<DirectoryNode>) {
        let roots = self.directory_import_roots();
        let snapshots = self.directory_snapshots();
        let all_songs = self.i18n.t("localMusic.allSongs");
        let all_songs = if all_songs == "localMusic.allSongs" { "All songs".to_owned() } else { all_songs.to_string() };
        build_local_directory_inputs(&self.library_rows, &roots, &snapshots, &all_songs)
    }

    /// The panel's rows when it is open — upstream useBravaisDirectoryPanel's projected
    /// rows plus the per-row selection targets. None while the panel is closed.
    pub fn directory_panel_rows(&self) -> Option<(Vec<BravaisDirectoryRow>, std::collections::HashMap<String, BravaisDirectoryRowTarget>)> {
        if !self.directory_panel.open {
            return None;
        }
        let (items, trees) = self.directory_panel_inputs();
        let ui_items: Vec<LibraryDirectoryItemInput> = items.iter().map(ui_item).collect();
        let ui_trees: Vec<UiDirectoryNode> = trees.iter().map(ui_node).collect();
        let collapsed: HashSet<String> = self.directory_panel.collapsed_ids.iter().cloned().collect();
        let selected: HashSet<String> = self.directory_panel.selected_ids.iter().cloned().collect();
        let rows = project_directory_rows(
            &ui_items,
            Some(&ui_trees),
            "",
            &collapsed,
            &selected,
            "ignored",
            |count| format!("{count} direct"),
            |selected, total| format!("{selected}/{total}"),
            |count| format!("{count} tracks"),
        );
        Some(rows)
    }

    /// The batch capabilities the panel's actions read — upstream
    /// resolveDirectoryBatchCapabilities: actions for the folders section, the pending
    /// action, and whether track-scope actions can run right now.
    pub fn directory_batch_capabilities(&self) -> DirectoryBatchCapabilities {
        let (_, _, _, track_ids) = self.directory_batch_scope();
        DirectoryBatchCapabilities {
            actions: resolve_directory_batch_actions(DirectorySelectionType::Folders),
            pending: self.directory_panel.host.pending().cloned(),
            can_use_tracks: !track_ids.is_empty() && self.directory_panel.host.pending().is_none(),
        }
    }

    /// The batch scope parts: visible items, display items, selected context items, and
    /// the deduplicated scope track ids. Hidden entries never apply to the folders
    /// directory upstream (folders are not hideable), so visibility passes an empty set.
    pub fn directory_batch_scope(&self) -> (Vec<DirectoryItem>, Vec<DirectoryItem>, Vec<DirectoryItem>, Vec<String>) {
        let (items, _) = self.directory_panel_inputs();
        let scope = folia_library::directory::resolve_directory_batch_scope(
            &items,
            &HashSet::new(),
            folia_library::directory::DirectoryVisibilityMode::Browse,
            "",
            &self.directory_panel.selected_ids,
        );
        (scope.visible_items, scope.display_items, scope.context.items, scope.context.track_ids)
    }

    /// The controller's context for a batch run right now.
    pub fn directory_batch_context(&self) -> DirectoryBatchContext {
        let (_, display, _, _) = self.directory_batch_scope();
        let (items, track_ids) = { let c = resolve_directory_batch_context(&display, &self.directory_panel.selected_ids); (c.items, c.track_ids) };
        DirectoryBatchContext { items, track_ids }
    }

    /// A row's selection click — upstream the checkbox applies the row's target ids
    /// joining or leaving together (the tri-state cycle lives in the projection).
    pub fn directory_row_select(&mut self, row_key: &str) {
        let Some((_, targets)) = self.directory_panel_rows() else { return };
        let Some(target) = targets.get(row_key) else { return };
        self.directory_panel.set_selected(&target.ids, target.selected);
    }

    /// A row body activation on an expandable node — upstream toggles the collapse.
    pub fn directory_row_toggle_expand(&mut self, node_id: &str) {
        self.directory_panel.toggle_collapsed(node_id);
    }

    /// Upstream select-all: every display item joins the selection.
    pub fn directory_select_all(&mut self) {
        let (_, display, _, _) = self.directory_batch_scope();
        let ids: Vec<String> = display.iter().map(|item| item.id.clone()).collect();
        self.directory_panel.replace_selection(&ids);
    }

    /// Run one batch action through the controller — the panel's button entry.
    pub fn directory_batch_run(
        &mut self,
        action: folia_library::directory::DirectoryBatchAction,
        arg: Option<&str>,
    ) -> crate::directory_batch_host::BatchResult {
        let context = self.directory_batch_context();
        self.run_directory_batch_action(action, &context, arg)
    }

    /// Open the panel — upstream entering the directory's batch mode.
    pub fn directory_panel_open(&mut self) {
        self.directory_panel.open = true;
    }

    pub fn directory_panel_close(&mut self) {
        self.directory_panel.close();
    }
}
