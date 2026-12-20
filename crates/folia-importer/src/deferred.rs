//! Deferred post-scan matching for local library items, playlists, lyric offsets and
//! recent/scratchpad entries whose Electron identity is a local file UUID rather than a Rust
//! numeric track id.
//!
//! The initial import records the metadata it could not resolve yet in the once-only marker
//! (`electron-import.json`). The first Rust library scan after import calls
//! [`apply_deferred_import`], which matches pending entries by path first and by
//! `(title, artist, album, duration)` second, applies the matches, and rewrites the marker with
//! whatever is still unresolved. No session payload or secret is ever stored here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use folia_core::Track;
use folia_library::{Library, PlaylistOrigin};
use folia_store::{LyricOffsets, RecentPlayEntry, RecentPlays, ScratchpadEntries, ScratchpadEntry};
use serde::{Deserialize, Serialize};

use crate::library::LocalSongInfo;
use crate::report::ImportReport;
use crate::ImportError;

pub(crate) const MARKER_VERSION: u32 = 2;
/// Unresolved pending entries expire after this many deferred scan passes or this many days,
/// whichever comes first, so stale local identities do not sit in the marker forever.
pub const MAX_PENDING_SCANS: u32 = 3;
pub const MAX_PENDING_AGE_DAYS: u64 = 30;
const MAX_PENDING_AGE_SECS: u64 = MAX_PENDING_AGE_DAYS * 24 * 60 * 60;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SongMeta {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artists: Vec<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingLocalSong {
    pub electron_id: String,
    #[serde(flatten)]
    pub metadata: SongMeta,
    #[serde(default)]
    pub root_name: Option<String>,
    #[serde(default)]
    pub relative_after_root: String,
    #[serde(default)]
    pub relative_path: String,
    #[serde(default)]
    pub absolute_path: Option<PathBuf>,
}

impl From<&LocalSongInfo> for PendingLocalSong {
    fn from(info: &LocalSongInfo) -> Self {
        Self {
            electron_id: info.electron_id.clone(),
            metadata: SongMeta {
                title: info.title.clone(),
                artists: info.artists.clone(),
                album: info.album.clone(),
                duration_ms: info.duration_ms,
            },
            root_name: info.root_name.clone(),
            relative_after_root: info.relative_after_root.clone(),
            relative_path: info.relative_path.clone(),
            absolute_path: info.absolute_path.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingLyricOffset {
    pub electron_key: String,
    pub seconds: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingRecentPlay {
    pub scope: String,
    #[serde(default)]
    pub electron_song_id: Option<String>,
    #[serde(flatten)]
    pub metadata: SongMeta,
    pub at: i64,
    #[serde(default)]
    pub heard_at: i64,
    #[serde(default)]
    pub days: Vec<(i64, i64)>,
    #[serde(default)]
    pub checked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingScratchpadEntry {
    pub electron_key: String,
    #[serde(default)]
    pub electron_song_id: Option<String>,
    #[serde(flatten)]
    pub metadata: SongMeta,
    pub added_at_ms: i64,
    #[serde(default)]
    pub origin_label: Option<String>,
    #[serde(default)]
    pub order: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingLocalPlaylistEntry {
    pub electron_entry_key: String,
    pub electron_song_id: String,
    #[serde(default)]
    pub added_at: i64,
    #[serde(default)]
    pub original_key: Option<String>,
    #[serde(default)]
    pub from_origin: bool,
    #[serde(default)]
    pub position: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPlaylistCreate {
    pub electron_id: String,
    pub name: String,
    pub favorite: bool,
    #[serde(default)]
    pub rank: f64,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub origin: Option<PlaylistOrigin>,
    pub entries: Vec<PendingLocalPlaylistEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPlaylistAppend {
    pub electron_id: String,
    pub rust_playlist_id: i64,
    pub entries: Vec<PendingLocalPlaylistEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeferredPlaylists {
    #[serde(default)]
    pub append: Vec<PendingPlaylistAppend>,
    #[serde(default)]
    pub create: Vec<PendingPlaylistCreate>,
}

impl DeferredPlaylists {
    pub fn is_empty(&self) -> bool {
        self.append.is_empty() && self.create.is_empty()
    }

    pub fn entry_count(&self) -> usize {
        self.append.iter().map(|item| item.entries.len()).sum::<usize>()
            + self.create.iter().map(|item| item.entries.len()).sum::<usize>()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeferredState {
    #[serde(default)]
    pub local_songs: Vec<PendingLocalSong>,
    #[serde(default)]
    pub lyric_offsets: Vec<PendingLyricOffset>,
    #[serde(default)]
    pub recent_plays: Vec<PendingRecentPlay>,
    #[serde(default)]
    pub scratchpad: Vec<PendingScratchpadEntry>,
    #[serde(default)]
    pub playlists: DeferredPlaylists,
}

impl DeferredState {
    pub fn is_empty(&self) -> bool {
        self.lyric_offsets.is_empty()
            && self.recent_plays.is_empty()
            && self.scratchpad.is_empty()
            && self.playlists.is_empty()
    }

    pub fn item_count(&self) -> usize {
        self.lyric_offsets.len()
            + self.recent_plays.len()
            + self.scratchpad.len()
            + self.playlists.entry_count()
    }
}

/// One unresolved pending entry, exposed by [`pending_import_summary`] for logs and a future UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingImportEntry {
    pub area: String,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_title: Option<String>,
}

/// Read-only summary of the import marker's pending entries and expiry policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingImportSummary {
    pub marker_present: bool,
    pub pending_items: usize,
    pub deferred_runs: u32,
    pub deferred_expired: usize,
    pub expires_after_scans: u32,
    pub expires_after_days: u64,
    pub completed_at_unix: u64,
    pub entries: Vec<PendingImportEntry>,
}

impl Default for PendingImportSummary {
    fn default() -> Self {
        Self {
            marker_present: false,
            pending_items: 0,
            deferred_runs: 0,
            deferred_expired: 0,
            expires_after_scans: MAX_PENDING_SCANS,
            expires_after_days: MAX_PENDING_AGE_DAYS,
            completed_at_unix: 0,
            entries: Vec::new(),
        }
    }
}

/// Read-time payload that the renderer mapper fills for items that need library matching.
#[derive(Debug, Clone, Default)]
pub struct DeferredInput {
    pub lyric_offsets: Vec<PendingLyricOffset>,
    pub recent_plays: Vec<PendingRecentPlay>,
    pub scratchpad: Vec<PendingScratchpadEntry>,
    pub online_providers: BTreeMap<String, String>,
}

impl DeferredInput {
    pub fn record_online_provider(&mut self, song: &serde_json::Value, provider: &str) {
        if provider.is_empty() {
            return;
        }
        if let Some(id) = song.get("id").and_then(crate::mapping::json_id_string) {
            if !id.is_empty() {
                self.online_providers.entry(id).or_insert_with(|| provider.to_owned());
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct MarkerFile {
    #[serde(default = "marker_version")]
    pub version: u32,
    #[serde(default)]
    pub completed_at_unix: u64,
    #[serde(default)]
    pub imported: usize,
    #[serde(default)]
    pub skipped: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<DeferredState>,
    #[serde(default)]
    pub deferred_runs: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deferred_completed_at_unix: Option<u64>,
    #[serde(default)]
    pub deferred_resolved: usize,
    #[serde(default)]
    pub deferred_expired: usize,
}

fn marker_version() -> u32 {
    MARKER_VERSION
}

impl Default for MarkerFile {
    fn default() -> Self {
        Self {
            version: MARKER_VERSION,
            completed_at_unix: 0,
            imported: 0,
            skipped: 0,
            pending: None,
            deferred_runs: 0,
            deferred_completed_at_unix: None,
            deferred_resolved: 0,
            deferred_expired: 0,
        }
    }
}

impl MarkerFile {
    pub(crate) fn new(imported: usize, skipped: usize, pending: Option<DeferredState>) -> Self {
        Self {
            version: MARKER_VERSION,
            completed_at_unix: now_unix(),
            imported,
            skipped,
            pending: pending.filter(|state| !state.is_empty()),
            deferred_runs: 0,
            deferred_completed_at_unix: None,
            deferred_resolved: 0,
            deferred_expired: 0,
        }
    }
}

pub(crate) fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_secs()).unwrap_or(0)
}

pub(crate) fn read_marker(path: &Path) -> Option<MarkerFile> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<MarkerFile>(&text).ok()
}

pub(crate) fn write_marker(path: &Path, marker: &MarkerFile) -> Result<(), ImportError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|source| ImportError::MarkerIo { path: path.to_path_buf(), source })?;
    }
    let text = serde_json::to_string_pretty(marker).unwrap_or_else(|_| "{}".to_owned());
    std::fs::write(path, text).map_err(|source| ImportError::MarkerIo { path: path.to_path_buf(), source })
}

/// The result of a deferred post-scan pass.
#[derive(Debug)]
pub struct DeferredOutcome {
    pub ran: bool,
    pub resolved: usize,
    pub remaining: usize,
    pub expired: usize,
    pub report: ImportReport,
}

// ---------------------------------------------------------------------------------------------
// Local track matching
// ---------------------------------------------------------------------------------------------

fn normalize_path(path: &Path) -> String {
    let mut text = path.to_string_lossy().replace('\\', "/");
    while text.ends_with('/') && text.len() > 1 {
        text.pop();
    }
    while text.starts_with("./") {
        text.drain(..2);
    }
    if cfg!(windows) { text.to_lowercase() } else { text }
}

fn normalize_text(text: &str) -> String {
    text.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_filename(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let name = normalized.rsplit('/').next().unwrap_or(&normalized).trim();
    if cfg!(windows) { name.to_lowercase() } else { name.to_owned() }
}

fn artist_names_match(electron: &[String], rust: Option<&str>) -> Option<bool> {
    let names: Vec<String> = electron
        .iter()
        .map(|name| normalize_text(name))
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() {
        return None;
    }
    let Some(rust) = rust.map(str::trim).filter(|value| !value.is_empty()) else {
        return Some(false);
    };
    let joined = names.join(", ");
    if normalize_text(rust) == joined {
        return Some(true);
    }
    let mut electron_set: Vec<String> = names.clone();
    electron_set.sort();
    electron_set.dedup();
    let mut rust_set: Vec<String> = rust
        .split([',', '、', ';'])
        .map(normalize_text)
        .filter(|name| !name.is_empty())
        .collect();
    rust_set.sort();
    rust_set.dedup();
    Some(electron_set == rust_set)
}

fn album_matches(electron: Option<&str>, rust: Option<&str>) -> Option<bool> {
    let electron = electron.map(str::trim).filter(|value| !value.is_empty());
    let Some(electron) = electron else { return None };
    let Some(rust) = rust.map(str::trim).filter(|value| !value.is_empty()) else {
        return Some(false);
    };
    Some(normalize_text(electron) == normalize_text(rust))
}

fn duration_matches(electron_ms: f64, rust_seconds: f64) -> Option<bool> {
    if !electron_ms.is_finite() || electron_ms <= 0.0 || !rust_seconds.is_finite() || rust_seconds <= 0.0 {
        return None;
    }
    let electron_seconds = electron_ms / 1000.0;
    let tolerance = 2.0_f64.max(rust_seconds * 0.01);
    Some((electron_seconds - rust_seconds).abs() <= tolerance)
}

#[derive(Debug, Clone)]
pub(crate) struct LocalMatcher {
    local_songs: BTreeMap<String, PendingLocalSong>,
    tracks: Vec<Track>,
    path_to_id: BTreeMap<String, i64>,
    by_filename: BTreeMap<String, Vec<usize>>,
    by_title: BTreeMap<String, Vec<usize>>,
}

impl LocalMatcher {
    pub(crate) fn new(local_songs: impl IntoIterator<Item = PendingLocalSong>, tracks: &[Track]) -> Self {
        let local_songs: BTreeMap<String, PendingLocalSong> = local_songs
            .into_iter()
            .map(|song| (song.electron_id.clone(), song))
            .collect();
        let mut path_to_id = BTreeMap::new();
        let mut by_filename: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut by_title: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, track) in tracks.iter().enumerate() {
            path_to_id.entry(normalize_path(&track.path)).or_insert(track.id);
            let filename = track
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let filename_key = normalize_filename(&filename);
            if !filename_key.is_empty() {
                by_filename.entry(filename_key).or_default().push(index);
            }
            let title = normalize_text(&track.title);
            if !title.is_empty() {
                by_title.entry(title).or_default().push(index);
            }
        }
        Self { local_songs, tracks: tracks.to_vec(), path_to_id, by_filename, by_title }
    }

    pub(crate) fn has_local_song(&self, electron_id: &str) -> bool {
        self.local_songs.contains_key(electron_id)
    }

    pub(crate) fn track(&self, id: i64) -> Option<Track> {
        self.tracks.iter().find(|track| track.id == id).cloned()
    }

    fn path_candidates(&self, relative: &str) -> Vec<usize> {
        let normalized = relative.replace('\\', "/").trim().to_string();
        if normalized.is_empty() {
            return Vec::new();
        }
        let key = normalize_filename(&normalized);
        let Some(candidates) = self.by_filename.get(&key) else { return Vec::new() };
        let needle = if cfg!(windows) { normalized.to_lowercase() } else { normalized.clone() };
        candidates
            .iter()
            .copied()
            .filter(|index| {
                let track_path = normalize_path(&self.tracks[*index].path);
                track_path == needle || track_path.ends_with(&format!("/{needle}"))
            })
            .collect()
    }

    fn metadata_candidates(&self, metadata: &SongMeta, restrict: Option<&[usize]>) -> Vec<usize> {
        let title = normalize_text(&metadata.title);
        if title.is_empty() {
            return Vec::new();
        }
        let Some(by_title) = self.by_title.get(&title) else { return Vec::new() };
        let allowed: Option<BTreeSet<usize>> = restrict.map(|items| items.iter().copied().collect());
        by_title
            .iter()
            .copied()
            .filter(|index| allowed.as_ref().is_none_or(|set| set.contains(index)))
            .filter(|index| {
                let track = &self.tracks[*index];
                let artist = artist_names_match(&metadata.artists, track.artist.as_deref());
                let album = album_matches(metadata.album.as_deref(), track.album.as_deref());
                let duration = duration_matches(metadata.duration_ms, track.duration);
                if artist == Some(false) || album == Some(false) || duration == Some(false) {
                    return false;
                }
                artist == Some(true) || album == Some(true) || duration == Some(true)
            })
            .collect()
    }

    fn unique_metadata(&self, metadata: &SongMeta, restrict: Option<&[usize]>) -> Option<i64> {
        let candidates = self.metadata_candidates(metadata, restrict);
        if candidates.len() == 1 {
            self.tracks.get(candidates[0]).map(|track| track.id)
        } else {
            None
        }
    }

    pub(crate) fn resolve_song(&self, song: &PendingLocalSong) -> Option<i64> {
        // 1. A known absolute path is the strongest identity.
        if let Some(absolute) = &song.absolute_path {
            if let Some(id) = self.path_to_id.get(&normalize_path(absolute)).copied() {
                return Some(id);
            }
        }
        // 2. Relative path suffix matching: Electron paths start with the root folder name, which
        //    is exactly the suffix of a Rust track path once the user adds that root.
        if song.absolute_path.is_none() {
            let candidates = self.path_candidates(&song.relative_path);
            if candidates.len() == 1 {
                return self.tracks.get(candidates[0]).map(|track| track.id);
            }
            if candidates.len() > 1 {
                if let Some(id) = self.unique_metadata(&song.metadata, Some(&candidates)) {
                    return Some(id);
                }
            }
            if song.relative_after_root != song.relative_path {
                let candidates = self.path_candidates(&song.relative_after_root);
                if candidates.len() == 1 {
                    return self.tracks.get(candidates[0]).map(|track| track.id);
                }
                if candidates.len() > 1 {
                    if let Some(id) = self.unique_metadata(&song.metadata, Some(&candidates)) {
                        return Some(id);
                    }
                }
            }
        } else if let Some(absolute) = &song.absolute_path {
            // The absolute path is stale or the file moved, but its suffix can still line up.
            let normalized = absolute.to_string_lossy().replace('\\', "/");
            let suffix = normalized.trim_start_matches('/');
            let key = normalize_filename(suffix);
            if let Some(candidates) = self.by_filename.get(&key) {
                let needle = if cfg!(windows) { suffix.to_lowercase() } else { suffix.to_owned() };
                let matches: Vec<usize> = candidates
                    .iter()
                    .copied()
                    .filter(|index| {
                        let track_path = normalize_path(&self.tracks[*index].path);
                        track_path == needle || track_path.ends_with(&format!("/{needle}"))
                    })
                    .collect();
                if matches.len() == 1 {
                    return self.tracks.get(matches[0]).map(|track| track.id);
                }
                if matches.len() > 1 {
                    if let Some(id) = self.unique_metadata(&song.metadata, Some(&matches)) {
                        return Some(id);
                    }
                }
            }
        }
        // 3. Metadata fallback after the library scan.
        self.unique_metadata(&song.metadata, None)
    }

    pub(crate) fn resolve_local_id(&self, electron_id: &str) -> Option<i64> {
        self.local_songs.get(electron_id).and_then(|song| self.resolve_song(song))
    }

    pub(crate) fn resolve_meta(&self, electron_song_id: Option<&str>, metadata: &SongMeta) -> Option<i64> {
        if let Some(id) = electron_song_id {
            if let Some(song) = self.local_songs.get(id) {
                if let Some(track_id) = self.resolve_song(song) {
                    return Some(track_id);
                }
            }
        }
        self.unique_metadata(metadata, None)
    }
}

// ---------------------------------------------------------------------------------------------
// Electron id/key classification
// ---------------------------------------------------------------------------------------------

fn known_provider_prefix(provider: &str) -> bool {
    matches!(
        provider,
        "bodian" | "kugou" | "netease" | "qishui" | "qq" | "spotify" | "ytm" | "navidrome"
    )
}

fn resolve_online_key(key: &str, providers: &BTreeMap<String, String>) -> Option<String> {
    if let Some(rest) = key.strip_prefix("online:") {
        let (provider, id) = rest.split_once(':')?;
        if !provider.is_empty() && !id.is_empty() {
            return Some(format!("{provider}:{id}"));
        }
    }
    if let Some(id) = key.strip_prefix("navidrome:") {
        if !id.is_empty() {
            return Some(format!("navidrome:{id}"));
        }
    }
    if let Some((provider, id)) = key.split_once(':') {
        if known_provider_prefix(provider) && !id.is_empty() {
            return Some(format!("{provider}:{id}"));
        }
    }
    providers.get(key).filter(|provider| !provider.is_empty()).map(|provider| format!("{provider}:{key}"))
}

enum OffsetResolution {
    Resolved(String),
    PendingLocal,
    Unknown,
}

fn resolve_offset_key(raw: &str, matcher: &LocalMatcher, providers: &BTreeMap<String, String>) -> OffsetResolution {
    let key = raw.trim();
    if key.is_empty() {
        return OffsetResolution::Unknown;
    }
    if let Some(rest) = key.strip_prefix("local:") {
        if matcher.has_local_song(rest) {
            return match matcher.resolve_local_id(rest) {
                Some(id) => OffsetResolution::Resolved(format!("local:{id}")),
                None => OffsetResolution::PendingLocal,
            };
        }
        return OffsetResolution::Unknown;
    }
    if matcher.has_local_song(key) {
        return match matcher.resolve_local_id(key) {
            Some(id) => OffsetResolution::Resolved(format!("local:{id}")),
            None => OffsetResolution::PendingLocal,
        };
    }
    match resolve_online_key(key, providers) {
        Some(resolved) => OffsetResolution::Resolved(resolved),
        None => OffsetResolution::Unknown,
    }
}

// ---------------------------------------------------------------------------------------------
// Settings-domain deferred resolution (lyric offsets, recent plays, scratchpad)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SettingsResolved {
    pub offsets: usize,
    pub recent: usize,
    pub scratchpad: usize,
}

fn add_recent_play(recent: &mut RecentPlays, pending: &PendingRecentPlay, track: &Track) {
    let key = format!("local:{}", track.id);
    let entry = RecentPlayEntry {
        key: key.clone(),
        title: track.title.clone(),
        artist: track.artist.clone().or_else(|| {
            (!pending.metadata.artists.is_empty()).then(|| pending.metadata.artists.join(", "))
        }),
        album: track.album.clone().or_else(|| pending.metadata.album.clone()),
        at: pending.at,
        heard_at: pending.heard_at,
        days: pending.days.clone(),
        checked: pending.checked,
    };
    let list = recent.scopes.entry(pending.scope.clone()).or_default();
    if let Some(existing) = list.iter_mut().find(|play| play.key == key) {
        if pending.at >= existing.at {
            *existing = entry;
        }
    } else {
        list.push(entry);
    }
    list.sort_by(|left, right| right.at.cmp(&left.at));
}

fn add_scratchpad_entry(scratchpad: &mut ScratchpadEntries, pending: &PendingScratchpadEntry, track: &Track) {
    let key = folia_store::track_key(track);
    if scratchpad.entries.iter().any(|entry| entry.key == key) {
        return;
    }
    scratchpad.entries.push(ScratchpadEntry {
        key,
        song: track.clone(),
        added_at_ms: pending.added_at_ms,
        origin_label: pending.origin_label.clone(),
    });
    scratchpad.entries.sort_by_key(|entry| entry.added_at_ms);
    scratchpad.entries.truncate(folia_store::SCRATCHPAD_CAPACITY);
}

/// Resolve all pending settings-domain entries against the supplied matcher. Entries that still do
/// not match stay in `pending` for the next scan. Returns how many entries were applied.
pub(crate) fn resolve_pending_settings(
    pending: &mut DeferredState,
    matcher: &LocalMatcher,
    online_providers: &BTreeMap<String, String>,
    offsets: &mut LyricOffsets,
    recent: &mut RecentPlays,
    scratchpad: &mut ScratchpadEntries,
    report: &mut ImportReport,
    area: &str,
) -> SettingsResolved {
    let mut resolved = SettingsResolved::default();
    let mut remaining_offsets = Vec::new();
    for offset in pending.lyric_offsets.drain(..) {
        match resolve_offset_key(&offset.electron_key, matcher, online_providers) {
            OffsetResolution::Resolved(key) => {
                if offsets.set(&key, offset.seconds, 0) {
                    resolved.offsets += 1;
                    report.imported(area, format!("lyric_offset:{}", offset.electron_key), "lyric_offsets.tracks");
                } else {
                    report.skipped(area, format!("lyric_offset:{}", offset.electron_key), "offset is zero, duplicate or outside the ±30s bound");
                }
            }
            OffsetResolution::PendingLocal => remaining_offsets.push(offset),
            OffsetResolution::Unknown => {
                report.skipped(
                    area,
                    format!("lyric_offset:{}", offset.electron_key),
                    "cannot map Electron song id to a Rust local track or provider",
                );
            }
        }
    }
    pending.lyric_offsets = remaining_offsets;

    let mut remaining_recent = Vec::new();
    for entry in pending.recent_plays.drain(..) {
        match matcher.resolve_meta(entry.electron_song_id.as_deref(), &entry.metadata) {
            Some(track_id) => {
                if let Some(track) = matcher.track(track_id) {
                    add_recent_play(recent, &entry, &track);
                    resolved.recent += 1;
                    report.imported(area, format!("recent_play:{}", entry.scope), "recent_plays.scopes");
                    continue;
                }
                remaining_recent.push(entry);
            }
            None => remaining_recent.push(entry),
        }
    }
    pending.recent_plays = remaining_recent;

    let mut remaining_scratchpad = Vec::new();
    for entry in pending.scratchpad.drain(..) {
        match matcher.resolve_meta(entry.electron_song_id.as_deref(), &entry.metadata) {
            Some(track_id) => {
                if let Some(track) = matcher.track(track_id) {
                    add_scratchpad_entry(scratchpad, &entry, &track);
                    resolved.scratchpad += 1;
                    report.imported(area, format!("scratchpad:{}", entry.electron_key), "scratchpad.entries");
                    continue;
                }
                remaining_scratchpad.push(entry);
            }
            None => remaining_scratchpad.push(entry),
        }
    }
    pending.scratchpad = remaining_scratchpad;
    resolved
}

// ---------------------------------------------------------------------------------------------
// Playlist deferred resolution
// ---------------------------------------------------------------------------------------------

fn resolve_pending_entries(
    entries: Vec<PendingLocalPlaylistEntry>,
    matcher: &LocalMatcher,
) -> (Vec<(PendingLocalPlaylistEntry, Track)>, Vec<PendingLocalPlaylistEntry>) {
    let mut resolved = Vec::new();
    let mut unresolved = Vec::new();
    for entry in entries {
        match matcher.resolve_local_id(&entry.electron_song_id).and_then(|id| matcher.track(id)) {
            Some(track) => resolved.push((entry, track)),
            None => unresolved.push(entry),
        }
    }
    resolved.sort_by_key(|(entry, _)| entry.position);
    unresolved.sort_by_key(|entry| entry.position);
    (resolved, unresolved)
}

fn add_resolved_entries(
    library: &Library,
    playlist_id: i64,
    resolved: &[(PendingLocalPlaylistEntry, Track)],
    report: &mut ImportReport,
    area: &str,
    electron_id: &str,
    resolved_count: &mut usize,
) {
    for (entry, track) in resolved {
        match library.insert_track_to_playlist(playlist_id, track, entry.position, entry.from_origin) {
            Ok(result) => {
                if result.added > 0 {
                    *resolved_count += 1;
                }
                if result.rejected > 0 {
                    report.skipped(area, format!("{electron_id}/{}", entry.electron_entry_key), "track rejected by the playlist");
                }
            }
            Err(error) => {
                report.skipped(area, format!("{electron_id}/{}", entry.electron_entry_key), format!("cannot append playlist entry: {error}"));
            }
        }
    }
}

/// Apply pending playlist creations and appends. Resolved entries leave the pending state;
/// unresolved entries remain for the next scan. Returns how many entries were applied.
pub(crate) fn apply_pending_playlists(
    pending: &mut DeferredPlaylists,
    matcher: &LocalMatcher,
    library: &mut Library,
    report: &mut ImportReport,
    area: &str,
) -> usize {
    let mut applied = 0usize;
    let mut keep_append = Vec::new();
    for append in pending.append.drain(..) {
        let playlist_exists = library
            .playlists()
            .map(|playlists| playlists.iter().any(|playlist| playlist.id == append.rust_playlist_id))
            .unwrap_or(false);
        if !playlist_exists {
            report.skipped(
                area,
                append.electron_id.clone(),
                format!("target playlist {} no longer exists; pending local entries skipped", append.rust_playlist_id),
            );
            continue;
        }
        let (resolved, unresolved) = resolve_pending_entries(append.entries, matcher);
        if !resolved.is_empty() {
            add_resolved_entries(
                library,
                append.rust_playlist_id,
                &resolved,
                report,
                area,
                &append.electron_id,
                &mut applied,
            );
            report.imported(
                area,
                append.electron_id.clone(),
                format!("library.playlists ({} deferred entry(ies) added)", resolved.len()),
            );
        }
        if !unresolved.is_empty() {
            keep_append.push(PendingPlaylistAppend { entries: unresolved, ..append });
        }
    }
    pending.append = keep_append;

    let mut keep_create = Vec::new();
    for create in pending.create.drain(..) {
        if !create.favorite && create.name.trim().is_empty() {
            report.skipped(area, create.electron_id.clone(), "playlist has no name");
            continue;
        }
        let (resolved, unresolved) = resolve_pending_entries(create.entries.clone(), matcher);
        if resolved.is_empty() {
            keep_create.push(create);
            continue;
        }
        if create.favorite {
            match library.favorite_playlist() {
                Ok(favorite) => {
                    add_resolved_entries(library, favorite.id, &resolved, report, area, &create.electron_id, &mut applied);
                    report.imported(area, create.electron_id.clone(), "library.playlists.favorite");
                    if !unresolved.is_empty() {
                        pending.append.push(PendingPlaylistAppend {
                            electron_id: create.electron_id,
                            rust_playlist_id: favorite.id,
                            entries: unresolved,
                        });
                    }
                }
                Err(error) => {
                    report.skipped(area, create.electron_id.clone(), format!("cannot create favorite playlist: {error}"));
                    let mut entries: Vec<PendingLocalPlaylistEntry> =
                        resolved.into_iter().map(|(entry, _)| entry).chain(unresolved).collect();
                    entries.sort_by_key(|entry| entry.position);
                    keep_create.push(PendingPlaylistCreate { entries, ..create });
                }
            }
        } else if let Some(origin) = create.origin.clone() {
            let tracks: Vec<Track> = resolved.iter().map(|(_, track)| track.clone()).collect();
            match library.save_collection_as_playlist(&create.name, &tracks, Some(origin)) {
                Ok((playlist, _)) => {
                    applied += resolved.len();
                    report.imported(area, create.electron_id.clone(), "library.playlists");
                    if !unresolved.is_empty() {
                        pending.append.push(PendingPlaylistAppend {
                            electron_id: create.electron_id,
                            rust_playlist_id: playlist.id,
                            entries: unresolved,
                        });
                    }
                }
                Err(error) => {
                    report.skipped(area, create.electron_id.clone(), format!("cannot save origin playlist: {error}"));
                    let mut entries: Vec<PendingLocalPlaylistEntry> =
                        resolved.into_iter().map(|(entry, _)| entry).chain(unresolved).collect();
                    entries.sort_by_key(|entry| entry.position);
                    keep_create.push(PendingPlaylistCreate { entries, ..create });
                }
            }
        } else {
            match library.create_playlist(&create.name) {
                Ok(playlist) => {
                    add_resolved_entries(library, playlist.id, &resolved, report, area, &create.electron_id, &mut applied);
                    report.imported(area, create.electron_id.clone(), "library.playlists");
                    if !unresolved.is_empty() {
                        pending.append.push(PendingPlaylistAppend {
                            electron_id: create.electron_id,
                            rust_playlist_id: playlist.id,
                            entries: unresolved,
                        });
                    }
                }
                Err(error) => {
                    report.skipped(area, create.electron_id.clone(), format!("cannot create playlist: {error}"));
                    let mut entries: Vec<PendingLocalPlaylistEntry> =
                        resolved.into_iter().map(|(entry, _)| entry).chain(unresolved).collect();
                    entries.sort_by_key(|entry| entry.position);
                    keep_create.push(PendingPlaylistCreate { entries, ..create });
                }
            }
        }
    }
    pending.create = keep_create;
    applied
}

fn pending_entry_list(pending: &DeferredState) -> Vec<PendingImportEntry> {
    let titles: BTreeMap<&str, &str> = pending
        .local_songs
        .iter()
        .map(|song| (song.electron_id.as_str(), song.metadata.title.as_str()))
        .collect();
    let title_for = |electron_id: &str| -> Option<String> {
        titles.get(electron_id).map(|title| (*title).to_owned())
    };
    let mut entries = Vec::new();
    for offset in &pending.lyric_offsets {
        let local_id = offset.electron_key.strip_prefix("local:").unwrap_or(&offset.electron_key);
        entries.push(PendingImportEntry {
            area: "lyric_offsets".to_owned(),
            key: offset.electron_key.clone(),
            song_title: title_for(local_id),
        });
    }
    for recent in &pending.recent_plays {
        let key = match recent.electron_song_id.as_deref() {
            Some(id) => format!("{}:{id}", recent.scope),
            None => format!("{}:{}", recent.scope, recent.metadata.title),
        };
        entries.push(PendingImportEntry {
            area: "recent_plays".to_owned(),
            key,
            song_title: Some(recent.metadata.title.clone()),
        });
    }
    for scratchpad in &pending.scratchpad {
        entries.push(PendingImportEntry {
            area: "scratchpad".to_owned(),
            key: scratchpad.electron_key.clone(),
            song_title: Some(scratchpad.metadata.title.clone()),
        });
    }
    for append in &pending.playlists.append {
        for entry in &append.entries {
            entries.push(PendingImportEntry {
                area: "playlists.append".to_owned(),
                key: format!("{}:{}", append.electron_id, entry.electron_entry_key),
                song_title: title_for(&entry.electron_song_id),
            });
        }
    }
    for create in &pending.playlists.create {
        for entry in &create.entries {
            entries.push(PendingImportEntry {
                area: "playlists.create".to_owned(),
                key: format!("{}:{}", create.electron_id, entry.electron_entry_key),
                song_title: title_for(&entry.electron_song_id),
            });
        }
    }
    entries
}

fn expire_pending_entries(
    marker: &mut MarkerFile,
    pending: &DeferredState,
    report: &mut ImportReport,
    now: u64,
) -> usize {
    let expired = pending.item_count();
    for entry in pending_entry_list(pending) {
        report.skipped(
            "deferred-expired",
            format!("{}:{}", entry.area, entry.key),
            format!(
                "expired after {MAX_PENDING_SCANS} scan passes or {MAX_PENDING_AGE_DAYS} days without matching a Rust track"
            ),
        );
    }
    marker.deferred_expired = marker.deferred_expired.saturating_add(expired);
    marker.deferred_completed_at_unix = Some(now);
    expired
}

/// Read-only debug/UI API: lists the unresolved entries still held in the import marker and the
/// expiry policy they are subject to. Never includes session material or setting values.
pub fn pending_import_summary(config_dir: &Path) -> PendingImportSummary {
    let marker_path = config_dir.join(crate::MARKER_FILE);
    let Some(marker) = read_marker(&marker_path) else {
        return PendingImportSummary::default();
    };
    let entries = marker.pending.as_ref().map(pending_entry_list).unwrap_or_default();
    PendingImportSummary {
        marker_present: true,
        pending_items: marker.pending.as_ref().map(DeferredState::item_count).unwrap_or(0),
        deferred_runs: marker.deferred_runs,
        deferred_expired: marker.deferred_expired,
        expires_after_scans: MAX_PENDING_SCANS,
        expires_after_days: MAX_PENDING_AGE_DAYS,
        completed_at_unix: marker.completed_at_unix,
        entries,
    }
}

/// The deferred post-scan pass. Reads the marker, resolves pending local entries against
/// `data_dir/library.db` using the current tracks, saves updated settings domains, and rewrites the
/// marker (clearing `pending` once everything resolved or expired). Unresolved entries expire after
/// [`MAX_PENDING_SCANS`] passes or [`MAX_PENDING_AGE_DAYS`] days, whichever comes first. A missing
/// marker, a v1 marker without pending state, or an already-cleared pending state is a no-op
/// (`ran: false`).
pub fn run_deferred_import(config_dir: &Path, data_dir: &Path) -> Result<DeferredOutcome, ImportError> {
    let marker_path = config_dir.join(crate::MARKER_FILE);
    let Some(mut marker) = read_marker(&marker_path) else {
        return Ok(DeferredOutcome { ran: false, resolved: 0, remaining: 0, expired: 0, report: ImportReport::default() });
    };
    let Some(mut pending) = marker.pending.take() else {
        return Ok(DeferredOutcome { ran: false, resolved: 0, remaining: 0, expired: 0, report: ImportReport::default() });
    };
    if pending.is_empty() {
        return Ok(DeferredOutcome { ran: false, resolved: 0, remaining: 0, expired: 0, report: ImportReport::default() });
    }
    let now = now_unix();
    let scan_number = marker.deferred_runs.saturating_add(1);
    let age_expired =
        marker.completed_at_unix > 0 && now.saturating_sub(marker.completed_at_unix) >= MAX_PENDING_AGE_SECS;
    let expire_after_pass = age_expired || scan_number >= MAX_PENDING_SCANS;
    let db_path = data_dir.join("library.db");
    if !db_path.is_file() {
        if expire_after_pass {
            let mut report = ImportReport::default();
            let expired = expire_pending_entries(&mut marker, &pending, &mut report, now);
            marker.deferred_runs = scan_number;
            marker.pending = None;
            write_marker(&marker_path, &marker)?;
            report.sort();
            return Ok(DeferredOutcome { ran: true, resolved: 0, remaining: 0, expired, report });
        }
        let remaining = pending.item_count();
        marker.pending = Some(pending);
        write_marker(&marker_path, &marker)?;
        return Ok(DeferredOutcome { ran: false, resolved: 0, remaining, expired: 0, report: ImportReport::default() });
    }
    let mut library = Library::open(&db_path).map_err(|error| ImportError::Library(error.to_string()))?;
    let tracks = library.tracks().map_err(|error| ImportError::Library(error.to_string()))?;
    let matcher = LocalMatcher::new(pending.local_songs.clone(), &tracks);
    let mut report = ImportReport::default();
    let store = folia_store::Store::at(config_dir);
    let mut offsets: LyricOffsets = store.load_or_default();
    let mut recent: RecentPlays = store.load_or_default();
    let mut scratchpad: ScratchpadEntries = store.load_or_default();
    let resolved_settings = resolve_pending_settings(
        &mut pending,
        &matcher,
        &std::collections::BTreeMap::new(),
        &mut offsets,
        &mut recent,
        &mut scratchpad,
        &mut report,
        "deferred",
    );
    let mut resolved = resolved_settings.offsets + resolved_settings.recent + resolved_settings.scratchpad;
    if resolved_settings.offsets > 0 {
        store.save(&offsets).map_err(|error| ImportError::ConfigWrite(error.to_string()))?;
    }
    if resolved_settings.recent > 0 {
        store.save(&recent).map_err(|error| ImportError::ConfigWrite(error.to_string()))?;
    }
    if resolved_settings.scratchpad > 0 {
        store.save(&scratchpad).map_err(|error| ImportError::ConfigWrite(error.to_string()))?;
    }
    resolved += apply_pending_playlists(&mut pending.playlists, &matcher, &mut library, &mut report, "deferred");
    marker.deferred_runs = scan_number;
    marker.deferred_resolved = marker.deferred_resolved.saturating_add(resolved);
    let (remaining, expired) = if pending.is_empty() {
        marker.pending = None;
        marker.deferred_completed_at_unix = Some(now);
        (0, 0)
    } else if expire_after_pass {
        let expired = expire_pending_entries(&mut marker, &pending, &mut report, now);
        marker.pending = None;
        (0, expired)
    } else {
        let remaining = pending.item_count();
        marker.pending = Some(pending);
        (remaining, 0)
    };
    write_marker(&marker_path, &marker)?;
    report.sort();
    Ok(DeferredOutcome { ran: true, resolved, remaining, expired, report })
}
