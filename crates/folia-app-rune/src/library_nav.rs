//! The library navigation stack: which collection layer the collection
//! surface sits on, plus the cached home groups.
//!
//! Ports upstream `useCollectionNavigationStore` semantics through the
//! fixture-verified pure rules in `folia_core::collection_nav`. The stack
//! is empty at the home root (the sectioned group-card surface); pushing a
//! collection opens its detail wall.
//!
//! Data-flow note: the scan feed (`CollectionHome.tracks`) holds every
//! library track; opening a collection rewrites the surface rows to the
//! group's songs in the group's own order, and popping back restores the
//! full library. `library_all` keeps the complete feed for both restores
//! and group rebuilds.

use folia_core::collection_nav::{
    CollectionIdentity, CollectionNavigationSnapshot, CollectionPushDecision, resolve_collection_pop_to,
    resolve_collection_push,
};
use folia_core::local_groups::{GroupableSong, LocalGroup, LocalGroupKind, build_local_home_groups};
use folia_ui_rune::collection::CollectionTrack;

/// The navigation state. Mirrors upstream `useCollectionNavigationStore`:
/// `snapshot` is `None` when no collection is open — the home root is NOT a
/// collection layer; the first open goes through `open_root` with the origin
/// recorded, and only deeper navigation pushes onto the stack.
#[derive(Debug, Clone, Default)]
pub struct LibraryNav {
    pub snapshot: Option<CollectionNavigationSnapshot>,
    pub folders: Vec<LocalGroup>,
    pub albums: Vec<LocalGroup>,
    pub artists: Vec<LocalGroup>,
}

impl LibraryNav {
    pub fn depth(&self) -> usize {
        self.snapshot.as_ref().map(|snapshot| snapshot.stack.len()).unwrap_or(0)
    }

    pub fn in_collection(&self) -> bool {
        self.snapshot.is_some()
    }
}

/// Project the scan rows into the grouping input.
///
/// Approximations, documented against upstream `LocalSong`:
/// - `folderName` upstream is scan metadata; here it derives from the file
///   path's parent directory name — same value for any ordinary library.
/// - `addedAt` (scan time) does not exist in the port; the file's last
///   modified time drives the cover pick instead. Both orderings are
///   "roughly newest first"; the cover pick itself is identical logic.
/// - `artistNames` upstream is the split tag list, but grouping joins it
///   back with ", " — so feeding the joined credit as a single entry lands
///   on the identical key.
pub fn project_groupable(track: &CollectionTrack) -> GroupableSong {
    let folder_name = track
        .file_path
        .as_deref()
        .and_then(|path| std::path::Path::new(path).parent())
        .and_then(|parent| parent.file_name())
        .map(|name| name.to_string_lossy().to_string());
    GroupableSong {
        id: track.id.to_string(),
        folder_name,
        album_name: track.album.clone(),
        artist_names: track.artist.clone().into_iter().collect(),
        added_at: track.file_last_modified.unwrap_or(0),
        has_cover: track.cover.is_some(),
        disc_number: track.disc_number,
        track_number: track.track_number,
        title: Some(track.title.clone()),
        file_name: track.file_name.clone().unwrap_or_else(|| track.title.clone()),
        file_path: track.file_path.clone().unwrap_or_default(),
    }
}

/// Rebuild the three home sections from the full library feed.
pub fn rebuild_groups(nav: &mut LibraryNav, tracks: &[CollectionTrack], labels: &folia_core::local_groups::LocalGroupLabels) {
    let songs: Vec<GroupableSong> = tracks.iter().map(project_groupable).collect();
    let (folders, albums, artists) = build_local_home_groups(&songs, labels);
    nav.folders = folders;
    nav.albums = albums;
    nav.artists = artists;
}

/// Find a group by identity key (`folder-…`, `album-…`, `artist-…` or the
/// virtual all-songs id) across the three sections.
pub fn find_group<'a>(nav: &'a LibraryNav, id: &str) -> Option<&'a LocalGroup> {
    nav.folders
        .iter()
        .chain(nav.albums.iter())
        .chain(nav.artists.iter())
        .find(|group| group.id == id)
}

/// The identity a group card pushes when opened. `name` is the display
/// name — upstream crumbs carry it through.
pub fn group_identity(group: &LocalGroup) -> CollectionIdentity {
    let kind = if group.id.starts_with("playlist-") {
        "playlist"
    } else {
        match group.kind {
            LocalGroupKind::Folder => "folder",
            LocalGroupKind::Album => "album",
            LocalGroupKind::Artist => "artist",
        }
    };
    CollectionIdentity {
        source: "local".to_string(),
        provider_id: None,
        kind: kind.to_string(),
        id: group.id.clone(),
        name: group.name.clone(),
    }
}

/// `openRoot` — open a collection from outside any collection (the home
/// grid's click). The origin says which host surface opened it.
pub fn open_root(nav: &mut LibraryNav, group: &LocalGroup, origin: &str) {
    nav.snapshot = Some(CollectionNavigationSnapshot {
        origin: origin.to_string(),
        stack: vec![group_identity(group)],
    });
}

/// Open a collection. Outside any collection this is `openRoot`; inside one
/// it is upstream `push` — and the back-collapse decision is applied
/// synchronously, which matches upstream's end state: there the decision
/// routes through `history.back()` and the popstate restores exactly the
/// collapsed snapshot (the port has no browser history, so the collapse is
/// direct). Returns the decision for the caller's transition selection.
pub fn open_group(nav: &mut LibraryNav, group: &LocalGroup) -> CollectionPushDecision {
    if nav.snapshot.is_none() {
        open_root(nav, group, "home");
        // openRoot always re-resolves rows — report it push-shaped.
        let snapshot = nav.snapshot.clone().expect("open_root sets the snapshot");
        return CollectionPushDecision::Push(snapshot);
    }
    let identity = group_identity(group);
    let decision = resolve_collection_push(nav.snapshot.as_ref(), &identity);
    match &decision {
        CollectionPushDecision::Push(snapshot) => nav.snapshot = Some(snapshot.clone()),
        // Upstream: the back branch does NOT touch the store — navigation
        // performs the back. The port applies the collapse here (see above).
        CollectionPushDecision::Back(to) => nav.snapshot = Some(to.clone()),
        CollectionPushDecision::Noop => {}
    }
    decision
}

/// One step back — the header's back affordance inside a collection. Depth
/// 1 closes the collection entirely (upstream popping the root layer lands
/// back on the host surface with `snapshot: null`). Returns false when no
/// collection is open.
pub fn pop_layer(nav: &mut LibraryNav) -> bool {
    let Some(snapshot) = nav.snapshot.as_mut() else { return false };
    snapshot.stack.pop();
    if snapshot.stack.is_empty() {
        nav.snapshot = None;
    }
    true
}

/// Breadcrumb pop-to-depth. Depth 0 closes the collection (upstream
/// `resolveCollectionPopTo` only resolves inside the stack; the root close
/// is the host's clear). Returns false when the depth does not resolve.
pub fn pop_to(nav: &mut LibraryNav, depth: i64) -> bool {
    if depth == 0 {
        if nav.snapshot.is_none() {
            return false;
        }
        nav.snapshot = None;
        return true;
    }
    if depth < 0 {
        return false;
    }
    let Some(snapshot) = nav.snapshot.as_ref() else { return false };
    match resolve_collection_pop_to(Some(snapshot), depth) {
        Some(Some(resolved)) => {
            nav.snapshot = Some(resolved);
            true
        }
        Some(None) => {
            nav.snapshot = None;
            true
        }
        None => false,
    }
}

/// The open collection layer's group id, or `None` when no collection is
/// open (the home root).
pub fn current_group_id(nav: &LibraryNav) -> Option<&str> {
    nav.snapshot.as_ref()?.stack.last().map(|layer| layer.id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::local_groups::LocalGroupLabels;

    fn labels() -> LocalGroupLabels {
        LocalGroupLabels {
            all_songs: "All Songs".into(),
            unknown_album: "Unknown Album".into(),
            unknown_artist: "Unknown Artist".into(),
            folder: "Folder".into(),
            albums: "Albums".into(),
            artists: "Artists".into(),
        }
    }

    fn track(id: i64, folder: &str, album: &str) -> CollectionTrack {
        CollectionTrack {
            liked: false,
            id,
            title: format!("t{id}"),
            album: Some(album.into()),
            file_name: Some(format!("t{id}.flac")),
            file_path: Some(format!("C:/music/{folder}/t{id}.flac")),
            ..Default::default()
        }
    }

    fn nav_with_library() -> LibraryNav {
        let mut nav = LibraryNav::default();
        let tracks = vec![track(1, "Rock", "A1"), track(2, "Rock", "A1"), track(3, "Jazz", "A2")];
        rebuild_groups(&mut nav, &tracks, &labels());
        nav
    }

    #[test]
    fn scan_projects_folder_groups() {
        let nav = nav_with_library();
        let rock = nav.folders.iter().find(|group| group.name == "Rock").expect("rock folder");
        assert_eq!(rock.song_ids, vec!["1", "2"]);
        // virtual all-songs card leads.
        assert_eq!(nav.folders[0].id, folia_core::local_groups::LOCAL_ALL_SONGS_ID);
    }

    #[test]
    fn open_push_pop_cycle() {
        let mut nav = nav_with_library();
        let album_a1 = nav.albums.iter().find(|group| group.name == "A1").unwrap().clone();
        let decision = open_group(&mut nav, &album_a1);
        assert!(matches!(decision, CollectionPushDecision::Push(_)));
        assert_eq!(nav.depth(), 1);
        assert_eq!(current_group_id(&nav), Some(album_a1.id.as_str()));

        let album_a2 = nav.albums.iter().find(|group| group.name == "A2").unwrap().clone();
        open_group(&mut nav, &album_a2);
        assert_eq!(nav.depth(), 2);

        // adjacent round trip collapses to a back.
        let decision = open_group(&mut nav, &album_a1);
        assert!(matches!(decision, CollectionPushDecision::Back(_)));
        assert_eq!(nav.depth(), 1);

        // depth-1 back closes the collection — the home root is not a layer.
        assert!(pop_layer(&mut nav));
        assert_eq!(nav.depth(), 0);
        assert!(!nav.in_collection());
        assert!(!pop_layer(&mut nav));
    }

    #[test]
    fn breadcrumb_pop_to() {
        let mut nav = nav_with_library();
        for group in nav.albums.clone() {
            open_group(&mut nav, &group);
        }
        assert!(nav.depth() >= 2);
        assert!(pop_to(&mut nav, 1));
        assert_eq!(nav.depth(), 1);
        assert!(pop_to(&mut nav, 0));
        assert_eq!(nav.depth(), 0);
        assert!(!nav.in_collection());
        // negative is upstream undefined; depth 0 with nothing open too.
        assert!(!pop_to(&mut nav, -1));
        assert!(!pop_to(&mut nav, 0));
    }
}
