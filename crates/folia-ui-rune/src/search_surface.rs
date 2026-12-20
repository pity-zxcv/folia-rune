//! Search surface pure logic, ported from Electron `components/app/search/`:
//! `searchSources.ts` (which sources the page lists), `searchTrackActions.ts`
//! (routing a result action to its playback source), `searchCollectionAdapters.ts`
//! (result → collection descriptor assembly) and the pure helpers of
//! `localSearchCollections.ts` (per-song artist resolution, album artist union,
//! the memoized reader). Store/omni wiring stays with the host.
//!
//! Note on `resolveSearchSources`: upstream judges the other platforms through
//! `resolveParticipants` (crossSource.ts). At this call site the inputs are
//! fixed — `enabled` is always true (only summarized providers are passed),
//! `matchingOnly` is never set, the feature is 'search' so no fallback exists —
//! and the general judge collapses exactly to: skipped when not configured,
//! skipped when the access is 'account' and nobody is signed in. The skip
//! *reasons* are discarded by the caller either way, so this port implements
//! the collapsed rule verbatim; see folia-omni `cross_source.rs` for the
//! general rule (not duplicated here).

/// A provider as the source list reads it.
#[derive(Debug, Clone)]
pub struct SearchProvider {
    pub provider_id: String,
    /// `availability.configured`.
    pub configured: bool,
    /// `status === 'authenticated'`.
    pub signed_in: bool,
    /// `requiresAccount === false` means anonymous use is fine — overruled by a
    /// Folium 2 declaration's `search@1` access when present.
    pub requires_account: bool,
    /// The declaration's `search@1` access ('anonymous'/'account') when the
    /// platform is a Folium 2 source that declares search.
    pub declared_access: Option<String>,
    /// omni.getProviderSearchKinds(providerId).length > 0 — a platform without
    /// search is not listed at all, not even as the current one (S4/S5 fix).
    pub can_search: bool,
}

impl SearchProvider {
    fn access(&self) -> &str {
        self.declared_access.as_deref().unwrap_or(if self.requires_account { "account" } else { "anonymous" })
    }

    /// The collapsed participation judgement (see the module note).
    fn participates(&self) -> bool {
        self.configured && (self.access() == "anonymous" || self.signed_in)
    }
}

/// `resolveSearchSources` verbatim: 当前平台在最前，其余在线平台按注册顺序，
/// 然后本地、Navidrome。Returns source ids in order ('local'/'navidrome' literal).
pub fn resolve_search_sources(
    providers: &[SearchProvider],
    active_provider_id: &str,
    has_local_songs: bool,
    navidrome_ready: bool,
) -> Vec<String> {
    let searchable: Vec<&SearchProvider> = providers.iter().filter(|provider| provider.can_search).collect();
    let mut sources: Vec<String> = Vec::new();
    // Not with no platform at all, nor where the active one has no search.
    if searchable.iter().any(|provider| provider.provider_id == active_provider_id) {
        sources.push(active_provider_id.to_owned());
    }
    for provider in searchable.iter().filter(|provider| provider.provider_id != active_provider_id) {
        if provider.participates() {
            sources.push(provider.provider_id.clone());
        }
    }
    if has_local_songs {
        sources.push("local".to_owned());
    }
    if navidrome_ready {
        sources.push("navidrome".to_owned());
    }
    sources
}

// --- searchTrackActions.ts ---

/// `dispatchSearchTrackAction` 的分流决定。unavailable 由宿主按 omni 的规则
/// 先算好传进来（that rule is registry-dependent, folia-omni song_availability）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTrackDispatch {
    /// 本地歌：交出曲库里那首（按 localRef.songId 找到才算）。
    Local,
    /// Navidrome：有播放载体才 dispatch，否则什么都不做。
    Navidrome,
    NavidromeNoCarrier,
    /// 其余按在线歌处理（含 isLocal 但曲库里找不到那首的 fall-through）。
    Online,
    /// 不可用：什么都不做，false。
    Unavailable,
}

pub fn dispatch_search_track_decision(
    unavailable: bool,
    is_local: bool,
    local_song_present: bool,
    is_navidrome: bool,
    navidrome_carrier_present: bool,
) -> SearchTrackDispatch {
    if unavailable {
        return SearchTrackDispatch::Unavailable;
    }
    if is_local && local_song_present {
        return SearchTrackDispatch::Local;
    }
    if is_navidrome {
        return if navidrome_carrier_present { SearchTrackDispatch::Navidrome } else { SearchTrackDispatch::NavidromeNoCarrier };
    }
    SearchTrackDispatch::Online
}

// --- searchCollectionAdapters.ts ---

/// A result → collection descriptor. `id` keeps the upstream loose typing as
/// a string (media ids are numbers on some platforms — stringify at the boundary).
#[derive(Debug, Clone, PartialEq)]
pub struct SearchCollectionDescriptor {
    pub source: String,
    pub provider_id: Option<String>,
    pub id: String,
    pub entity_id: Option<String>,
    pub name: String,
    pub kind: String,
    pub cover_url: Option<String>,
    pub song_ids: Vec<String>,
}

/// `createSearchArtistCollection`/`createSearchAlbumCollection` 的描述装配 —
/// 同一份逻辑两个 kind。`resolved_ref` 是在线分支宿主经 resolveSongCatalogRef
/// 解出来的 (providerId, id)；本地/navidrome 分支不需要它。
#[allow(clippy::too_many_arguments)]
pub fn search_item_collection(
    track_is_local: bool,
    track_is_navidrome: bool,
    track_source_is_online: bool,
    local_song_id: Option<&str>,
    entity_id: Option<&str>,
    navidrome_item_id: Option<&str>,
    resolved_ref: Option<(&str, &str)>,
    item_name: &str,
    kind: &str,
    cover_url: Option<String>,
) -> Option<SearchCollectionDescriptor> {
    if track_is_local {
        let song_id = local_song_id?;
        let entity = entity_id?;
        return Some(SearchCollectionDescriptor {
            source: "local".to_owned(),
            provider_id: None,
            id: entity.to_owned(),
            entity_id: Some(entity.to_owned()),
            name: item_name.to_owned(),
            kind: kind.to_owned(),
            cover_url,
            song_ids: vec![song_id.to_owned()],
        });
    }
    if track_is_navidrome {
        let id = navidrome_item_id?;
        return Some(SearchCollectionDescriptor {
            source: "navidrome".to_owned(),
            provider_id: None,
            id: id.to_owned(),
            entity_id: None,
            name: item_name.to_owned(),
            kind: kind.to_owned(),
            cover_url,
            song_ids: Vec::new(),
        });
    }
    if !track_source_is_online {
        return None;
    }
    let (provider_id, id) = resolved_ref?;
    Some(SearchCollectionDescriptor {
        source: "online".to_owned(),
        provider_id: Some(provider_id.to_owned()),
        id: id.to_owned(),
        entity_id: None,
        name: item_name.to_owned(),
        kind: kind.to_owned(),
        cover_url,
        song_ids: Vec::new(),
    })
}

// --- localSearchCollections.ts pure helpers ---

use std::collections::HashMap;

/// One resolved artist for the search list subtitles.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchArtist {
    pub id: String,
    pub entity_id: String,
    pub name: String,
}

/// `buildSongArtists` verbatim: 每首歌的歌手（跟随合并后的歌手实体），一次建好
/// 给所有专辑用。Assignments/entities are folia-core's index shape (serde Values);
/// the port takes the folia-core `LocalLibraryIndex` products pre-extracted:
/// per song id, the artist entity ids of its assignment.
pub fn build_song_artists(
    assignments: &[(String, Vec<String>)],
    entities_by_id: &HashMap<String, serde_json::Value>,
) -> HashMap<String, Vec<SearchArtist>> {
    let mut song_artists = HashMap::new();
    for (song_id, artist_entity_ids) in assignments {
        let mut artists = Vec::new();
        for artist_entity_id in artist_entity_ids {
            let Some(active_id) = folia_core::follow_entity_redirect(artist_entity_id, entities_by_id) else { continue };
            let Some(entity) = entities_by_id.get(&active_id) else { continue };
            if entity.get("kind").and_then(serde_json::Value::as_str) != Some("artist") {
                continue;
            }
            let id = entity.get("id").and_then(serde_json::Value::as_str).unwrap_or(&active_id).to_owned();
            let name = entity
                .get("displayName")
                .or_else(|| entity.get("display_name"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            artists.push(SearchArtist { entity_id: id.clone(), id, name });
        }
        if !artists.is_empty() {
            song_artists.insert(song_id.clone(), artists);
        }
    }
    song_artists
}

/// `albumArtistsOf` verbatim: the union of the album's songs' artists, first
/// appearance order, deduped by artist id.
pub fn album_artists_of(song_ids: &[String], song_artists: &HashMap<String, Vec<SearchArtist>>) -> Vec<SearchArtist> {
    let mut seen = std::collections::HashSet::new();
    let mut artists = Vec::new();
    for song_id in song_ids {
        if let Some(list) = song_artists.get(song_id) {
            for artist in list {
                if seen.insert(artist.id.clone()) {
                    artists.push(artist.clone());
                }
            }
        }
    }
    artists
}

/// The memo structure of `createLocalSearchCollectionsReader`: 分组到第一次搜
/// 本地专辑或歌单时才算，同一份曲库数据只算一次；自定义封面可能在两次搜索之间
/// 换过：快照换了才重新套一遍。The group construction itself is host-assembled
/// (it needs the t() labels and full catalog); this machine models exactly the
/// caching semantics upstream implements.
pub struct LocalSearchReaderMemo<K: PartialEq + Clone> {
    groups_built: bool,
    playlist_groups_built: bool,
    song_artists_built: bool,
    albums_snapshot: Option<K>,
}

impl<K: PartialEq + Clone> Default for LocalSearchReaderMemo<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: PartialEq + Clone> LocalSearchReaderMemo<K> {
    pub fn new() -> Self {
        Self { groups_built: false, playlist_groups_built: false, song_artists_built: false, albums_snapshot: None }
    }

    /// 分组只算一次：true = 这次该算（第一次问）。
    pub fn take_groups_build(&mut self) -> bool {
        let first = !self.groups_built;
        self.groups_built = true;
        first
    }

    pub fn take_playlist_groups_build(&mut self) -> bool {
        let first = !self.playlist_groups_built;
        self.playlist_groups_built = true;
        first
    }

    /// 专辑歌手表在 catalog ready 后、第一次重整专辑列表时算一次。
    pub fn take_song_artists_build(&mut self) -> bool {
        let first = !self.song_artists_built;
        self.song_artists_built = true;
        first
    }

    /// 封面快照换了才重新套一遍自定义封面：true = 这次该重整专辑列表。
    pub fn albums_stale(&mut self, snapshot: &K) -> bool {
        if self.albums_snapshot.as_ref() != Some(snapshot) {
            self.albums_snapshot = Some(snapshot.clone());
            true
        } else {
            false
        }
    }
}
