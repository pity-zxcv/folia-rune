//! The library feed: a background scan thread filling the collection
//! surface with the user's real tracks.
//!
//! Mirrors the iced shell's startup flow (`dirs.data/library.db`,
//! scan-on-launch) minus the progress UI — the scan runs on a plain thread
//! and results land in a shared slot the per-frame pump drains. Production
//! only: tests never spawn it (the scan thread would open the real user
//! database).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use folia_ui_rune::collection::CollectionTrack;

/// Scan/import threads in flight. Rune's strict-zero idle window draws no
/// frame for a bare completion wake — the same rule the lyric-match probe
/// documents — so the transport tick arms its wake chain while this count is
/// non-zero, and the drain lands on one of those turns instead of whenever
/// the next interaction happens.
static SCAN_IN_FLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn scan_in_flight() -> bool {
    SCAN_IN_FLIGHT.load(std::sync::atomic::Ordering::Relaxed) != 0
}

/// Shared result slot: `Some` once the scan thread has mapped the library —
/// the display rows plus the original tracks they were mapped from (same
/// order), so activation can hand the engine real paths and metadata.
pub type LibrarySlot = Arc<Mutex<Option<(Vec<CollectionTrack>, Vec<folia_core::Track>)>>>;

/// The scan thread: open the database, rescan the configured folders (the
/// iced shell scans on launch the same way), then map every track into the
/// collection row shape. `wake` fires once results are stored so the frame
/// that drains them happens immediately instead of whenever the next
/// interaction redraws.
pub fn spawn_scan(db_path: PathBuf, cache_dir: PathBuf, slot: LibrarySlot, wake: rune::Waker) {
    SCAN_IN_FLIGHT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::thread::Builder::new()
        .name("folia-library-scan".to_owned())
        .spawn(move || {
            let mapped = scan_and_map(&db_path, &cache_dir);
            match mapped {
                Some((rows, tracks)) => {
                    let count = rows.len();
                    *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((rows, tracks));
                    tracing::info!(count, "library scan fed the collection");
                }
                None => tracing::warn!("library scan produced nothing — collection stays empty"),
            }
            SCAN_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            wake();
        })
        .map_err(|error| {
            SCAN_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            tracing::warn!(%error, "library scan thread could not start");
        })
        .ok();
}

/// Re-scan one already imported root in place (upstream `resyncFolder`):
/// watcher batches and `.foliaignore` saves use the same scan→map→slot path
/// as import.
pub fn spawn_rescan_root(root: PathBuf, db_path: PathBuf, cache_dir: PathBuf, slot: LibrarySlot, wake: rune::Waker) {
    SCAN_IN_FLIGHT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::thread::Builder::new()
        .name("folia-library-rescan".to_owned())
        .spawn(move || {
            let mapped = scan_one_root_and_map(&root, &db_path, &cache_dir);
            match mapped {
                Some((rows, tracks)) => {
                    let count = rows.len();
                    *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((rows, tracks));
                    tracing::info!(count, root = %root.display(), "incremental library rescan fed the collection");
                }
                None => tracing::warn!(root = %root.display(), "incremental library rescan produced nothing"),
            }
            SCAN_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            wake();
        })
        .map_err(|error| {
            SCAN_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            tracing::warn!(%error, "library rescan thread could not start");
        })
        .ok();
}

/// One root scan + map, callable synchronously by the folder watcher thread.
pub fn scan_one_root_and_map(
    root: &std::path::Path,
    db_path: &PathBuf,
    cache_dir: &std::path::Path,
) -> Option<(Vec<CollectionTrack>, Vec<folia_core::Track>)> {
    let mut library = folia_library::Library::open(db_path)
        .map_err(|error| tracing::warn!(%error, "library database open failed"))
        .ok()?;
    if let Err(error) = library.scan_folder(root) {
        tracing::warn!(%error, root = %root.display(), "library root rescan failed — feeding whatever the database holds");
    }
    let tracks = library
        .tracks()
        .map_err(|error| tracing::warn!(%error, "library track query failed"))
        .ok()?;
    let covers = cache_dir.join("covers");
    let rows = tracks.iter().map(|track| map_track(track, &covers)).collect();
    Some((rows, tracks))
}

/// Read every current track row back out of SQLite without rescanning the disk
/// (metadata fill / restore mutations refresh the collection through this).
pub fn load_collection_rows(
    db_path: &std::path::Path,
    cache_dir: &std::path::Path,
) -> Option<(Vec<CollectionTrack>, Vec<folia_core::Track>)> {
    let library = folia_library::Library::open(db_path).ok()?;
    let tracks = library.tracks().ok()?;
    let covers = cache_dir.join("covers");
    let rows = tracks.iter().map(|track| map_track(track, &covers)).collect();
    Some((rows, tracks))
}

/// Refresh `state.library_rows`/`library_tracks` from the database after a
/// metadata mutation; rebuilds the same grouping/layer state `drain_library_slot` uses.
pub fn refresh_library_from_db(state: &mut crate::state::AppState) -> bool {
    let (Some(db), Some(cache)) = (state.library_db.as_ref(), state.cache_dir.as_ref()) else { return false };
    let Some((rows, tracks)) = load_collection_rows(db, cache) else { return false };
    state.library_rows = rows;
    state.library_tracks = tracks;
    state.library_rebuild_groups();
    state.library_apply_layer();
    true
}

/// Import a folder into the library: upstream's importFolder registers the
/// picked root and scans it in one mutation — already-imported roots rescan
/// in place (`add_folder` is INSERT OR IGNORE), so picking the same folder
/// twice is a refresh, never a duplicate. The scan+map then re-feeds the
/// collection slot exactly like the launch scan.
pub fn spawn_import(folder: PathBuf, db_path: PathBuf, cache_dir: PathBuf, slot: LibrarySlot, wake: rune::Waker) {
    SCAN_IN_FLIGHT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::thread::Builder::new()
        .name("folia-library-import".to_owned())
        .spawn(move || {
            let mapped = import_and_map(&folder, &db_path, &cache_dir);
            match mapped {
                Some((rows, tracks)) => {
                    let count = rows.len();
                    *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((rows, tracks));
                    tracing::info!(count, folder = %folder.display(), "library import fed the collection");
                }
                None => tracing::warn!(folder = %folder.display(), "library import produced nothing"),
            }
            SCAN_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            wake();
        })
        .map_err(|error| {
            SCAN_IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            tracing::warn!(%error, "library import thread could not start");
        })
        .ok();
}

fn import_and_map(folder: &std::path::Path, db_path: &PathBuf, cache_dir: &std::path::Path) -> Option<(Vec<CollectionTrack>, Vec<folia_core::Track>)> {
    let mut library = folia_library::Library::open(db_path)
        .map_err(|error| tracing::warn!(%error, "library database open failed"))
        .ok()?;
    if let Err(error) = library.add_folder(folder) {
        tracing::warn!(%error, folder = %folder.display(), "library folder import failed");
        return None;
    }
    if let Err(error) = library.scan() {
        tracing::warn!(%error, "library scan after import failed — feeding whatever the database already holds");
    }
    let tracks = library
        .tracks()
        .map_err(|error| tracing::warn!(%error, "library track query failed"))
        .ok()?;
    let covers = cache_dir.join("covers");
    let rows = tracks.iter().map(|track| map_track(track, &covers)).collect();
    drop(library);
    crate::electron_import::after_library_scan(db_path);
    Some((rows, tracks))
}

fn scan_and_map(db_path: &PathBuf, cache_dir: &std::path::Path) -> Option<(Vec<CollectionTrack>, Vec<folia_core::Track>)> {
    let mut library = folia_library::Library::open(db_path)
        .map_err(|error| tracing::warn!(%error, "library database open failed"))
        .ok()?;
    if let Err(error) = library.scan() {
        tracing::warn!(%error, "library scan failed — feeding whatever the database already holds");
    }
    let tracks = library.tracks()
        .map_err(|error| tracing::warn!(%error, "library track query failed"))
        .ok()?;
    let covers = cache_dir.join("covers");
    let rows = tracks.iter().map(|track| map_track(track, &covers)).collect();
    drop(library);
    crate::electron_import::after_library_scan(db_path);
    Some((rows, tracks))
}

/// The track's cover as a cache file the rune ImageCache can decode:
/// embedded art extracted to `covers/<id>.<ext>` (written once, reused
/// across restarts), or the sidecar file beside the track used in place —
/// upstream's folder-cover names in its priority order (cover.png/jpg/jpeg).
/// Embedded wins over sidecar: it is the more specific artwork.
fn cover_file(track: &folia_core::Track, covers_dir: &std::path::Path) -> Option<PathBuf> {
    if let Some(bytes) = folia_library::embedded_bytes(&track.path) {
        let extension = if bytes.starts_with(&[0x89, 0x50]) { "png" } else { "jpg" };
        let cached = covers_dir.join(format!("{}.{extension}", track.id));
        if !cached.exists() {
            if std::fs::create_dir_all(covers_dir).is_ok() {
                if let Err(error) = std::fs::write(&cached, &bytes) {
                    tracing::debug!(%error, "cover cache write failed");
                    return None;
                }
            }
        }
        return Some(cached);
    }
    // Upstream PREFERRED_FOLDER_COVER_FILES order; the file must exist.
    ["cover.png", "cover.jpg", "cover.jpeg"].iter().find_map(|name| {
        let candidate = track.path.parent()?.join(name);
        candidate.exists().then_some(candidate)
    })
}

fn map_track(track: &folia_core::Track, covers_dir: &std::path::Path) -> CollectionTrack {
    let file_name = track.path.file_name().map(|name| name.to_string_lossy().into_owned());
    CollectionTrack {
        liked: false,
        id: track.id,
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration: track.duration,
        cover: cover_file(track, covers_dir),
        file_name,
        file_path: Some(track.path.to_string_lossy().into_owned()),
        file_last_modified: (track.mtime > 0).then_some(track.mtime),
        disc_number: track.disc_no,
        track_number: track.track_no,
        aliases: Vec::new(),
        translated_names: Vec::new(),
            online: None,
        artists: track.online_info.as_ref().map(|info| info.artists.iter().map(|artist| artist.name.clone()).collect()).unwrap_or_default(),
        cover_url: track.cover_url.clone(),
        listen_count: None,
    }
}
