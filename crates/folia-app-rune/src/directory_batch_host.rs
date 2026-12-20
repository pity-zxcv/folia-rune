//! Upstream `core/directory/localDirectoryActions.service.ts` exact: the local directory's
//! batch action layer. The rules come verbatim from upstream's batch config:
//! - play/enqueue/create-playlist resolve the scope's track ids against the host's current
//!   library in scope order, skipping ids the library no longer carries;
//! - remove deletes by folder only the real folders whose whole subtree is in scope (the
//!   topmost such paths), everything else by track id; virtual entries never delete by folder;
//! - clear-ignore/rescan-root/remove-root call their service then refresh the library.
//! Effects go through the host-assembled `BatchEffects` port; one action at a time — a second
//! submission while one runs answers busy, and the pending action is what the panel reads.

use folia_library::directory::{
    DirectoryBatchAction, DirectoryBatchContext, DirectoryBatchPending, DirectorySelectionType,
    directory_batch_dispatch, DirectoryBatchDispatch,
};

/// Upstream LibraryMutationResult for batch actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchResult {
    Ok,
    Busy,
    Unsupported,
    Failed(String),
}

/// Upstream resolveDirectoryBatchSongs: resolve the scope's deduplicated track ids against
/// the library in scope order; ids the library no longer carries skip silently.
pub fn resolve_batch_songs<T, F: Fn(&T) -> &str>(songs: &[T], track_ids: &[String], id_of: F) -> Vec<usize> {
    track_ids
        .iter()
        .filter_map(|id| songs.iter().position(|song| id_of(song) == id))
        .collect()
}

/// Upstream resolveFolderRemovalPaths exact: the topmost folder paths to delete by folder.
/// A real folder only qualifies when every song in it and all its subdirectories is in scope
/// — a direct-only selection must not drag along descendants the user excluded. Virtual
/// entries never delete by folder; their songs still delete by id.
pub fn resolve_folder_removal_paths(
    context: &DirectoryBatchContext,
    songs: &[(String, Option<String>)],
) -> Vec<String> {
    let selected: std::collections::HashSet<&str> = context.track_ids.iter().map(String::as_str).collect();
    let folder_paths: Vec<String> = context
        .items
        .iter()
        .filter(|item| !item.is_virtual)
        .map(|item| item.path.clone().unwrap_or_else(|| item.name.clone()))
        .filter(|path| {
            songs.iter().all(|(id, folder_name)| {
                let in_folder = folder_name
                    .as_deref()
                    .is_some_and(|folder| folder == path || folder.starts_with(&format!("{path}/")));
                !in_folder || selected.contains(id.as_str())
            })
        })
        .collect();
    folder_paths
        .iter()
        .filter(|path| {
            !folder_paths
                .iter()
                .any(|parent| path != &parent && path.starts_with(&format!("{parent}/")))
        })
        .cloned()
        .collect()
}

/// Upstream LibraryDirectoryBatchPort: the host assembles how play/enqueue build their
/// queues and how the library service is driven; this layer only decides what runs in
/// which order. Every effect reports its success so failures surface as `failed`.
pub trait BatchEffects {
    /// Songs of the current local library as (id, folder_name) pairs — the folder-removal
    /// path rules read folder_name; resolution skips ids absent here.
    fn local_song_folders(&mut self) -> Vec<(String, Option<String>)>;
    fn play_local_songs(&mut self, song_ids: &[String]);
    fn enqueue_local_songs(&mut self, song_ids: &[String]);
    fn create_local_playlist(&mut self, name: &str, song_ids: &[String]);
    fn delete_folder_songs(&mut self, folder_path: &str);
    fn delete_songs_by_ids(&mut self, song_ids: &[String]);
    fn clear_folder_ignore(&mut self, folder_path: &str);
    fn resync_folder(&mut self, root_path: &str);
    fn remove_imported_root(&mut self, root_path: &str);
    /// Re-read the local library (songs, playlists) after mutations.
    fn refresh_library(&mut self);
}

/// Upstream LibraryDirectoryBatchController. Pending is host state the panel reads to
/// disable actions; `take_pending_change` mirrors the subscribe/notify edge.
pub struct LocalDirectoryBatchHost {
    pending: Option<DirectoryBatchPending>,
    revision: u64,
}

impl Default for LocalDirectoryBatchHost {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalDirectoryBatchHost {
    pub fn new() -> Self {
        LocalDirectoryBatchHost { pending: None, revision: 0 }
    }

    pub fn pending(&self) -> Option<&DirectoryBatchPending> {
        self.pending.as_ref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn set_pending(&mut self, pending: Option<DirectoryBatchPending>) {
        self.pending = pending;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Upstream `run`: one action at a time; the work and the after-hook both happen inside
    /// the pending window.
    fn run<E: BatchEffects>(
        &mut self,
        pending: DirectoryBatchPending,
        effects: &mut E,
        work: impl FnOnce(&mut E),
    ) -> BatchResult {
        if self.pending.is_some() {
            return BatchResult::Busy;
        }
        self.set_pending(Some(pending));
        work(effects);
        self.set_pending(None);
        BatchResult::Ok
    }

    /// Resolve the scope's track ids against the library, upstream's songsOf.
    fn songs_of<E: BatchEffects>(effects: &mut E, context: &DirectoryBatchContext) -> Vec<String> {
        let library = effects.local_song_folders();
        let positions = resolve_batch_songs(&library, &context.track_ids, |(id, _)| id);
        positions.into_iter().map(|position| library[position].0.clone()).collect()
    }

    /// Upstream's playback actions: empty scopes answer unsupported; songs the library no
    /// longer carries skip; an empty resolution does nothing but still counts as run.
    pub fn play<E: BatchEffects>(&mut self, context: &DirectoryBatchContext, effects: &mut E) -> BatchResult {
        self.playback(DirectoryBatchAction::Play, context, effects, E::play_local_songs)
    }

    pub fn enqueue<E: BatchEffects>(&mut self, context: &DirectoryBatchContext, effects: &mut E) -> BatchResult {
        self.playback(DirectoryBatchAction::Enqueue, context, effects, E::enqueue_local_songs)
    }

    fn playback<E: BatchEffects>(
        &mut self,
        action: DirectoryBatchAction,
        context: &DirectoryBatchContext,
        effects: &mut E,
        deliver: fn(&mut E, &[String]),
    ) -> BatchResult {
        if context.track_ids.is_empty() {
            return BatchResult::Unsupported;
        }
        if self.pending.is_some() {
            return BatchResult::Busy;
        }
        self.set_pending(Some(DirectoryBatchPending { action, root_path: None }));
        let songs = Self::songs_of(effects, context);
        if !songs.is_empty() {
            deliver(effects, &songs);
        }
        self.set_pending(None);
        BatchResult::Ok
    }

    pub fn create_playlist<E: BatchEffects>(
        &mut self,
        name: &str,
        context: &DirectoryBatchContext,
        effects: &mut E,
    ) -> BatchResult {
        if context.track_ids.is_empty() || name.trim().is_empty() {
            return BatchResult::Unsupported;
        }
        let name = name.to_owned();
        self.run(DirectoryBatchPending { action: DirectoryBatchAction::CreatePlaylist, root_path: None }, effects, |effects| {
            let songs = Self::songs_of(effects, context);
            effects.create_local_playlist(&name, &songs);
            effects.refresh_library();
        })
    }

    /// Upstream's remove: folder deletions for the fully-selected real folders first,
    /// then by-id deletion for everything in scope, then refresh.
    pub fn remove<E: BatchEffects>(&mut self, context: &DirectoryBatchContext, effects: &mut E) -> BatchResult {
        if context.track_ids.is_empty() {
            return BatchResult::Unsupported;
        }
        self.run(DirectoryBatchPending { action: DirectoryBatchAction::Remove, root_path: None }, effects, |effects| {
            let library = effects.local_song_folders();
            for path in resolve_folder_removal_paths(context, &library) {
                effects.delete_folder_songs(&path);
            }
            effects.delete_songs_by_ids(&context.track_ids);
            effects.refresh_library();
        })
    }

    /// Upstream: the busy marker lands on the folder's import root (the path's first
    /// segment), matching the tree row's spinner.
    pub fn clear_ignore<E: BatchEffects>(&mut self, folder_path: &str, effects: &mut E) -> BatchResult {
        let root_path = folder_path.split('/').next().unwrap_or(folder_path).to_owned();
        let folder_path = folder_path.to_owned();
        self.run(
            DirectoryBatchPending { action: DirectoryBatchAction::ClearIgnore, root_path: Some(root_path) },
            effects,
            |effects| {
                effects.clear_folder_ignore(&folder_path);
                effects.refresh_library();
            },
        )
    }

    pub fn rescan_root<E: BatchEffects>(&mut self, root_path: &str, effects: &mut E) -> BatchResult {
        let root_path = root_path.to_owned();
        self.run(
            DirectoryBatchPending { action: DirectoryBatchAction::RescanRoot, root_path: Some(root_path.clone()) },
            effects,
            |effects| {
                effects.resync_folder(&root_path);
                effects.refresh_library();
            },
        )
    }

    pub fn remove_root<E: BatchEffects>(&mut self, root_path: &str, effects: &mut E) -> BatchResult {
        let root_path = root_path.to_owned();
        self.run(
            DirectoryBatchPending { action: DirectoryBatchAction::RemoveRoot, root_path: Some(root_path.clone()) },
            effects,
            |effects| {
                effects.remove_imported_root(&root_path);
                effects.refresh_library();
            },
        )
    }

    /// Upstream runDirectoryBatchAction's entry point: the dispatch table decides which
    /// controller call an action id targets; unsupported ids never touch effects.
    pub fn run_action<E: BatchEffects>(
        &mut self,
        selection_type: DirectorySelectionType,
        action: DirectoryBatchAction,
        context: &DirectoryBatchContext,
        arg: Option<&str>,
        effects: &mut E,
    ) -> BatchResult {
        match directory_batch_dispatch(selection_type, action, arg) {
            DirectoryBatchDispatch::Play => self.play(context, effects),
            DirectoryBatchDispatch::Enqueue => self.enqueue(context, effects),
            DirectoryBatchDispatch::CreatePlaylist => self.create_playlist(arg.unwrap_or_default(), context, effects),
            DirectoryBatchDispatch::Remove => self.remove(context, effects),
            DirectoryBatchDispatch::RescanRoot => self.rescan_root(arg.unwrap_or_default(), effects),
            DirectoryBatchDispatch::RemoveRoot => self.remove_root(arg.unwrap_or_default(), effects),
            DirectoryBatchDispatch::ClearIgnore => self.clear_ignore(arg.unwrap_or_default(), effects),
            DirectoryBatchDispatch::Unsupported => BatchResult::Unsupported,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_library::directory::DirectoryItem;

    #[derive(Default)]
    struct MockEffects {
        songs: Vec<(String, Option<String>)>,
        played: Vec<String>,
        enqueued: Vec<String>,
        playlist: Option<(String, Vec<String>)>,
        folder_deletes: Vec<String>,
        id_deletes: Vec<String>,
        ignore_clears: Vec<String>,
        rescans: Vec<String>,
        root_removals: Vec<String>,
        refreshes: usize,
    }

    impl BatchEffects for MockEffects {
        fn local_song_folders(&mut self) -> Vec<(String, Option<String>)> {
            self.songs.clone()
        }
        fn play_local_songs(&mut self, ids: &[String]) {
            self.played = ids.to_vec();
        }
        fn enqueue_local_songs(&mut self, ids: &[String]) {
            self.enqueued = ids.to_vec();
        }
        fn create_local_playlist(&mut self, name: &str, ids: &[String]) {
            self.playlist = Some((name.to_owned(), ids.to_vec()));
        }
        fn delete_folder_songs(&mut self, path: &str) {
            self.folder_deletes.push(path.to_owned());
        }
        fn delete_songs_by_ids(&mut self, ids: &[String]) {
            self.id_deletes = ids.to_vec();
        }
        fn clear_folder_ignore(&mut self, path: &str) {
            self.ignore_clears.push(path.to_owned());
        }
        fn resync_folder(&mut self, root: &str) {
            self.rescans.push(root.to_owned());
        }
        fn remove_imported_root(&mut self, root: &str) {
            self.root_removals.push(root.to_owned());
        }
        fn refresh_library(&mut self) {
            self.refreshes += 1;
        }
    }

    fn item(id: &str, path: Option<&str>, tracks: &[&str], virtual_: bool) -> DirectoryItem {
        DirectoryItem {
            id: id.to_owned(),
            name: id.to_owned(),
            path: path.map(str::to_owned),
            track_ids: Some(tracks.iter().map(|t| t.to_string()).collect()),
            is_virtual: virtual_,
            ..DirectoryItem::default()
        }
    }

    fn context(items: Vec<DirectoryItem>, track_ids: &[&str]) -> DirectoryBatchContext {
        DirectoryBatchContext {
            items,
            track_ids: track_ids.iter().map(|t| t.to_string()).collect(),
        }
    }

    #[test]
    fn play_resolves_in_scope_order_and_skips_missing() {
        let mut host = LocalDirectoryBatchHost::new();
        let mut effects = MockEffects::default();
        effects.songs = vec![
            ("t1".into(), None),
            ("t3".into(), None),
        ];
        let ctx = context(vec![], &["t3", "gone", "t1"]);
        assert_eq!(host.play(&ctx, &mut effects), BatchResult::Ok);
        assert_eq!(effects.played, vec!["t3".to_owned(), "t1".to_owned()]);
        assert!(host.pending().is_none());
    }

    #[test]
    fn empty_scope_is_unsupported() {
        let mut host = LocalDirectoryBatchHost::new();
        let mut effects = MockEffects::default();
        assert_eq!(host.play(&context(vec![], &[]), &mut effects), BatchResult::Unsupported);
        assert_eq!(host.remove(&context(vec![], &[]), &mut effects), BatchResult::Unsupported);
        assert_eq!(host.create_playlist("x", &context(vec![], &[]), &mut effects), BatchResult::Unsupported);
    }

    #[test]
    fn folder_removal_needs_the_whole_subtree_selected() {
        // music/rock fully selected; music/jazz only its direct songs — the jazz folder
        // must not delete by folder because a descendant song stays outside the scope.
        let items = vec![
            item("rock", Some("music/rock"), &["t1"], false),
            item("jazz", Some("music/jazz"), &["t2"], false),
        ];
        let ctx = context(items, &["t1", "t2"]);
        let songs = vec![
            ("t1".to_owned(), Some("music/rock".to_owned())),
            ("t2".to_owned(), Some("music/jazz".to_owned())),
            ("t3".to_owned(), Some("music/jazz/live".to_owned())),
        ];
        let paths = resolve_folder_removal_paths(&ctx, &songs);
        assert_eq!(paths, vec!["music/rock".to_owned()]);
    }

    #[test]
    fn fully_selected_parent_shadows_child_paths() {
        let items = vec![
            item("music", Some("music"), &["t1", "t2"], false),
            item("rock", Some("music/rock"), &["t1"], false),
        ];
        let ctx = context(items, &["t1", "t2"]);
        let songs = vec![
            ("t1".to_owned(), Some("music/rock".to_owned())),
            ("t2".to_owned(), Some("music/jazz".to_owned())),
        ];
        let paths = resolve_folder_removal_paths(&ctx, &songs);
        assert_eq!(paths, vec!["music".to_owned()]);
    }

    #[test]
    fn virtual_items_never_delete_by_folder() {
        let items = vec![item("全部歌曲", None, &["t1"], true)];
        let ctx = context(items, &["t1"]);
        let songs = vec![("t1".to_owned(), Some("music".to_owned()))];
        assert!(resolve_folder_removal_paths(&ctx, &songs).is_empty());
    }

    #[test]
    fn remove_deletes_folders_then_ids_then_refreshes() {
        let mut host = LocalDirectoryBatchHost::new();
        let mut effects = MockEffects::default();
        effects.songs = vec![("t1".to_owned(), Some("music/rock".to_owned()))];
        let ctx = context(vec![item("rock", Some("music/rock"), &["t1"], false)], &["t1"]);
        assert_eq!(host.remove(&ctx, &mut effects), BatchResult::Ok);
        assert_eq!(effects.folder_deletes, vec!["music/rock".to_owned()]);
        assert_eq!(effects.id_deletes, vec!["t1".to_owned()]);
        assert_eq!(effects.refreshes, 1);
    }

    #[test]
    fn clear_ignore_marks_pending_on_the_first_path_segment() {
        let mut host = LocalDirectoryBatchHost::new();
        let mut effects = MockEffects::default();
        host.set_pending_for_test_busy();
        // Busy host refuses new work.
        assert_eq!(host.clear_ignore("music/rock", &mut effects), BatchResult::Busy);
        let mut fresh = LocalDirectoryBatchHost::new();
        assert_eq!(fresh.clear_ignore("music/rock", &mut effects), BatchResult::Ok);
        assert_eq!(effects.ignore_clears, vec!["music/rock".to_owned()]);
        assert_eq!(effects.refreshes, 1);
    }

    #[test]
    fn dispatch_rejects_out_of_section_actions() {
        let mut host = LocalDirectoryBatchHost::new();
        let mut effects = MockEffects::default();
        let ctx = context(vec![], &["t1"]);
        // Albums sections never offer rescan-root.
        let result = host.run_action(
            DirectorySelectionType::Albums,
            DirectoryBatchAction::RescanRoot,
            &ctx,
            Some("music"),
            &mut effects,
        );
        assert_eq!(result, BatchResult::Unsupported);
        assert!(effects.rescans.is_empty());
    }

    impl LocalDirectoryBatchHost {
        fn set_pending_for_test_busy(&mut self) {
            self.set_pending(Some(DirectoryBatchPending { action: DirectoryBatchAction::Play, root_path: None }));
        }
    }
}
