//! Local-library services: the auto-scan folder watcher, `.foliaignore`
//! settings/editor state, online metadata auto-match fill, and restore-to-file
//! metadata for the 本地曲库 settings page and its palette commands.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use folia_core::Track;
use folia_library::{ImportedMetadata, Library, LocalSongMetadata, StoredOnlineMetadata, MetadataName};
use folia_omni::{MetadataCandidate, MetadataTarget};
use folia_store::StatusMessage;
use rune::{Color, El, TextStyle, col, el, row, text};

use crate::library_host::LibrarySlot;
use crate::state::AppState;

const WATCH_QUIET_PERIOD: Duration = Duration::from_millis(1500);
const WATCH_MAX_BATCH_DELAY: Duration = Duration::from_millis(20_000);
const WATCH_POLL_INTERVAL: Duration = Duration::from_millis(100);
const IGNORE_FILE_NAME: &str = ".foliaignore";

fn unix_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as i64)
}

fn wake() {
    if let Some(waker) = crate::SCAN_WAKER.get() {
        waker();
    }
}

// --- folder watcher ---------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchRootState {
    pub root: PathBuf,
    pub root_name: String,
    pub watching: bool,
    pub recursive: bool,
    pub skip_reason: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalLibraryWatchSnapshot {
    pub supported: bool,
    pub enabled: bool,
    pub scanning: bool,
    pub last_scan_at: Option<i64>,
    pub last_scan_root_name: Option<String>,
    pub last_error: Option<String>,
    pub roots: Vec<WatchRootState>,
}

impl Default for LocalLibraryWatchSnapshot {
    fn default() -> Self {
        Self {
            supported: !cfg!(target_arch = "wasm32"),
            enabled: false,
            scanning: false,
            last_scan_at: None,
            last_scan_root_name: None,
            last_error: None,
            roots: Vec::new(),
        }
    }
}

struct WatcherHandle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

static WATCHER: Mutex<Option<WatcherHandle>> = Mutex::new(None);
static WATCH_STATE: Mutex<Option<LocalLibraryWatchSnapshot>> = Mutex::new(None);
static WATCH_ROOTS_DIRTY: AtomicBool = AtomicBool::new(true);
static IGNORE_ROOTS_DIRTY: AtomicBool = AtomicBool::new(true);
static LAST_IGNORE_REFRESH: Mutex<Option<Instant>> = Mutex::new(None);

/// Called after a folder import or library change so the watcher re-reads roots.
pub fn invalidate_roots() {
    WATCH_ROOTS_DIRTY.store(true, Ordering::Release);
    IGNORE_ROOTS_DIRTY.store(true, Ordering::Release);
}

fn watch_state_snapshot() -> LocalLibraryWatchSnapshot {
    let mut guard = WATCH_STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.get_or_insert_default().clone()
}

fn update_watch_state(f: impl FnOnce(&mut LocalLibraryWatchSnapshot)) {
    let mut guard = WATCH_STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    f(guard.get_or_insert_default());
}

/// Every audio file and `.foliaignore` under a root with its size and mtime,
/// sorted by path. Used by the polling watcher to detect additions, removals
/// and edits without holding OS-specific handles.
pub fn root_signature(root: &Path) -> std::io::Result<Vec<(PathBuf, u64, u64)>> {
    fn visit(dir: &Path, out: &mut Vec<(PathBuf, u64, u64)>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if meta.is_dir() {
                visit(&path, out)?;
            } else {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name == IGNORE_FILE_NAME || folia_library::is_audio(&path) {
                    let mtime = meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                    out.push((path, meta.len(), mtime));
                }
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    visit(root, &mut out)?;
    out.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(out)
}

/// Debounce decision: quiet for 1.5s after the last change or 20s since the
/// first change of a batch, whichever comes first (upstream constants).
pub fn should_flush_watch(dirty_since: Instant, last_change: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last_change) >= WATCH_QUIET_PERIOD
        || now.saturating_duration_since(dirty_since) >= WATCH_MAX_BATCH_DELAY
}

struct WatchedRoot {
    initialized: bool,
    baseline: Vec<(PathBuf, u64, u64)>,
    dirty_since: Option<Instant>,
    last_change: Instant,
    error: Option<String>,
}

fn stop_watcher() {
    let handle = WATCHER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
    if let Some(mut handle) = handle {
        handle.stop.store(true, Ordering::Release);
        if let Some(thread) = handle.thread.take() {
            let _ = thread.join();
        }
    }
}

fn start_watcher(roots: Vec<PathBuf>, db_path: PathBuf, cache_dir: PathBuf, slot: LibrarySlot) {
    stop_watcher();
    let mut root_states = Vec::new();
    for root in &roots {
        let name = folia_library::snapshot::root_folder_name(root);
        root_states.push(WatchRootState {
            root: root.clone(),
            root_name: name,
            watching: true,
            recursive: true,
            skip_reason: None,
            error: None,
        });
    }
    update_watch_state(|state| {
        state.roots = root_states;
        state.scanning = false;
        state.last_error = None;
        state.last_scan_at = None;
        state.last_scan_root_name = None;
    });
    if roots.is_empty() {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let stop_for_thread = stop.clone();
    let thread = std::thread::Builder::new()
        .name("folia-local-library-watch".to_owned())
        .spawn(move || {
            let mut watched: HashMap<PathBuf, WatchedRoot> = HashMap::new();
            while !stop_for_thread.load(Ordering::Acquire) {
                let now = Instant::now();
                for root in &roots {
                    if stop_for_thread.load(Ordering::Acquire) {
                        break;
                    }
                    let signature = root_signature(root);
                    let state = watched.entry(root.clone()).or_insert_with(|| WatchedRoot {
                        initialized: false,
                        baseline: Vec::new(),
                        dirty_since: None,
                        last_change: now,
                        error: None,
                    });
                    match signature {
                        Ok(signature) => {
                            if state.error.is_some() {
                                state.error = None;
                                update_watch_root_error(root, None);
                            }
                            if !state.initialized {
                                state.initialized = true;
                                state.baseline = signature;
                                continue;
                            }
                            if signature != state.baseline {
                                state.baseline = signature;
                                state.dirty_since.get_or_insert(now);
                                state.last_change = now;
                            }
                        }
                        Err(error) => {
                            let message = error.to_string();
                            if state.error.as_deref() != Some(message.as_str()) {
                                state.error = Some(message.clone());
                                update_watch_root_error(root, Some(message.clone()));
                                update_watch_state(|state| state.last_error = Some(message));
                            }
                            continue;
                        }
                    }
                    if let Some(dirty_since) = state.dirty_since
                        && should_flush_watch(dirty_since, state.last_change, now)
                    {
                        state.dirty_since = None;
                        let root_name = folia_library::snapshot::root_folder_name(root);
                        update_watch_state(|state| {
                            state.scanning = true;
                            state.last_scan_root_name = Some(root_name);
                        });
                        let result = crate::library_host::scan_one_root_and_map(root, &db_path, &cache_dir);
                        match result {
                            Some((rows, tracks)) => {
                                *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((rows, tracks));
                                if let Ok(signature) = root_signature(root) {
                                    state.baseline = signature;
                                }
                                update_watch_state(|state| {
                                    state.scanning = false;
                                    state.last_scan_at = Some(unix_ms());
                                    state.last_error = None;
                                });
                            }
                            None => {
                                update_watch_state(|state| {
                                    state.scanning = false;
                                    state.last_scan_at = Some(unix_ms());
                                    state.last_error = Some("scan-failed".to_owned());
                                });
                            }
                        }
                        wake();
                    }
                }
                std::thread::sleep(WATCH_POLL_INTERVAL);
            }
        })
        .ok();
    *WATCHER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) =
        Some(WatcherHandle { stop, thread });
}

fn update_watch_root_error(root: &Path, error: Option<String>) {
    update_watch_state(|state| {
        if let Some(entry) = state.roots.iter_mut().find(|entry| entry.root == root) {
            entry.watching = error.is_none();
            entry.error = error;
        }
    });
}

fn library_roots(state: &AppState) -> Vec<PathBuf> {
    let Some(db) = state.library_db.as_ref() else { return Vec::new() };
    Library::open(db).ok().and_then(|library| library.folders().ok()).unwrap_or_default()
}

// --- .foliaignore settings / editor -----------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IgnoreRootInfo {
    pub root_name: String,
    pub root_path: PathBuf,
    pub ignore_files: Vec<String>,
    pub ignored_folders: Vec<String>,
    pub folder_paths: Vec<String>,
    pub ignore_files_recorded: bool,
}

#[derive(Clone, Debug)]
pub struct IgnoreEditorState {
    pub path: String,
    pub edit: rune::TextEdit,
    pub original: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IgnoreSavePreview {
    pub path: String,
    pub text: String,
    pub removed_count: usize,
    pub in_playlist_count: usize,
}

fn collect_folder_paths(node: &folia_library::snapshot::SnapshotNode, target: &mut Vec<String>) {
    if node.ignored {
        return;
    }
    target.push(node.relative_path.clone());
    for child in &node.children {
        collect_folder_paths(child, target);
    }
}

/// Resolve a root-prefixed `.foliaignore` path (`Music/sub/.foliaignore`) to
/// its disk path and the owning root path. Rejects empty, `.` or `..` parts.
pub fn resolve_ignore_path(root_path: &Path, root_name: &str, ignore_path: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = ignore_path.split('/').collect();
    if parts.len() < 2 || parts.last() != Some(&IGNORE_FILE_NAME) || parts[0] != root_name {
        return None;
    }
    if parts.iter().any(|part| part.is_empty() || *part == "." || *part == "..") {
        return None;
    }
    let mut path = root_path.to_path_buf();
    for part in &parts[1..] {
        path.push(part);
    }
    Some(path)
}

fn load_ignore_roots(state: &AppState) -> Vec<IgnoreRootInfo> {
    let Some(db) = state.library_db.as_ref() else { return Vec::new() };
    let Ok(library) = Library::open(db) else { return Vec::new() };
    let Ok(folders) = library.folders() else { return Vec::new() };
    let snapshots: HashMap<String, folia_library::snapshot::RootSnapshot> =
        library.snapshots().ok().unwrap_or_default().into_iter().collect();
    let mut roots = Vec::new();
    for folder in folders {
        let root_name = folia_library::snapshot::root_folder_name(&folder);
        let key = folder.to_string_lossy().into_owned();
        let snapshot = snapshots.get(&key);
        let ignored_folders = snapshot.map(|snapshot| snapshot.ignored_paths.clone()).unwrap_or_default();
        let mut folder_paths = Vec::new();
        if let Some(snapshot) = snapshot {
            collect_folder_paths(&snapshot.tree, &mut folder_paths);
        } else {
            folder_paths.push(root_name.clone());
        }
        let walk = folia_library::snapshot::walk_root(&folder, &root_name, &ignored_folders);
        let mut ignore_files: Vec<String> = walk
            .ignore_files
            .into_iter()
            .filter(|path| !ignored_folders.iter().any(|folder| path.starts_with(&format!("{folder}/"))))
            .collect();
        ignore_files.sort();
        let mut ignored_folders = ignored_folders;
        ignored_folders.sort();
        roots.push(IgnoreRootInfo {
            root_name,
            root_path: folder,
            ignore_files,
            ignored_folders,
            folder_paths,
            ignore_files_recorded: snapshot.is_some(),
        });
    }
    roots.sort_by(|left, right| left.root_name.cmp(&right.root_name));
    roots
}

// --- online metadata auto match ---------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FillFlags {
    pub title: bool,
    pub artists: bool,
    pub album: bool,
    pub cover: bool,
}

impl FillFlags {
    pub fn any(self) -> bool {
        self.title || self.artists || self.album || self.cover
    }
}

#[derive(Clone, Debug)]
struct FillWork {
    id: i64,
    flags: FillFlags,
    target: MetadataTarget,
    query: String,
}

enum FillMessage {
    Result { work: FillWork, result: Result<Option<StoredOnlineMetadata>, String> },
    Done { cancelled: bool },
}

struct FillRun {
    rx: std::sync::mpsc::Receiver<FillMessage>,
    cancel: Arc<AtomicBool>,
}

static FILL_RUN: Mutex<Option<FillRun>> = Mutex::new(None);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MetadataFillState {
    pub active: bool,
    pub pending: usize,
    pub running: usize,
    pub completed: usize,
    pub total: usize,
    pub last_finished_at: Option<i64>,
    pub last_end: Option<String>,
    pub last_error: Option<String>,
    pub cancel_requested: bool,
}

/// Upstream `getEditableLocalSongId`-style plan helpers: which fields of one
/// local song are missing and switched on for online fill.
pub fn plan_fill_flags(track: &Track, metadata: Option<&LocalSongMetadata>, settings: &folia_store::LocalLibrarySettings) -> FillFlags {
    if metadata.is_some_and(|metadata| metadata.no_auto_match || metadata.marked_pure_music) {
        return FillFlags::default();
    }
    let title_missing = track.title.trim().is_empty() || filename_titles(&track.path).iter().any(|candidate| candidate.eq_ignore_ascii_case(track.title.trim()));
    let artist_missing = track.artist.as_deref().is_none_or(|artist| artist.trim().is_empty());
    let album_missing = track.album.as_deref().is_none_or(|album| album.trim().is_empty());
    let cover_missing = track.cover_url.is_none() && !has_local_cover(&track.path);
    FillFlags {
        title: settings.auto_match_title && title_missing,
        artists: settings.auto_match_artists && artist_missing,
        album: settings.auto_match_album && album_missing,
        cover: settings.auto_match_cover && cover_missing,
    }
}

fn strip_track_number(name: &str) -> &str {
    let digits = |value: &str| value.bytes().take_while(u8::is_ascii_digit).count();
    let first = digits(name);
    if !(1..=3).contains(&first) {
        return name;
    }
    let mut rest = &name[first..];
    if let Some(after) = rest.strip_prefix(['-', '.'])
        && (1..=3).contains(&digits(after))
    {
        rest = &after[digits(after)..];
    }
    let trimmed = rest.trim_start();
    if let Some(after) = trimmed.strip_prefix(['-', '.']) {
        return after.trim_start();
    }
    if trimmed.len() < rest.len() { trimmed } else { name }
}

fn filename_titles(path: &Path) -> Vec<String> {
    let stem = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let stripped = strip_track_number(&stem).to_owned();
    let mut titles = vec![stem, stripped.clone()];
    if let Some((artist, title)) = stripped.split_once(" - ")
        && !title.contains(" - ")
    {
        titles.push(artist.trim().to_owned());
        titles.push(title.trim().to_owned());
    }
    titles
}

fn has_local_cover(path: &Path) -> bool {
    if folia_library::embedded_bytes(path).is_some() {
        return true;
    }
    ["cover.png", "cover.jpg", "cover.jpeg"]
        .iter()
        .any(|name| path.parent().is_some_and(|parent| parent.join(name).is_file()))
}

fn build_fill_work(track: &Track, metadata: Option<&LocalSongMetadata>, settings: &folia_store::LocalLibrarySettings) -> Option<FillWork> {
    let flags = plan_fill_flags(track, metadata, settings);
    if !flags.any() {
        return None;
    }
    let title = if flags.title {
        let raw = track.title.trim();
        if raw.is_empty() {
            filename_titles(&track.path).into_iter().next().unwrap_or_else(|| track.title.clone())
        } else {
            track.title.clone()
        }
    } else {
        track.title.clone()
    };
    let artist = track
        .artist
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| metadata.and_then(|metadata| metadata.imported.artist.clone()))
        .unwrap_or_default();
    let album = track
        .album
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| metadata.and_then(|metadata| metadata.imported.album.clone()))
        .unwrap_or_default();
    let target = MetadataTarget {
        title,
        artist,
        album,
        duration_ms: (track.duration.max(0.0) * 1000.0) as u64,
    };
    let query = folia_omni::query_for_target(&target);
    Some(FillWork { id: track.id, flags, target, query })
}

fn stored_from_candidate(candidate: &MetadataCandidate) -> StoredOnlineMetadata {
    StoredOnlineMetadata {
        source: candidate.source.clone(),
        song_id: candidate.song_id.clone(),
        album_id: candidate.album.as_ref().map(|(id, _)| id.clone()).filter(|id| !id.is_empty()),
        title: candidate.title.clone(),
        artists: candidate
            .artists
            .iter()
            .map(|(id, name)| MetadataName { id: Some(id.clone()).filter(|id| !id.is_empty()), name: name.clone() })
            .collect(),
        album: candidate.album.as_ref().map(|(id, name)| MetadataName { id: Some(id.clone()).filter(|id| !id.is_empty()), name: name.clone() }),
        cover_url: candidate.cover_url.clone(),
        match_mode: "strict".to_owned(),
        matched_at: unix_ms(),
    }
}

fn work_items(state: &AppState) -> Vec<FillWork> {
    let (Some(db), settings) = (state.library_db.as_ref(), &state.settings.local_library) else { return Vec::new() };
    let Ok(library) = Library::open(db) else { return Vec::new() };
    let Ok(tracks) = library.tracks() else { return Vec::new() };
    let ids: Vec<i64> = tracks.iter().map(|track| track.id).collect();
    let metadata = library.song_metadata_many(&ids).ok().unwrap_or_default();
    tracks.iter().filter_map(|track| build_fill_work(track, metadata.get(&track.id), settings)).collect()
}

impl AppState {
    /// `setAutoMatchSetting` + persistence: toggling a field changes what the next
    /// fill may write and refreshes the settings file.
    pub fn set_local_auto_match(&mut self, field: LocalAutoMatchField, enabled: bool) {
        let settings = &mut self.settings.local_library;
        match field {
            LocalAutoMatchField::Lyrics => settings.auto_match_lyrics = enabled,
            LocalAutoMatchField::Title => settings.auto_match_title = enabled,
            LocalAutoMatchField::Artists => settings.auto_match_artists = enabled,
            LocalAutoMatchField::Album => settings.auto_match_album = enabled,
            LocalAutoMatchField::Cover => settings.auto_match_cover = enabled,
        }
        self.settings.save_local_library();
    }

    pub fn toggle_local_auto_match(&mut self, field: LocalAutoMatchField) {
        let next = match field {
            LocalAutoMatchField::Lyrics => !self.settings.local_library.auto_match_lyrics,
            LocalAutoMatchField::Title => !self.settings.local_library.auto_match_title,
            LocalAutoMatchField::Artists => !self.settings.local_library.auto_match_artists,
            LocalAutoMatchField::Album => !self.settings.local_library.auto_match_album,
            LocalAutoMatchField::Cover => !self.settings.local_library.auto_match_cover,
        };
        self.set_local_auto_match(field, next);
    }

    /// Queue every local song that lacks a switched-on field for online matching.
    /// Returns the number of songs queued.
    pub fn start_local_metadata_fill(&mut self) -> usize {
        let work = work_items(self);
        self.spawn_local_metadata_fill(work)
    }

    /// Folder/song-scoped metadata fill (the organizer panel's folder action).
    pub fn start_local_metadata_fill_for_songs(&mut self, ids: &[i64]) -> usize {
        let wanted: HashSet<i64> = ids.iter().copied().collect();
        let work: Vec<FillWork> = work_items(self).into_iter().filter(|item| wanted.contains(&item.id)).collect();
        self.spawn_local_metadata_fill(work)
    }

    fn spawn_local_metadata_fill(&mut self, work: Vec<FillWork>) -> usize {
        if self.local_metadata_fill.active {
            return 0;
        }
        if !self.settings.local_library.any_metadata_field_on() {
            return 0;
        }
        let Some(online) = self.online.as_ref() else { return 0 };
        let omni = online.omni().clone();
        let runtime = online.runtime_handle();
        let total = work.len();
        if total == 0 {
            self.local_metadata_fill = MetadataFillState { last_end: Some("done".to_owned()), ..MetadataFillState::default() };
            return 0;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let task_cancel = cancel.clone();
        runtime.spawn(async move {
            for item in work {
                if task_cancel.load(Ordering::Acquire) {
                    break;
                }
                let result = folia_omni::find_automatic_candidate(omni.clone(), item.target.clone(), &item.query)
                    .await
                    .map(|candidate| candidate.as_ref().map(stored_from_candidate))
                    .map_err(|error| error.to_string());
                let _ = tx.send(FillMessage::Result { work: item, result });
            }
            let _ = tx.send(FillMessage::Done { cancelled: task_cancel.load(Ordering::Acquire) });
            wake();
        });
        *FILL_RUN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(FillRun { rx, cancel });
        self.local_metadata_fill = MetadataFillState {
            active: true,
            pending: total,
            running: 1,
            completed: 0,
            total,
            last_finished_at: None,
            last_end: None,
            last_error: None,
            cancel_requested: false,
        };
        total
    }

    /// Single-song restore to file metadata (`playback-restore-file-metadata`).
    pub fn restore_playing_song_file_metadata(&mut self) -> bool {
        let Some(id) = self.playback.current().filter(|track| track.online.is_none()).map(|track| track.id) else { return false };
        let Some(db) = self.library_db.as_ref() else { return false };
        let Ok(mut library) = Library::open(db) else { return false };
        let restorable = library.song_metadata(id).ok().flatten().is_some_and(|metadata| {
            metadata.online.is_some() || metadata.title_origin == "online" || metadata.use_online_cover == Some(true)
        });
        if !restorable {
            return false;
        }
        match library.restore_imported_metadata(id) {
            Ok(true) => {
                crate::library_host::refresh_library_from_db(self);
                self.status_messages.set_message(Some(StatusMessage::new("success", "Restored the file metadata")));
                true
            }
            _ => false,
        }
    }

    pub fn can_restore_playing_song_file_metadata(&self) -> bool {
        let Some(id) = self.playback.current().filter(|track| track.online.is_none()).map(|track| track.id) else { return false };
        let Some(db) = self.library_db.as_ref() else { return false };
        let Ok(library) = Library::open(db) else { return false };
        library.song_metadata(id).ok().flatten().is_some_and(|metadata| {
            metadata.online.is_some() || metadata.title_origin == "online" || metadata.use_online_cover == Some(true)
        })
    }

    /// Palette / settings-button entry with upstream's queued / nothing-missing toast.
    pub fn start_local_metadata_fill_with_toast(&mut self) {
        let count = self.start_local_metadata_fill();
        let text = if count > 0 { format!("Queued {count} songs for filling") } else { "No song is missing anything to fill".to_owned() };
        self.status_messages.set_message(Some(StatusMessage::new(if count > 0 { "success" } else { "info" }, &text)));
    }

    pub fn cancel_local_metadata_fill(&mut self) {
        let mut guard = FILL_RUN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(run) = guard.as_ref() {
            run.cancel.store(true, Ordering::Release);
        }
        self.local_metadata_fill.cancel_requested = true;
    }

    pub fn request_restore_all_local_metadata(&mut self) {
        self.local_restore_confirm_open = true;
        self.settings_open = Some(crate::settings_ui::SettingsSection::LocalLibrary);
    }

    pub fn cancel_restore_all_local_metadata(&mut self) {
        self.local_restore_confirm_open = false;
    }

    /// Restore every automatically matched song back to its imported file metadata
    /// and refresh the collection; returns the changed song count.
    pub fn confirm_restore_all_local_metadata(&mut self) -> usize {
        self.local_restore_confirm_open = false;
        let Some(db) = self.library_db.clone() else { return 0 };
        let Ok(mut library) = Library::open(&db) else {
            self.status_messages.set_message(Some(StatusMessage::new("error", "Restore failed")));
            return 0;
        };
        match library.restore_all_auto_matched_metadata() {
            Ok(ids) => {
                let count = ids.len();
                crate::library_host::refresh_library_from_db(self);
                let text = if count > 0 { format!("Restored {count} songs") } else { "No song was changed by automatic matching".to_owned() };
                self.status_messages
                    .set_message(Some(StatusMessage::new(if count > 0 { "success" } else { "info" }, &text)));
                count
            }
            Err(error) => {
                tracing::warn!(%error, "restore local metadata failed");
                self.status_messages.set_message(Some(StatusMessage::new("error", "Restore failed")));
                0
            }
        }
    }

    pub fn refresh_local_ignore_roots(&mut self) {
        self.local_ignore_roots = load_ignore_roots(self);
        IGNORE_ROOTS_DIRTY.store(false, Ordering::Release);
    }

    pub fn start_edit_ignore_file(&mut self, path: &str) {
        let Some(root) = self.local_ignore_roots.iter().find(|root| path.starts_with(&format!("{}/", root.root_name))).cloned() else {
            self.local_ignore_notice = Some(format!("No imported folder for {path}"));
            return;
        };
        let Some(disk_path) = resolve_ignore_path(&root.root_path, &root.root_name, path) else {
            self.local_ignore_notice = Some(format!("Invalid .foliaignore path: {path}"));
            return;
        };
        let Some(parent) = disk_path.parent() else { return };
        if !parent.is_dir() {
            self.local_ignore_notice = Some(format!("The folder for {path} no longer exists"));
            return;
        }
        let text = std::fs::read_to_string(&disk_path).unwrap_or_default();
        self.local_ignore_save_preview = None;
        self.local_ignore_editor = Some(IgnoreEditorState {
            path: path.to_owned(),
            edit: rune::TextEdit::new(text.clone()),
            original: text,
            error: None,
        });
    }

    pub fn start_new_ignore_file(&mut self, root_name: &str) {
        let Some(root) = self.local_ignore_roots.iter().find(|root| root.root_name == root_name).cloned() else {
            self.local_ignore_notice = Some(format!("No imported folder named {root_name}"));
            return;
        };
        let path = format!("{root_name}/{IGNORE_FILE_NAME}");
        let disk_path = root.root_path.join(IGNORE_FILE_NAME);
        let text = std::fs::read_to_string(&disk_path).unwrap_or_default();
        self.local_ignore_save_preview = None;
        self.local_ignore_editor = Some(IgnoreEditorState {
            path,
            edit: rune::TextEdit::new(text.clone()),
            original: text,
            error: None,
        });
    }

    pub fn cancel_ignore_editor(&mut self) {
        self.local_ignore_editor = None;
        self.local_ignore_save_preview = None;
    }

    pub fn cancel_save_ignore_editor(&mut self) {
        self.local_ignore_save_preview = None;
    }

    /// Compute the removal preview; saves immediately when no songs would leave.
    pub fn request_save_ignore_editor(&mut self) {
        let Some(editor) = self.local_ignore_editor.as_mut() else { return };
        let path = editor.path.clone();
        let text_value = editor.edit.text.clone();
        editor.error = None;
        let Some(root) = self.local_ignore_roots.iter().find(|root| path.starts_with(&format!("{}/", root.root_name))).cloned() else {
            if let Some(editor) = self.local_ignore_editor.as_mut() {
                editor.error = Some("This folder is no longer imported".to_owned());
            }
            return;
        };
        let Some(disk_path) = resolve_ignore_path(&root.root_path, &root.root_name, &path) else {
            if let Some(editor) = self.local_ignore_editor.as_mut() {
                editor.error = Some("Invalid .foliaignore path".to_owned());
            }
            return;
        };
        let Some(parent) = disk_path.parent() else { return };
        if !parent.is_dir() {
            if let Some(editor) = self.local_ignore_editor.as_mut() {
                editor.error = Some("The folder no longer exists".to_owned());
            }
            return;
        }
        let preview = self
            .library_db
            .as_ref()
            .and_then(|db| Library::open(db).ok())
            .and_then(|library| library.preview_ignore_removal(&root.root_path, &path, &text_value).ok());
        let removed_count = preview.as_ref().map_or(0, |preview| preview.removed_track_ids.len());
        if removed_count > 0 {
            self.local_ignore_save_preview = Some(IgnoreSavePreview {
                path,
                text: text_value,
                removed_count,
                in_playlist_count: preview.map_or(0, |preview| preview.in_playlist_count),
            });
            return;
        }
        self.write_ignore_and_rescan(&root, &disk_path, &path, &text_value);
    }

    pub fn confirm_save_ignore_editor(&mut self) {
        let Some(preview) = self.local_ignore_save_preview.take() else { return };
        let Some(root) = self.local_ignore_roots.iter().find(|root| preview.path.starts_with(&format!("{}/", root.root_name))).cloned() else {
            return;
        };
        let Some(disk_path) = resolve_ignore_path(&root.root_path, &root.root_name, &preview.path) else { return };
        self.write_ignore_and_rescan(&root, &disk_path, &preview.path, &preview.text);
    }

    fn write_ignore_and_rescan(&mut self, root: &IgnoreRootInfo, disk_path: &Path, path: &str, contents: &str) {
        if let Err(error) = std::fs::write(disk_path, contents) {
            if let Some(editor) = self.local_ignore_editor.as_mut() {
                editor.error = Some(format!("Could not write the file: {error}"));
            }
            self.local_ignore_save_preview = None;
            return;
        }
        let (Some(db), Some(cache_dir), Some(slot)) = (self.library_db.clone(), self.cache_dir.clone(), self.library_slot.clone()) else {
            return;
        };
        let wake: rune::Waker = Arc::new(|| {
            if let Some(waker) = crate::SCAN_WAKER.get() {
                waker();
            }
        });
        crate::library_host::spawn_rescan_root(root.root_path.clone(), db, cache_dir, slot, wake);
        self.local_ignore_editor = None;
        self.local_ignore_save_preview = None;
        self.local_ignore_notice = Some(format!("Saved {path} and rescanned"));
        invalidate_roots();
        self.refresh_local_ignore_roots();
    }

    pub fn clear_local_ignore_notice(&mut self) {
        self.local_ignore_notice = None;
    }

    /// Editing the `.foliaignore` of one root starts from its current file list.
    pub fn ignore_editor_path(&self, root_name: &str) -> String {
        format!("{root_name}/{IGNORE_FILE_NAME}")
    }

    pub fn recheck_local_watch(&mut self) {
        invalidate_roots();
        self.local_watch = watch_state_snapshot();
    }

    /// Upstream `clearFolderIgnore` then rescan: take an app-ignored subfolder back in.
    pub fn unignore_local_folder(&mut self, folder_path: &str) {
        let Some(db) = self.library_db.clone() else { return };
        let Ok(library) = Library::open(&db) else { return };
        match library.set_folder_ignored(folder_path, false) {
            Ok(true) => {
                let root_name = folder_path.split('/').next().unwrap_or(folder_path);
                let root_path = library
                    .folders()
                    .ok()
                    .and_then(|folders| folders.into_iter().find(|root| folia_library::snapshot::root_folder_name(root) == root_name));
                if let Some(root_path) = root_path {
                    let (db_path, cache_dir, slot) = match (self.library_db.clone(), self.cache_dir.clone(), self.library_slot.clone()) {
                        (Some(db), Some(cache), Some(slot)) => (db, cache, slot),
                        _ => return,
                    };
                    let wake: rune::Waker = Arc::new(|| {
                        if let Some(waker) = crate::SCAN_WAKER.get() {
                            waker();
                        }
                    });
                    crate::library_host::spawn_rescan_root(root_path, db_path, cache_dir, slot, wake);
                }
                self.local_ignore_notice = Some(format!("{folder_path} is back in"));
                invalidate_roots();
                self.refresh_local_ignore_roots();
            }
            Ok(false) => self.local_ignore_notice = Some(format!("Could not take {folder_path} back in")),
            Err(error) => {
                tracing::warn!(%error, folder = folder_path, "clear folder ignore failed");
                self.local_ignore_notice = Some(format!("Could not take {folder_path} back in"));
            }
        }
    }
}

// --- per-tick service pump --------------------------------------------------

/// Per-tick local-library service maintenance: poll metadata fill answers,
/// keep the watcher aligned with settings/imported roots, and load the ignore
/// roots while the local-library settings page is open.
pub fn sync(state: &mut AppState, tx: &mut rune::Tx) {
    fill_sync(state);
    if state.local_metadata_fill.active {
        tx.wake_after(Duration::from_millis(50));
    }

    let enabled = state.settings.home.local_library_auto_scan;
    let roots = if enabled { library_roots(state) } else { Vec::new() };
    let watcher_running = WATCHER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).is_some();
    if WATCH_ROOTS_DIRTY.load(Ordering::Acquire) || (enabled && !roots.is_empty() && !watcher_running) || (!enabled && watcher_running) {
        WATCH_ROOTS_DIRTY.store(false, Ordering::Release);
        if enabled && !roots.is_empty() {
            if let (Some(db), Some(cache_dir), Some(slot)) =
                (state.library_db.clone(), state.cache_dir.clone(), state.library_slot.clone())
            {
                start_watcher(roots.clone(), db, cache_dir, slot);
            }
        } else {
            stop_watcher();
            let states: Vec<WatchRootState> = roots
                .iter()
                .map(|root| WatchRootState {
                    root: root.clone(),
                    root_name: folia_library::snapshot::root_folder_name(root),
                    watching: false,
                    recursive: false,
                    skip_reason: Some("disabled".to_owned()),
                    error: None,
                })
                .collect();
            update_watch_state(|snapshot| snapshot.roots = states);
        }
    }
    let mut snapshot = watch_state_snapshot();
    snapshot.enabled = enabled;
    if !enabled {
        snapshot.scanning = false;
    }
    state.local_watch = snapshot;

    if state.settings_open == Some(crate::settings_ui::SettingsSection::LocalLibrary) {
        let due = {
            let mut last = LAST_IGNORE_REFRESH.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let due = IGNORE_ROOTS_DIRTY.load(Ordering::Acquire)
                || last.is_none_or(|at| at.elapsed() >= Duration::from_secs(1));
            if due {
                *last = Some(Instant::now());
            }
            due
        };
        if due {
            state.refresh_local_ignore_roots();
        }
    } else {
        *LAST_IGNORE_REFRESH.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }
}

fn fill_sync(state: &mut AppState) {
    let mut messages = Vec::new();
    let mut finished = None;
    {
        let mut guard = FILL_RUN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(run) = guard.as_mut() else { return };
        loop {
            match run.rx.try_recv() {
                Ok(message) => messages.push(message),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    finished = Some("done".to_owned());
                    break;
                }
            }
        }
        if guard.is_some() && finished.is_some() {
            *guard = None;
        }
    }
    let mut dirty_rows = false;
    for message in messages {
        match message {
            FillMessage::Result { work, result } => {
                let applied = match result {
                    Ok(Some(candidate)) => {
                        if let Some(db) = state.library_db.as_ref()
                            && let Ok(mut library) = Library::open(db)
                        {
                            match library.apply_auto_matched_metadata(
                                work.id,
                                &candidate,
                                work.flags.title,
                                work.flags.artists,
                                work.flags.album,
                                work.flags.cover,
                            ) {
                                Ok(changed) => changed,
                                Err(error) => {
                                    tracing::warn!(%error, track = work.id, "local metadata match write failed");
                                    state.local_metadata_fill.last_error = Some(error.to_string());
                                    false
                                }
                            }
                        } else {
                            false
                        }
                    }
                    Ok(None) => false,
                    Err(error) => {
                        state.local_metadata_fill.last_error = Some(error);
                        false
                    }
                };
                if applied {
                    dirty_rows = true;
                }
                state.local_metadata_fill.completed = state.local_metadata_fill.completed.saturating_add(1);
                state.local_metadata_fill.pending = state.local_metadata_fill.total.saturating_sub(state.local_metadata_fill.completed);
            }
            FillMessage::Done { cancelled } => {
                finished = Some(if cancelled { "stopped".to_owned() } else { "done".to_owned() });
            }
        }
    }
    if finished.is_some() {
        *FILL_RUN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }
    if let Some(end) = finished {
        state.local_metadata_fill.active = false;
        state.local_metadata_fill.running = 0;
        state.local_metadata_fill.pending = 0;
        state.local_metadata_fill.last_end = Some(end);
        state.local_metadata_fill.last_finished_at = Some(unix_ms());
        state.local_metadata_fill.cancel_requested = false;
    }
    if dirty_rows {
        crate::library_host::refresh_library_from_db(state);
    }
}

/// The local-library settings page's own status key (`fillStatus.ts`).
pub fn fill_idle_status_key(state: &AppState) -> &'static str {
    let fill = &state.local_metadata_fill;
    if fill.last_finished_at.is_none() {
        return "options.localLibraryFillNever";
    }
    match fill.last_end.as_deref() {
        Some("stopped") => "options.localLibraryFillStopped",
        Some("unreachable") => "options.localLibraryFillUnreachable",
        _ => "options.localLibraryFillDone",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalAutoMatchField {
    Lyrics,
    Title,
    Artists,
    Album,
    Cover,
}

/// Shared warning panel for destructive restores / ignore saves.
pub fn confirm_panel(key: &str, title: &str, description: &str, action: &str, cancel: &str, on_confirm: impl Fn(&mut AppState, &mut rune::Tx) + 'static, on_cancel: impl Fn(&mut AppState, &mut rune::Tx) + 'static) -> El {
    col()
        .key(key)
        .w_full()
        .padding(12.0)
        .radius(10.0)
        .gap(8.0)
        .fill(Color { r: 0.32, g: 0.12, b: 0.12, a: 0.35 })
        .child(text(title.to_owned()).font(TextStyle::new(13.0, 600.0)).color(Color { r: 1.0, g: 0.86, b: 0.86, a: 1.0 }))
        .child(text(description.to_owned()).font(TextStyle::new(11.5, 400.0)).color(Color { r: 0.86, g: 0.78, b: 0.78, a: 1.0 }))
        .child(
            row()
                .gap(8.0)
                .child(
                    el().key(format!("{key}_cancel"))
                        .h(30.0)
                        .px(12.0)
                        .radius(8.0)
                        .center()
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
                        .child(text(cancel.to_owned()).font(TextStyle::new(11.5, 500.0)).color(Color { r: 0.9, g: 0.9, b: 0.92, a: 1.0 }))
                        .on_press(on_cancel),
                )
                .child(
                    el().key(format!("{key}_confirm"))
                        .h(30.0)
                        .px(12.0)
                        .radius(8.0)
                        .center()
                        .fill(Color { r: 0.78, g: 0.24, b: 0.24, a: 0.9 })
                        .child(text(action.to_owned()).font(TextStyle::new(11.5, 600.0)).color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }))
                        .on_press(on_confirm),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::Track;

    fn temp_root(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("folia-local-host-{}-{}-{}", label, std::process::id(), unix_ms()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn root_signature_tracks_audio_and_ignore_file_changes() {
        let root = temp_root("sig");
        std::fs::write(root.join("one.mp3"), b"a").unwrap();
        let first = root_signature(&root).unwrap();
        std::fs::write(root.join("notes.txt"), b"unrelated").unwrap();
        assert_eq!(first, root_signature(&root).unwrap(), "non-audio files are ignored");
        std::fs::write(root.join("two.flac"), b"b").unwrap();
        let second = root_signature(&root).unwrap();
        assert_ne!(first, second);
        std::fs::write(root.join(".foliaignore"), b"*.flac\n").unwrap();
        let third = root_signature(&root).unwrap();
        assert_ne!(second, third);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn watch_debounce_flushes_on_quiet_or_max_batch() {
        let start = Instant::now();
        let change = start + Duration::from_millis(500);
        assert!(!should_flush_watch(start, change, start + Duration::from_millis(1500)));
        assert!(should_flush_watch(start, change, start + Duration::from_millis(2000)));
        let no_quiet = start + Duration::from_millis(20_000);
        assert!(should_flush_watch(start, no_quiet - Duration::from_millis(10), no_quiet));
    }

    #[test]
    fn ignore_path_resolution_rejects_escapes_and_resolves_nested() {
        let root = PathBuf::from("C:/Music");
        assert_eq!(
            resolve_ignore_path(&root, "Music", "Music/sub/.foliaignore"),
            Some(PathBuf::from("C:/Music/sub/.foliaignore"))
        );
        assert_eq!(resolve_ignore_path(&root, "Music", "Music/.foliaignore"), Some(PathBuf::from("C:/Music/.foliaignore")));
        assert!(resolve_ignore_path(&root, "Music", "Music/../x/.foliaignore").is_none());
        assert!(resolve_ignore_path(&root, "Music", "Other/.foliaignore").is_none());
        assert!(resolve_ignore_path(&root, "Music", "Music/sub/other.txt").is_none());
    }

    #[test]
    fn fill_flags_only_miss_switched_on_fields() {
        let track = Track {
            id: 1,
            path: PathBuf::from("C:/Music/Artist - Song.mp3"),
            title: "Song".to_owned(),
            artist: None,
            album: None,
            duration: 10.0,
            ..Track::default()
        };
        let all = folia_store::LocalLibrarySettings::default();
        let flags = plan_fill_flags(&track, None, &all);
        assert!(flags.title, "title read off the file name is fillable");
        assert!(flags.artists && flags.album && flags.cover);
        let only_album = folia_store::LocalLibrarySettings {
            auto_match_title: false,
            auto_match_artists: false,
            auto_match_album: true,
            auto_match_cover: false,
            ..all.clone()
        };
        let flags = plan_fill_flags(&track, None, &only_album);
        assert_eq!(flags, FillFlags { album: true, ..FillFlags::default() });
        let metadata = LocalSongMetadata {
            no_auto_match: true,
            imported: ImportedMetadata::default(),
            ..LocalSongMetadata::default()
        };
        assert!(!plan_fill_flags(&track, Some(&metadata), &all).any(), "no_auto_match pins skip fill");
    }

    #[test]
    fn candidate_converts_to_stored_metadata() {
        let candidate = MetadataCandidate {
            source: "netease".to_owned(),
            song_id: "42".to_owned(),
            title: "Title".to_owned(),
            artists: vec![("7".to_owned(), "Artist".to_owned())],
            album: Some(("9".to_owned(), "Album".to_owned())),
            cover_url: Some("https://example/cover.jpg".to_owned()),
            duration_ms: 1234,
            score: 90,
            title_matched: true,
            artist_matched: true,
            duration_matched: Some(true),
            track: Track::default(),
        };
        let stored = stored_from_candidate(&candidate);
        assert_eq!(stored.match_mode, "strict");
        assert_eq!(stored.source, "netease");
        assert_eq!(stored.album_id.as_deref(), Some("9"));
        assert_eq!(stored.artists[0].name, "Artist");
    }
}
