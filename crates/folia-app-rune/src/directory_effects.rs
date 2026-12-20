//! The host-assembled `BatchEffects` port for the local directory batch controller —
//! upstream's `createLibraryDirectoryBatchPort`: how play/enqueue build their queues and
//! how the library service is driven lives host-side, the controller only decides what
//! runs in which order. Implemented for `AppState` here so the wiring is one module;
//! the panel activation in the wall calls `run_directory_batch_action`.
//!
//! Documented adaptations:
//! - upstream keys import roots by their display name; the port's roots are absolute
//!   paths and the tree's root nodes carry the leaf name, so root actions resolve the
//!   leaf back to the absolute path before touching the database.
//! - folder deletion resolves to the same track-id deletion the by-id pass uses; the
//!   port's folders are scan-derived, so empty folders vanish with their songs exactly
//!   as upstream's folder-record removal intends.

use crate::directory_batch_host::BatchEffects;
use crate::directory_panel_host::track_folder_path;
use crate::state::AppState;

impl AppState {
    /// The import roots as absolute paths, read fresh — the batch actions run rarely
    /// enough that the tiny table read beats a cache invalidation story.
    pub(crate) fn directory_import_roots(&self) -> Vec<String> {
        self.library_db
            .as_ref()
            .and_then(|db| folia_library::Library::open(db).ok())
            .and_then(|library| library.folders().ok())
            .unwrap_or_default()
            .iter()
            .map(|path| path.to_string_lossy().to_string())
            .collect()
    }

    /// The persisted scan snapshots keyed by absolute root path, read fresh like the roots.
    pub(crate) fn directory_snapshots(&self) -> std::collections::HashMap<String, folia_library::snapshot::RootSnapshot> {
        self.library_db
            .as_ref()
            .and_then(|db| folia_library::Library::open(db).ok())
            .and_then(|library| library.snapshots().ok())
            .unwrap_or_default()
            .into_iter()
            .collect()
    }

    /// Resolve a root node's display name back to its absolute import path.
    /// Longest leaf match wins; ambiguous leaves are a documented approximation.
    fn directory_root_absolute(&self, root_name: &str) -> Option<std::path::PathBuf> {
        self.directory_import_roots()
            .into_iter()
            .filter(|root| {
                std::path::Path::new(root)
                    .file_name()
                    .map(|name| name.to_string_lossy() == root_name)
                    .unwrap_or(false)
            })
            .max_by_key(|root| root.len())
            .map(std::path::PathBuf::from)
    }

    fn directory_resolve_track(&self, id: i64) -> Option<folia_core::Track> {
        self.library_tracks.iter().find(|track| track.id == id).cloned()
    }

    fn directory_spawn_rescan(&self) {
        let (Some(db), Some(cache_dir), Some(slot)) = (self.library_db.clone(), self.cache_dir.clone(), self.library_slot.clone()) else {
            return;
        };
        let wake: rune::Waker = std::sync::Arc::new(|| {
            if let Some(waker) = crate::SCAN_WAKER.get() {
                waker();
            }
        });
        crate::library_host::spawn_scan(db, cache_dir, slot, wake);
    }

    /// The panel's batch entry point: the controller's dispatch decides what runs;
    /// effects land through the `BatchEffects` implementation below. The host is taken
    /// out of the panel state for the duration so the borrow holds — it returns even
    /// when the action refuses, exactly as upstream's controller keeps its identity.
    pub fn run_directory_batch_action(
        &mut self,
        action: folia_library::directory::DirectoryBatchAction,
        context: &folia_library::directory::DirectoryBatchContext,
        arg: Option<&str>,
    ) -> crate::directory_batch_host::BatchResult {
        let mut host = std::mem::take(&mut self.directory_panel.host);
        let result = host.run_action(
            folia_library::directory::DirectorySelectionType::Folders,
            action,
            context,
            arg,
            self,
        );
        self.directory_panel.host = host;
        result
    }
}

impl BatchEffects for AppState {
    fn local_song_folders(&mut self) -> Vec<(String, Option<String>)> {
        let roots = self.directory_import_roots();
        self.library_rows
            .iter()
            .map(|row| {
                let folder = row.file_path.as_deref().and_then(|path| track_folder_path(path, &roots));
                (row.id.to_string(), folder)
            })
            .collect()
    }

    fn play_local_songs(&mut self, song_ids: &[String]) {
        // The scope becomes the queue starting at its first song, upstream's
        // playLocalSongs — the same shape a collection activation builds.
        let ids: Vec<i64> = song_ids.iter().filter_map(|id| id.parse().ok()).collect();
        self.queue_tracks = ids.iter().filter_map(|id| self.directory_resolve_track(*id)).collect();
        self.queue = ids;
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = Some(0);
        self.playback_failures = 0;
        self.playback_failure_forward = true;
        self.play_queue_current();
    }

    fn enqueue_local_songs(&mut self, song_ids: &[String]) {
        // The batch form of upstream's queue-add behavior: current never re-enters,
        // batch duplicates collapse, existing copies move with the insert.
        let batch: Vec<i64> = song_ids.iter().filter_map(|id| id.parse().ok()).collect();
        if batch.is_empty() {
            return;
        }
        let current_id = self.queue_index.and_then(|index| self.queue.get(index)).copied();
        let mut seen = std::collections::HashSet::new();
        let batch: Vec<i64> = batch
            .into_iter()
            .filter(|id| Some(*id) != current_id && seen.insert(*id))
            .collect();
        let batch_set: std::collections::HashSet<i64> = batch.iter().copied().collect();
        let mut queue: Vec<i64> = Vec::new();
        let mut queue_tracks: Vec<folia_core::Track> = Vec::new();
        let mut anchor_shift = 0usize;
        let current_index = self.queue_index;
        for (index, queued) in self.queue.iter().enumerate() {
            if batch_set.contains(queued) {
                if current_index.is_some_and(|anchor| index < anchor) {
                    anchor_shift += 1;
                }
                continue;
            }
            queue.push(*queued);
            if let Some(track) = self.queue_tracks.get(index) {
                queue_tracks.push(track.clone());
            }
        }
        let anchor = current_index.map(|index| index.saturating_sub(anchor_shift));
        let resolved: Vec<folia_core::Track> = batch.iter().filter_map(|id| self.directory_resolve_track(*id)).collect();
        match self.settings.playback.queue_add_behavior {
            folia_store::QueueAddBehavior::Append => {
                queue.extend(batch.iter().copied());
                queue_tracks.extend(resolved);
            }
            folia_store::QueueAddBehavior::Next => {
                let at = anchor.map(|index| index + 1).unwrap_or(0);
                for (offset, id) in batch.iter().enumerate() {
                    queue.insert((at + offset).min(queue.len()), *id);
                }
                for (offset, track) in resolved.into_iter().enumerate() {
                    queue_tracks.insert((at + offset).min(queue_tracks.len()), track);
                }
            }
        }
        self.queue_index = anchor;
        self.queue = queue;
        self.queue_tracks = queue_tracks;
        self.queue_revision = self.queue_revision.wrapping_add(1);
    }

    fn create_local_playlist(&mut self, name: &str, song_ids: &[String]) {
        let ids: Vec<i64> = song_ids.iter().filter_map(|id| id.parse().ok()).collect();
        let Some(library) = self.library_db.as_ref().and_then(|db| folia_library::Library::open(db).ok()) else { return };
        match library.create_playlist(name) {
            Ok(playlist) => {
                if let Err(error) = library.add_to_playlist(playlist.id, &ids) {
                    tracing::warn!(%error, "directory batch playlist fill failed");
                }
            }
            Err(error) => tracing::warn!(%error, "directory batch playlist creation failed"),
        }
    }

    fn delete_folder_songs(&mut self, folder_path: &str) {
        let roots = self.directory_import_roots();
        let prefix = format!("{folder_path}/");
        let ids: Vec<i64> = self
            .library_rows
            .iter()
            .filter(|row| {
                row.file_path
                    .as_deref()
                    .and_then(|path| track_folder_path(path, &roots))
                    .is_some_and(|folder| folder == folder_path || folder.starts_with(&prefix))
            })
            .map(|row| row.id)
            .collect();
        self.delete_songs_by_ids(&ids.iter().map(|id| id.to_string()).collect::<Vec<_>>());
    }

    fn delete_songs_by_ids(&mut self, song_ids: &[String]) {
        let ids: Vec<i64> = song_ids.iter().filter_map(|id| id.parse().ok()).collect();
        if ids.is_empty() {
            return;
        }
        let Some(library) = self.library_db.as_ref().and_then(|db| folia_library::Library::open(db).ok()) else { return };
        let mut library = library;
        if let Err(error) = library.delete_tracks_by_ids(&ids) {
            tracing::warn!(%error, "directory batch track deletion failed");
        }
    }

    fn clear_folder_ignore(&mut self, folder_path: &str) {
        // Upstream clearFolderIgnore then refreshLibrary: unmark the path in its root's
        // snapshot — the node stays as an empty entry — then rescan so the folder's songs
        // re-enter the library and the tree node refills.
        let Some(library) = self.library_db.as_ref().and_then(|db| folia_library::Library::open(db).ok()) else { return };
        match library.set_folder_ignored(folder_path, false) {
            Ok(true) => self.directory_spawn_rescan(),
            Ok(false) => tracing::warn!(folder = %folder_path, "clear-ignore matched no known root"),
            Err(error) => tracing::warn!(folder = %folder_path, %error, "clear-ignore failed"),
        }
    }

    fn resync_folder(&mut self, root_path: &str) {
        // Upstream resyncFolder: the root re-scans in place. The port's import path is
        // exactly that — add_folder is INSERT OR IGNORE and the scan refreshes.
        let Some(absolute) = self.directory_root_absolute(root_path) else { return };
        let (Some(db), Some(cache_dir), Some(slot)) = (self.library_db.clone(), self.cache_dir.clone(), self.library_slot.clone()) else {
            return;
        };
        let wake: rune::Waker = std::sync::Arc::new(|| {
            if let Some(waker) = crate::SCAN_WAKER.get() {
                waker();
            }
        });
        crate::library_host::spawn_import(absolute, db, cache_dir, slot, wake);
    }

    fn remove_imported_root(&mut self, root_path: &str) {
        let Some(absolute) = self.directory_root_absolute(root_path) else { return };
        let Some(library) = self.library_db.as_ref().and_then(|db| folia_library::Library::open(db).ok()) else { return };
        let mut library = library;
        if let Err(error) = library.remove_folder(&absolute) {
            tracing::warn!(%error, root = %root_path, "directory batch root removal failed");
        }
    }

    fn refresh_library(&mut self) {
        self.directory_spawn_rescan();
    }
}
