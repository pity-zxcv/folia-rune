//! Local-library metadata, watched-folder roots and playlist/favorite import from the Electron
//! IndexedDB databases, applied through the public `folia-library` API into `library.db`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use folia_core::Track;
use folia_library::{Library, PlaylistOrigin};
use serde_json::{Map, Value};

use crate::deferred::{
    DeferredPlaylists, LocalMatcher, PendingLocalPlaylistEntry, PendingLocalSong, PendingPlaylistAppend,
    PendingPlaylistCreate,
};
use crate::mapping::{json_bool, json_f64, json_i64, json_id_string, json_string, online_track_from_song};
use crate::report::ImportReport;
use crate::storage::{idb_key_array, idb_key_string, IdbRow, IndexedDbSnapshot};
use crate::{ImportError, ImportOptions};

#[derive(Debug, Clone, Default)]
pub struct RootFolderHint {
    pub name: String,
    pub song_count: usize,
}

#[derive(Debug, Clone)]
pub struct LocalSongInfo {
    pub electron_id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: f64,
    pub root_name: Option<String>,
    /// The full Electron `filePath` as stored (relative for current File System Access roots).
    pub relative_path: String,
    pub relative_after_root: String,
    pub legacy_absolute: Option<PathBuf>,
    pub absolute_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct ImportedPlaylistEntry {
    pub key: String,
    pub track: PlaylistEntryTrack,
    pub added_at: i64,
    pub original_key: Option<String>,
    pub from_origin: bool,
}

#[derive(Debug, Clone)]
pub enum PlaylistEntryTrack {
    Online(Track),
    Local { song_id: String },
}

#[derive(Debug, Clone)]
pub struct ImportedPlaylist {
    pub id: String,
    pub name: String,
    pub favorite: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub rank: f64,
    pub origin: Option<PlaylistOrigin>,
    pub entries: Vec<ImportedPlaylistEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct LibraryImport {
    pub roots: Vec<PathBuf>,
    pub root_hints: Vec<RootFolderHint>,
    pub local_songs: BTreeMap<String, LocalSongInfo>,
    pub playlists: Vec<ImportedPlaylist>,
}

fn normalize_relative(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").trim_matches('/').to_owned()
}

fn is_absolute_any(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/')
        || (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/')
        || path.starts_with("//")
}

fn first_segment(path: &str) -> Option<String> {
    let normalized = normalize_relative(path);
    let segment = normalized.split('/').next().unwrap_or_default().trim();
    (!segment.is_empty()).then(|| segment.to_owned())
}

fn strip_relative_root(path: &str, root: &str) -> String {
    let normalized = normalize_relative(path);
    if let Some(rest) = normalized.strip_prefix(&format!("{root}/")) {
        rest.to_owned()
    } else {
        normalized
    }
}

fn parse_local_song_music_row(
    row: &IdbRow,
    options: &ImportOptions,
    roots: &mut BTreeMap<String, PathBuf>,
    root_names: &mut BTreeSet<String>,
    report: &mut ImportReport,
) -> Option<(String, LocalSongInfo)> {
    let value = row.value.as_object()?;
    let electron_id = value.get("id").and_then(json_id_string)?;
    let file_path = value
        .get("filePath")
        .or_else(|| value.get("file_path"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let file_name = value.get("fileName").and_then(Value::as_str).unwrap_or_default().to_owned();
    let folder_name = value.get("folderName").and_then(Value::as_str).unwrap_or_default().to_owned();
    let normalized_file = normalize_relative(&file_path);
    let folder_normalized = normalize_relative(&folder_name);
    let root_name = first_segment(&folder_normalized).or_else(|| {
        if !is_absolute_any(&normalized_file) {
            first_segment(&normalized_file)
        } else {
            None
        }
    });
    if let Some(root) = &root_name {
        root_names.insert(root.clone());
        if let Some(path) = options.root_folders.get(root) {
            if path.is_absolute() {
                roots.entry(root.clone()).or_insert_with(|| path.clone());
            }
        }
    }
    let mut legacy_absolute = None;
    if is_absolute_any(&file_path) {
        let path = PathBuf::from(file_path.trim());
        legacy_absolute = Some(path.clone());
        if let (Some(root), Some(name)) = (root_name.as_deref(), path.file_name()) {
            if name.to_string_lossy() == root {
                roots.entry(root.to_owned()).or_insert_with(|| path.clone());
            } else {
                for ancestor in path.ancestors().skip(1) {
                    if ancestor.file_name().is_some_and(|candidate| candidate.to_string_lossy() == root) {
                        roots.entry(root.to_owned()).or_insert_with(|| ancestor.to_path_buf());
                        break;
                    }
                }
            }
        }
    }
    let relative_after_root = root_name
        .as_deref()
        .map(|root| strip_relative_root(&normalized_file, root))
        .unwrap_or_else(|| normalized_file.clone());

    let imported = value.get("importedMetadata");
    let online = value.get("onlineMetadata");
    let title = imported
        .and_then(|metadata| metadata.get("title"))
        .and_then(Value::as_str)
        .or_else(|| value.get("title").and_then(Value::as_str))
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            (!file_name.is_empty()).then(|| {
                Path::new(&file_name).file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_else(|| file_name.clone())
            })
        })
        .unwrap_or_else(|| "Unknown Song".to_owned());
    let mut artists: Vec<String> = imported
        .and_then(|metadata| metadata.get("artistNames"))
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    if artists.is_empty() {
        artists = online
            .and_then(|metadata| metadata.get("artists"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("name").and_then(Value::as_str).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
    }
    let album = imported
        .and_then(|metadata| metadata.get("albumName"))
        .and_then(Value::as_str)
        .or_else(|| online.and_then(|metadata| metadata.get("album")).and_then(|album| album.get("name")).and_then(Value::as_str))
        .map(str::trim)
        .filter(|album| !album.is_empty())
        .map(str::to_owned);
    let duration_ms = value
        .get("duration")
        .or_else(|| value.get("durationMs"))
        .and_then(json_f64)
        .unwrap_or(0.0);
    let _ = (row.key.clone(), value.get("addedAt"));
    let info = LocalSongInfo {
        electron_id: electron_id.clone(),
        title,
        artists,
        album,
        duration_ms,
        root_name,
        relative_path: normalized_file,
        relative_after_root,
        legacy_absolute,
        absolute_path: None,
    };
    report.imported(
        "IndexedDB/KineticPlayerDB/local_music",
        electron_id.clone(),
        "library.local_songs (planned)",
    );
    Some((electron_id, info))
}

fn parse_origin(raw: &Value) -> Option<PlaylistOrigin> {
    let object = raw.as_object()?;
    let mut extra = Map::new();
    let known = [
        "sourceId",
        "collectionId",
        "name",
        "savedAt",
        "playVia",
        "refreshedAt",
        "collectionType",
        "collectionData",
        "fromFile",
        "confirmedAt",
    ];
    for (key, value) in object {
        if !known.contains(&key.as_str()) {
            extra.insert(key.clone(), value.clone());
        }
    }
    Some(PlaylistOrigin {
        source_id: object.get("sourceId").and_then(json_id_string).unwrap_or_default(),
        collection_id: object.get("collectionId").and_then(json_id_string).unwrap_or_default(),
        name: object.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
        saved_at: object.get("savedAt").and_then(json_i64).unwrap_or_default(),
        play_via: object.get("playVia").and_then(json_string),
        refreshed_at: object.get("refreshedAt").and_then(json_i64),
        collection_type: object.get("collectionType").and_then(json_string),
        collection_data: object.get("collectionData").cloned(),
        from_file: object.get("fromFile").and_then(json_bool).unwrap_or(false),
        confirmed_at: object.get("confirmedAt").and_then(json_i64),
        extra,
    })
}

fn entry_from_value(
    raw: &Value,
    key_hint: Option<&str>,
    report: &mut ImportReport,
    area: &str,
) -> Option<ImportedPlaylistEntry> {
    let object = raw.as_object()?;
    let key = object
        .get("key")
        .and_then(json_string)
        .or_else(|| key_hint.map(str::to_owned))?;
    if key.is_empty() {
        return None;
    }
    let added_at = object.get("addedAt").and_then(json_i64).unwrap_or_default();
    let original_key = object.get("originalKey").and_then(json_string);
    let from_origin = object.get("fromOrigin").and_then(json_bool).unwrap_or(false);
    let local_song_id = object
        .get("localSongId")
        .and_then(json_id_string)
        .or_else(|| key.strip_prefix("local:").map(str::to_owned))
        .or_else(|| {
            object
                .get("song")
                .and_then(|song| song.get("localRef"))
                .and_then(|local| local.get("songId"))
                .and_then(json_id_string)
        });
    if key.starts_with("local:") || object.get("song").and_then(|song| song.get("isLocal")).and_then(json_bool) == Some(true) {
        let Some(song_id) = local_song_id else {
            report.skipped(area, key, "local playlist entry has no local song id");
            return None;
        };
        return Some(ImportedPlaylistEntry {
            key,
            track: PlaylistEntryTrack::Local { song_id },
            added_at,
            original_key,
            from_origin,
        });
    }
    let Some(song) = object.get("song") else {
        report.skipped(area, key, "playlist entry has no song snapshot");
        return None;
    };
    match online_track_from_song(song, Some(&key)) {
        Some(track) => Some(ImportedPlaylistEntry {
            key,
            track: PlaylistEntryTrack::Online(track),
            added_at,
            original_key,
            from_origin,
        }),
        None => {
            report.skipped(area, key, "playlist entry is neither a local reference nor an online song snapshot");
            None
        }
    }
}

fn read_folia_playlists(
    snapshot: &IndexedDbSnapshot,
    online_providers: &mut BTreeMap<String, String>,
    report: &mut ImportReport,
) -> Vec<ImportedPlaylist> {
    let area_playlists = "IndexedDB/FoliaPlaylistsDB/playlists";
    let area_entries = "IndexedDB/FoliaPlaylistsDB/entries";
    let mut playlists: BTreeMap<String, (ImportedPlaylist, BTreeMap<i64, Vec<(i64, ImportedPlaylistEntry)>>)> = BTreeMap::new();
    for row in snapshot.rows.iter().filter(|row| row.database == "FoliaPlaylistsDB") {
        match row.store.as_str() {
            "playlists" => {
                let Some(value) = row.value.as_object() else {
                    report.skipped(area_playlists, "row", "playlist row is not an object");
                    continue;
                };
                let id = value
                    .get("id")
                    .and_then(json_string)
                    .or_else(|| idb_key_string(&row.key))
                    .unwrap_or_default();
                if id.is_empty() {
                    report.skipped(area_playlists, "row", "playlist row has no id");
                    continue;
                }
                let name = value.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
                let created_at = value.get("createdAt").and_then(json_i64).unwrap_or_default();
                let updated_at = value.get("updatedAt").and_then(json_i64).unwrap_or_default();
                let rank = value.get("rank").and_then(json_f64).unwrap_or(0.0);
                let favorite = value.get("isFavorite").and_then(json_bool).unwrap_or(false);
                let origin = value.get("origin").and_then(parse_origin);
                playlists.insert(
                    id.clone(),
                    (
                        ImportedPlaylist {
                            id: id.clone(),
                            name,
                            favorite,
                            created_at,
                            updated_at,
                            rank,
                            origin,
                            entries: Vec::new(),
                        },
                        BTreeMap::new(),
                    ),
                );
            }
            "entries" => {
                if let Some(song) = row.value.get("song") {
                    if let Some(track) = online_track_from_song(song, None) {
                        if let Some(online) = &track.online {
                            if let Some(raw_id) = song.get("id").and_then(json_id_string) {
                                online_providers.entry(raw_id).or_insert_with(|| online.provider.clone());
                            }
                            if !online.id.is_empty() {
                                online_providers.entry(online.id.clone()).or_insert_with(|| online.provider.clone());
                            }
                        }
                    }
                }
                let object = row.value.as_object();
                let playlist_id = object
                    .and_then(|object| object.get("playlistId").and_then(json_string))
                    .or_else(|| {
                        idb_key_array(&row.key)
                            .and_then(|parts| parts.first())
                            .and_then(|part| idb_key_string(part))
                    });
                let key_hint = object
                    .and_then(|object| object.get("key").and_then(json_string))
                    .or_else(|| {
                        idb_key_array(&row.key)
                            .and_then(|parts| parts.get(1))
                            .and_then(|part| idb_key_string(part))
                    });
                let (Some(playlist_id), Some(entry_key)) = (playlist_id, key_hint.clone()) else {
                    report.skipped(area_entries, "row", "entry row has no playlist id or entry key");
                    continue;
                };
                let Some(entry) = row.value.as_object().and_then(|_| entry_from_value(&row.value, key_hint.as_deref(), report, area_entries)) else {
                    continue;
                };
                let pos = row.value.get("pos").and_then(json_i64).unwrap_or(0);
                let Some((_, grouped)) = playlists.get_mut(&playlist_id) else {
                    report.skipped(area_entries, entry_key, "entry references a playlist row that is absent");
                    continue;
                };
                let list = grouped.entry(pos).or_default();
                let order = list.len() as i64;
                list.push((order, entry));
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (id, (mut playlist, grouped)) in playlists {
        let mut ordered: Vec<(i64, i64, ImportedPlaylistEntry)> = Vec::new();
        for (pos, entries) in grouped {
            for (order, entry) in entries {
                ordered.push((pos, order, entry));
            }
        }
        ordered.sort_by_key(|(pos, order, _)| (*pos, *order));
        playlist.entries = ordered.into_iter().map(|(_, _, entry)| entry).collect();
        report.imported(
            area_playlists,
            id.clone(),
            if playlist.favorite { "library.playlists.favorite" } else { "library.playlists" },
        );
        out.push(playlist);
    }
    out.sort_by(|left, right| {
        left.rank
            .partial_cmp(&right.rank)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.created_at.cmp(&right.created_at))
            .then_with(|| left.id.cmp(&right.id))
    });
    out
}

fn cache_data(value: &Value) -> &Value {
    value.get("data").unwrap_or(value)
}

fn legacy_local_playlists(
    snapshot: &IndexedDbSnapshot,
    report: &mut ImportReport,
) -> Vec<ImportedPlaylist> {
    let area = "IndexedDB/KineticPlayerDB/api_cache";
    let mut out = Vec::new();
    for row in snapshot.rows.iter().filter(|row| row.database == "KineticPlayerDB") {
        if row.store != "api_cache" && row.store != "user_cache" {
            continue;
        }
        let Some(name) = idb_key_string(&row.key) else { continue };
        if name != "local_playlists" {
            continue;
        }
        let data = cache_data(&row.value);
        let Some(items) = data.as_array() else {
            report.skipped(area, "local_playlists", "legacy playlist row is not an array");
            continue;
        };
        for (index, item) in items.iter().enumerate() {
            let Some(object) = item.as_object() else { continue };
            let id = object.get("id").and_then(json_id_string).unwrap_or_else(|| format!("legacy-{index}"));
            let name = object.get("name").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
            if name.is_empty() {
                report.skipped(area, format!("local_playlists/{id}"), "legacy playlist has no name");
                continue;
            }
            let created_at = object.get("createdAt").and_then(json_i64).unwrap_or_default();
            let updated_at = object.get("updatedAt").and_then(json_i64).unwrap_or_default();
            let favorite = object.get("isFavorite").and_then(json_bool).unwrap_or(false);
            let ids = object
                .get("songIds")
                .or_else(|| object.get("trackIds"))
                .and_then(Value::as_array)
                .map(|ids| {
                    ids.iter()
                        .filter_map(|id| id.as_str().map(str::to_owned).or_else(|| id.get("id").and_then(json_id_string)))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let entries = ids
                .into_iter()
                .map(|song_id| ImportedPlaylistEntry {
                    key: format!("local:{song_id}"),
                    track: PlaylistEntryTrack::Local { song_id },
                    added_at: updated_at.max(created_at),
                    original_key: None,
                    from_origin: false,
                })
                .collect();
            out.push(ImportedPlaylist {
                id: id.clone(),
                name,
                favorite,
                created_at,
                updated_at,
                rank: index as f64,
                origin: None,
                entries,
            });
            report.imported(area, format!("local_playlists/{id}"), "library.playlists (legacy)");
        }
    }
    out
}

fn collect_snapshot_audio_samples(data: &Value, root: &str, samples: &mut Vec<String>, depth: usize) {
    if depth > 64 {
        return;
    }
    let Some(node) = data.get("tree").unwrap_or(data).as_object() else { return };
    if let Some(files) = node.get("files").and_then(Value::as_array) {
        for file in files {
            if file.get("kind").and_then(Value::as_str) != Some("audio") {
                continue;
            }
            let Some(relative) = file.get("relativePath").and_then(Value::as_str) else { continue };
            let sample = strip_relative_root(relative, root);
            if !sample.is_empty() {
                samples.push(sample);
            }
        }
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            collect_snapshot_audio_samples(child, root, samples, depth + 1);
        }
    }
}

fn candidate_root_bases(options: &ImportOptions, resolved_roots: &BTreeMap<String, PathBuf>) -> Vec<PathBuf> {
    let mut bases = options.root_search_dirs.clone();
    if let Some(user) = directories::UserDirs::new() {
        let home = user.home_dir().to_path_buf();
        bases.push(home.clone());
        bases.push(home.join("OneDrive"));
        for directory in [user.audio_dir(), user.desktop_dir(), user.document_dir(), user.download_dir()] {
            if let Some(directory) = directory {
                if let Some(parent) = directory.parent() {
                    bases.push(parent.to_path_buf());
                }
            }
        }
        for directory in [user.audio_dir(), user.desktop_dir(), user.document_dir(), user.download_dir()] {
            if let Some(directory) = directory {
                bases.push(directory.to_path_buf());
            }
        }
    }
    for path in resolved_roots.values() {
        if let Some(parent) = path.parent() {
            bases.push(parent.to_path_buf());
        }
    }
    bases.retain(|base| !base.as_os_str().is_empty());
    bases.sort();
    bases.dedup();
    bases
}

/// Find an absolute root folder for an Electron root name. Electron only persists opaque File
/// System Access handles and root-relative song paths, so the only safe automatic discovery is to
/// look for an existing directory with the root's name under known user folders (or the caller's
/// explicit search dirs) and verify that at least one persisted relative song path exists inside it.
fn discover_root_path(
    root: &str,
    samples: &[String],
    options: &ImportOptions,
    resolved_roots: &BTreeMap<String, PathBuf>,
) -> Option<PathBuf> {
    if root.trim().is_empty() || samples.is_empty() {
        return None;
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    for base in candidate_root_bases(options, resolved_roots) {
        if base.file_name().is_some_and(|name| name.to_string_lossy() == root) {
            candidates.push(base.clone());
        }
        candidates.push(base.join(root));
    }
    // The known user media folders themselves can be the selected root (for example `Music`).
    if let Some(user) = directories::UserDirs::new() {
        for directory in [user.audio_dir(), user.desktop_dir(), user.document_dir(), user.download_dir()] {
            if let Some(directory) = directory {
                if directory.file_name().is_some_and(|name| name.to_string_lossy() == root) {
                    candidates.push(directory.to_path_buf());
                }
            }
        }
    }
    candidates.sort();
    candidates.dedup();
    let mut best: Option<(usize, PathBuf)> = None;
    for candidate in candidates {
        if !candidate.is_dir() {
            continue;
        }
        let matching = samples
            .iter()
            .filter(|relative| {
                let relative = relative.trim_start_matches('/');
                !relative.is_empty() && candidate.join(relative).is_file()
            })
            .count();
        if matching == 0 {
            continue;
        }
        let replace = match &best {
            Some((previous, _)) => matching > *previous,
            None => true,
        };
        if replace {
            best = Some((matching, candidate));
        }
    }
    best.map(|(_, path)| path)
}

pub(crate) fn read_library(
    snapshot: &IndexedDbSnapshot,
    options: &ImportOptions,
    online_providers: &mut BTreeMap<String, String>,
    report: &mut ImportReport,
) -> LibraryImport {
    let mut roots: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut root_names: BTreeSet<String> = BTreeSet::new();
    let mut root_samples: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut local_songs: BTreeMap<String, LocalSongInfo> = BTreeMap::new();
    for row in snapshot.rows.iter().filter(|row| row.database == "KineticPlayerDB") {
        if row.store == "local_music" {
            if let Some((id, info)) = parse_local_song_music_row(row, options, &mut roots, &mut root_names, report) {
                local_songs.insert(id, info);
            } else {
                report.skipped(
                    "IndexedDB/KineticPlayerDB/local_music",
                    idb_key_or_unknown(&row.key),
                    "local song row is not a usable LocalSong object",
                );
            }
        } else if row.store == "api_cache" || row.store == "user_cache" {
            let Some(name) = idb_key_string(&row.key) else { continue };
            if name.starts_with("local_snapshot_") {
                let root = cache_data(&row.value)
                    .get("rootFolderName")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| name.strip_prefix("local_snapshot_").map(str::to_owned));
                if let Some(root) = root.filter(|root| !root.is_empty()) {
                    root_names.insert(root.clone());
                    let data = cache_data(&row.value);
                    let samples = root_samples.entry(root.clone()).or_default();
                    collect_snapshot_audio_samples(data, &root, samples, 0);
                    if let Some(path) = options.root_folders.get(&root) {
                        if path.is_absolute() {
                            roots.entry(root).or_insert_with(|| path.clone());
                        }
                    }
                }
            } else if name == "local_dir_handles" {
                if let Value::Object(map) = &row.value {
                    for root in map.keys() {
                        if !root.is_empty() && root != "key" && root != "data" && root != "timestamp" {
                            root_names.insert(root.clone());
                        }
                    }
                }
            }
        }
    }
    for info in local_songs.values() {
        let Some(root) = info.root_name.as_deref() else { continue };
        let sample = if !info.relative_after_root.is_empty() && !is_absolute_any(&info.relative_after_root) {
            Some(info.relative_after_root.clone())
        } else if !info.relative_path.is_empty() && !is_absolute_any(&info.relative_path) {
            Some(strip_relative_root(&info.relative_path, root))
        } else {
            None
        };
        if let Some(sample) = sample.filter(|sample| !sample.is_empty()) {
            let samples = root_samples.entry(root.to_owned()).or_default();
            if !samples.iter().any(|existing| existing == &sample) {
                samples.push(sample);
            }
        }
    }
    let unresolved_root_names: Vec<String> = root_names
        .iter()
        .filter(|root| !roots.contains_key(root.as_str()))
        .cloned()
        .collect();
    for root in unresolved_root_names {
        let samples = root_samples.get(&root).map(Vec::as_slice).unwrap_or(&[]);
        if let Some(path) = discover_root_path(&root, samples, options, &roots) {
            report.imported(
                "IndexedDB/KineticPlayerDB/local_music",
                format!("root:{root}"),
                format!("library.folders (auto-discovered {})", path.display()),
            );
            roots.insert(root, path);
        }
    }

    let mut playlists = read_folia_playlists(snapshot, online_providers, report);
    let legacy = legacy_local_playlists(snapshot, report);
    if playlists.is_empty() && !legacy.is_empty() {
        playlists = legacy;
    } else if !legacy.is_empty() {
        for item in legacy {
            report.skipped(
                "IndexedDB/KineticPlayerDB/api_cache",
                format!("local_playlists/{}", item.id),
                "legacy playlist row ignored because FoliaPlaylistsDB already has playlists",
            );
        }
    }

    for store in &snapshot.stores {
        let handled = match (store.database.as_str(), store.store.as_str()) {
            ("FoliaPlaylistsDB", "playlists" | "entries" | "meta") => true,
            ("KineticPlayerDB", "local_music") => true,
            ("KineticPlayerDB", "api_cache" | "user_cache") => true,
            _ => false,
        };
        if !handled && (store.database == "FoliaPlaylistsDB" || store.database == "KineticPlayerDB") {
            report.skipped(
                format!("IndexedDB/{}/{}", store.database, store.store),
                "table",
                format!(
                    "IndexedDB table not mapped ({} live record(s), {} decoded, {} undecoded)",
                    store.total, store.decoded, store.undecoded
                ),
            );
        }
        if handled && store.undecoded > 0 {
            report.skipped(
                format!("IndexedDB/{}/{}", store.database, store.store),
                "undecoded values",
                format!(
                    "{} record(s) contain Blink host objects/blobs and were not decoded",
                    store.undecoded
                ),
            );
        }
    }
    for undecoded in &snapshot.undecoded {
        if undecoded.database == "FoliaPlaylistsDB" || undecoded.database == "KineticPlayerDB" {
            if undecoded.database == "KineticPlayerDB"
                && (undecoded.store == "api_cache" || undecoded.store == "user_cache")
            {
                if let Some(root) = undecoded.key.strip_prefix("local_snapshot_") {
                    if !root.is_empty() {
                        root_names.insert(root.to_owned());
                    }
                }
            }
            report.skipped(
                format!("IndexedDB/{}/{}", undecoded.database, undecoded.store),
                undecoded.key.clone(),
                "value is not a decodable V8 structured-clone record",
            );
        }
    }

    let root_abs = roots;
    for info in local_songs.values_mut() {
        if let Some(path) = &info.legacy_absolute {
            info.absolute_path = Some(path.clone());
        } else if let Some(root) = info.root_name.as_deref() {
            if let Some(root_path) = root_abs.get(root) {
                let relative = info.relative_after_root.trim_start_matches('/');
                if relative.is_empty() {
                    info.absolute_path = Some(root_path.clone());
                } else {
                    info.absolute_path = Some(root_path.join(relative));
                }
            }
        }
    }
    let mut root_hints = Vec::new();
    for root in &root_names {
        if root_abs.contains_key(root) || root_abs.values().any(|path| path.file_name().is_some_and(|name| name.to_string_lossy() == *root)) {
            continue;
        }
        let song_count = local_songs.values().filter(|song| song.root_name.as_deref() == Some(root.as_str())).count();
        root_hints.push(RootFolderHint { name: root.clone(), song_count });
    }
    // A root resolved only by absolute legacy paths is also in root_names when songs name it.
    let resolved_roots = root_abs.values().cloned().collect();
    LibraryImport { roots: resolved_roots, root_hints, local_songs, playlists }
}

fn idb_key_or_unknown(key: &chromium_storage_indexeddb::IdbKey) -> String {
    idb_key_string(key).unwrap_or_else(|| "<non-string key>".to_owned())
}

pub(crate) struct LibraryApplied {
    pub tracks: Vec<Track>,
    pub pending_playlists: DeferredPlaylists,
}

fn pending_local_entry(entry: &ImportedPlaylistEntry, position: usize) -> Option<PendingLocalPlaylistEntry> {
    match &entry.track {
        PlaylistEntryTrack::Local { song_id } => Some(PendingLocalPlaylistEntry {
            electron_entry_key: entry.key.clone(),
            electron_song_id: song_id.clone(),
            added_at: entry.added_at,
            original_key: entry.original_key.clone(),
            from_origin: entry.from_origin,
            position,
        }),
        PlaylistEntryTrack::Online(_) => None,
    }
}

fn split_playlist_entries(
    playlist: &ImportedPlaylist,
    matcher: &LocalMatcher,
) -> (Vec<Track>, Vec<PendingLocalPlaylistEntry>, usize) {
    let mut tracks = Vec::new();
    let mut pending = Vec::new();
    let mut skipped = 0usize;
    for (position, entry) in playlist.entries.iter().enumerate() {
        match &entry.track {
            PlaylistEntryTrack::Online(track) => tracks.push(track.clone()),
            PlaylistEntryTrack::Local { song_id } => match matcher.resolve_local_id(song_id).and_then(|id| matcher.track(id)) {
                Some(track) => tracks.push(track),
                None => match pending_local_entry(entry, position) {
                    Some(pending_entry) => pending.push(pending_entry),
                    None => skipped += 1,
                },
            },
        }
    }
    (tracks, pending, skipped)
}

pub(crate) fn apply_library(
    import: &LibraryImport,
    data_dir: &Path,
    scan_library: bool,
    report: &mut ImportReport,
) -> Result<LibraryApplied, ImportError> {
    let db_path = data_dir.join("library.db");
    let mut library = Library::open(&db_path).map_err(|error| ImportError::Library(error.to_string()))?;
    for root in &import.roots {
        match library.add_folder(root) {
            Ok(()) => report.imported(
                "library.db",
                format!("folder:{}", root.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()),
                "library.folders",
            ),
            Err(error) => report.skipped("library.db", "folder", format!("cannot add watched folder: {error}")),
        }
    }
    if scan_library && !import.roots.is_empty() {
        match library.scan() {
            Ok(scan) => report.imported(
                "library.db",
                "tracks",
                format!("library.tracks ({} file(s) indexed)", scan.total),
            ),
            Err(error) => report.skipped("library.db", "tracks", format!("library scan failed: {error}")),
        }
    }
    let tracks = library.tracks().map_err(|error| ImportError::Library(error.to_string()))?;
    let pending_songs: Vec<PendingLocalSong> = import.local_songs.values().map(PendingLocalSong::from).collect();
    let matcher = LocalMatcher::new(pending_songs, &tracks);
    let mut resolved_local = 0usize;
    let mut unresolved_local = 0usize;
    for electron_id in import.local_songs.keys() {
        if matcher.resolve_local_id(electron_id).is_some() {
            resolved_local += 1;
        } else {
            unresolved_local += 1;
        }
    }
    if !import.local_songs.is_empty() {
        if resolved_local > 0 {
            report.imported(
                "IndexedDB/KineticPlayerDB/local_music",
                "local_music",
                format!("library.tracks ({resolved_local} song(s) resolved by path or metadata)"),
            );
        }
        if unresolved_local > 0 {
            report.skipped(
                "IndexedDB/KineticPlayerDB/local_music",
                "local_music_unresolved",
                format!(
                    "{unresolved_local} local song(s) not matched yet; queued in the import marker for post-scan matching by path or title/artist/album/duration"
                ),
            );
        }
    }
    for hint in &import.root_hints {
        report.skipped(
            "IndexedDB/KineticPlayerDB/local_music",
            format!("folder:{}", hint.name),
            format!(
                "watched folder root was an opaque File System Access handle ({} song(s)); absolute path not found, queued local entries can still match after the Rust scan",
                hint.song_count
            ),
        );
    }

    let mut pending_playlists = DeferredPlaylists::default();
    let mut favorites: Vec<&ImportedPlaylist> = import.playlists.iter().filter(|playlist| playlist.favorite).collect();
    let mut regular: Vec<&ImportedPlaylist> = import.playlists.iter().filter(|playlist| !playlist.favorite).collect();
    favorites.sort_by_key(|playlist| playlist.created_at);
    regular.sort_by(|left, right| {
        left.rank
            .partial_cmp(&right.rank)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.created_at.cmp(&right.created_at))
            .then_with(|| left.id.cmp(&right.id))
    });

    for playlist in favorites {
        let area = "IndexedDB/FoliaPlaylistsDB/playlists";
        let target = "library.playlists.favorite";
        let (resolved, pending_entries, skipped) = split_playlist_entries(playlist, &matcher);
        if resolved.is_empty() && !playlist.entries.is_empty() {
            if pending_entries.is_empty() {
                report.skipped(area, playlist.id.clone(), format!("favorite playlist has no entries resolvable to Rust tracks ({skipped} skipped)"));
            } else {
                pending_playlists.create.push(PendingPlaylistCreate {
                    electron_id: playlist.id.clone(),
                    name: playlist.name.clone(),
                    favorite: true,
                    rank: playlist.rank,
                    created_at: playlist.created_at,
                    updated_at: playlist.updated_at,
                    origin: playlist.origin.clone(),
                    entries: pending_entries,
                });
                report.skipped(
                    area,
                    playlist.id.clone(),
                    "favorite playlist queued in the import marker until its local entries match after the first scan",
                );
            }
            continue;
        }
        let favorite = match library.favorite_playlist() {
            Ok(favorite) => favorite,
            Err(error) => {
                report.skipped(area, playlist.id.clone(), format!("cannot create favorite playlist: {error}"));
                continue;
            }
        };
        let result = if resolved.is_empty() {
            Ok(folia_library::PlaylistAddResult::default())
        } else {
            library.add_tracks_to_playlist(favorite.id, &resolved, false)
        };
        match result {
            Ok(result) => {
                report.imported(area, playlist.id.clone(), target);
                if skipped > 0 {
                    report.skipped(
                        area,
                        format!("{}/entries", playlist.id),
                        format!("{skipped} favorite entry(ies) skipped: no usable local song id ({}, {} added, {} duplicate(s))", result.rejected, result.added, result.duplicates),
                    );
                }
                if !pending_entries.is_empty() {
                    let deferred = pending_entries.len();
                    pending_playlists.append.push(PendingPlaylistAppend {
                        electron_id: playlist.id.clone(),
                        rust_playlist_id: favorite.id,
                        entries: pending_entries,
                    });
                    report.skipped(
                        area,
                        format!("{}/entries", playlist.id),
                        format!("{deferred} favorite local entry(ies) queued in the import marker for post-scan matching"),
                    );
                }
            }
            Err(error) => report.skipped(area, playlist.id.clone(), format!("cannot write favorite playlist: {error}")),
        }
    }

    for playlist in regular {
        let area = "IndexedDB/FoliaPlaylistsDB/playlists";
        let target = "library.playlists";
        if playlist.name.trim().is_empty() {
            report.skipped(area, playlist.id.clone(), "playlist has no name");
            continue;
        }
        let (resolved, pending_entries, skipped) = split_playlist_entries(playlist, &matcher);
        if resolved.is_empty() && !playlist.entries.is_empty() {
            if pending_entries.is_empty() {
                report.skipped(area, playlist.id.clone(), format!("playlist has no entries resolvable to Rust tracks ({skipped} skipped)"));
            } else {
                pending_playlists.create.push(PendingPlaylistCreate {
                    electron_id: playlist.id.clone(),
                    name: playlist.name.clone(),
                    favorite: false,
                    rank: playlist.rank,
                    created_at: playlist.created_at,
                    updated_at: playlist.updated_at,
                    origin: playlist.origin.clone(),
                    entries: pending_entries,
                });
                report.skipped(
                    area,
                    playlist.id.clone(),
                    "playlist queued in the import marker until its local entries match after the first scan",
                );
            }
            continue;
        }
        if resolved.is_empty() {
            match library.create_playlist(&playlist.name) {
                Ok(_) => report.imported(area, playlist.id.clone(), target),
                Err(error) => report.skipped(area, playlist.id.clone(), format!("cannot create playlist: {error}")),
            }
            continue;
        }
        let mut created_id = None;
        let result = if let Some(origin) = &playlist.origin {
            match library.save_collection_as_playlist(&playlist.name, &resolved, Some(origin.clone())) {
                Ok((created, _)) => {
                    created_id = Some(created.id);
                    Ok(())
                }
                Err(error) => Err(error),
            }
        } else {
            match library.create_playlist(&playlist.name) {
                Ok(created) => match library.add_tracks_to_playlist(created.id, &resolved, false) {
                    Ok(_) => {
                        created_id = Some(created.id);
                        Ok(())
                    }
                    Err(error) => Err(error),
                },
                Err(error) => Err(error),
            }
        };
        match result {
            Ok(()) => {
                report.imported(area, playlist.id.clone(), target);
                if skipped > 0 {
                    report.skipped(
                        area,
                        format!("{}/entries", playlist.id),
                        format!("{skipped} playlist entry(ies) skipped: no usable local song id"),
                    );
                }
                if !pending_entries.is_empty() {
                    if let Some(playlist_id) = created_id {
                        let deferred = pending_entries.len();
                        pending_playlists.append.push(PendingPlaylistAppend {
                            electron_id: playlist.id.clone(),
                            rust_playlist_id: playlist_id,
                            entries: pending_entries,
                        });
                        report.skipped(
                            area,
                            format!("{}/entries", playlist.id),
                            format!("{deferred} local playlist entry(ies) queued in the import marker for post-scan matching"),
                        );
                    }
                }
            }
            Err(error) => report.skipped(area, playlist.id.clone(), format!("cannot write playlist: {error}")),
        }
    }
    Ok(LibraryApplied { tracks, pending_playlists })
}
