// The listener's own playlists: ordered cross-source entries, snapshots and origin metadata.

use std::time::{SystemTime, UNIX_EPOCH};

use folia_core::Track;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::LibraryError;

/// Where a playlist came from when it was saved (`sourceId`, `collectionId` and friends upstream).
/// Unknown JSON members are kept in `extra` so a newer writer's metadata survives a round trip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistOrigin {
    pub source_id: String,
    pub collection_id: String,
    pub name: String,
    pub saved_at: i64,
    pub play_via: Option<String>,
    pub refreshed_at: Option<i64>,
    pub collection_type: Option<String>,
    pub collection_data: Option<Value>,
    pub from_file: bool,
    pub confirmed_at: Option<i64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for PlaylistOrigin {
    fn default() -> Self {
        Self {
            source_id: String::new(),
            collection_id: String::new(),
            name: String::new(),
            saved_at: 0,
            play_via: None,
            refreshed_at: None,
            collection_type: None,
            collection_data: None,
            from_file: false,
            confirmed_at: None,
            extra: Map::new(),
        }
    }
}

impl PlaylistOrigin {
    pub fn new(
        source_id: impl Into<String>,
        collection_id: impl Into<String>,
        name: impl Into<String>,
        saved_at: i64,
    ) -> Self {
        Self {
            source_id: source_id.into(),
            collection_id: collection_id.into(),
            name: name.into(),
            saved_at,
            ..Self::default()
        }
    }
}

/// One durable playlist entry. `key` is the playback identity (`online:<provider>:<media id>` or
/// `local:<library id>`); `track` is the stored snapshot used when the source is unavailable.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistEntry {
    pub key: String,
    pub track: Track,
    pub track_id: Option<i64>,
    pub provider: Option<String>,
    pub online_id: Option<String>,
    pub added_at: i64,
    pub original_key: Option<String>,
    pub from_origin: bool,
}

/// A local playlist: its name, its entries in order and whether it is the liked-songs list.
#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub favorite: bool,
    /// Local library ids in order; online entries are absent here, as in the M3U export.
    pub song_ids: Vec<i64>,
    pub entries: Vec<PlaylistEntry>,
    pub origin: Option<PlaylistOrigin>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlaylistAddResult {
    pub added: usize,
    pub duplicates: usize,
    pub rejected: usize,
}

/// Counts from saving an ordered origin collection (`FoliaTransferCounts` upstream). `added` is
/// `swapped + not_swapped` and is kept for the caller-facing save report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlaylistTransferResult {
    pub added: usize,
    pub swapped: usize,
    pub not_swapped: usize,
    pub duplicates: usize,
    pub rejected: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlaylistRefreshResult {
    pub added: usize,
    /// Entries switched to a playVia counterpart.
    pub swapped: usize,
    pub detached: usize,
    pub duplicates: usize,
    pub rejected: usize,
}

/// The durable playback key (`getPlaybackSongKey` upstream). Rust has no Navidrome source yet;
/// online rows are `online:<provider>:<media id>` and indexed local rows are `local:<id>`.
pub fn playback_entry_key(track: &Track) -> Option<String> {
    if let Some(online) = track.online.as_ref() {
        return (!online.provider.is_empty() && !online.id.is_empty())
            .then(|| format!("online:{}:{}", online.provider, online.id));
    }
    (track.id > 0).then(|| format!("local:{}", track.id))
}

/// The stored snapshot (`toStoredSongSnapshot` upstream): online songs carry their complete display
/// object, while local songs keep the library id as their playback reference. Rust local tracks are
/// already free of file handles and blobs, so the clone itself is the durable snapshot.
pub fn stored_track_snapshot(track: &Track) -> Track {
    let mut snapshot = track.clone();
    // Local rows carry the library id as their playback reference and online rows never need a local
    // scratch path; neither snapshot stores one (`toStoredSongSnapshot` strips non-durable local data).
    snapshot.path.clear();
    snapshot
}

fn entry_for_track(track: &Track, added_at: i64, from_origin: bool) -> Option<PlaylistEntry> {
    let key = playback_entry_key(track)?;
    let snapshot = stored_track_snapshot(track);
    let (track_id, provider, online_id) = match snapshot.online.as_ref() {
        Some(online) => (None, Some(online.provider.clone()), Some(online.id.clone())),
        None => (Some(track.id), None, None),
    };
    Some(PlaylistEntry {
        key,
        track: snapshot,
        track_id,
        provider,
        online_id,
        added_at,
        original_key: None,
        from_origin,
    })
}

/// Organizes aligned counterpart answers into the upstream `origin key -> counterpart` map
/// (`toFoliaCounterparts`). Answers without a durable key, or resolving to the song itself, are no swap.
pub fn counterpart_map(tracks: &[Track], answers: &[Option<Track>]) -> std::collections::HashMap<String, Track> {
    let mut counterparts = std::collections::HashMap::new();
    for (track, answer) in tracks.iter().zip(answers.iter()) {
        let (Some(answer), Some(key), Some(answer_key)) =
            (answer, playback_entry_key(track), answer.as_ref().and_then(playback_entry_key))
        else {
            continue;
        };
        if answer_key != key {
            counterparts.entry(key).or_insert_with(|| answer.clone());
        }
    }
    counterparts
}

fn transfer_entry(track: &Track, counterpart: Option<&Track>, added_at: i64) -> Option<PlaylistEntry> {
    let origin_key = playback_entry_key(track)?;
    let (playback, original_key) = match counterpart {
        Some(counterpart) => (counterpart, Some(origin_key)),
        None => (track, None),
    };
    let mut entry = entry_for_track(playback, added_at, true)?;
    entry.original_key = original_key;
    Some(entry)
}

/// Builds entries for saving an ordered origin collection (`buildFoliaTransferEntries` upstream).
/// A counterpart is used only when its playback key does not collide with an entry already built;
/// a collision leaves that origin song in its original source instead.
pub fn build_transfer_entries(
    tracks: &[Track],
    counterparts: &std::collections::HashMap<String, Track>,
    added_at: i64,
) -> (Vec<PlaylistEntry>, PlaylistTransferResult) {
    let mut result = PlaylistTransferResult::default();
    let mut entries = Vec::new();
    let mut play_keys = std::collections::HashSet::new();
    let mut origin_keys = std::collections::HashSet::new();
    for track in tracks {
        let Some(origin_key) = playback_entry_key(track) else {
            result.rejected += 1;
            continue;
        };
        if !origin_keys.insert(origin_key.clone()) {
            result.duplicates += 1;
            continue;
        }
        let counterpart = counterparts.get(&origin_key).and_then(|candidate| {
            let key = playback_entry_key(candidate)?;
            (!play_keys.contains(&key)).then_some(candidate)
        });
        let Some(entry) = transfer_entry(track, counterpart, added_at) else {
            result.rejected += 1;
            continue;
        };
        if !play_keys.insert(entry.key.clone()) {
            result.duplicates += 1;
            continue;
        }
        if counterpart.is_some() {
            result.swapped += 1;
        } else {
            result.not_swapped += 1;
        }
        result.added += 1;
        entries.push(entry);
    }
    (entries, result)
}

/// Appends songs after `entries`, rejecting rows without a durable playback key and de-duplicating
/// by key (`appendFoliaPlaylistEntries` upstream).
pub fn append_entries(
    entries: &[PlaylistEntry],
    tracks: &[Track],
    added_at: i64,
    from_origin: bool,
) -> (Vec<PlaylistEntry>, PlaylistAddResult) {
    let mut keys: std::collections::HashSet<String> = entries.iter().map(|entry| entry.key.clone()).collect();
    let mut next = entries.to_vec();
    let mut result = PlaylistAddResult::default();
    for track in tracks {
        let Some(entry) = entry_for_track(track, added_at, from_origin) else {
            result.rejected += 1;
            continue;
        };
        if !keys.insert(entry.key.clone()) {
            result.duplicates += 1;
            continue;
        }
        next.push(entry);
        result.added += 1;
    }
    (next, result)
}

/// Pure refresh rule used by the database writer. This is the upstream conservative rule:
/// adopt matching user-added rows in place, swap rows that now have a playVia counterpart,
/// order origin rows by the origin's current order into the slots origin rows already occupied,
/// append overflow at the end, and detach missing origin rows instead of deleting them
/// (`refreshFoliaPlaylistEntries`).
pub fn refresh_entries_with_counterparts(
    entries: &[PlaylistEntry],
    origin_tracks: &[Track],
    counterparts: &std::collections::HashMap<String, Track>,
    added_at: i64,
) -> (Vec<PlaylistEntry>, PlaylistRefreshResult) {
    let mut result = PlaylistRefreshResult::default();
    let mut index_by_origin_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut index_by_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (index, entry) in entries.iter().enumerate() {
        let origin_key = entry.original_key.clone().unwrap_or_else(|| entry.key.clone());
        let replace =
            index_by_origin_key.get(&origin_key).is_none_or(|known| entry.from_origin && !entries[*known].from_origin);
        if replace {
            index_by_origin_key.insert(origin_key, index);
        }
        index_by_key.insert(entry.key.clone(), index);
    }

    enum Ordered {
        Claimed(usize),
        Added(Box<PlaylistEntry>),
    }

    let mut used_keys: std::collections::HashSet<String> = entries.iter().map(|entry| entry.key.clone()).collect();
    let mut claimed: std::collections::HashMap<usize, PlaylistEntry> = std::collections::HashMap::new();
    let mut ordered: Vec<Ordered> = Vec::new();
    let mut adopted: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut seen_origin_keys: std::collections::HashSet<String> = std::collections::HashSet::new();

    for track in origin_tracks {
        let Some(origin_entry) = entry_for_track(track, added_at, true) else {
            result.rejected += 1;
            continue;
        };
        let origin_key = origin_entry.key.clone();
        if !seen_origin_keys.insert(origin_key.clone()) {
            continue;
        }
        let counterpart = counterparts.get(&origin_key);
        let counterpart_key = counterpart.and_then(playback_entry_key);

        let mut index = index_by_origin_key.get(&origin_key).copied().filter(|index| !claimed.contains_key(index));
        let mut via_counterpart = false;
        if index.is_none()
            && let Some(counterpart_key) = counterpart_key.as_deref()
            && let Some(other) = index_by_key.get(counterpart_key).copied().filter(|index| !claimed.contains_key(index))
        {
            index = Some(other);
            via_counterpart = true;
        }

        if let Some(index) = index {
            let old = &entries[index];
            let mut next = old.clone();
            if !old.from_origin {
                // A user-added copy is adopted in place: it is marked this time and participates
                // in ordering only from the next refresh, exactly like the upstream transition rule.
                next.from_origin = true;
                if via_counterpart {
                    next.original_key = Some(origin_key.clone());
                }
                adopted.insert(index);
            } else if old.original_key.is_none()
                && let (Some(counterpart), Some(counterpart_key)) = (counterpart, counterpart_key.as_deref())
                && !used_keys.contains(counterpart_key)
                && let Some(mut swapped) = transfer_entry(track, Some(counterpart), old.added_at)
            {
                // An origin-owned row not swapped yet can now move to its playVia counterpart while
                // keeping the time at which it entered the playlist.
                swapped.original_key = Some(origin_key.clone());
                used_keys.remove(&old.key);
                used_keys.insert(counterpart_key.to_owned());
                next = swapped;
                result.swapped += 1;
            }
            claimed.insert(index, next);
            if !adopted.contains(&index) {
                ordered.push(Ordered::Claimed(index));
            }
            continue;
        }

        let swap = counterpart.and_then(|candidate| {
            let key = playback_entry_key(candidate)?;
            (!used_keys.contains(&key)).then_some(candidate)
        });
        let Some(entry) = transfer_entry(track, swap, added_at) else {
            result.rejected += 1;
            continue;
        };
        if used_keys.contains(&entry.key) {
            result.duplicates += 1;
            continue;
        }
        used_keys.insert(entry.key.clone());
        ordered.push(Ordered::Added(Box::new(entry)));
        result.added += 1;
        if swap.is_some() {
            result.swapped += 1;
        }
    }

    let queue: Vec<PlaylistEntry> = ordered
        .into_iter()
        .filter_map(|item| match item {
            Ordered::Claimed(index) => claimed.get(&index).cloned(),
            Ordered::Added(entry) => Some(*entry),
        })
        .collect();
    let mut cursor = 0usize;
    let mut next = Vec::with_capacity(entries.len() + result.added);
    for (index, entry) in entries.iter().enumerate() {
        if adopted.contains(&index) {
            if let Some(entry) = claimed.get(&index) {
                next.push(entry.clone());
            }
        } else if claimed.contains_key(&index) {
            if let Some(filled) = queue.get(cursor) {
                next.push(filled.clone());
                cursor += 1;
            }
        } else if !entry.from_origin {
            next.push(entry.clone());
        } else {
            let mut detached = entry.clone();
            detached.from_origin = false;
            result.detached += 1;
            next.push(detached);
        }
    }
    next.extend(queue.into_iter().skip(cursor));
    (next, result)
}

/// Refresh without a playVia target, retained for callers that have no counterpart answers.
pub fn refresh_entries(
    entries: &[PlaylistEntry],
    origin_tracks: &[Track],
    added_at: i64,
) -> (Vec<PlaylistEntry>, PlaylistRefreshResult) {
    refresh_entries_with_counterparts(entries, origin_tracks, &std::collections::HashMap::new(), added_at)
}

pub(super) fn migrate(conn: &Connection) -> Result<(), LibraryError> {
    ensure_origin_column(conn)?;
    migrate_legacy_rows(conn)
}

fn ensure_origin_column(conn: &Connection) -> Result<(), LibraryError> {
    let columns: Vec<String> = conn
        .prepare("PRAGMA table_info(playlists)")?
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<_, _>>()?;
    if !columns.iter().any(|column| column == "origin_json") {
        conn.execute_batch("ALTER TABLE playlists ADD COLUMN origin_json TEXT;")?;
    }
    Ok(())
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, rusqlite::Error> {
    Ok(conn
        .query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1", [name], |_| Ok(true))
        .optional()?
        .unwrap_or(false))
}

fn migrate_legacy_rows(conn: &Connection) -> Result<(), LibraryError> {
    if !table_exists(conn, "playlist_songs")? {
        return Ok(());
    }
    let rows: Vec<(i64, i64, i64)> = conn
        .prepare("SELECT playlist_id, track_id, position FROM playlist_songs ORDER BY playlist_id, position")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<_, _>>()?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut find_track = conn.prepare(&format!("{} WHERE id = ?1", crate::TRACK_COLUMNS))?;
    let mut insert = conn.prepare(
        "INSERT OR IGNORE INTO playlist_entries
         (playlist_id, entry_key, position, track_id, provider, online_id, snapshot_json, added_at, original_key, from_origin)
         VALUES (?1, ?2, ?3, ?4, NULL, NULL, ?5, ?6, NULL, 0)",
    )?;
    let mut migrated = 0usize;
    let mut missing = 0usize;
    for (playlist, track_id, position) in rows {
        let Some(track) = find_track.query_row([track_id], crate::map_track).optional()? else {
            missing += 1;
            continue;
        };
        let snapshot = serde_json::to_string(&track).map_err(LibraryError::Json)?;
        let Some(added_at): Option<i64> = conn
            .query_row("SELECT updated_at FROM playlists WHERE id = ?1", [playlist], |row| row.get(0))
            .optional()?
        else {
            missing += 1;
            continue;
        };
        migrated +=
            insert.execute(params![playlist, format!("local:{track_id}"), position, track_id, snapshot, added_at])?;
    }
    if migrated > 0 || missing > 0 {
        tracing::info!(migrated, missing, "migrated legacy local playlist rows");
    }
    Ok(())
}

fn parse_origin(text: Option<String>) -> Option<PlaylistOrigin> {
    text.and_then(|json| match serde_json::from_str::<PlaylistOrigin>(&json) {
        Ok(origin) => Some(origin),
        Err(error) => {
            tracing::warn!(error = &error as &dyn std::error::Error, "skipping malformed playlist origin");
            None
        }
    })
}

pub(super) fn entries(conn: &Connection, playlist: i64) -> Result<Vec<PlaylistEntry>, LibraryError> {
    let mut stmt = conn.prepare(
        "SELECT entry_key, track_id, provider, online_id, snapshot_json, added_at, original_key, from_origin
         FROM playlist_entries WHERE playlist_id = ?1 ORDER BY position, rowid",
    )?;
    let rows = stmt.query_map([playlist], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<i64>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, i64>(5)?,
            row.get::<_, Option<String>>(6)?,
            row.get::<_, i64>(7)?,
        ))
    })?;
    let mut entries = Vec::new();
    for row in rows {
        let (key, track_id, provider, online_id, snapshot_json, added_at, original_key, from_origin) = row?;
        match serde_json::from_str::<Track>(&snapshot_json) {
            Ok(track) => entries.push(PlaylistEntry {
                key,
                track,
                track_id,
                provider,
                online_id,
                added_at,
                original_key,
                from_origin: from_origin != 0,
            }),
            Err(error) => tracing::warn!(
                playlist,
                error = &error as &dyn std::error::Error,
                "skipping malformed playlist entry snapshot"
            ),
        }
    }
    Ok(entries)
}

pub(super) fn all(conn: &Connection) -> Result<Vec<Playlist>, LibraryError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, favorite, created_at, updated_at, origin_json FROM playlists ORDER BY favorite DESC, created_at, id",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get::<_, Option<String>>(5)?,
        ))
    })?;
    let mut playlists = Vec::new();
    for row in rows {
        let (id, name, favorite, created_at, updated_at, origin_json) = row?;
        let entries = entries(conn, id)?;
        playlists.push(Playlist {
            id,
            name,
            favorite: favorite != 0,
            song_ids: entries.iter().filter_map(|entry| entry.track_id).collect(),
            entries,
            origin: parse_origin(origin_json),
            created_at,
            updated_at,
        });
    }
    Ok(playlists)
}

fn local_tracks(conn: &Connection, ids: &[i64]) -> Result<Vec<Track>, LibraryError> {
    let mut find = conn.prepare(&format!("{} WHERE id = ?1", crate::TRACK_COLUMNS))?;
    let mut tracks = Vec::new();
    for id in ids {
        if let Some(track) = find.query_row([id], crate::map_track).optional()? {
            tracks.push(track);
        }
    }
    Ok(tracks)
}

pub(super) fn insert_entries(
    conn: &Connection,
    playlist: i64,
    entries: &[PlaylistEntry],
) -> Result<usize, LibraryError> {
    let position: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM playlist_entries WHERE playlist_id = ?1",
        [playlist],
        |row| row.get(0),
    )?;
    let mut added = 0;
    for (entry, position) in entries.iter().zip(position..) {
        let snapshot = serde_json::to_string(&entry.track).map_err(LibraryError::Json)?;
        added += conn.execute(
            "INSERT OR IGNORE INTO playlist_entries
             (playlist_id, entry_key, position, track_id, provider, online_id, snapshot_json, added_at, original_key, from_origin)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                playlist,
                &entry.key,
                position,
                entry.track_id,
                entry.provider.as_deref(),
                entry.online_id.as_deref(),
                snapshot,
                entry.added_at,
                entry.original_key.as_deref(),
                if entry.from_origin { 1 } else { 0 },
            ],
        )?;
    }
    Ok(added)
}

/// Adds a playlist with no songs and returns it.
pub(super) fn create(conn: &Connection, name: &str) -> Result<Playlist, LibraryError> {
    create_with_origin(conn, name, None)
}

pub(super) fn create_with_origin(
    conn: &Connection,
    name: &str,
    origin: Option<&PlaylistOrigin>,
) -> Result<Playlist, LibraryError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(LibraryError::EmptyPlaylistName);
    }
    let now = now_millis();
    let origin_json = origin.map(serde_json::to_string).transpose().map_err(LibraryError::Json)?;
    conn.execute(
        "INSERT INTO playlists (name, favorite, created_at, updated_at, origin_json) VALUES (?1, 0, ?2, ?2, ?3)",
        params![name, now, origin_json],
    )?;
    let id = conn.last_insert_rowid();
    tracing::info!(playlist = id, "local playlist created");
    Ok(Playlist {
        id,
        name: name.to_owned(),
        favorite: false,
        song_ids: Vec::new(),
        entries: Vec::new(),
        origin: origin.cloned(),
        created_at: now,
        updated_at: now,
    })
}

/// The liked-songs playlist, created the first time it is asked for.
pub(super) fn favorite(conn: &Connection) -> Result<Playlist, LibraryError> {
    let existing: Option<(i64, String, i64, i64)> = conn
        .query_row("SELECT id, name, created_at, updated_at FROM playlists WHERE favorite = 1", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .optional()?;
    match existing {
        Some((id, name, created_at, updated_at)) => {
            let entries = entries(conn, id)?;
            Ok(Playlist {
                id,
                name,
                favorite: true,
                song_ids: entries.iter().filter_map(|entry| entry.track_id).collect(),
                entries,
                origin: None,
                created_at,
                updated_at,
            })
        }
        None => {
            let now = now_millis();
            conn.execute(
                "INSERT INTO playlists (name, favorite, created_at, updated_at) VALUES ('Liked Songs', 1, ?1, ?1)",
                [now],
            )?;
            let id = conn.last_insert_rowid();
            Ok(Playlist {
                id,
                name: "Liked Songs".to_owned(),
                favorite: true,
                song_ids: Vec::new(),
                entries: Vec::new(),
                origin: None,
                created_at: now,
                updated_at: now,
            })
        }
    }
}

/// Appends cross-source tracks not already in the playlist.
pub(super) fn add_tracks(
    conn: &Connection,
    playlist: i64,
    tracks: &[Track],
    from_origin: bool,
) -> Result<PlaylistAddResult, LibraryError> {
    let existing = entries(conn, playlist)?;
    let (appended, result) = append_entries(&existing, tracks, now_millis(), from_origin);
    insert_entries(conn, playlist, appended.get(existing.len()..).unwrap_or(&[]))?;
    touch(conn, playlist)?;
    Ok(result)
}

/// Inserts one cross-source track at a specific playlist index, preserving existing entries.
/// Used when merging imported entries into the position they held in their source playlist.
pub(super) fn insert_track_at(
    conn: &Connection,
    playlist: i64,
    track: &Track,
    index: usize,
    from_origin: bool,
) -> Result<PlaylistAddResult, LibraryError> {
    let existing = entries(conn, playlist)?;
    let Some(entry) = entry_for_track(track, now_millis(), from_origin) else {
        return Ok(PlaylistAddResult { rejected: 1, ..Default::default() });
    };
    if existing.iter().any(|item| item.key == entry.key) {
        return Ok(PlaylistAddResult { duplicates: 1, ..Default::default() });
    }
    let index = index.min(existing.len()) as i64;
    conn.execute(
        "UPDATE playlist_entries SET position = position + 1 WHERE playlist_id = ?1 AND position >= ?2",
        params![playlist, index],
    )?;
    let snapshot = serde_json::to_string(&entry.track).map_err(LibraryError::Json)?;
    let added = conn.execute(
        "INSERT OR IGNORE INTO playlist_entries
         (playlist_id, entry_key, position, track_id, provider, online_id, snapshot_json, added_at, original_key, from_origin)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            playlist,
            &entry.key,
            index,
            entry.track_id,
            entry.provider.as_deref(),
            entry.online_id.as_deref(),
            snapshot,
            entry.added_at,
            entry.original_key.as_deref(),
            if entry.from_origin { 1 } else { 0 },
        ],
    )?;
    if added == 0 {
        return Ok(PlaylistAddResult { duplicates: 1, ..Default::default() });
    }
    touch(conn, playlist)?;
    Ok(PlaylistAddResult { added: 1, ..Default::default() })
}

/// Appends indexed local tracks not already in the playlist; returns how many were added.
pub(super) fn add(conn: &Connection, playlist: i64, tracks: &[i64]) -> Result<usize, LibraryError> {
    let songs = local_tracks(conn, tracks)?;
    Ok(add_tracks(conn, playlist, &songs, false)?.added)
}

/// Removes the tracks from the playlist; returns how many left.
pub(super) fn remove(conn: &Connection, playlist: i64, tracks: &[i64]) -> Result<usize, LibraryError> {
    let mut removed = 0;
    for &track in tracks {
        removed += conn.execute(
            "DELETE FROM playlist_entries WHERE playlist_id = ?1 AND track_id = ?2",
            params![playlist, track],
        )?;
    }
    if removed > 0 {
        compact_positions(conn, playlist)?;
    }
    touch(conn, playlist)?;
    Ok(removed)
}

/// Removes entries by durable playback key; returns how many left.
pub(super) fn remove_keys(conn: &Connection, playlist: i64, keys: &[String]) -> Result<usize, LibraryError> {
    let mut removed = 0;
    for key in keys {
        removed += conn.execute(
            "DELETE FROM playlist_entries WHERE playlist_id = ?1 AND entry_key = ?2",
            params![playlist, key],
        )?;
    }
    if removed > 0 {
        compact_positions(conn, playlist)?;
    }
    touch(conn, playlist)?;
    Ok(removed)
}

fn compact_positions(conn: &Connection, playlist: i64) -> Result<(), rusqlite::Error> {
    let rows: Vec<(i64, i64)> = {
        let mut stmt = conn
            .prepare("SELECT rowid, position FROM playlist_entries WHERE playlist_id = ?1 ORDER BY position, rowid")?;
        stmt.query_map([playlist], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?
    };
    for (position, (rowid, current)) in rows.into_iter().enumerate() {
        let position = position as i64;
        if current != position {
            conn.execute("UPDATE playlist_entries SET position = ?1 WHERE rowid = ?2", params![position, rowid])?;
        }
    }
    Ok(())
}

/// Answers whether the track is in the liked-songs list (`isLocalSongLiked`).
pub(super) fn is_favorite(conn: &Connection, track: i64) -> Result<bool, LibraryError> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM playlist_entries WHERE track_id = ?1 AND playlist_id IN
             (SELECT id FROM playlists WHERE favorite = 1)",
            [track],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Puts the track in the liked-songs list or takes it out (`setLocalSongFavorite`).
pub(super) fn set_favorite(conn: &Connection, track: i64, favorite: bool) -> Result<(), LibraryError> {
    let list = self::favorite(conn)?;
    if favorite {
        add(conn, list.id, &[track])?;
    } else {
        remove(conn, list.id, &[track])?;
    }
    Ok(())
}

/// Drops a playlist unless it is the liked-songs list.
pub(super) fn delete(conn: &Connection, playlist: i64) -> Result<(), LibraryError> {
    conn.execute("DELETE FROM playlist_entries WHERE playlist_id = ?1", [playlist])?;
    conn.execute("DELETE FROM playlists WHERE id = ?1 AND favorite = 0", [playlist])?;
    Ok(())
}

/// Drops the playlist rows of tracks that left the index. Online rows are source references and stay.
pub(super) fn forget_tracks(tx: &Connection, tracks: &[i64]) -> Result<(), rusqlite::Error> {
    if tracks.is_empty() {
        return Ok(());
    }
    {
        let mut stmt = tx.prepare("DELETE FROM playlist_entries WHERE track_id = ?1")?;
        for track in tracks {
            stmt.execute([track])?;
        }
    }
    let playlists: Vec<i64> = {
        let mut stmt = tx.prepare("SELECT id FROM playlists")?;
        stmt.query_map([], |row| row.get(0))?.collect::<Result<_, _>>()?
    };
    for playlist in playlists {
        compact_positions(tx, playlist)?;
    }
    Ok(())
}

/// Renames a playlist (`renamePlaylist` upstream). The liked-songs list keeps its name.
pub(super) fn rename(conn: &Connection, playlist: i64, name: &str) -> Result<bool, LibraryError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(LibraryError::EmptyPlaylistName);
    }
    let changed =
        conn.execute("UPDATE playlists SET name = ?1 WHERE id = ?2 AND favorite = 0", params![name, playlist])?;
    if changed > 0 {
        touch(conn, playlist)?;
    }
    Ok(changed > 0)
}

/// Moves one entry to a new position, shifting the entries between (`reorderPlaylist` upstream).
/// Positions are compacted first so a stale caller cannot corrupt the order.
pub(super) fn move_song(conn: &Connection, playlist: i64, from: usize, to: usize) -> Result<bool, LibraryError> {
    compact_positions(conn, playlist)?;
    let rows: Vec<i64> = {
        let mut stmt =
            conn.prepare("SELECT rowid FROM playlist_entries WHERE playlist_id = ?1 ORDER BY position, rowid")?;
        stmt.query_map([playlist], |row| row.get(0))?.collect::<Result<_, _>>()?
    };
    if from >= rows.len() || to >= rows.len() || from == to {
        return Ok(false);
    }
    let mut order = rows;
    let rowid = order.remove(from);
    order.insert(to, rowid);
    for (position, rowid) in order.into_iter().enumerate() {
        conn.execute("UPDATE playlist_entries SET position = ?1 WHERE rowid = ?2", params![position as i64, rowid])?;
    }
    touch(conn, playlist)?;
    Ok(true)
}

/// Replaces the entry list in the caller's transaction; used by origin refresh.
pub(super) fn replace_entries(conn: &Connection, playlist: i64, next: &[PlaylistEntry]) -> Result<(), LibraryError> {
    conn.execute("DELETE FROM playlist_entries WHERE playlist_id = ?1", [playlist])?;
    for (position, entry) in next.iter().enumerate() {
        let snapshot = serde_json::to_string(&entry.track).map_err(LibraryError::Json)?;
        conn.execute(
            "INSERT INTO playlist_entries
             (playlist_id, entry_key, position, track_id, provider, online_id, snapshot_json, added_at, original_key, from_origin)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                playlist,
                &entry.key,
                position as i64,
                entry.track_id,
                entry.provider.as_deref(),
                entry.online_id.as_deref(),
                snapshot,
                entry.added_at,
                entry.original_key.as_deref(),
                if entry.from_origin { 1 } else { 0 },
            ],
        )?;
    }
    touch(conn, playlist)?;
    Ok(())
}

pub(super) fn set_origin_refreshed(conn: &Connection, playlist: i64, refreshed_at: i64) -> Result<(), LibraryError> {
    let json: Option<String> =
        conn.query_row("SELECT origin_json FROM playlists WHERE id = ?1", [playlist], |row| row.get(0)).optional()?;
    let Some(mut origin) = parse_origin(json) else { return Ok(()) };
    origin.refreshed_at = Some(refreshed_at);
    let encoded = serde_json::to_string(&origin).map_err(LibraryError::Json)?;
    conn.execute("UPDATE playlists SET origin_json = ?1 WHERE id = ?2", params![encoded, playlist])?;
    touch(conn, playlist)?;
    Ok(())
}

fn touch(conn: &Connection, playlist: i64) -> Result<(), rusqlite::Error> {
    conn.execute("UPDATE playlists SET updated_at = ?1 WHERE id = ?2", params![now_millis(), playlist])?;
    Ok(())
}

fn now_millis() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as i64)
}
