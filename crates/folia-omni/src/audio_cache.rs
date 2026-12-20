// Audio URL prefetch and progressive disk downloads shared by native and LX sources.

use crate::{AudioChunkSink, AudioSource, BoxFuture, Omni, OmniError, StreamingAudioFile, resolve_quality};
use folia_core::{AudioInput, AudioQuality, CrossProviderMode, Download, OnlineId, Queue, Repeat, Track};
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::watch;

const URL_TTL: Duration = Duration::from_secs(1200);
const MAX_ENTRIES: usize = 200;
const PLAYABLE_PREFIX: u64 = 64 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);
/// Piece size for hosts that throttle whole-file GETs but serve ranged chunks at full speed.
/// Small on purpose: live probes show googlevideo answering back-to-back 64 KiB range pieces at
/// full speed even on its strict edge hosts, where a 1 MiB piece past the first one is answered
/// with a bare 403 — the refusal decision is made per request before a byte is transferred, so
/// it is the size of one range request that trips it, not the sustained transfer rate.
const DOWNLOAD_CHUNK: u64 = 64 * 1024;
/// A refused or broken piece is retried after a delay that doubles from here to the ceiling;
/// retries fit inside the download's no-progress deadline, never beyond it.
const RETRY_FIRST: Duration = Duration::from_millis(300);
const RETRY_CAP: Duration = Duration::from_secs(5);
/// Before the first byte is written, refusal recovery gives up this early at the latest: a truly
/// dead track must still fail fast enough for the queue to move on, while a re-resolution
/// round-trip answers in well under a second.
const INITIAL_RETRY_BUDGET: Duration = Duration::from_secs(12);
const BEST_QUALITY_SEARCH_TIMEOUT: Duration = Duration::from_millis(2400);

/// Re-resolution of a refused stream address through the same resolution the download started
/// from. googlevideo addresses die mid-stream in the wild; the fresh address serves the same
/// bytes (same song, same tier), so the pieces already written stay valid and the download
/// continues at its byte frontier instead of dying and taking playback with it.
type Refresh = Box<dyn Fn() -> BoxFuture<'static, Result<AudioSource, OmniError>> + Send + Sync>;

pub fn url_is_fresh(fetched: Instant, now: Instant) -> bool {
    now.saturating_duration_since(fetched) < URL_TTL
}

/// How stale a partial download must be before the startup sweep removes it. A live download's
/// `.part` file is written continuously and its no-progress deadline kills it at 60 seconds, so
/// anything older than twice that is the corpse of a killed process — never a live download,
/// not even one of another instance sharing the cache directory.
const PARTIAL_CORPSE_AGE: Duration = Duration::from_secs(120);

/// Longest encoded cache stem accepted. Platform ids are tiny; this only stops malicious or
/// corrupt identifiers from running into the filesystem's own path-length failure modes.
const CACHE_STEM_MAX: usize = 180;

/// Runs one small blocking filesystem operation on Tokio's shared blocking pool.
pub(crate) async fn file_io<T: Send + 'static>(
    work: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> std::io::Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(std::io::Error::other)?
}

/// A download writer whose individual writes/flush run in the blocking pool. Chunks are small
/// (64 KiB at most), so copying one chunk is far cheaper than blocking an async executor thread.
#[derive(Clone)]
struct AsyncFile {
    file: Arc<Mutex<File>>,
}

impl AsyncFile {
    async fn create(path: &Path) -> std::io::Result<Self> {
        let path = path.to_owned();
        file_io(move || File::create(path)).await.map(|file| Self { file: Arc::new(Mutex::new(file)) })
    }

    async fn open(path: &Path) -> std::io::Result<File> {
        let path = path.to_owned();
        file_io(move || File::open(path)).await
    }

    async fn write_all(&self, bytes: Vec<u8>) -> std::io::Result<()> {
        let file = Arc::clone(&self.file);
        file_io(move || file.lock().write_all(&bytes)).await
    }

    async fn flush(&self) -> std::io::Result<()> {
        let file = Arc::clone(&self.file);
        file_io(move || file.lock().flush()).await
    }
}
/// Default combined capacity for completed on-disk audio and cover cache files.
pub const DEFAULT_CACHE_LIMIT_BYTES: u64 = 5 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheStats {
    pub entries: usize,
    pub bytes: u64,
    pub limit_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum CacheFileKind {
    Audio,
    Cover,
}

impl CacheFileKind {
    fn directory(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Cover => "covers",
        }
    }
}

#[derive(Debug, Clone)]
struct DiskEntry {
    kind: CacheFileKind,
    stem: String,
    path: PathBuf,
    size: u64,
    access: u64,
}

#[derive(Debug)]
struct DiskIndex {
    entries: HashMap<PathBuf, DiskEntry>,
    by_key: HashMap<(CacheFileKind, String), PathBuf>,
    total_bytes: u64,
    next_access: u64,
}

impl DiskIndex {
    fn scan(root: &Path) -> Self {
        let mut found = Vec::new();
        for kind in [CacheFileKind::Audio, CacheFileKind::Cover] {
            if let Ok(entries) = std::fs::read_dir(root.join(kind.directory())) {
                for entry in entries.filter_map(Result::ok) {
                    let path = entry.path();
                    let partial = path.extension().is_some_and(|extension| extension == "part");
                    let resolution_cache = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with("cross-provider-resolutions.sqlite"));
                    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()).map(str::to_owned) else {
                        continue;
                    };
                    let Ok(metadata) = entry.metadata() else { continue };
                    if partial || resolution_cache || !metadata.is_file() {
                        continue;
                    }
                    let modified =
                        metadata.accessed().or_else(|_| metadata.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                    found.push((modified, DiskEntry { kind, stem, path, size: metadata.len(), access: 0 }));
                }
            }
        }
        found.sort_by_key(|(modified, _)| *modified);
        let mut index = Self { entries: HashMap::new(), by_key: HashMap::new(), total_bytes: 0, next_access: 1 };
        for (_, mut entry) in found {
            entry.access = index.next_access;
            index.next_access = index.next_access.saturating_add(1);
            index.insert_entry(entry);
        }
        index
    }

    fn insert_entry(&mut self, entry: DiskEntry) {
        self.remove_path(&entry.path);
        self.total_bytes = self.total_bytes.saturating_add(entry.size);
        self.by_key.insert((entry.kind, entry.stem.clone()), entry.path.clone());
        self.entries.insert(entry.path.clone(), entry);
    }

    fn remove_path(&mut self, path: &Path) -> Option<DiskEntry> {
        let removed = self.entries.remove(path)?;
        self.total_bytes = self.total_bytes.saturating_sub(removed.size);
        if self.by_key.get(&(removed.kind, removed.stem.clone())) == Some(&removed.path) {
            self.by_key.remove(&(removed.kind, removed.stem.clone()));
        }
        Some(removed)
    }

    fn touch(&mut self, path: &Path) {
        let access = self.next_access;
        self.next_access = self.next_access.saturating_add(1);
        if let Some(entry) = self.entries.get_mut(path) {
            entry.access = access;
        }
    }

    fn lookup(&mut self, kind: CacheFileKind, stem: &str) -> Option<PathBuf> {
        let key = (kind, stem.to_owned());
        if let Some(path) = self.by_key.get(&key).cloned() {
            if path.is_file() {
                self.touch(&path);
                return Some(path);
            }
            self.remove_path(&path);
        }
        let alternate = self
            .entries
            .values()
            .filter(|entry| entry.kind == kind && entry.stem == stem)
            .max_by_key(|entry| entry.access)
            .map(|entry| entry.path.clone());
        let path = alternate?;
        if !path.is_file() {
            self.remove_path(&path);
            return None;
        }
        self.by_key.insert(key, path.clone());
        self.touch(&path);
        Some(path)
    }

    fn claim_victims(&mut self, limit: u64, protected_audio: &HashSet<String>) -> Vec<DiskEntry> {
        let mut victims = Vec::new();
        while self.total_bytes > limit {
            let victim = self
                .entries
                .values()
                .filter(|entry| entry.kind != CacheFileKind::Audio || !protected_audio.contains(&entry.stem))
                .min_by_key(|entry| entry.access)
                .map(|entry| entry.path.clone());
            let Some(victim) = victim else { break };
            let Some(entry) = self.remove_path(&victim) else { break };
            victims.push(entry);
        }
        victims
    }

    fn restore(&mut self, entry: DiskEntry) {
        if self.entries.contains_key(&entry.path) {
            return;
        }
        self.total_bytes = self.total_bytes.saturating_add(entry.size);
        let replace_key = self
            .by_key
            .get(&(entry.kind, entry.stem.clone()))
            .and_then(|path| self.entries.get(path))
            .is_none_or(|current| current.access <= entry.access);
        if replace_key {
            self.by_key.insert((entry.kind, entry.stem.clone()), entry.path.clone());
        }
        self.entries.insert(entry.path.clone(), entry);
    }
}

/// Startup-scanned disk index shared by lookup and LRU eviction. The scan is a background
/// preparation job: requests can probe their own key before it finishes, inserts are retained
/// in the live index, and eviction waits for preparation so pre-existing files are accounted for.
pub(crate) struct DiskCache {
    state: Arc<Mutex<DiskState>>,
    scan_ready: Arc<Condvar>,
    limit_bytes: AtomicU64,
}

/// Live operations during preparation are deliberately ordered after the startup scan: they are
/// actual accesses happening now, while scanned files only have their last filesystem timestamp.
const PREPARING_ACCESS_BASE: u64 = 1 << 62;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanState {
    Scanning,
    Ready,
}

#[derive(Debug)]
struct DiskState {
    root: PathBuf,
    index: DiskIndex,
    scan_id: u64,
    scan: ScanState,
}

impl DiskIndex {
    fn empty() -> Self {
        Self { entries: HashMap::new(), by_key: HashMap::new(), total_bytes: 0, next_access: PREPARING_ACCESS_BASE }
    }

    /// Merges a completed scan without dropping operations that arrived while the scan was
    /// reading the directories. Scanned entries keep their low, mtime-ordered access values.
    fn merge_scanned(&mut self, scanned: DiskIndex) {
        for entry in scanned.entries.into_values() {
            if self.entries.contains_key(&entry.path) {
                continue;
            }
            self.total_bytes = self.total_bytes.saturating_add(entry.size);
            let replace_key = self
                .by_key
                .get(&(entry.kind, entry.stem.clone()))
                .and_then(|path| self.entries.get(path))
                .is_none_or(|current| current.access <= entry.access);
            if replace_key {
                self.by_key.insert((entry.kind, entry.stem.clone()), entry.path.clone());
            }
            self.entries.insert(entry.path.clone(), entry);
        }
    }
}

impl DiskCache {
    pub(crate) fn new(root: PathBuf) -> Self {
        let cache = Self {
            state: Arc::new(Mutex::new(DiskState {
                index: DiskIndex::empty(),
                root,
                scan_id: 0,
                scan: ScanState::Scanning,
            })),
            scan_ready: Arc::new(Condvar::new()),
            limit_bytes: AtomicU64::new(DEFAULT_CACHE_LIMIT_BYTES),
        };
        {
            let mut state = cache.state.lock();
            cache.start_scan(&mut state);
        }
        cache
    }

    /// Starts the scan/generation pair for the state's current root. Completion is accepted only
    /// if neither the root nor the generation has moved on, so a stale scan cannot overwrite a
    /// newer cache location.
    fn start_scan(&self, state: &mut DiskState) {
        state.scan_id = state.scan_id.saturating_add(1);
        state.scan = ScanState::Scanning;
        let scan_id = state.scan_id;
        let root = state.root.clone();
        let shared = Arc::clone(&self.state);
        let scan_ready = Arc::clone(&self.scan_ready);
        let scan_root = root.clone();
        let spawned = std::thread::Builder::new().name("folia-cache-scan".to_owned()).spawn(move || {
            sweep_stale_partials(&scan_root);
            let scanned = DiskIndex::scan(&scan_root);
            let mut state = shared.lock();
            if state.scan_id == scan_id && state.root == scan_root {
                state.index.merge_scanned(scanned);
                state.scan = ScanState::Ready;
            }
            scan_ready.notify_all();
        });
        if let Err(error) = spawned {
            tracing::warn!(error = &error as &dyn std::error::Error, "cache scan thread could not start");
            state.scan = ScanState::Ready;
            self.scan_ready.notify_all();
        }
    }

    fn ensure_root(&self, state: &mut DiskState, root: &Path) {
        if state.root == root {
            return;
        }
        state.root = root.to_owned();
        state.index = DiskIndex::empty();
        self.start_scan(state);
        self.scan_ready.notify_all();
    }

    fn limit(&self) -> u64 {
        self.limit_bytes.load(Ordering::Acquire)
    }

    pub(crate) fn set_limit(&self, limit: Option<u64>) {
        self.limit_bytes.store(limit.unwrap_or(DEFAULT_CACHE_LIMIT_BYTES), Ordering::Release);
    }

    /// Looks only in the live index. This never scans a directory on the calling thread.
    pub(crate) fn lookup(&self, root: &Path, kind: CacheFileKind, stem: &str) -> Option<PathBuf> {
        let mut state = self.state.lock();
        self.ensure_root(&mut state, root);
        state.index.lookup(kind, stem)
    }

    /// Before the full scan is ready, answers a miss with a filesystem probe limited to this one
    /// key. The probe itself runs in Tokio's blocking pool, keeping playback setup asynchronous.
    pub(crate) async fn lookup_preparing(&self, root: &Path, kind: CacheFileKind, stem: &str) -> Option<PathBuf> {
        if let Some(path) = self.lookup(root, kind, stem) {
            return Some(path);
        }
        let scanning = {
            let mut state = self.state.lock();
            self.ensure_root(&mut state, root);
            state.scan == ScanState::Scanning
        };
        if !scanning {
            return None;
        }
        let directory = root.join(kind.directory());
        let stem_owned = stem.to_owned();
        let found = file_io(move || Ok(probe_cache_key(&directory, &stem_owned))).await.ok().flatten()?;
        let (path, size) = found;
        self.insert(root, kind, path.clone(), size);
        Some(path)
    }

    pub(crate) fn insert(&self, root: &Path, kind: CacheFileKind, path: PathBuf, size: u64) {
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()).map(str::to_owned) else { return };
        let mut state = self.state.lock();
        self.ensure_root(&mut state, root);
        let access = state.index.next_access;
        state.index.next_access = state.index.next_access.saturating_add(1);
        state.index.insert_entry(DiskEntry { kind, stem, path, size, access });
    }

    pub(crate) fn stats(&self, root: &Path) -> CacheStats {
        let mut state = self.state.lock();
        self.ensure_root(&mut state, root);
        while state.scan == ScanState::Scanning && state.root == root {
            self.scan_ready.wait(&mut state);
        }
        CacheStats { entries: state.index.entries.len(), bytes: state.index.total_bytes, limit_bytes: self.limit() }
    }

    async fn wait_ready(&self, root: &Path) {
        {
            let mut state = self.state.lock();
            self.ensure_root(&mut state, root);
            if state.scan == ScanState::Ready {
                return;
            }
        }
        let state_arc = Arc::clone(&self.state);
        let scan_ready = Arc::clone(&self.scan_ready);
        let wanted = root.to_owned();
        let _ = file_io(move || {
            let mut state = state_arc.lock();
            while state.scan == ScanState::Scanning && state.root == wanted {
                scan_ready.wait(&mut state);
            }
            Ok(())
        })
        .await;
    }

    /// Removes least-recently-used completed files. Audio entries named in `protected_audio`
    /// (currently playing or downloading) are never selected; deletion failures restore entries.
    /// Eviction deliberately waits for the root's scan generation so files present before startup
    /// participate in the capacity decision instead of being discovered only after deleting new work.
    pub(crate) async fn enforce(&self, root: &Path, protected_audio: HashSet<String>) {
        self.wait_ready(root).await;
        let limit = self.limit();
        let victims = {
            let mut state = self.state.lock();
            if state.root != root || state.scan != ScanState::Ready {
                return;
            }
            state.index.claim_victims(limit, &protected_audio)
        };
        if victims.is_empty() {
            return;
        }
        let mut failed = Vec::new();
        for victim in victims {
            let removal = victim.path.clone();
            match file_io(move || std::fs::remove_file(removal)).await {
                Ok(()) => tracing::debug!(path = %victim.path.display(), bytes = victim.size, "evicted cached media"),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    tracing::warn!(path = %victim.path.display(), error = &err as &dyn std::error::Error, "cannot evict cached media");
                    failed.push(victim);
                }
            }
        }
        if !failed.is_empty() {
            let mut state = self.state.lock();
            if state.root == root && state.scan == ScanState::Ready {
                for victim in failed {
                    state.index.restore(victim);
                }
            }
        }
    }
}

fn probe_cache_key(directory: &Path, stem: &str) -> Option<(PathBuf, u64)> {
    let entries = std::fs::read_dir(directory).ok()?;
    let mut best: Option<(SystemTime, PathBuf, u64)> = None;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let resolution_cache = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("cross-provider-resolutions.sqlite"));
        if path.extension().is_some_and(|extension| extension == "part")
            || resolution_cache
            || path.file_stem().and_then(|name| name.to_str()) != Some(stem)
        {
            continue;
        }
        let Ok(metadata) = entry.metadata() else { continue };
        if !metadata.is_file() {
            continue;
        }
        let modified = metadata.accessed().or_else(|_| metadata.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(current, _, _)| modified >= *current) {
            best = Some((modified, path, metadata.len()));
        }
    }
    best.map(|(_, path, size)| (path, size))
}

/// The filename spelling of a cache key. Platform ids are exact case-sensitive bytes, while the
/// filesystems Folia runs on are not reliably case-sensitive and several treat ASCII punctuation
/// as path structure. Lowercase bytes are kept readable; everything else uses an unambiguous
/// lowercase hexadecimal escape, so `abc`, `ABC`, `~41` and `x/../../y` can never collide or
/// escape the audio cache directory. Keys made only of the common lowercase safe alphabet keep
/// their existing filenames.
fn escaped_cache_key(key: &str) -> Option<String> {
    if key.is_empty() {
        return None;
    }
    let mut escaped = String::with_capacity(key.len());
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &byte in key.as_bytes() {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.') {
            escaped.push(char::from(byte));
        } else {
            escaped.push('~');
            escaped.push(char::from(HEX[(byte >> 4) as usize]));
            escaped.push(char::from(HEX[(byte & 0x0f) as usize]));
        }
    }
    (escaped.len() <= CACHE_STEM_MAX).then_some(escaped)
}

fn cache_key(key: &str) -> Result<String, OmniError> {
    escaped_cache_key(key).ok_or_else(|| OmniError::Response("invalid or overlong audio cache key".into()))
}

/// Removes the corpses of downloads a killed process left behind. Every handled failure removes
/// its partial file itself, so a `.part` older than any live download's freshness only ever
/// comes from a crash or a power loss; unfinished files are never resumed anyway — a download
/// starts its partial file empty — so they are pure leftovers.
pub(crate) fn sweep_stale_partials(cache_dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(cache_dir.join("audio")) else { return };
    let now = std::time::SystemTime::now();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "part") {
            continue;
        }
        let corpse = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > PARTIAL_CORPSE_AGE);
        if corpse {
            if let Err(err) = std::fs::remove_file(&path) {
                tracing::warn!(error = &err as &dyn std::error::Error, "cannot remove stale partial audio");
            } else {
                tracing::debug!(path = %path.display(), "swept stale partial audio");
            }
        }
    }
}

/// Forward first, two ahead and one behind; repeat-all also prepares the wraparound successor.
pub fn prefetch_indices(len: usize, current: Option<usize>, repeat: Repeat) -> Vec<usize> {
    let Some(current) = current.filter(|index| *index < len) else { return Vec::new() };
    let mut indices = Vec::with_capacity(4);
    if repeat == Repeat::All && current + 1 == len && len > 1 {
        indices.push(0);
    }
    indices.extend((current + 1..len).take(2));
    if current > 0 && !indices.contains(&(current - 1)) {
        indices.push(current - 1);
    }
    indices
}

/// A queue-window identity lets UI hosts restart work only when its resources actually change.
#[derive(Clone, Debug, PartialEq)]
pub struct PrefetchPlan {
    pub tracks: Vec<Track>,
    pub quality: AudioQuality,
}
impl PrefetchPlan {
    pub fn new(queue: &Queue<Track>, quality: AudioQuality) -> Self {
        let tracks = prefetch_indices(queue.items().len(), queue.current_index(), queue.repeat)
            .into_iter()
            .filter_map(|index| queue.items().get(index))
            .filter(|track| track.online.is_some())
            .cloned()
            .collect();
        Self { tracks, quality }
    }
}

#[derive(Default)]
struct Entry {
    source: Option<(AudioSource, Instant, u64)>,
    input: Option<AudioInput>,
    lyrics: Option<Option<folia_core::Lyrics>>,
}
type SharedEntry = Arc<tokio::sync::Mutex<Entry>>;

#[derive(Default)]
pub(crate) struct AudioCache {
    // Short-lived index lock, then one async lock per track/quality/source; unrelated songs never wait.
    entries: Mutex<VecDeque<(String, SharedEntry)>>,
    revision: std::sync::atomic::AtomicU64,
    // The one gated single-consumer producer. A newer stream sends here before waiting on the gate,
    // so a skipped song's background completion cannot hold googlevideo hostage until EOF/timeout.
    stream_cancel: Mutex<Option<watch::Sender<bool>>>,
}
impl AudioCache {
    pub(crate) fn clear(&self) {
        self.entries.lock().clear();
        self.invalidate();
    }
    pub(crate) fn invalidate(&self) {
        self.revision.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }

    fn cancel_stream(&self) {
        if let Some(cancel) = self.stream_cancel.lock().as_ref() {
            cancel.send_replace(true);
        }
    }

    fn register_stream(&self, cancel: watch::Sender<bool>) {
        *self.stream_cancel.lock() = Some(cancel);
    }
    fn entry(&self, key: &str) -> SharedEntry {
        let mut entries = self.entries.lock();
        let entry = entries
            .iter()
            .position(|(name, _)| name == key)
            .and_then(|index| entries.remove(index))
            .map_or_else(|| Arc::new(tokio::sync::Mutex::new(Entry::default())), |(_, entry)| entry);
        entries.push_back((key.to_owned(), entry.clone()));
        // Do not evict a download/resolution another caller is using.
        if entries.len() > MAX_ENTRIES
            && let Some(index) = entries.iter().position(|(_, entry)| {
                Arc::strong_count(entry) == 1
                    && entry.try_lock().is_ok_and(|entry| {
                        entry
                            .input
                            .as_ref()
                            .and_then(|input| input.download.as_ref())
                            .is_none_or(|download| download.progress().1)
                    })
            })
        {
            entries.remove(index);
        }
        entry
    }

    /// Completed-file stems that must survive LRU eviction: anything a caller is resolving or
    /// downloading now, plus files already handed to playback. Preview file names carry their suffix.
    fn protected_stems(&self) -> HashSet<String> {
        let mut protected = HashSet::new();
        for (key, shared) in self.entries.lock().iter() {
            let active = Arc::strong_count(shared) > 1
                || match shared.try_lock() {
                    Ok(entry) => entry.input.is_some(),
                    Err(_) => true,
                };
            if !active {
                continue;
            }
            protected.insert(key.clone());
            protected.insert(format!("{key}-preview"));
            if let Ok(entry) = shared.try_lock()
                && let Some(input) = &entry.input
                && let Some(stem) = input.path.file_stem().and_then(|stem| stem.to_str())
            {
                protected.insert(stem.to_owned());
            }
        }
        protected
    }
}

enum CrossCacheOutcome {
    Input(AudioInput),
    Negative,
    Miss,
}

#[derive(Clone, Copy)]
struct RankedProvider {
    id: &'static str,
    quality: AudioQuality,
    rank: u16,
}

#[derive(Clone)]
struct ProviderCandidate {
    provider: &'static str,
    quality: AudioQuality,
    target: OnlineId,
    score: crate::resolver::MatchScore,
    cached: bool,
}

#[derive(Clone)]
enum ProviderProbe {
    Candidate(ProviderCandidate),
    NoMatch,
    Negative,
    Unavailable,
}

struct ProviderSearchOutcome {
    result: Option<ProviderProbe>,
    claimed: bool,
}

struct BestProviderSearch {
    tasks: tokio::task::JoinSet<(usize, ProviderProbe)>,
    outcomes: Vec<ProviderSearchOutcome>,
    saw_candidate: bool,
}

impl BestProviderSearch {
    async fn next_candidate(&mut self) -> Option<ProviderCandidate> {
        loop {
            let ready = self.outcomes.iter().enumerate().find_map(|(index, outcome)| {
                if outcome.claimed {
                    return None;
                }
                let Some(ProviderProbe::Candidate(candidate)) = &outcome.result else { return None };
                self.outcomes[..index].iter().all(|higher| higher.result.is_some()).then(|| (index, candidate.clone()))
            });
            if let Some((index, candidate)) = ready {
                self.outcomes[index].claimed = true;
                self.saw_candidate = true;
                return Some(candidate);
            }
            if self.tasks.is_empty() {
                return None;
            }
            let Some(joined) = self.tasks.join_next().await else { continue };
            match joined {
                Ok((index, candidate)) => {
                    if let Some(outcome) = self.outcomes.get_mut(index) {
                        outcome.result = Some(candidate);
                    }
                }
                Err(err) => {
                    tracing::warn!(error = &err as &dyn std::error::Error, "best-quality provider search task failed");
                    if let Some(outcome) = self.outcomes.iter_mut().find(|outcome| outcome.result.is_none()) {
                        outcome.result = Some(ProviderProbe::Unavailable);
                    }
                }
            }
        }
    }

    fn abort(&mut self) {
        self.tasks.abort_all();
    }
}

/// Finds the same song on its native provider again. Restored queue entries can carry stale or
/// cross-written durations; the provider's own current row is the metadata authority used before
/// a negative cross-resolution answer is cached.
async fn refreshed_source_track(native: &dyn crate::Provider, source_track: &Track) -> Option<Track> {
    let query = crate::resolver::search_query(source_track);
    if query.trim().is_empty() {
        return None;
    }
    let page = native.search_songs(&query, crate::resolver::SEARCH_LIMIT, 0).await.ok()?;
    page.items.into_iter().find(|item| item.online == source_track.online)
}

/// Merges only authoritative metadata fields used by cross-provider matching. Playback identity,
/// path, cover and queue-local state belong to the original track and are intentionally kept.
fn merge_source_metadata(source: &mut Track, refreshed: Track) {
    if !refreshed.title.trim().is_empty() {
        source.title = refreshed.title;
    }
    if let Some(artist) = refreshed.artist.filter(|artist| !artist.trim().is_empty()) {
        source.artist = Some(artist);
    }
    if let Some(album) = refreshed.album.filter(|album| !album.trim().is_empty()) {
        source.album = Some(album);
    }
    if refreshed.duration.is_finite() && refreshed.duration > 0.0 {
        source.duration = refreshed.duration;
    }
    if let Some(info) = refreshed.online_info {
        let target = source.online_info.get_or_insert_with(Default::default);
        if !info.album_id.is_empty() {
            target.album_id = info.album_id;
        }
        if !info.artists.is_empty() {
            target.artists = info.artists;
        }
        if info.isrc.is_some() {
            target.isrc = info.isrc;
        }
    }
}

impl Omni {
    /// Memory-only check for the loading toast; disk cache checks remain on the background request.
    pub fn audio_is_prefetched(&self, track: &Track, quality: AudioQuality) -> bool {
        let Some(song) = &track.online else { return false };
        let Ok(provider) = self.provider(&song.provider) else { return false };
        let stem = format!("{}-{}", song.provider, song.id);
        let mut keys = Vec::new();
        if let Some(info) = provider.lx_music_info(track) {
            for (id, _) in self.sources.active(info.source) {
                if let Some(key) = escaped_cache_key(&format!("{stem}-lx-{id}-{}", quality.id())) {
                    keys.push(key);
                }
            }
        }
        if !self.sources.custom_only()
            && let Some(key) =
                escaped_cache_key(&format!("{stem}-{}", resolve_quality(provider.audio_quality_levels(), quality).id()))
        {
            keys.push(key);
        }
        let entries = self.audio_cache.entries.lock();
        keys.iter().any(|key| {
            entries.iter().find(|(name, _)| name == key).is_some_and(|(_, entry)| {
                entry.try_lock().is_ok_and(|entry| {
                    let input_healthy = entry
                        .input
                        .as_ref()
                        .and_then(|input| input.download.as_ref())
                        .is_none_or(|download| download.progress().2.is_none());
                    input_healthy
                        && (entry.source.as_ref().is_some_and(|(_, at, revision)| {
                            *revision == self.audio_cache_revision() && url_is_fresh(*at, Instant::now())
                        }) || (entry.source.is_none()
                            && entry.input.as_ref().is_some_and(|input| input.download.is_some())))
                })
            })
        })
    }
    pub fn audio_cache_revision(&self) -> u64 {
        self.audio_cache.revision.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Overrides the combined completed audio/cover disk capacity. `None` restores the 5 GiB default.
    pub fn set_cache_limit_bytes(&self, limit: Option<u64>) {
        self.disk_cache.set_limit(limit);
    }

    pub fn cache_stats(&self) -> CacheStats {
        self.disk_cache.stats(&self.cache.path())
    }

    async fn cached_audio_file(&self, cache: &Path, stem: &str) -> Option<PathBuf> {
        self.disk_cache.lookup_preparing(cache, CacheFileKind::Audio, stem).await
    }

    pub(crate) async fn cached_cover_file(&self, cache: &Path, stem: &str) -> Option<PathBuf> {
        if let Some(path) = self.disk_cache.lookup(cache, CacheFileKind::Cover, stem) {
            return Some(path);
        }
        // Cover names are deterministic, so an externally primed private cache can be adopted with one
        // O(1) metadata check rather than a directory scan.
        let path = cache.join("covers").join(stem);
        let probe = path.clone();
        let metadata = file_io(move || std::fs::metadata(probe)).await.ok().filter(|metadata| metadata.is_file())?;
        self.disk_cache.insert(cache, CacheFileKind::Cover, path.clone(), metadata.len());
        Some(path)
    }

    async fn enforce_cache_limit(&self, cache: &Path, pinned_audio: Option<&str>) {
        let mut protected = self.audio_cache.protected_stems();
        if let Some(stem) = pinned_audio {
            protected.insert(stem.to_owned());
        }
        self.disk_cache.enforce(cache, protected).await;
    }

    async fn cached_audio_input(&self, cache: &Path, path: PathBuf) -> Result<AudioInput, OmniError> {
        let stem = path.file_stem().and_then(|stem| stem.to_str()).map(str::to_owned);
        self.enforce_cache_limit(cache, stem.as_deref()).await;
        Ok(path.into())
    }

    pub(crate) async fn note_cover_cached(&self, cache: &Path, path: PathBuf, size: u64) {
        self.disk_cache.insert(cache, CacheFileKind::Cover, path, size);
        self.enforce_cache_limit(cache, None).await;
    }

    pub async fn lyrics(&self, track: &Track) -> Result<Option<folia_core::Lyrics>, OmniError> {
        let song = track.online.as_ref().ok_or(OmniError::Unavailable)?;
        let key = format!("lyrics-{}-{}", song.provider, song.id);
        let entry = self.audio_cache.entry(&key);
        let mut entry = entry.lock().await;
        if let Some(lyrics) = &entry.lyrics {
            return Ok(lyrics.clone());
        }
        let lyrics = self.fetch_lyrics(track).await?;
        entry.lyrics = Some(lyrics.clone());
        Ok(lyrics)
    }
    /// Resolves the original lightweight prefetch window sequentially; dropping the future cancels the pass.
    pub async fn prefetch(&self, plan: PrefetchPlan) {
        let revision = self.audio_cache_revision();
        for track in &plan.tracks {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if self.audio_cache_revision() != revision {
                return;
            }
            if let Err(err) = self.track_input(track, plan.quality, Load::Prefetch, &[]).await {
                tracing::debug!(error = &err as &dyn std::error::Error, "audio prefetch unavailable");
            }
            if self.audio_cache_revision() != revision {
                return;
            }
            if track.online.is_some()
                && let Err(err) = self.lyrics(track).await
            {
                tracing::debug!(error = &err as &dyn std::error::Error, "lyrics prefetch unavailable");
            }
        }
    }

    /// Returns as soon as a prefix is available; the decoder waits for later bytes on its own thread.
    pub async fn prepare_track_audio(&self, track: &Track, preference: AudioQuality) -> Result<AudioInput, OmniError> {
        self.prepare_track_audio_after(track, preference, &[]).await
    }

    /// Continues source fallback after a stream failed beyond the initial playable prefix.
    pub async fn prepare_track_audio_after(
        &self,
        track: &Track,
        preference: AudioQuality,
        failed: &[PathBuf],
    ) -> Result<AudioInput, OmniError> {
        self.read_track_input(track, preference, Load::Stream, failed).await
    }

    /// Compatibility for callers that need the complete file, including platform downloads.
    pub async fn fetch_track_audio(&self, track: &Track, preference: AudioQuality) -> Result<PathBuf, OmniError> {
        Ok(self.read_track_input(track, preference, Load::Complete, &[]).await?.path)
    }

    async fn read_track_input(
        &self,
        track: &Track,
        quality: AudioQuality,
        load: Load,
        failed: &[PathBuf],
    ) -> Result<AudioInput, OmniError> {
        if let Some(song) = track.online.as_ref()
            && !self.is_source_shown(&song.provider)
        {
            // Upstream isSourceSwitchedOn: a matching-only/off source never plays, even from a kept cache copy.
            return Err(OmniError::Unavailable);
        }
        loop {
            let mut access = self.cache.read().await?;
            let result = tokio::select! {
                biased;
                _ = access.changed.changed() => continue,
                result = self.track_input(track, quality, load, failed) => result,
            };
            if matches!(result, Err(OmniError::CacheMoving)) {
                continue;
            }
            return result;
        }
    }

    fn ranked_alternative_providers(&self, source_provider: &str) -> Vec<RankedProvider> {
        let mut ranked: Vec<_> = self
            .providers
            .iter()
            .filter(|provider| provider.id() != source_provider)
            .filter(|provider| self.is_source_shown(provider.id()))
            .filter_map(|provider| {
                provider.playback_quality_ceiling().map(|quality| RankedProvider {
                    id: provider.id(),
                    quality,
                    rank: crate::provider_quality_rank(provider.id(), quality),
                })
            })
            .collect();
        ranked.sort_by(|left, right| right.rank.cmp(&left.rank));
        ranked
    }

    async fn best_provider_candidate(
        &self,
        provider: RankedProvider,
        source_track: &Track,
        source: &OnlineId,
        metadata_key: &str,
        query: &str,
        use_cache: bool,
    ) -> ProviderProbe {
        let cache = self.cache.path();
        if use_cache {
            match crate::resolver::lookup_resolution(&cache, source, provider.id, metadata_key).await {
                Ok(Some(crate::resolver::CachedResolution::Positive(target))) => {
                    return ProviderProbe::Candidate(ProviderCandidate {
                        provider: provider.id,
                        quality: provider.quality,
                        target,
                        score: crate::resolver::MatchScore { score: 100, isrc: false, duration_delta: None },
                        cached: true,
                    });
                }
                Ok(Some(crate::resolver::CachedResolution::Negative)) => return ProviderProbe::Negative,
                Ok(None) => {}
                Err(err) => {
                    tracing::warn!(error = &err as &dyn std::error::Error, "best-quality resolution cache unreadable")
                }
            }
        }
        let Ok(target_provider) = self.provider(provider.id) else { return ProviderProbe::Unavailable };
        let page = match target_provider.search_songs(query, crate::resolver::SEARCH_LIMIT, 0).await {
            Ok(page) => page,
            Err(err) => {
                tracing::info!(
                    provider = provider.id,
                    error = &err as &dyn std::error::Error,
                    "best-quality provider search unavailable"
                );
                return ProviderProbe::Unavailable;
            }
        };
        let selected = crate::resolver::select_cross_provider_match(source_track, &page.items)
            .and_then(|(target, score)| target.online.map(|target| (target, score)));
        if let Some((target, score)) = selected {
            return ProviderProbe::Candidate(ProviderCandidate {
                provider: provider.id,
                quality: provider.quality,
                target,
                score,
                cached: false,
            });
        }
        if let Err(err) = crate::resolver::store_negative_resolution(&cache, source, metadata_key, provider.id).await {
            tracing::warn!(error = &err as &dyn std::error::Error, "best-quality negative cache write failed");
        }
        ProviderProbe::NoMatch
    }

    fn start_best_provider_search(
        &self,
        providers: &[RankedProvider],
        source_track: &Track,
        source: &OnlineId,
        metadata_key: &str,
        query: &str,
    ) -> BestProviderSearch {
        let mut tasks = tokio::task::JoinSet::new();
        for (index, provider) in providers.iter().copied().enumerate() {
            let omni = self.clone();
            let source_track = source_track.clone();
            let source = source.clone();
            let metadata_key = metadata_key.to_owned();
            let query = query.to_owned();
            tasks.spawn(async move {
                let result = tokio::time::timeout(
                    BEST_QUALITY_SEARCH_TIMEOUT,
                    omni.best_provider_candidate(provider, &source_track, &source, &metadata_key, &query, true),
                )
                .await;
                match result {
                    Ok(candidate) => (index, candidate),
                    Err(_) => {
                        tracing::info!(provider = provider.id, "best-quality provider search timed out");
                        (index, ProviderProbe::Unavailable)
                    }
                }
            });
        }
        BestProviderSearch {
            tasks,
            outcomes: providers.iter().map(|_| ProviderSearchOutcome { result: None, claimed: false }).collect(),
            saw_candidate: false,
        }
    }

    async fn best_quality_search_pass(
        &self,
        providers: &[RankedProvider],
        source_track: &Track,
        source: &OnlineId,
        metadata_key: &str,
        load: Load,
        failed: &[PathBuf],
    ) -> Result<(Option<AudioInput>, bool, bool), OmniError> {
        let query = crate::resolver::search_query(source_track);
        if query.trim().is_empty() || providers.is_empty() {
            return Ok((None, false, false));
        }
        let mut search = self.start_best_provider_search(providers, source_track, source, metadata_key, &query);
        while let Some(initial) = search.next_candidate().await {
            let mut candidate = initial;
            let mut refresh_cached = candidate.cached;
            loop {
                match self.platform_track_input(&candidate.target, candidate.quality, load, failed).await {
                    Ok(mut input) => {
                        input.resolved_via = Some(candidate.target.clone());
                        if !candidate.cached
                            && let Err(err) = crate::resolver::store_resolution(
                                &self.cache.path(),
                                source,
                                metadata_key,
                                Some((&candidate.target, candidate.score.score)),
                            )
                            .await
                        {
                            tracing::warn!(
                                error = &err as &dyn std::error::Error,
                                "best-quality positive cache write failed"
                            );
                        }
                        tracing::info!(
                            source = %format!("{}:{}", source.provider, source.id),
                            target = %format!("{}:{}", candidate.target.provider, candidate.target.id),
                            score = candidate.score.score,
                            isrc = candidate.score.isrc,
                            "resolved track through best-quality provider search"
                        );
                        search.abort();
                        return Ok((Some(input), true, false));
                    }
                    Err(err) if matches!(err, OmniError::CacheMoving | OmniError::StreamCancelled) => {
                        search.abort();
                        return Err(err);
                    }
                    Err(err) => {
                        tracing::info!(
                            provider = candidate.provider,
                            error = &err as &dyn std::error::Error,
                            "best-quality candidate unavailable; demoting"
                        );
                        if candidate.cached && refresh_cached {
                            refresh_cached = false;
                            if let Err(remove_err) = crate::resolver::remove_resolution(
                                &self.cache.path(),
                                source,
                                candidate.provider,
                                metadata_key,
                            )
                            .await
                            {
                                tracing::warn!(
                                    error = &remove_err as &dyn std::error::Error,
                                    "stale best-quality cache entry could not be removed"
                                );
                            }
                            let ranked =
                                RankedProvider { id: candidate.provider, quality: AudioQuality::Hires, rank: 0 };
                            if let ProviderProbe::Candidate(fresh) = self
                                .best_provider_candidate(ranked, source_track, source, metadata_key, &query, false)
                                .await
                            {
                                candidate = fresh;
                                continue;
                            }
                        }
                        break;
                    }
                }
            }
        }
        let saw_candidate = search.saw_candidate;
        let fresh_miss = search.outcomes.iter().any(|outcome| matches!(outcome.result, Some(ProviderProbe::NoMatch)));
        search.abort();
        Ok((None, saw_candidate, fresh_miss))
    }

    async fn best_quality_track_input(
        &self,
        track: &Track,
        song: &OnlineId,
        providers: &[RankedProvider],
        load: Load,
        failed: &[PathBuf],
    ) -> Result<Option<AudioInput>, OmniError> {
        let native = self.provider(&song.provider)?;
        let mut source_track = track.clone();
        match native.track_isrc(&source_track).await {
            Ok(Some(isrc)) => {
                source_track.online_info.get_or_insert_with(Default::default).isrc = Some(isrc);
            }
            Ok(None) => {}
            Err(err) => {
                tracing::debug!(error = &err as &dyn std::error::Error, "source track ISRC unavailable")
            }
        }
        let mut metadata_key = crate::resolver::resolution_metadata_key(&source_track);
        let (input, saw_candidate, fresh_miss) =
            self.best_quality_search_pass(providers, &source_track, song, &metadata_key, load, failed).await?;
        if input.is_some() || saw_candidate || !fresh_miss {
            return Ok(input);
        }
        if let Some(refreshed) = refreshed_source_track(&*native, &source_track).await {
            let previous_key = metadata_key.clone();
            merge_source_metadata(&mut source_track, refreshed);
            metadata_key = crate::resolver::resolution_metadata_key(&source_track);
            if metadata_key != previous_key {
                return self
                    .best_quality_search_pass(providers, &source_track, song, &metadata_key, load, failed)
                    .await
                    .map(|(input, _, _)| input);
            }
        }
        Ok(None)
    }

    async fn track_input(
        &self,
        track: &Track,
        preference: AudioQuality,
        load: Load,
        failed: &[PathBuf],
    ) -> Result<AudioInput, OmniError> {
        let song = track.online.as_ref().ok_or(OmniError::Unavailable)?;
        let lx_direct = song.provider == crate::LX_MUSIC_PROVIDER;
        let provider = if lx_direct { None } else { Some(self.provider(&song.provider)?) };
        let stem = format!("{}-{}", song.provider, song.id);
        let lx_info = if lx_direct {
            crate::counterparts::lxmusic_music_info(track)
        } else {
            provider.as_ref().and_then(|provider| provider.lx_music_info(track))
        };
        if let Some(info) = lx_info {
            for (id, script) in self.sources.active(info.source) {
                let key = cache_key(&format!("{stem}-lx-{id}-{}", preference.id()))?;
                if failed_key(failed, &key) {
                    continue;
                }
                // Owned captures: the same resolution runs again when a stream address dies
                // mid-download, after the resolving frame is long gone.
                let resolve = {
                    let (id, script, source, data) = (id.clone(), script.clone(), info.source, info.data.clone());
                    move || {
                        let (id, script, data) = (id.clone(), script.clone(), data.clone());
                        async move {
                            let info = crate::lx::MusicInfo { source, data };
                            Self::custom_audio_source(&id, &script, &info, preference)
                                .await
                                .ok_or(OmniError::Unavailable)
                        }
                    }
                };
                match self.load_source(&key, resolve, load).await {
                    Ok(input) => return Ok(input),
                    Err(err) => tracing::warn!(
                        source = id,
                        error = &err as &dyn std::error::Error,
                        "custom audio failed; trying next source"
                    ),
                }
            }
        }
        if lx_direct {
            return Err(OmniError::CustomSourceUnavailable);
        }
        let Some(provider) = provider else { return Err(OmniError::Unavailable) };
        self.allow_native_audio()?;
        let mode = self.cross_provider_mode();
        let mut cross_tried = false;
        if mode == CrossProviderMode::PreferYtm && song.provider != crate::resolver::TARGET_PROVIDER {
            cross_tried = true;
            match self.cross_provider_track_input(track, song, preference, load, failed).await {
                Ok(input) => return Ok(input),
                Err(err) => {
                    tracing::info!(error = &err as &dyn std::error::Error, "preferred cross-provider audio unavailable")
                }
            }
        }
        let mut best_tried = false;
        let alternatives = if mode == CrossProviderMode::BestQuality {
            self.ranked_alternative_providers(&song.provider)
        } else {
            Vec::new()
        };
        if mode == CrossProviderMode::BestQuality {
            let native_ceiling = provider.playback_quality_ceiling();
            let higher_exists = native_ceiling
                .is_none_or(|ceiling| alternatives.iter().any(|alternative| alternative.quality > ceiling));
            if higher_exists {
                best_tried = true;
                if let Some(input) = self.best_quality_track_input(track, song, &alternatives, load, failed).await? {
                    return Ok(input);
                }
            }
        }
        let result = self.platform_track_input(song, preference, load, failed).await;
        let result = match result {
            Err(err)
                if mode == CrossProviderMode::BestQuality
                    && !best_tried
                    && matches!(err, OmniError::SubscriptionRequired | OmniError::Unavailable) =>
            {
                match self.best_quality_track_input(track, song, &alternatives, load, failed).await {
                    Ok(Some(input)) => Ok(input),
                    Ok(None) => Err(err),
                    Err(resolve_err) => Err(resolve_err),
                }
            }
            Err(err)
                if !cross_tried
                    && mode == CrossProviderMode::Fallback
                    && matches!(err, OmniError::SubscriptionRequired | OmniError::Unavailable)
                    && song.provider != crate::resolver::TARGET_PROVIDER =>
            {
                match self.cross_provider_track_input(track, song, preference, load, failed).await {
                    Ok(input) => Ok(input),
                    Err(resolve_err) => {
                        tracing::info!(
                            error = &resolve_err as &dyn std::error::Error,
                            "cross-provider audio resolution found no playable match"
                        );
                        Err(err)
                    }
                }
            }
            result => result,
        };
        self.allow_native_audio()?;
        result
    }

    /// Resolves a track whose own provider cannot play it to a conservative YouTube Music match.
    /// Positive mappings are permanent for the same source metadata; negative answers are cached
    /// briefly because catalogs change, but only under a metadata fingerprint so stale queue rows
    /// cannot poison a later, better-identified copy of the same song.
    async fn cross_provider_track_input(
        &self,
        track: &Track,
        song: &folia_core::OnlineId,
        preference: AudioQuality,
        load: Load,
        failed: &[PathBuf],
    ) -> Result<AudioInput, OmniError> {
        let cache = self.cache.path();
        let native = self.provider(&song.provider)?;
        let mut source_track = track.clone();
        match native.track_isrc(&source_track).await {
            Ok(Some(isrc)) => {
                source_track.online_info.get_or_insert_with(Default::default).isrc = Some(isrc);
            }
            Ok(None) => {}
            Err(err) => {
                tracing::debug!(error = &err as &dyn std::error::Error, "source track ISRC unavailable")
            }
        }

        let mut metadata_key = crate::resolver::resolution_metadata_key(&source_track);
        match self.cached_cross_provider_input(&cache, song, &metadata_key, preference, load, failed).await? {
            CrossCacheOutcome::Input(input) => return Ok(input),
            CrossCacheOutcome::Negative => return Err(OmniError::Unavailable),
            CrossCacheOutcome::Miss => {}
        }

        if let Some((target_id, input, score)) =
            self.cross_provider_match_input(&source_track, preference, load, failed).await?
        {
            return self.finish_cross_provider_input(&cache, song, &metadata_key, target_id, input, score).await;
        }

        // No acceptable candidate yet. Before writing a negative answer, re-read the source row:
        // restored queues have carried a duration written by a previous substitute rather than by
        // the native catalog, which makes even an exact YouTube match look 8-10 seconds too far away.
        if let Some(refreshed) = refreshed_source_track(&*native, &source_track).await {
            let previous_key = metadata_key.clone();
            merge_source_metadata(&mut source_track, refreshed);
            metadata_key = crate::resolver::resolution_metadata_key(&source_track);
            if metadata_key != previous_key {
                tracing::info!(
                    source = %format!("{}:{}", song.provider, song.id),
                    "source metadata refreshed before cross-provider negative caching"
                );
                match self.cached_cross_provider_input(&cache, song, &metadata_key, preference, load, failed).await? {
                    CrossCacheOutcome::Input(input) => return Ok(input),
                    CrossCacheOutcome::Negative => return Err(OmniError::Unavailable),
                    CrossCacheOutcome::Miss => {}
                }
                if let Some((target_id, input, score)) =
                    self.cross_provider_match_input(&source_track, preference, load, failed).await?
                {
                    return self
                        .finish_cross_provider_input(&cache, song, &metadata_key, target_id, input, score)
                        .await;
                }
            }
        }

        if let Err(err) = crate::resolver::store_resolution(&cache, song, &metadata_key, None).await {
            tracing::warn!(error = &err as &dyn std::error::Error, "cross-provider negative cache write failed");
        }
        Err(OmniError::Unavailable)
    }

    async fn cached_cross_provider_input(
        &self,
        cache: &Path,
        song: &folia_core::OnlineId,
        metadata_key: &str,
        preference: AudioQuality,
        load: Load,
        failed: &[PathBuf],
    ) -> Result<CrossCacheOutcome, OmniError> {
        match crate::resolver::lookup_resolution(cache, song, crate::resolver::TARGET_PROVIDER, metadata_key).await {
            Ok(Some(crate::resolver::CachedResolution::Positive(target))) => {
                match self.platform_track_input(&target, preference, load, failed).await {
                    Ok(mut input) => {
                        input.resolved_via = Some(target);
                        Ok(CrossCacheOutcome::Input(input))
                    }
                    Err(err) if matches!(err, OmniError::Unavailable | OmniError::SubscriptionRequired) => {
                        tracing::info!(
                            error = &err as &dyn std::error::Error,
                            "cached cross-provider target is no longer playable; resolving again"
                        );
                        Ok(CrossCacheOutcome::Miss)
                    }
                    Err(err) => Err(err),
                }
            }
            Ok(Some(crate::resolver::CachedResolution::Negative)) => Ok(CrossCacheOutcome::Negative),
            Ok(None) => Ok(CrossCacheOutcome::Miss),
            Err(err) => {
                tracing::warn!(error = &err as &dyn std::error::Error, "cross-provider cache unreadable");
                Ok(CrossCacheOutcome::Miss)
            }
        }
    }

    async fn cross_provider_match_input(
        &self,
        source_track: &Track,
        preference: AudioQuality,
        load: Load,
        failed: &[PathBuf],
    ) -> Result<Option<(folia_core::OnlineId, AudioInput, crate::resolver::MatchScore)>, OmniError> {
        let query = crate::resolver::search_query(source_track);
        if query.trim().is_empty() {
            return Ok(None);
        }
        let target_provider = self.provider(crate::resolver::TARGET_PROVIDER)?;
        let page = target_provider.search_songs(&query, crate::resolver::SEARCH_LIMIT, 0).await?;
        let Some((target, score)) = crate::resolver::select_cross_provider_match(source_track, &page.items) else {
            return Ok(None);
        };
        let target_id = target.online.clone().ok_or(OmniError::Unavailable)?;
        let input = self.platform_track_input(&target_id, preference, load, failed).await?;
        Ok(Some((target_id, input, score)))
    }

    async fn finish_cross_provider_input(
        &self,
        cache: &Path,
        song: &folia_core::OnlineId,
        metadata_key: &str,
        target_id: folia_core::OnlineId,
        mut input: AudioInput,
        score: crate::resolver::MatchScore,
    ) -> Result<AudioInput, OmniError> {
        input.resolved_via = Some(target_id.clone());
        if let Err(err) =
            crate::resolver::store_resolution(cache, song, metadata_key, Some((&target_id, score.score))).await
        {
            tracing::warn!(error = &err as &dyn std::error::Error, "cross-provider cache write failed");
        }
        tracing::info!(
            source = %format!("{}:{}", song.provider, song.id),
            target = %format!("{}:{}", target_id.provider, target_id.id),
            score = score.score,
            isrc = score.isrc,
            "resolved track through cross-provider audio"
        );
        Ok(input)
    }

    async fn platform_track_input(
        &self,
        song: &folia_core::OnlineId,
        preference: AudioQuality,
        load: Load,
        failed: &[PathBuf],
    ) -> Result<AudioInput, OmniError> {
        let provider = self.provider(&song.provider)?;
        let level = resolve_quality(provider.audio_quality_levels(), preference);
        let raw_stem = format!("{}-{}", song.provider, song.id);
        let stem = cache_key(&raw_stem)?;
        let key = cache_key(&format!("{raw_stem}-{}", level.id()))?;
        if failed_key(failed, &key) || failed_key(failed, &stem) {
            return Err(OmniError::Unavailable);
        }
        let cache = self.cache.path();
        let dir = cache.join("audio");
        if let Some(path) = self.cached_audio_file(&cache, &key).await {
            return self.cached_audio_input(&cache, path).await;
        }
        if let Some(path) = self.cached_audio_file(&cache, &stem).await {
            return self.cached_audio_input(&cache, path).await;
        }
        if let Some(stream) = provider.streaming_audio_file(song, level) {
            let shared = self.audio_cache.entry(&key);
            let mut entry = shared.lock().await;
            if let Some(path) = self.cached_audio_file(&cache, &key).await {
                return self.cached_audio_input(&cache, path).await;
            }
            if let Some(input) = &entry.input {
                let result = ready(input, load).await;
                if result.is_ok() {
                    return result;
                }
                entry.input = None;
            }
            let stream = stream.await.map_err(|err| {
                if song.provider == "spotify" && spotify_audio_key_refusal(&err) {
                    OmniError::SubscriptionRequired
                } else {
                    err
                }
            })?;
            let input = self.download_streaming(&key, stream).await?;
            entry.input = Some(input.clone());
            let result = ready(&input, load).await;
            if result.is_err() {
                entry.input = None;
            }
            return result;
        }
        if let Some(file) = provider.audio_file(song, level) {
            if load == Load::Prefetch {
                return Ok(PathBuf::new().into());
            }
            let entry = self.audio_cache.entry(&key);
            let _guard = entry.lock().await;
            if let Some(path) = self.cached_audio_file(&cache, &key).await {
                return self.cached_audio_input(&cache, path).await;
            }
            let file = file.await?;
            validate_extension(&file.extension)?;
            let path = dir.join(format!("{key}.{}", file.extension));
            let io_err = |source| OmniError::Io { path: path.clone(), source };
            let partial = path.with_extension("part");
            let size = file.bytes.len() as u64;
            let (write_dir, write_partial, write_path, bytes) =
                (dir.clone(), partial.clone(), path.clone(), file.bytes);
            file_io(move || {
                std::fs::create_dir_all(write_dir)?;
                std::fs::write(&write_partial, bytes)?;
                std::fs::rename(write_partial, write_path)
            })
            .await
            .map_err(io_err)?;
            self.disk_cache.insert(&cache, CacheFileKind::Audio, path.clone(), size);
            self.enforce_cache_limit(&cache, Some(&key)).await;
            return Ok(path.into());
        }
        // Owned captures: re-resolution after a mid-download refusal repeats this exact call.
        let omni = self.clone();
        let song = song.clone();
        let resolve = move || {
            let (omni, song) = (omni.clone(), song.clone());
            async move {
                let provider = omni.provider(&song.provider)?;
                provider.audio_source(&song, level).await
            }
        };
        self.load_source(&key, resolve, load).await
    }

    async fn load_source<F: Future<Output = Result<AudioSource, OmniError>> + Send + 'static>(
        &self,
        key: &str,
        resolve: impl Fn() -> F + Send + Sync + 'static,
        load: Load,
    ) -> Result<AudioInput, OmniError> {
        let started = Instant::now();
        let cache = self.cache.path();
        let shared = self.audio_cache.entry(key);
        let mut entry = shared.lock().await;
        if let Some(path) = self.cached_audio_file(&cache, key).await {
            let mut input = self.cached_audio_input(&cache, path).await?;
            input.replay_gain = entry.source.as_ref().and_then(|(source, _, _)| source.replay_gain);
            input.clip_start_ms = entry.source.as_ref().and_then(|(source, _, _)| source.clip_start_ms);
            return Ok(input);
        }
        if entry.source.as_ref().is_some_and(|(source, at, revision)| {
            source.preview && (*revision != self.audio_cache_revision() || !url_is_fresh(*at, Instant::now()))
        }) {
            entry.input = None;
        }
        if let Some(input) = &entry.input {
            let result = ready(input, load).await;
            if result.is_ok() {
                return result;
            }
            entry.input = None;
            entry.source = None;
        }
        let revision = self.audio_cache_revision();
        if entry
            .source
            .as_ref()
            .is_none_or(|(_, at, generation)| *generation != revision || !url_is_fresh(*at, Instant::now()))
        {
            entry.source = Some((resolve().await?, Instant::now(), revision));
        }
        let Some((source, _, _)) = &entry.source else { return Err(OmniError::Unavailable) };
        tracing::debug!(
            song = key,
            resolve_ms = started.elapsed().as_secs_f64() * 1000.0,
            prefetch = load == Load::Prefetch,
            "playback address ready"
        );
        if load == Load::Prefetch {
            return Ok(PathBuf::new().into());
        }
        let refresh: Refresh =
            Box::new(move || -> BoxFuture<'static, Result<AudioSource, OmniError>> { Box::pin(resolve()) });
        let input = match self.download(key, source, started, refresh, load).await {
            Ok(input) => input,
            Err(err) => {
                entry.source = None;
                return Err(err);
            }
        };
        entry.input = Some(input.clone());
        let result = ready(&input, load).await;
        if result.is_err() {
            entry.source = None;
            entry.input = None;
        }
        tracing::debug!(
            song = key,
            ready_ms = started.elapsed().as_secs_f64() * 1000.0,
            streaming = load == Load::Stream,
            "playback input ready"
        );
        result
    }

    async fn download(
        &self,
        key: &str,
        source: &AudioSource,
        started: Instant,
        refresh: Refresh,
        load: Load,
    ) -> Result<AudioInput, OmniError> {
        validate_extension(&source.extension)?;
        let name = if source.preview { format!("{key}-preview") } else { key.to_owned() };
        let mut access = self.cache.writer()?;
        let dir = access.path.join("audio");
        let path = dir.join(format!("{name}.{}", source.extension));
        let io_err = |source| OmniError::Io { path: path.clone(), source };
        let create_dir = dir.clone();
        file_io(move || std::fs::create_dir_all(create_dir)).await.map_err(io_err)?;
        // YouTube's googlevideo hosts throttle a whole-file GET to a crawl but answer ranged
        // chunks at full speed, which is how their own DASH clients fetch. The loopback mod-media
        // bridge takes the same sequential shape: upstream Chromium issues range reads into the
        // mod's TrackBuffer, and a plain GET would ask ytm for the whole file in one logical read.
        let exclusive = single_consumer_host(&source.url) || self.force_single_consumer();
        let chunked = exclusive || mod_media_bridge_url(&source.url);
        // Single-consumer hosts never see two downloads of this app at once: not a skipped track
        // still finishing behind the next one, not an automix preload inside the last seconds.
        // The permit rides into the background task so the whole file — not just the first
        // piece — is covered, and waiting for it is bounded because every holder's deadline is.
        if exclusive && load == Load::Stream {
            self.audio_cache.cancel_stream();
        }
        let gate = if exclusive {
            Some(
                self.stream_gate
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| OmniError::Response("stream gate closed".into()))?,
            )
        } else {
            None
        };
        // Registration happens only after the permit is ours, preserving the invariant that at most
        // one live producer is represented. The original sender is kept inside the producer task so
        // non-gated downloads never see a closed cancellation channel.
        let (cancel_sender, mut cancel) = watch::channel(false);
        if exclusive {
            self.audio_cache.register_stream(cancel_sender.clone());
        }
        // The no-progress deadline starts only once the download can actually reach the network:
        // time spent queued behind the gate is not this download's progress to watchdog.
        let deadline = tokio::time::Instant::now() + DOWNLOAD_TIMEOUT;
        // Nothing is written yet, so refusal recovery here is bounded tighter than mid-download:
        // a dead track must still fail in time for the queue, a refused one gets its fresh address.
        let give_up = deadline.min(tokio::time::Instant::now() + INITIAL_RETRY_BUDGET);
        let mut url = source.url.clone();
        let piece0 = chunked.then_some((0, DOWNLOAD_CHUNK - 1));
        let response = tokio::select! {
            biased;
            _ = stream_cancelled(&mut cancel) => Err(OmniError::StreamCancelled),
            response = fetch_retried(&self.http, &mut url, piece0, &refresh, source, deadline, give_up, key) => response,
        }?;
        let ranged = chunked && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        let total = if ranged {
            let total = response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(crate::content_range_total);
            match total {
                Some(total) => {
                    validate_piece(&response, 0, total, DOWNLOAD_CHUNK)?;
                    Some(total)
                }
                None => return Err(OmniError::Response("audio chunk without a content range".into())),
            }
        } else {
            None
        };
        tracing::debug!(song = key, headers_ms = started.elapsed().as_secs_f64() * 1000.0, "playback download started");
        let partial = path.with_extension("part");
        let writer = AsyncFile::create(&partial).await.map_err(io_err)?;
        let reader = AsyncFile::open(&partial).await.map_err(io_err)?;
        let download = Download::new(reader, total.or_else(|| response.content_length()));
        if exclusive {
            download.mark_exclusive();
        }
        // The out-of-band range worker is itself a second consumer of the host, exactly what
        // single-consumer hosts answer with 403; there decoder seeks wait at the byte frontier
        // instead. Every other host keeps its seek ranges as before.
        let ranges = if chunked {
            None
        } else {
            crate::audio_ranges::start(self.http.clone(), &response, partial.clone(), download.clone())
        };
        let input = AudioInput {
            path: path.clone(),
            download: Some(download.clone()),
            resolved_via: None,
            replay_gain: source.replay_gain,
            clip_start_ms: source.clip_start_ms,
        };
        let key = key.to_owned();
        let stem = name.clone();
        let cache = access.path.clone();
        let disk_cache = Arc::clone(&self.disk_cache);
        let memory_cache = Arc::clone(&self.audio_cache);
        let http = self.http.clone();
        let url = response.url().to_string();
        let expected = source.clone();
        tokio::spawn(async move {
            // Held until the file is complete or the attempt dies: the next single-consumer
            // download may only start once this one is fully off the host.
            let _gate = gate;
            let _cancel_sender = cancel_sender;
            let mut finish_guard = DownloadFinishGuard::new(&download);
            let result = tokio::select! {
                biased;
                _ = access.changed.changed() => Err(OmniError::CacheMoving),
                _ = stream_cancelled(&mut cancel) => Err(OmniError::StreamCancelled),
                result = async {
                    match (ranged, total) {
                        (true, Some(total)) => {
                            write_ranged_download(
                                http,
                                Some(response),
                                url,
                                refresh,
                                expected,
                                total,
                                0,
                                DOWNLOAD_CHUNK,
                                writer,
                                &download,
                                &key,
                                &path,
                                started,
                                deadline,
                            )
                            .await
                        }
                        _ => write_download(response, writer, &download, &key, &path, started, deadline).await,
                    }
                } => result,
            };
            if let Some(ranges) = ranges {
                ranges.abort();
                if let Err(err) = ranges.await
                    && !err.is_cancelled()
                {
                    tracing::warn!(error = &err as &dyn std::error::Error, "audio range worker stopped");
                }
            }
            let result = match result {
                Ok(()) => {
                    let (rename_partial, rename_path) = (partial.clone(), path.clone());
                    match file_io(move || {
                        std::fs::rename(rename_partial, &rename_path)?;
                        std::fs::metadata(rename_path).map(|metadata| metadata.len())
                    })
                    .await
                    {
                        Ok(size) => {
                            disk_cache.insert(&cache, CacheFileKind::Audio, path.clone(), size);
                            let mut protected = memory_cache.protected_stems();
                            protected.insert(stem.clone());
                            disk_cache.enforce(&cache, protected).await;
                            Ok(())
                        }
                        Err(source) => Err(OmniError::Io { path: path.clone(), source }),
                    }
                }
                Err(error) => Err(error),
            };
            if let Err(error) = &result {
                if matches!(error, OmniError::CacheMoving | OmniError::StreamCancelled) {
                    tracing::debug!(song = key, error = error as &dyn std::error::Error, "audio download cancelled");
                } else {
                    tracing::error!(song = key, error = error as &dyn std::error::Error, "audio download failed");
                }
                let cleanup = partial.clone();
                if let Err(err) = file_io(move || std::fs::remove_file(cleanup)).await {
                    tracing::warn!(error = &err as &dyn std::error::Error, "cannot remove incomplete audio");
                }
            }
            download.finish(result.map_err(|error| folia_store::error_chain(&error)));
            finish_guard.disarm();
            drop(access);
        });
        Ok(input)
    }

    /// Starts a provider-owned decrypted byte producer behind Omni's progressive disk file.
    /// The first chunks become readable immediately; the producer continues in the background,
    /// so streaming playback, prefetch/automix reuse and the completed disk cache share one copy.
    async fn download_streaming(&self, key: &str, stream: StreamingAudioFile) -> Result<AudioInput, OmniError> {
        validate_extension(&stream.extension)?;
        let mut access = self.cache.writer()?;
        let dir = access.path.join("audio");
        let path = dir.join(format!("{key}.{}", stream.extension));
        let io_err = |source| OmniError::Io { path: path.clone(), source };
        let create_dir = dir.clone();
        file_io(move || std::fs::create_dir_all(create_dir)).await.map_err(io_err)?;
        let partial = path.with_extension("part");
        let write_partial = partial.clone();
        let writer = file_io(move || File::create(write_partial)).await.map_err(io_err)?;
        let read_partial = partial.clone();
        let reader = file_io(move || File::open(read_partial)).await.map_err(io_err)?;
        let download = Download::new(reader, stream.total);
        let input =
            AudioInput { path: path.clone(), download: Some(download.clone()), resolved_via: None, replay_gain: None, clip_start_ms: None };
        let key = key.to_owned();
        let stem = key.clone();
        let cache = access.path.clone();
        let disk_cache = Arc::clone(&self.disk_cache);
        let memory_cache = Arc::clone(&self.audio_cache);
        tokio::spawn(async move {
            let mut finish_guard = DownloadFinishGuard::new(&download);
            let produce = stream.produce;
            let producer_download = download.clone();
            let producer_path = partial.clone();
            let result = tokio::select! {
                biased;
                _ = access.changed.changed() => Err(OmniError::CacheMoving),
                result = tokio::task::spawn_blocking(move || {
                    let mut sink = ProgressiveSink { file: writer, bytes: 0, download: producer_download, path: producer_path };
                    (produce)(&mut sink)?;
                    sink.file.flush().map_err(|source| OmniError::Io { path: sink.path.clone(), source })
                }) => match result {
                    Ok(result) => result,
                    Err(err) => Err(OmniError::Response(format!("streaming audio producer stopped: {err}"))),
                },
            };
            let result = match result {
                Ok(()) => {
                    let (rename_partial, rename_path) = (partial.clone(), path.clone());
                    match file_io(move || {
                        std::fs::rename(rename_partial, &rename_path)?;
                        std::fs::metadata(rename_path).map(|metadata| metadata.len())
                    })
                    .await
                    {
                        Ok(size) => {
                            disk_cache.insert(&cache, CacheFileKind::Audio, path.clone(), size);
                            let mut protected = memory_cache.protected_stems();
                            protected.insert(stem.clone());
                            disk_cache.enforce(&cache, protected).await;
                            Ok(())
                        }
                        Err(source) => Err(OmniError::Io { path: path.clone(), source }),
                    }
                }
                Err(error) => Err(error),
            };
            if let Err(error) = &result {
                if matches!(error, OmniError::CacheMoving) {
                    tracing::debug!(song = key, "streaming audio cancelled for cache relocation");
                } else {
                    tracing::error!(song = key, error = error as &dyn std::error::Error, "streaming audio failed");
                }
                if let Err(err) = std::fs::remove_file(&partial) {
                    tracing::warn!(error = &err as &dyn std::error::Error, "cannot remove incomplete streaming audio");
                }
            }
            download.finish(result.map_err(|error| folia_store::error_chain(&error)));
            finish_guard.disarm();
            drop(access);
        });
        Ok(input)
    }
}

/// Streams off these hosts are fetched one piece at a time, one download at a time, nothing
/// else in parallel: googlevideo answers overlapping fast consumers — even of different videos —
/// with 403 past the first piece, and the refusal outlives the overlap itself. Live probe evidence:
/// six parallel piecewise downloads, five refused at their second piece while the one winner
/// stayed clean; a hot address space then keeps refusing even fresh re-resolved addresses.
pub fn single_consumer_host(url: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .is_some_and(|host| host == "googlevideo.com" || host.ends_with(".googlevideo.com"))
}

/// The app bridge serving rewritten `folia-mod://` media. It is not a fragile
/// single-consumer host — the mod-side TrackBuffer explicitly supports shared
/// readers — but its media contract is the browser's ranged one, so Omni fetches
/// it in the same sequential pieces instead of one whole-file logical read.
fn mod_media_bridge_url(url: &str) -> bool {
    reqwest::Url::parse(url).ok().is_some_and(|url| {
        matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "::1")) && url.path().starts_with("/m/")
    })
}

async fn stream_cancelled(cancel: &mut watch::Receiver<bool>) {
    if *cancel.borrow() {
        return;
    }
    loop {
        if cancel.changed().await.is_err() || *cancel.borrow() {
            break;
        }
    }
}

/// Omni's side of a provider stream: ordered decrypted bytes land at the frontier and every
/// chunk is published before the producer is asked for the next one.
struct ProgressiveSink {
    file: File,
    bytes: u64,
    download: Download,
    path: PathBuf,
}

impl AudioChunkSink for ProgressiveSink {
    fn write_chunk(&mut self, chunk: &[u8]) -> Result<(), OmniError> {
        if chunk.is_empty() {
            return Ok(());
        }
        self.file.write_all(chunk).map_err(|source| OmniError::Io { path: self.path.clone(), source })?;
        self.bytes += chunk.len() as u64;
        self.download.publish(self.bytes);
        Ok(())
    }
}

/// Publishes a terminal error if the producer task ends before its explicit completion publish.
/// Without this a panic or unexpected task cancellation would leave decoder readers asleep forever.
struct DownloadFinishGuard {
    download: Download,
    armed: bool,
}

impl DownloadFinishGuard {
    fn new(download: &Download) -> Self {
        Self { download: download.clone(), armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for DownloadFinishGuard {
    fn drop(&mut self) {
        if self.armed {
            self.download.finish(Err("audio download producer ended before completion".into()));
        }
    }
}

fn spotify_audio_key_refusal(err: &OmniError) -> bool {
    let text = err.to_string().to_ascii_lowercase();
    text.contains("audio key") || text.contains("key error") || text.contains("keying error")
}

fn failed_key(failed: &[PathBuf], key: &str) -> bool {
    failed.iter().any(|path| {
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| stem == key || stem.strip_suffix("-preview") == Some(key))
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Load {
    Prefetch,
    Stream,
    Complete,
}

async fn ready(input: &AudioInput, load: Load) -> Result<AudioInput, OmniError> {
    if let Some(download) = &input.download {
        loop {
            let (bytes, done, error) = download.progress();
            if let Some(error) = error {
                return Err(OmniError::Response(error));
            }
            if done || load == Load::Prefetch || (load == Load::Stream && bytes >= PLAYABLE_PREFIX) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    Ok(input.clone())
}

/// One ranged GET of `[start, end]` (open-ended without `end`). The answer is only the transport
/// here; callers validate its content range against the frontier they asked for.
async fn get_ranged(
    http: &reqwest::Client,
    url: &str,
    start: u64,
    end: Option<u64>,
    deadline: tokio::time::Instant,
) -> Result<reqwest::Response, OmniError> {
    let range = match end {
        Some(end) => format!("bytes={start}-{end}"),
        None => format!("bytes={start}-"),
    };
    tokio::time::timeout_at(
        deadline,
        http.get(url).header(reqwest::header::RANGE, range).header(reqwest::header::ACCEPT_ENCODING, "identity").send(),
    )
    .await
    .map_err(|_| OmniError::AudioTimeout("more audio data"))?
    .and_then(reqwest::Response::error_for_status)
    .map_err(|err| OmniError::Http(err.without_url()))
}

/// `(start, end, total)` of a `Content-Range` answer, all three parsed or nothing.
fn piece_content_range(response: &reqwest::Response) -> Option<(u64, u64, u64)> {
    let header = response.headers().get(reqwest::header::CONTENT_RANGE)?.to_str().ok()?;
    crate::stream::content_range(header)
}

/// The inclusive end a piece request for `[start, start + chunk)` truncated at `total` asks for.
fn piece_end(start: u64, total: u64, chunk: u64) -> u64 {
    start.saturating_add(chunk).min(total) - 1
}

/// A piece answer is only usable when it is partial content covering exactly the byte interval
/// asked for, out of the same total length: anything else written at the frontier would corrupt
/// the progressive file rather than continue it. Both endpoint and total are checked because a
/// wildcard or malformed range is not evidence that these are the requested bytes.
fn validate_piece(response: &reqwest::Response, start: u64, total: u64, chunk: u64) -> Result<(), OmniError> {
    if response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(OmniError::Response("audio chunk refused".into()));
    }
    if total == 0
        || start >= total
        || piece_content_range(response)
            .is_none_or(|(from, end, length)| from != start || length != total || end != piece_end(start, total, chunk))
    {
        return Err(OmniError::Response("audio chunk mismatched".into()));
    }
    Ok(())
}

/// The refusal currencies worth a fresh address: forbidden and gone mean the signed URL itself
/// died, which is what googlevideo does to its stream addresses mid-playback; ytm's mod media
/// contract uses bare 503 for the same permanent-for-this-URL meaning.
fn refused_forever(err: &OmniError) -> bool {
    matches!(err, OmniError::Http(err) if err.status().is_some_and(|status| {
        matches!(status, reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::GONE | reqwest::StatusCode::SERVICE_UNAVAILABLE)
    }))
}

/// Retryable transport damage: an HTTP error answer, a broken connection, or a piece body whose
/// length contradicts its validated range. Timeouts and disk failures are the download's own
/// designed failures and never retried.
fn retryable(err: &OmniError) -> bool {
    matches!(err, OmniError::Http(_))
        || matches!(err, OmniError::Response(message) if matches!(message.as_str(), "audio piece body overrun" | "audio piece body short"))
}

fn retry_delay(failures: u32) -> Duration {
    (RETRY_FIRST * 2u32.pow(failures.saturating_sub(1).min(4))).min(RETRY_CAP)
}

/// A fresh address for the same song from the same resolution, adopted only when it describes
/// the same audio object: container, quality level and preview/full-track identity all match.
/// Otherwise bytes already written cannot be assumed to belong to the refreshed object.
async fn refresh_url(refresh: &Refresh, expected: &AudioSource, key: &str) -> Option<String> {
    match refresh().await {
        Ok(source)
            if source.extension == expected.extension
                && source.level == expected.level
                && source.preview == expected.preview
                && !source.url.is_empty() =>
        {
            Some(source.url)
        }
        Ok(_) => {
            tracing::warn!(song = key, "refreshed audio source changed identity; keeping the refused address");
            None
        }
        Err(err) => {
            tracing::debug!(song = key, error = &err as &dyn std::error::Error, "audio address refresh unavailable");
            None
        }
    }
}

/// One GET with bounded retries: a refused or broken answer is re-asked after a growing delay, and
/// a forbidden answer first re-resolves the stream address, since googlevideo URLs die mid-stream.
/// Retries never outlive `give_up`; the deadline watchdogs each attempt itself. `url` carries the
/// address currently in use, replaced when a refresh is adopted.
async fn fetch_retried(
    http: &reqwest::Client,
    url: &mut String,
    piece: Option<(u64, u64)>,
    refresh: &Refresh,
    expected: &AudioSource,
    deadline: tokio::time::Instant,
    give_up: tokio::time::Instant,
    key: &str,
) -> Result<reqwest::Response, OmniError> {
    let mut failures = 0_u32;
    let mut refreshed = false;
    loop {
        let result = match piece {
            Some((start, end)) => get_ranged(http, url, start, Some(end), deadline).await,
            None => tokio::time::timeout_at(
                deadline,
                http.get(url.as_str()).header(reqwest::header::ACCEPT_ENCODING, "identity").send(),
            )
            .await
            .map_err(|_| OmniError::AudioTimeout("response headers"))?
            .and_then(reqwest::Response::error_for_status)
            .map_err(|err| OmniError::Http(err.without_url())),
        };
        let err = match result {
            Ok(response) => return Ok(response),
            Err(err) => err,
        };
        if !retryable(&err) || tokio::time::Instant::now() >= give_up {
            return Err(err);
        }
        failures += 1;
        if refused_forever(&err) && !refreshed {
            refreshed = true;
            if let Some(fresh) = refresh_url(refresh, expected, key).await {
                tracing::info!(song = key, "stream address refused; re-resolved a fresh one");
                *url = fresh;
                continue;
            }
        }
        let delay = retry_delay(failures);
        tracing::debug!(
            song = key,
            failures,
            delay_ms = delay.as_millis() as u64,
            error = &err as &dyn std::error::Error,
            "audio piece refused; retrying"
        );
        let remaining = give_up.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(err);
        }
        tokio::time::sleep(delay.min(remaining)).await;
    }
}

/// The shared body copy loop: bytes land at the frontier in order, the no-progress deadline
/// extends with every byte once playback can start. One failure anywhere in the body abandons
/// the piece; what was written stays valid because the frontier only moves forward.
async fn stream_body(
    response: &mut reqwest::Response,
    file: &mut AsyncFile,
    download: &Download,
    bytes: &mut u64,
    limit: Option<u64>,
    key: &str,
    started: Instant,
    deadline: &mut tokio::time::Instant,
    path: &std::path::Path,
) -> Result<(), OmniError> {
    let io_err = |source| OmniError::Io { path: path.to_owned(), source };
    while let Some(chunk) = tokio::time::timeout_at(*deadline, response.chunk())
        .await
        .map_err(|_| {
            OmniError::AudioTimeout(if *bytes < PLAYABLE_PREFIX { "initial audio data" } else { "more audio data" })
        })?
        .map_err(|err| OmniError::Http(err.without_url()))?
    {
        if *bytes == 0 {
            tracing::debug!(
                song = key,
                first_ms = started.elapsed().as_secs_f64() * 1000.0,
                "playback first audio bytes"
            );
        }
        let (write_len, overrun) = match limit {
            Some(limit) => {
                let remaining = limit.saturating_sub(*bytes).min(usize::MAX as u64) as usize;
                (remaining.min(chunk.len()), chunk.len() > remaining)
            }
            None => (chunk.len(), false),
        };
        file.write_all(chunk[..write_len].to_vec()).await.map_err(io_err)?;
        *bytes += write_len as u64;
        download.publish(*bytes);
        if *bytes >= PLAYABLE_PREFIX && write_len != 0 {
            *deadline = tokio::time::Instant::now() + DOWNLOAD_TIMEOUT;
        }
        if overrun {
            return Err(OmniError::Response("audio piece body overrun".into()));
        }
    }
    if limit.is_some_and(|limit| *bytes != limit) {
        return Err(OmniError::Response("audio piece body short".into()));
    }
    Ok(())
}

/// One piece at the byte frontier: the preloaded answer is used as-is, anything else is asked for
/// and validated before its body joins the file. Partial writes are never a corruption risk —
/// the next attempt re-asks exactly the frontier they advanced to.
async fn piece_unit(
    http: &reqwest::Client,
    url: &str,
    preloaded: Option<reqwest::Response>,
    bytes: &mut u64,
    total: u64,
    chunk: u64,
    file: &mut AsyncFile,
    download: &Download,
    key: &str,
    started: Instant,
    deadline: &mut tokio::time::Instant,
    path: &std::path::Path,
) -> Result<(), OmniError> {
    let end = piece_end(*bytes, total, chunk);
    let mut open = match preloaded {
        Some(open) => open,
        None => get_ranged(http, url, *bytes, Some(end), *deadline).await?,
    };
    validate_piece(&open, *bytes, total, chunk)?;
    stream_body(&mut open, file, download, bytes, Some(end + 1), key, started, deadline, path).await
}

/// The progressive file, filled one ranged piece at a time — for hosts that throttle plain GETs
/// from the start, or continuing a broken plain download at its frontier. A piece that is refused
/// or breaks mid-body is retried at the byte frontier it left, never duplicating a byte; a
/// forbidden answer re-resolves the stream address once per failure streak and the download
/// carries on against the fresh address, since the platform hands out the same bytes again.
/// Retries ride inside the download's no-progress deadline, so a poisoned-address episode shorter
/// than a minute is survived instead of killing playback.
async fn write_ranged_download(
    http: reqwest::Client,
    preloaded: Option<reqwest::Response>,
    mut url: String,
    refresh: Refresh,
    expected: AudioSource,
    total: u64,
    mut bytes: u64,
    chunk: u64,
    mut file: AsyncFile,
    download: &Download,
    key: &str,
    path: &std::path::Path,
    started: Instant,
    mut deadline: tokio::time::Instant,
) -> Result<(), OmniError> {
    let io_err = |source| OmniError::Io { path: path.to_owned(), source };
    let mut preloaded = preloaded;
    let mut failures = 0_u32;
    let mut refreshed = false;
    while bytes < total {
        let piece = piece_unit(
            &http,
            &url,
            preloaded.take(),
            &mut bytes,
            total,
            chunk,
            &mut file,
            download,
            key,
            started,
            &mut deadline,
            path,
        )
        .await;
        if let Err(err) = piece {
            if !retryable(&err) || tokio::time::Instant::now() >= deadline {
                return Err(err);
            }
            failures += 1;
            if refused_forever(&err) && !refreshed {
                refreshed = true;
                if let Some(fresh) = refresh_url(&refresh, &expected, key).await {
                    tracing::info!(song = key, bytes, "stream address refused mid-download; re-resolved a fresh one");
                    url = fresh;
                    continue;
                }
            }
            let delay = retry_delay(failures);
            tracing::debug!(
                song = key,
                bytes,
                total,
                failures,
                delay_ms = delay.as_millis() as u64,
                error = &err as &dyn std::error::Error,
                "audio piece failed; retrying at the byte frontier"
            );
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Err(err);
            }
            tokio::time::sleep(delay.min(remaining)).await;
        } else {
            failures = 0;
            refreshed = false;
        }
    }
    if bytes != total {
        return Err(OmniError::Response("incomplete audio download".into()));
    }
    file.flush().await.map_err(io_err)?;
    tracing::debug!(
        song = key,
        bytes,
        complete_ms = started.elapsed().as_secs_f64() * 1000.0,
        "playback download complete"
    );
    Ok(())
}

/// The plain whole-file GET every host always had. Its mid-stream failure semantics are
/// unchanged on purpose: the stream is one request, so there is nothing to re-ask at a frontier
/// the host never validated. Refusal recovery for these hosts happens at the initial request.
async fn write_download(
    response: reqwest::Response,
    mut file: AsyncFile,
    download: &Download,
    key: &str,
    path: &std::path::Path,
    started: Instant,
    mut deadline: tokio::time::Instant,
) -> Result<(), OmniError> {
    let expected = response.content_length();
    let io_err = |source| OmniError::Io { path: path.to_owned(), source };
    let mut response = response;
    let mut bytes = 0_u64;
    stream_body(&mut response, &mut file, download, &mut bytes, None, key, started, &mut deadline, path).await?;
    if bytes == 0 || expected.is_some_and(|length| length != bytes) {
        return Err(OmniError::Response("incomplete audio download".into()));
    }
    file.flush().await.map_err(io_err)?;
    tracing::debug!(
        song = key,
        bytes,
        complete_ms = started.elapsed().as_secs_f64() * 1000.0,
        "playback download complete"
    );
    Ok(())
}

fn validate_extension(extension: &str) -> Result<(), OmniError> {
    if extension.is_empty() || !extension.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(OmniError::Response("invalid audio extension".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    // Piecewise download recovery against scripted fixture servers: refusal retries, stream
    // address refresh mid-download, frontier-exact continuation and validation hard failures.
    use super::*;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::sync::Mutex as SyncMutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn write_response(stream: &mut std::net::TcpStream, status: &str, headers: &str, body: &[u8]) {
        write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n", body.len())
            .unwrap();
        stream.write_all(body).unwrap();
        stream.flush().unwrap();
    }

    fn read_range(stream: &mut std::net::TcpStream) -> Option<(u64, Option<u64>)> {
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut request = Vec::new();
        let mut block = [0_u8; 2048];
        loop {
            let read = stream.read(&mut block).unwrap_or(0);
            if read == 0 {
                break;
            }
            request.extend_from_slice(&block[..read]);
            if request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                break;
            }
        }
        let text = String::from_utf8_lossy(&request).to_ascii_lowercase();
        let line = text.lines().find_map(|line| line.strip_prefix("range: bytes="))?;
        let (start, end) = line.trim_end().split_once('-')?;
        Some((start.parse().ok()?, if end.is_empty() { None } else { end.parse().ok() }))
    }

    /// One piecewise fixture server on a thread: every connection is answered by `answer`
    /// with its requested range and how many connections came before it.
    struct Fixture {
        url: String,
        stop: Arc<AtomicBool>,
        ranges: Arc<SyncMutex<Vec<(u64, Option<u64>)>>>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Fixture {
        fn start(answer: impl Fn(&mut std::net::TcpStream, u64, Option<u64>, usize) + Send + 'static) -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/audio", listener.local_addr().unwrap());
            listener.set_nonblocking(true).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let ranges = Arc::new(SyncMutex::new(Vec::new()));
            let (stopping, seen) = (stop.clone(), ranges.clone());
            let thread = std::thread::spawn(move || {
                let mut index = 0_usize;
                while !stopping.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            stream.set_nonblocking(false).unwrap();
                            // Abandoned or malformed connections are dropped, not answered.
                            let Some((start, end)) = read_range(&mut stream) else { continue };
                            seen.lock().unwrap().push((start, end));
                            answer(&mut stream, start, end, index);
                            index += 1;
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        Err(_) => return,
                    }
                }
            });
            Self { url, stop, ranges, thread: Some(thread) }
        }

        fn requested(&self) -> Vec<(u64, Option<u64>)> {
            self.ranges.lock().unwrap().clone()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    fn pieceful(data: &'static [u8]) -> impl Fn(&mut std::net::TcpStream, u64, Option<u64>, usize) {
        move |stream, start, end, _| {
            let end = end.unwrap_or(data.len() as u64 - 1).min(data.len() as u64 - 1);
            let total = data.len() as u64;
            write_response(
                stream,
                "206 Partial Content",
                &format!("Content-Range: bytes {start}-{end}/{total}\r\n"),
                &data[start as usize..=end as usize],
            );
        }
    }

    fn bytes_pattern(len: usize) -> Vec<u8> {
        (0..len).map(|index| ((index / 977) % 233) as u8).collect()
    }

    fn failing_refresh() -> Refresh {
        Box::new(|| -> BoxFuture<'static, Result<AudioSource, OmniError>> {
            Box::pin(async { Err(OmniError::Unavailable) })
        })
    }

    fn refreshing(url: String) -> Refresh {
        Box::new(move || -> BoxFuture<'static, Result<AudioSource, OmniError>> {
            let url = url.clone();
            Box::pin(async move {
                Ok(AudioSource {
                    url,
                    extension: "m4a".into(),
                    preview: false,
                    clip_start_ms: None,
                    level: AudioQuality::High,
                    replay_gain: None,
                })
            })
        })
    }

    fn expected_source() -> AudioSource {
        AudioSource {
            url: "unused".into(),
            extension: "m4a".into(),
            preview: false,
            clip_start_ms: None,
            level: AudioQuality::High,
            replay_gain: None,
        }
    }

    struct Download3 {
        dir: PathBuf,
    }

    impl Download3 {
        fn new() -> Self {
            let unique = format!(
                "folia-audio-cache-test-{}-{}",
                std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos())
            );
            let dir = std::env::temp_dir().join(unique);
            std::fs::create_dir_all(&dir).unwrap();
            Self { dir }
        }

        fn path(&self) -> PathBuf {
            self.dir.join("piece.part")
        }
    }

    impl Drop for Download3 {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    async fn run_download(
        fixture_url: &str,
        refresh: Refresh,
        total: u64,
        deadline: Duration,
    ) -> (Result<(), OmniError>, PathBuf, Download3) {
        run_download_pieces(fixture_url, refresh, total, deadline, DOWNLOAD_CHUNK).await
    }

    async fn run_download_pieces(
        fixture_url: &str,
        refresh: Refresh,
        total: u64,
        deadline: Duration,
        chunk: u64,
    ) -> (Result<(), OmniError>, PathBuf, Download3) {
        let scratch = Download3::new();
        let path = scratch.path();
        let file = AsyncFile::create(&path).await.unwrap();
        let reader = File::open(&path).unwrap();
        let download = Download::new(reader, Some(total));
        let result = write_ranged_download(
            crate::test_reqwest_client(),
            None,
            fixture_url.to_owned(),
            refresh,
            expected_source(),
            total,
            0,
            chunk,
            file,
            &download,
            "test-song",
            &path,
            Instant::now(),
            tokio::time::Instant::now() + deadline,
        )
        .await;
        (result, path, scratch)
    }

    #[tokio::test]
    async fn refreshed_address_with_a_changed_identity_is_never_adopted() {
        let expected = expected_source();
        assert_eq!(
            refresh_url(&refreshing("https://fresh.test/audio".into()), &expected, "song").await.as_deref(),
            Some("https://fresh.test/audio")
        );
        for (preview, level, extension) in [
            (true, AudioQuality::High, "m4a"),
            (false, AudioQuality::Standard, "m4a"),
            (false, AudioQuality::High, "webm"),
        ] {
            let refresh: Refresh = Box::new(move || -> BoxFuture<'static, Result<AudioSource, OmniError>> {
                Box::pin(async move {
                    Ok(AudioSource {
                        url: "https://fresh.test/other".into(),
                        extension: extension.into(),
                        preview,
                        clip_start_ms: None,
                        level,
                        replay_gain: None,
                    })
                })
            });
            assert!(refresh_url(&refresh, &expected, "song").await.is_none(), "preview/quality/container changed");
        }
    }

    #[tokio::test]
    async fn piece_validation_requires_the_exact_requested_interval() {
        let fixture = Fixture::start(move |stream, _start, _end, _index| {
            write_response(stream, "206 Partial Content", "Content-Range: bytes 5-20/100\r\n", b"");
        });
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let response = get_ranged(&crate::test_reqwest_client(), &fixture.url, 0, Some(15), deadline).await.unwrap();
        assert!(
            validate_piece(&response, 0, 100, 16).is_err(),
            "the answer starts at 5 rather than the requested frontier"
        );
    }

    #[tokio::test]
    async fn refused_piece_is_retried_until_it_passes() {
        let data: &'static [u8] = Box::leak(bytes_pattern((2 * DOWNLOAD_CHUNK + 512) as usize).into_boxed_slice());
        let total = data.len() as u64;
        let fixture = Fixture::start(move |stream, start, end, index| {
            if index == 1 {
                write_response(stream, "403 Forbidden", "", b"");
                return;
            }
            pieceful(data)(stream, start, end, index);
        });
        let (result, path, _scratch) =
            run_download(&fixture.url, failing_refresh(), total, Duration::from_secs(30)).await;
        result.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), data);
        let requested = fixture.requested();
        assert!(requested.len() >= 4, "piece 1 must be asked again after the refusal: {requested:?}");
        assert_eq!(requested[0], (0, Some(DOWNLOAD_CHUNK - 1)));
        assert!(requested.iter().all(|&(start, _)| start % DOWNLOAD_CHUNK == 0));
    }

    #[tokio::test]
    async fn forbidden_piece_replaces_the_address_through_refresh() {
        let data: &'static [u8] = Box::leak(bytes_pattern((2 * DOWNLOAD_CHUNK + 512) as usize).into_boxed_slice());
        let total = data.len() as u64;
        let dead = Fixture::start(move |stream, start, end, index| {
            if index == 0 {
                pieceful(data)(stream, start, end, index);
            } else {
                write_response(stream, "403 Forbidden", "", b"");
            }
        });
        let alive = Fixture::start(pieceful(data));
        let (result, path, _scratch) =
            run_download(&dead.url, refreshing(alive.url.clone()), total, Duration::from_secs(30)).await;
        result.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), data);
        assert_eq!(dead.requested().len(), 2, "the dead address is asked once more before the refresh");
        let alive_requests = alive.requested();
        assert_eq!(alive_requests.first().copied(), Some((DOWNLOAD_CHUNK, Some(2 * DOWNLOAD_CHUNK - 1))));
    }

    #[tokio::test]
    async fn piece_broken_mid_body_continues_exactly_at_the_frontier() {
        let data: &'static [u8] = Box::leak(bytes_pattern((2 * DOWNLOAD_CHUNK + 512) as usize).into_boxed_slice());
        let total = data.len() as u64;
        let torn = Arc::new(AtomicBool::new(false));
        let torn_server = torn.clone();
        let fixture = Fixture::start(move |stream, start, end, _index| {
            let end = end.unwrap_or(total - 1);
            if start == DOWNLOAD_CHUNK && !torn_server.swap(true, Ordering::Relaxed) {
                // Half the piece, then the connection dies: an incomplete body at the frontier.
                let half = (DOWNLOAD_CHUNK / 2) as usize;
                write!(
                    stream,
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{total}\r\nConnection: close\r\n\r\n",
                    end - start + 1
                )
                .unwrap();
                stream.write_all(&data[start as usize..start as usize + half]).unwrap();
                stream.flush().unwrap();
                stream.shutdown(std::net::Shutdown::Both).ok();
                return;
            }
            pieceful(data)(stream, start, Some(end), 0);
        });
        let (result, path, _scratch) =
            run_download(&fixture.url, failing_refresh(), total, Duration::from_secs(30)).await;
        result.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), data);
        let requested = fixture.requested();
        let frontier = DOWNLOAD_CHUNK + DOWNLOAD_CHUNK / 2;
        assert!(
            requested.iter().any(|&(start, _)| start == frontier),
            "the retry must continue at the torn frontier {frontier}: {requested:?}"
        );
        assert!(requested.windows(2).all(|pair| pair[1].0 >= pair[0].0), "ranges never overlap: {requested:?}");
    }

    #[tokio::test]
    async fn piece_body_overrun_is_never_written_past_the_validated_range() {
        let data: &'static [u8] = Box::leak(bytes_pattern((2 * DOWNLOAD_CHUNK + 512) as usize).into_boxed_slice());
        let total = data.len() as u64;
        let fixture = Fixture::start(move |stream, start, end, index| {
            if index == 0 {
                let end = end.unwrap();
                let mut body = data[start as usize..=end as usize].to_vec();
                body.extend_from_slice(b"junk beyond the range");
                write_response(
                    stream,
                    "206 Partial Content",
                    &format!("Content-Range: bytes {start}-{end}/{total}\r\n"),
                    &body,
                );
            } else {
                pieceful(data)(stream, start, end, index);
            }
        });
        let (result, path, _scratch) =
            run_download(&fixture.url, failing_refresh(), total, Duration::from_secs(30)).await;
        result.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), data);
    }

    #[tokio::test]
    async fn refreshed_address_with_a_different_length_is_rejected() {
        let data: &'static [u8] = Box::leak(bytes_pattern((2 * DOWNLOAD_CHUNK + 512) as usize).into_boxed_slice());
        let total = data.len() as u64;
        let dead = Fixture::start(move |stream, start, end, index| {
            if index == 0 {
                pieceful(data)(stream, start, end, index);
            } else {
                write_response(stream, "403 Forbidden", "", b"");
            }
        });
        // The refresh serves a shorter file: continuing from it would corrupt the download.
        let shorter: &'static [u8] = Box::leak(bytes_pattern((DOWNLOAD_CHUNK + 128) as usize).into_boxed_slice());
        let alien = Fixture::start(pieceful(shorter));
        let (result, _path, _scratch) =
            run_download(&dead.url, refreshing(alien.url.clone()), total, Duration::from_secs(30)).await;
        let error = result.unwrap_err();
        assert!(error.to_string().contains("mismatched"), "{error}");
    }

    #[tokio::test]
    async fn persistent_refusal_gives_up_at_the_deadline() {
        // Tiny pieces keep the frontier under the playable prefix, so the no-progress deadline
        // never extends and the injected short deadline decides when recovery gives up.
        let chunk = 8 * 1024;
        let data: &'static [u8] = Box::leak(bytes_pattern(5 * chunk as usize).into_boxed_slice());
        let total = data.len() as u64;
        let fixture = Fixture::start(move |stream, start, end, index| {
            if index == 0 {
                pieceful(data)(stream, start, end, index);
            } else {
                write_response(stream, "403 Forbidden", "", b"");
            }
        });
        let began = Instant::now();
        let (result, _path, _scratch) =
            run_download_pieces(&fixture.url, failing_refresh(), total, Duration::from_millis(1200), chunk).await;
        let error = result.unwrap_err();
        assert!(matches!(error, OmniError::Http(_) | OmniError::AudioTimeout(_)), "{error}");
        let elapsed = began.elapsed();
        assert!(elapsed >= Duration::from_millis(900), "refusal recovery gave up before retries: {elapsed:?}");
        assert!(elapsed < Duration::from_secs(10), "refusal recovery must stay inside the deadline: {elapsed:?}");
    }

    #[tokio::test]
    async fn provider_chunks_are_published_before_the_stream_completes() {
        let unique = format!(
            "folia-streaming-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos())
        );
        let dir = std::env::temp_dir().join(unique);
        let omni = Omni::with_providers(dir.clone(), "folia-streaming-test".to_owned(), Vec::new()).unwrap();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let stream = StreamingAudioFile {
            extension: "ogg".to_owned(),
            level: AudioQuality::Standard,
            total: Some(11),
            produce: Box::new(move |sink| {
                sink.write_chunk(b"hello")?;
                wait.recv().map_err(|_| OmniError::Response("test producer release missing".into()))?;
                sink.write_chunk(b"world")
            }),
        };
        let input = omni.download_streaming("spotify-test", stream).await.unwrap();
        let download = input.download.clone().unwrap();
        for _ in 0..100 {
            if download.progress().0 >= 5 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(download.progress().0, 5, "the first chunk must be readable before EOF");
        assert!(!input.path.exists(), "the finished cache name is not renamed into place early");
        release.send(()).unwrap();
        for _ in 0..100 {
            if download.progress().1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(download.progress().1, "the stream did not finish");
        assert_eq!(std::fs::read(&input.path).unwrap(), b"helloworld");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unfinished_producer_publishes_error_instead_of_leaving_readers_asleep() {
        let scratch = Download3::new();
        let writer = File::create(scratch.path()).unwrap();
        let download = Download::new(writer, Some(10));
        drop(DownloadFinishGuard::new(&download));
        let (_, done, error) = download.progress();
        assert!(done);
        assert_eq!(error.as_deref(), Some("audio download producer ended before completion"));

        let writer = File::create(scratch.path()).unwrap();
        let download = Download::new(writer, Some(10));
        let mut guard = DownloadFinishGuard::new(&download);
        download.finish(Ok(()));
        guard.disarm();
        drop(guard);
        assert_eq!(download.progress().2, None);
    }

    #[test]
    fn retry_delays_double_to_their_ceiling() {
        assert_eq!(retry_delay(1), Duration::from_millis(300));
        assert_eq!(retry_delay(2), Duration::from_millis(600));
        assert_eq!(retry_delay(3), Duration::from_millis(1200));
        assert_eq!(retry_delay(4), Duration::from_millis(2400));
        assert_eq!(retry_delay(5), Duration::from_millis(4800));
        assert_eq!(retry_delay(8), Duration::from_millis(4800));
    }

    #[test]
    fn single_consumer_hosts_are_exactly_the_googlevideo_family() {
        for url in [
            "https://rr1---sn-abcdef.googlevideo.com/videoplayback?itag=140",
            "https://googlevideo.com/videoplayback",
            "https://rr5---sn-x.googlevideo.com:443/videoplayback",
        ] {
            assert!(single_consumer_host(url), "{url}");
        }
        for url in [
            "https://m701.music.126.net/song.mp3",
            "https://example.com/googlevideo.com.evil",
            "https://notgooglevideo.com/x",
            "not a url at all",
        ] {
            assert!(!single_consumer_host(url), "{url}");
        }
    }

    #[test]
    fn loopback_mod_media_is_piecewise_without_becoming_single_consumer() {
        for url in [
            "http://127.0.0.1:43107/m/ytm/audio/dQw4w9WgXcQ/high?once=session-key",
            "http://localhost:43107/m/ytm/audio/song/high?once=key",
        ] {
            assert!(mod_media_bridge_url(url), "{url}");
            assert!(!single_consumer_host(url), "{url}");
        }
        for url in [
            "http://127.0.0.1:43107/data/token",
            "https://127.0.0.1.evil.example/m/ytm/audio/song",
            "not a url at all",
        ] {
            assert!(!mod_media_bridge_url(url), "{url}");
        }
    }

    #[test]
    fn the_partial_sweep_removes_only_corpses() {
        let scratch = Download3::new();
        let audio = scratch.dir.join("audio");
        std::fs::create_dir_all(&audio).unwrap();
        let corpse = audio.join("dead.part");
        let fresh = audio.join("live.part");
        let finished = audio.join("done.m4a");
        std::fs::write(&corpse, b"half").unwrap();
        std::fs::write(&fresh, b"half").unwrap();
        std::fs::write(&finished, b"whole").unwrap();
        // Age the corpse beyond any live download's freshness; the fresh one keeps the mtime
        // of a download in progress right now.
        let aged = std::time::SystemTime::now() - PARTIAL_CORPSE_AGE - Duration::from_secs(60);
        let times = std::fs::FileTimes::new().set_modified(aged);
        std::fs::File::options().write(true).open(&corpse).unwrap().set_times(times).unwrap();

        sweep_stale_partials(&scratch.dir);

        assert!(!corpse.exists(), "a corpse of a killed process is swept");
        assert!(fresh.exists(), "a partial fresh enough to be a live download's stays");
        assert!(finished.exists(), "finished audio is never touched");
        // A missing cache or audio directory is a silent no-op, not an error.
        sweep_stale_partials(&scratch.dir.join("missing"));
    }

    #[test]
    fn a_completed_scan_merge_keeps_live_insertions_ahead() {
        let scratch = Download3::new();
        let audio = scratch.dir.join("audio");
        std::fs::create_dir_all(&audio).unwrap();
        let scanned_alternate = audio.join("song.m4a");
        let live_path = audio.join("song.mp3");
        let other = audio.join("other.ogg");
        std::fs::write(&scanned_alternate, b"old").unwrap();
        std::fs::write(&live_path, b"live").unwrap();
        std::fs::write(&other, b"other").unwrap();

        let scanned = DiskIndex::scan(&scratch.dir);
        let mut live = DiskIndex::empty();
        live.insert_entry(DiskEntry {
            kind: CacheFileKind::Audio,
            stem: "song".to_owned(),
            path: live_path.clone(),
            size: 4,
            access: PREPARING_ACCESS_BASE,
        });
        live.merge_scanned(scanned);

        assert_eq!(live.lookup(CacheFileKind::Audio, "song"), Some(live_path));
        assert_eq!(live.lookup(CacheFileKind::Audio, "other"), Some(other));
        assert_eq!(live.entries.len(), 3, "both physical spellings and the unrelated file remain accounted for");
    }

    #[test]
    fn the_preparing_probe_selects_only_completed_files_for_the_requested_stem() {
        let scratch = Download3::new();
        let audio = scratch.dir.join("audio");
        std::fs::create_dir_all(&audio).unwrap();
        let wanted = audio.join("song.ogg");
        std::fs::write(&wanted, b"done").unwrap();
        std::fs::write(audio.join("song.part"), b"partial").unwrap();
        std::fs::write(audio.join("other.ogg"), b"other").unwrap();
        std::fs::write(audio.join("cross-provider-resolutions.sqlite"), b"db").unwrap();

        assert_eq!(probe_cache_key(&audio, "song"), Some((wanted, 4)));
        assert_eq!(probe_cache_key(&audio, "missing"), None);
        assert_eq!(probe_cache_key(&audio, "cross-provider-resolutions"), None);
    }
}
