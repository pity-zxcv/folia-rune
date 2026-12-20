//! Pure artist-page rules ported verbatim from Electron
//! `src/library/core/artist/artistSurface.ts` and the artist-model surface
//! helpers in `artistModel.ts`.
//!
//! Dynamic song/album/descriptor fields stay as JSON because upstream keeps
//! provider-specific album fields verbatim and playback identity is itself a
//! dynamic-song rule (`folia_core::playback_guards`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use folia_core::collection_nav::{CollectionIdentity, collection_key};
use folia_core::{get_playback_song_key, js_string};

/// `artistModel.ts`: `ARTIST_TOP_SONG_LIMIT`.
pub const ARTIST_TOP_SONG_LIMIT: usize = 10;
/// `artistModel.ts`: `ARTIST_ALBUM_PAGE_SIZE`.
pub const ARTIST_ALBUM_PAGE_SIZE: usize = 50;
/// `artistModel.ts`: `ARTIST_ALBUM_PAGE_GAP_MS`.
pub const ARTIST_ALBUM_PAGE_GAP_MS: u64 = 60;
/// `artistModel.ts`: `ARTIST_ALBUM_OFFSET_CAP`.
pub const ARTIST_ALBUM_OFFSET_CAP: usize = 10000;
/// `artistModel.ts`: `NAVIDROME_TOP_SONG_ALBUM_COUNT`.
pub const NAVIDROME_TOP_SONG_ALBUM_COUNT: usize = 5;
/// `artistModel.ts`: `UNKNOWN_LOCAL_ALBUM_KEY`.
pub const UNKNOWN_LOCAL_ALBUM_KEY: &str = "__unknown-album__";
/// `artistModel.ts`: `ARTIST_SONGS_COLLECTION_TYPE`.
pub const ARTIST_SONGS_COLLECTION_TYPE: &str = "artist_songs";

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    object(value)?.get(key)
}

fn string_field<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a str> {
    value.and_then(|value| get(value, key)).and_then(Value::as_str)
}

/// `artistModel.ts`: `toHttpsCoverUrl`.
pub fn artist_to_https_cover_url(url: Option<&str>) -> String {
    let Some(url) = url else {
        return String::new();
    };
    if url.is_empty() {
        return String::new();
    }
    if url.starts_with("http:")
        && !url.contains("/rest/")
        && !url.contains("localhost")
        && !url.contains("127.0.0.1")
        && !url.contains("192.168.")
        && !url.contains("10.")
        && !url.contains("172.")
    {
        return url.replacen("http:", "https:", 1);
    }
    url.to_owned()
}

/// `artistModel.ts`: `artistAlbumCoverUrl`.
pub fn artist_album_cover_url(album: &Value) -> Option<String> {
    let cover = get(album, "coverUrl").and_then(Value::as_str)?;
    if cover.is_empty() {
        return None;
    }
    Some(artist_to_https_cover_url(Some(cover)))
}

/// `artistModel.ts`: `filterArtistAlbums` — album names only, trimmed,
/// case-insensitive substring; top songs are deliberately outside this rule.
pub fn filter_artist_albums(albums: &[Value], query: &str) -> Vec<Value> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return albums.to_vec();
    }
    albums
        .iter()
        .filter(|album| {
            get(album, "name")
                .map(js_string_some)
                .unwrap_or_default()
                .to_lowercase()
                .contains(&needle)
        })
        .cloned()
        .collect()
}

fn js_string_some(value: &Value) -> String {
    js_string(Some(value))
}

/// `artistModel.ts`: `artistAlbumLink`; provider-specific unknown album
/// fields pass through unchanged.
pub fn artist_album_link(album: &Value, artist: &Value) -> Value {
    let mut out = object(album).cloned().unwrap_or_default();
    if let Some(id) = get(album, "id") {
        out.insert("id".to_owned(), id.clone());
    }
    if let Some(name) = get(album, "name") {
        out.insert("name".to_owned(), name.clone());
    }
    if let Some(cover) = artist_album_cover_url(album) {
        out.insert("coverUrl".to_owned(), Value::String(cover));
    } else {
        out.remove("coverUrl");
    }
    out.insert("type".to_owned(), json!("album"));
    if let Some(source) = string_field(Some(artist), "source") {
        out.insert("source".to_owned(), json!(source));
    }
    let provider = get(album, "providerId").filter(|value| truthy(Some(value))).or_else(|| get(artist, "providerId"));
    if let Some(provider) = provider.filter(|value| truthy(Some(value))) {
        out.insert("providerId".to_owned(), provider.clone());
    } else {
        out.remove("providerId");
    }
    Value::Object(out)
}

fn collection_identity(collection: &Value) -> CollectionIdentity {
    CollectionIdentity {
        source: string_field(Some(collection), "source").unwrap_or_default().to_owned(),
        provider_id: get(collection, "providerId").and_then(Value::as_str).map(str::to_owned),
        kind: string_field(Some(collection), "type").unwrap_or_default().to_owned(),
        id: js_string(get(collection, "id")),
        name: string_field(Some(collection), "name").unwrap_or_default().to_owned(),
    }
}

/// `artistSurface.ts`: `artistSessionKey` — the resource key wins; absent a
/// resource the descriptor's `collectionKey` is the fallback.
pub fn artist_session_key(collection: &Value, resource_key: Option<&str>) -> String {
    resource_key.filter(|key| !key.is_empty()).map(str::to_owned).unwrap_or_else(|| collection_key(&collection_identity(collection)))
}

/// `artistSurface.ts`: `artistSongEntryKey`.
pub fn artist_song_entry_key(song: &Value) -> String {
    format!("song:{}", get_playback_song_key(song))
}

/// `artistSurface.ts`: `artistAlbumEntryKey`.
pub fn artist_album_entry_key(album: &Value) -> String {
    format!("album:{}", js_string(get(album, "id")))
}

/// `artistSurface.ts`: `artistEntryPane`.
pub fn artist_entry_pane(entry_key: Option<&str>) -> Option<&'static str> {
    let entry_key = entry_key?;
    if entry_key.starts_with("song:") {
        Some("songs")
    } else if entry_key.starts_with("album:") {
        Some("albums")
    } else {
        None
    }
}

/// `artistModel.ts`: `artistSongsCollection` (#918). Only online artists get
/// this layer; local and Navidrome songs live in albums.
pub fn artist_songs_collection(collection: &Value, detail: Option<&Value>, name: &str) -> Option<Value> {
    if string_field(Some(collection), "source") != Some("online") {
        return None;
    }
    let detail_cover = detail.and_then(|detail| get(detail, "coverUrl"));
    let cover = [detail_cover, get(collection, "coverUrl")]
        .into_iter()
        .flatten()
        .find(|value| truthy(Some(value)))
        .cloned();
    let track_count = detail
        .and_then(|detail| get(detail, "trackCount"))
        .filter(|value| truthy(Some(value)))
        .cloned();
    let artist_name = detail
        .and_then(|detail| string_field(Some(detail), "name"))
        .filter(|name| !name.is_empty())
        .or_else(|| string_field(Some(collection), "name"))
        .unwrap_or_default();

    let mut out = Map::new();
    out.insert("source".to_owned(), json!("online"));
    if let Some(provider) = get(collection, "providerId") {
        out.insert("providerId".to_owned(), provider.clone());
    }
    if let Some(id) = get(collection, "id") {
        out.insert("id".to_owned(), id.clone());
    }
    out.insert("type".to_owned(), json!(ARTIST_SONGS_COLLECTION_TYPE));
    out.insert("name".to_owned(), json!(name));
    out.insert("isOwned".to_owned(), json!(false));
    out.insert(
        "artists".to_owned(),
        json!([{ "id": get(collection, "id").cloned().unwrap_or(Value::Null), "name": artist_name }]),
    );
    if let Some(cover) = cover {
        out.insert("coverUrl".to_owned(), cover);
    }
    if let Some(track_count) = track_count {
        out.insert("trackCount".to_owned(), track_count);
    }
    Some(Value::Object(out))
}

/// `suite.contract.ts`: `LibraryArtistActionId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArtistActionId {
    Play,
    Enqueue,
    PlayScope,
    ShuffleScope,
    EnqueueScope,
    Filter,
    Reload,
    ResumeSync,
    EditEntity,
    OpenAlbum,
    OpenArtist,
    OpenAllSongs,
}

impl ArtistActionId {
    pub const ALL: [Self; 12] = [
        Self::Play,
        Self::Enqueue,
        Self::PlayScope,
        Self::ShuffleScope,
        Self::EnqueueScope,
        Self::Filter,
        Self::Reload,
        Self::ResumeSync,
        Self::EditEntity,
        Self::OpenAlbum,
        Self::OpenArtist,
        Self::OpenAllSongs,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::Enqueue => "enqueue",
            Self::PlayScope => "play-scope",
            Self::ShuffleScope => "shuffle-scope",
            Self::EnqueueScope => "enqueue-scope",
            Self::Filter => "filter",
            Self::Reload => "reload",
            Self::ResumeSync => "resume-sync",
            Self::EditEntity => "edit-entity",
            Self::OpenAlbum => "open-album",
            Self::OpenArtist => "open-artist",
            Self::OpenAllSongs => "open-all-songs",
        }
    }
}

/// `capability.contract.ts`: `LibraryCapabilityReason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CapabilityReason {
    Unsupported,
    Loading,
    Empty,
}

/// `capability.contract.ts`: `LibraryCapability`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistCapability {
    pub supported: bool,
    pub enabled: bool,
    pub pending: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<CapabilityReason>,
}

fn capability(supported: bool, enabled: bool, reason: Option<CapabilityReason>) -> ArtistCapability {
    let is_enabled = supported && enabled;
    ArtistCapability {
        supported,
        enabled: is_enabled,
        pending: false,
        reason: if is_enabled {
            None
        } else if supported {
            reason
        } else {
            Some(CapabilityReason::Unsupported)
        },
    }
}

/// `artist.contract.ts`: `LibraryArtistCapabilities`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ArtistCapabilities {
    pub play: ArtistCapability,
    pub enqueue: ArtistCapability,
    #[serde(rename = "play-scope")]
    pub play_scope: ArtistCapability,
    #[serde(rename = "shuffle-scope")]
    pub shuffle_scope: ArtistCapability,
    #[serde(rename = "enqueue-scope")]
    pub enqueue_scope: ArtistCapability,
    pub filter: ArtistCapability,
    pub reload: ArtistCapability,
    #[serde(rename = "resume-sync")]
    pub resume_sync: ArtistCapability,
    #[serde(rename = "edit-entity")]
    pub edit_entity: ArtistCapability,
    #[serde(rename = "open-album")]
    pub open_album: ArtistCapability,
    #[serde(rename = "open-artist")]
    pub open_artist: ArtistCapability,
    #[serde(rename = "open-all-songs")]
    pub open_all_songs: ArtistCapability,
}

impl ArtistCapabilities {
    pub fn get(&self, action: ArtistActionId) -> ArtistCapability {
        match action {
            ArtistActionId::Play => self.play,
            ArtistActionId::Enqueue => self.enqueue,
            ArtistActionId::PlayScope => self.play_scope,
            ArtistActionId::ShuffleScope => self.shuffle_scope,
            ArtistActionId::EnqueueScope => self.enqueue_scope,
            ArtistActionId::Filter => self.filter,
            ArtistActionId::Reload => self.reload,
            ArtistActionId::ResumeSync => self.resume_sync,
            ArtistActionId::EditEntity => self.edit_entity,
            ArtistActionId::OpenAlbum => self.open_album,
            ArtistActionId::OpenArtist => self.open_artist,
            ArtistActionId::OpenAllSongs => self.open_all_songs,
        }
    }
}

fn status<'a>(snapshot: Option<&'a Value>) -> &'a str {
    snapshot.and_then(|snapshot| string_field(Some(snapshot), "status")).unwrap_or("idle")
}

fn array_len(value: Option<&Value>) -> usize {
    value.and_then(Value::as_array).map_or(0, Vec::len)
}

/// `artistSurface.ts`: `resolveArtistCapabilities` verbatim.
pub fn resolve_artist_capabilities(
    collection: &Value,
    snapshot: Option<&Value>,
    playable_top_song_count: usize,
    queueable_top_song_count: usize,
) -> ArtistCapabilities {
    let status = status(snapshot);
    let is_loading = matches!(status, "idle" | "loading");
    let empty_reason = Some(if is_loading { CapabilityReason::Loading } else { CapabilityReason::Empty });
    let album_sync = snapshot.and_then(|snapshot| get(snapshot, "albumSync"));
    let albums_failed = string_field(album_sync, "state") == Some("interrupted")
        && string_field(album_sync, "reason") == Some("failed");
    let has_playable = playable_top_song_count > 0;
    let source = string_field(Some(collection), "source").unwrap_or_default();
    let detail_present = snapshot.and_then(|snapshot| get(snapshot, "detail")).is_some_and(|value| truthy(Some(value)));
    let album_count = snapshot.and_then(|snapshot| get(snapshot, "albums")).map_or(0, |albums| array_len(Some(albums)));
    let top_song_count = snapshot.and_then(|snapshot| get(snapshot, "topSongs")).map_or(0, |songs| array_len(Some(songs)));
    let has_more_songs = snapshot.and_then(|snapshot| get(snapshot, "hasMoreSongs")).is_some_and(|value| truthy(Some(value)));

    ArtistCapabilities {
        play: capability(true, has_playable, empty_reason),
        enqueue: capability(true, has_playable, empty_reason),
        play_scope: capability(true, has_playable, empty_reason),
        shuffle_scope: capability(true, has_playable, empty_reason),
        enqueue_scope: capability(true, queueable_top_song_count > 0, empty_reason),
        filter: capability(true, true, None),
        reload: capability(source != "local" || status == "error", !is_loading, Some(CapabilityReason::Loading)),
        resume_sync: capability(albums_failed, albums_failed, None),
        edit_entity: capability(source == "local" && truthy(get(collection, "entityId")), true, None),
        open_album: capability(true, album_count > 0, empty_reason),
        open_artist: capability(true, top_song_count > 0, empty_reason),
        open_all_songs: capability(
            source == "online",
            status == "ready" && detail_present && has_more_songs,
            empty_reason,
        ),
    }
}

/// `artist.contract.ts`: `LibraryArtistSurfaceActionId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArtistSurfaceActionId {
    PlayTopSongs,
    ShuffleTopSongs,
    EnqueueTopSongs,
    Reload,
    RetryAlbums,
    EditEntity,
    OpenAllSongs,
}

impl ArtistSurfaceActionId {
    pub const ORDER: [Self; 7] = [
        Self::PlayTopSongs,
        Self::ShuffleTopSongs,
        Self::EnqueueTopSongs,
        Self::Reload,
        Self::RetryAlbums,
        Self::EditEntity,
        Self::OpenAllSongs,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PlayTopSongs => "play-top-songs",
            Self::ShuffleTopSongs => "shuffle-top-songs",
            Self::EnqueueTopSongs => "enqueue-top-songs",
            Self::Reload => "reload",
            Self::RetryAlbums => "retry-albums",
            Self::EditEntity => "edit-entity",
            Self::OpenAllSongs => "open-all-songs",
        }
    }

    /// `ARTIST_SURFACE_ACTION_SOURCES` for this palette action.
    pub fn source_action(self) -> ArtistActionId {
        match self {
            Self::PlayTopSongs => ArtistActionId::PlayScope,
            Self::ShuffleTopSongs => ArtistActionId::ShuffleScope,
            Self::EnqueueTopSongs => ArtistActionId::EnqueueScope,
            Self::Reload => ArtistActionId::Reload,
            Self::RetryAlbums => ArtistActionId::ResumeSync,
            Self::EditEntity => ArtistActionId::EditEntity,
            Self::OpenAllSongs => ArtistActionId::OpenAllSongs,
        }
    }
}

/// `artistSurface.ts`: `resolveArtistSurfaceActions`; no declaration means no
/// filtering, exactly as upstream's optional argument.
pub fn resolve_artist_surface_actions(
    capabilities: &ArtistCapabilities,
    declared_actions: Option<&[ArtistActionId]>,
) -> Vec<ArtistSurfaceActionId> {
    ArtistSurfaceActionId::ORDER
        .into_iter()
        .filter(|action| {
            let source = action.source_action();
            capabilities.get(source).enabled
                && declared_actions.is_none_or(|declared| declared.contains(&source))
        })
        .collect()
}

/// `artistSurface.ts`: `resolveOfferedArtistActions` — declared ∩ supported,
/// ignoring enabled.
pub fn resolve_offered_artist_actions(
    declared_actions: &[ArtistActionId],
    capabilities: &ArtistCapabilities,
) -> Vec<ArtistActionId> {
    ArtistActionId::ALL
        .into_iter()
        .filter(|action| capabilities.get(*action).supported && declared_actions.contains(action))
        .collect()
}
