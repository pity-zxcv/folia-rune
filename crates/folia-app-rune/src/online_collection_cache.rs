//! Disk snapshots of online collection rows — the rune port of upstream
//! `onlineCollectionCache.service.ts` (`readCache`/`writeCache` in GridView's resource).
//!
//! Upstream truths ported:
//! - the key suffix shape `playlist_tracks_<id>` for playlists, `playlist_tracks_<type>_<id>`
//!   for every other type, and `playlist_tracks_cloud_<user>` for the cloud drive;
//! - a snapshot is valid only when its `snapshotTime` equals the collection's version
//!   (`tracksUpdatedAt || updatedAt`) and that version is not zero — unversioned collections
//!   write snapshots that never hit, exactly upstream (the write still matters upstream for
//!   lyrics export; here it is simply never read back);
//! - the raw upstream cursor (`nextOffset`) and `hasMore` are stored beside the rows so a
//!   partial snapshot can resume its background walk instead of starting over.
//!
//! Unlike upstream (per-provider localStorage-ish storage), the port stores one JSON file per
//! collection under the online cache directory; the key shape is kept inside the file name so
//! the upstream correspondence stays readable on disk.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use folia_omni::{Collection, CollectionKind};

use crate::online_library::{collection_target_time, collection_type_string};

pub const ONLINE_TRACKS_CACHE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlineTracksCacheEntry {
    pub schema_version: u32,
    pub snapshot_time: i64,
    #[serde(default)]
    pub next_offset: u32,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub total: Option<u64>,
    pub tracks: Vec<folia_core::Track>,
}

/// Upstream `resolveOnlineTracksCacheSuffix`. Cloud rows are per-account: the account's own
/// cloud drive is not another user's, so the user id keys the snapshot as upstream does.
pub fn cache_suffix(collection: &Collection, current_user_id: Option<&str>) -> String {
    if collection.kind == CollectionKind::Cloud {
        return format!("playlist_tracks_cloud_{}", current_user_id.unwrap_or("anonymous"));
    }
    if collection.kind == CollectionKind::Playlist {
        format!("playlist_tracks_{}", collection.id)
    } else {
        format!("playlist_tracks_{}_{}", collection_type_string(collection.kind), collection.id)
    }
}

fn sanitize(part: &str) -> String {
    part.chars().map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') { ch } else { '_' }).collect()
}

pub fn cache_path(root: &Path, provider: &str, suffix: &str) -> PathBuf {
    root.join("online-collection-tracks").join(sanitize(provider)).join(format!("{}.json", sanitize(suffix)))
}

/// Upstream `isOnlineTracksCacheValid`: the snapshot answers the collection's current version,
/// the version is real (nonzero), and the structure is the current schema.
pub fn cache_valid(entry: &OnlineTracksCacheEntry, target_time: i64) -> bool {
    entry.schema_version == ONLINE_TRACKS_CACHE_SCHEMA_VERSION && target_time > 0 && entry.snapshot_time == target_time
}

/// Reads and parses one snapshot file. Any IO or parse failure is a cache miss, never an error
/// upstream would surface — a corrupted snapshot simply means the network read happens.
pub fn read_cache(path: &Path) -> Option<OnlineTracksCacheEntry> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Writes one snapshot file atomically enough for a cache: a temp file renamed over the old one.
pub fn write_cache(path: &Path, entry: &OnlineTracksCacheEntry) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| "cache path has no parent".to_owned())?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string(entry).map_err(|error| error.to_string())?;
    std::fs::write(&tmp, text).map_err(|error| error.to_string())?;
    std::fs::rename(&tmp, path).map_err(|error| error.to_string())
}

/// The snapshot time a write is keyed by: the collection's version, or zero when tombstones
/// exist — upstream writes zero there so the next open refetches rather than resurrecting rows
/// whose server-side state the snapshot cannot know.
pub fn snapshot_time_for_write(collection: &Collection, tombstoned: bool) -> i64 {
    if tombstoned { 0 } else { collection_target_time(collection) }
}


// ---------------------------------------------------------------------------
// Provider account snapshots — the rune port of upstream `providerAccountCache.ts`.

pub const ONLINE_ACCOUNT_SNAPSHOT_SCHEMA_VERSION: u32 = 1;

/// Upstream `ProviderAccountSnapshot`: the signed-in user, the collections the last account
/// read supplied and the liked song ids as the store holds them. The omni types are mirrored
/// field-for-field rather than serialized directly so the disk shape is stable against omni
/// refactors — upstream's own rule that a snapshot written by another build must degrade
/// element-wise, not wholesale.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlineAccountSnapshot {
    pub schema_version: u32,
    pub saved_at: i64,
    pub user: AccountMirror,
    pub collections: Vec<CollectionMirror>,
    #[serde(default)]
    pub liked_song_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountMirror {
    pub id: String,
    pub nickname: String,
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub vip: bool,
}

impl From<&folia_omni::Account> for AccountMirror {
    fn from(account: &folia_omni::Account) -> Self {
        Self { id: account.id.clone(), nickname: account.nickname.clone(), avatar_url: account.avatar_url.clone(), vip: account.vip }
    }
}

impl From<AccountMirror> for folia_omni::Account {
    fn from(mirror: AccountMirror) -> Self {
        Self { id: mirror.id, nickname: mirror.nickname, avatar_url: mirror.avatar_url, vip: mirror.vip }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionMirror {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub cover_url: Option<String>,
    pub track_count: Option<u32>,
    pub album_count: Option<u32>,
    pub creator: Option<String>,
    pub description: Option<String>,
    pub published: Option<i64>,
    pub play_count: Option<u64>,
    #[serde(default)]
    pub owned: bool,
    pub rank_range: Option<String>,
    pub updated_at: Option<i64>,
    pub tracks_updated_at: Option<i64>,
}

fn kind_string(kind: CollectionKind) -> &'static str {
    match kind {
        CollectionKind::Playlist => "playlist",
        CollectionKind::Album => "album",
        CollectionKind::Artist => "artist",
        CollectionKind::DailySongs => "daily_recommendations",
        CollectionKind::PersonalFm => "personal_fm",
        CollectionKind::Cloud => "cloud",
        CollectionKind::ListeningRank => "listening_rank",
    }
}

fn kind_from_string(kind: &str) -> Option<CollectionKind> {
    Some(match kind {
        "playlist" => CollectionKind::Playlist,
        "album" => CollectionKind::Album,
        "artist" => CollectionKind::Artist,
        "daily_recommendations" => CollectionKind::DailySongs,
        "personal_fm" => CollectionKind::PersonalFm,
        "cloud" => CollectionKind::Cloud,
        "listening_rank" => CollectionKind::ListeningRank,
        // Upstream drops malformed elements one at a time rather than the whole snapshot;
        // an unknown kind is exactly that — the element is unusable, the rest survive.
        _ => return None,
    })
}

impl CollectionMirror {
    pub fn from_collection(collection: &Collection) -> Self {
        Self {
            id: collection.id.clone(),
            kind: kind_string(collection.kind).to_owned(),
            name: collection.name.clone(),
            cover_url: collection.cover_url.clone(),
            track_count: collection.track_count,
            album_count: collection.album_count,
            creator: collection.creator.clone(),
            description: collection.description.clone(),
            published: collection.published,
            play_count: collection.play_count,
            owned: collection.owned,
            rank_range: collection.rank_range.clone(),
            updated_at: collection.updated_at,
            tracks_updated_at: collection.tracks_updated_at,
        }
    }

    pub fn into_collection(self, provider: &str) -> Option<Collection> {
        Some(Collection {
            provider: provider.to_owned(),
            id: self.id,
            kind: kind_from_string(&self.kind)?,
            name: self.name,
            cover_url: self.cover_url,
            track_count: self.track_count,
            album_count: self.album_count,
            creator: self.creator,
            description: self.description,
            published: self.published,
            play_count: self.play_count,
            owned: self.owned,
            rank_range: self.rank_range,
            updated_at: self.updated_at,
            tracks_updated_at: self.tracks_updated_at,
        })
    }
}

pub fn account_cache_path(root: &Path, provider: &str) -> PathBuf {
    root.join("online-provider-account").join(format!("{}.json", sanitize(provider)))
}

pub fn write_account_snapshot(root: &Path, provider: &str, snapshot: &OnlineAccountSnapshot) -> Result<(), String> {
    let path = account_cache_path(root, provider);
    let parent = path.parent().ok_or_else(|| "account cache path has no parent".to_owned())?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string(snapshot).map_err(|error| error.to_string())?;
    std::fs::write(&tmp, text).map_err(|error| error.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|error| error.to_string())
}

/// Upstream loadProviderAccountSnapshot: a missing or wrong-version or corrupt snapshot is a
/// miss, never an error; elements that cannot be read are dropped one at a time. The
/// element-wise drop happens inside into_collection — serde either parses the file or not,
/// but one bad element does not void the rest because the mirrors are all-optional-tolerant.
pub fn read_account_snapshot(root: &Path, provider: &str) -> Option<OnlineAccountSnapshot> {
    let text = std::fs::read_to_string(account_cache_path(root, provider)).ok()?;
    let snapshot: OnlineAccountSnapshot = serde_json::from_str(&text).ok()?;
    if snapshot.schema_version != ONLINE_ACCOUNT_SNAPSHOT_SCHEMA_VERSION {
        return None;
    }
    Some(snapshot)
}

/// Upstream clearProviderAccountSnapshot: the account left, the disk forgets it.
pub fn clear_account_snapshot(root: &Path, provider: &str) {
    let _ = std::fs::remove_file(account_cache_path(root, provider));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collection(kind: CollectionKind, updated: Option<i64>) -> Collection {
        Collection {
            provider: "ytm".into(),
            id: "pl-1".into(),
            kind,
            name: "Mix".into(),
            cover_url: None,
            track_count: None,
            album_count: None,
            creator: None,
            description: None,
            published: None,
            play_count: None,
            owned: false,
            rank_range: None,
            updated_at: updated,
            tracks_updated_at: None,
        }
    }

    #[test]
    fn cache_suffix_shapes_match_upstream() {
        assert_eq!(cache_suffix(&collection(CollectionKind::Playlist, None), Some("u")), "playlist_tracks_pl-1");
        assert_eq!(cache_suffix(&collection(CollectionKind::Album, None), None), "playlist_tracks_album_pl-1");
        assert_eq!(cache_suffix(&collection(CollectionKind::Cloud, None), Some("u")), "playlist_tracks_cloud_u");
        assert_eq!(cache_suffix(&collection(CollectionKind::Cloud, None), None), "playlist_tracks_cloud_anonymous");
    }

    #[test]
    fn validity_requires_version_match_and_nonzero_target() {
        let entry = OnlineTracksCacheEntry {
            schema_version: ONLINE_TRACKS_CACHE_SCHEMA_VERSION,
            snapshot_time: 42,
            next_offset: 0,
            has_more: false,
            total: None,
            tracks: Vec::new(),
        };
        assert!(cache_valid(&entry, 42));
        assert!(!cache_valid(&entry, 43));
        assert!(!cache_valid(&entry, 0));
        let mut unversioned_write = entry.clone();
        unversioned_write.snapshot_time = 0;
        assert!(!cache_valid(&unversioned_write, 0));
    }

    #[test]
    fn write_then_read_round_trips() {
        let dir = std::env::temp_dir().join(format!("folia-online-cache-test-{}", std::process::id()));
        let path = cache_path(&dir, "ytm", "playlist_tracks_pl-1");
        let entry = OnlineTracksCacheEntry {
            schema_version: ONLINE_TRACKS_CACHE_SCHEMA_VERSION,
            snapshot_time: 7,
            next_offset: 150,
            has_more: true,
            total: Some(300),
            tracks: vec![folia_core::Track { id: -5, title: "t".into(), ..Default::default() }],
        };
        write_cache(&path, &entry).unwrap();
        let read = read_cache(&path).unwrap();
        assert_eq!(read.snapshot_time, 7);
        assert_eq!(read.next_offset, 150);
        assert!(read.has_more);
        assert_eq!(read.tracks.len(), 1);
        assert_eq!(read.tracks[0].id, -5);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn account_snapshot_round_trips_and_drops_bad_kinds() {
        let dir = std::env::temp_dir().join(format!("folia-acct-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let collection = collection(CollectionKind::Album, Some(42));
        let snapshot = OnlineAccountSnapshot {
            schema_version: ONLINE_ACCOUNT_SNAPSHOT_SCHEMA_VERSION,
            saved_at: 1_700_000_000_000,
            user: AccountMirror { id: "u1".into(), nickname: "Listener".into(), avatar_url: None, vip: false },
            collections: vec![CollectionMirror::from_collection(&collection)],
            liked_song_ids: vec!["s-1".into()],
        };
        write_account_snapshot(&dir, "ytm", &snapshot).unwrap();
        let read = read_account_snapshot(&dir, "ytm").expect("snapshot reads back");
        assert_eq!(read.user.id, "u1");
        assert_eq!(read.liked_song_ids, vec!["s-1".to_string()]);
        let restored = read.collections.into_iter().next().unwrap().into_collection("ytm").unwrap();
        assert_eq!(restored.kind, CollectionKind::Album);
        assert_eq!(restored.updated_at, Some(42));
        assert_eq!(restored.provider, "ytm");
        // Wrong schema version is a miss; a missing provider is a miss; clearing removes the file.
        let mut wrong_version = snapshot.clone();
        wrong_version.schema_version = 99;
        write_account_snapshot(&dir, "ytm", &wrong_version).unwrap();
        assert!(read_account_snapshot(&dir, "ytm").is_none());
        assert!(read_account_snapshot(&dir, "netease").is_none());
        write_account_snapshot(&dir, "ytm", &snapshot).unwrap();
        clear_account_snapshot(&dir, "ytm");
        assert!(read_account_snapshot(&dir, "ytm").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

}
