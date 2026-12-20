// Spotify's catalogue and the account's library through pathfinder and spclient, as the original's adapter reads them.

use folia_core::Track;
use folia_lyrics::Format;
use serde_json::{Value, json};

use super::api::{Client, SPCLIENT_URL, User};
use super::{album_of, playlist_of, song_of, spotify_id};
use crate::ProviderLyrics;
use crate::{
    Account, Collection, CollectionDetail, CollectionKind, ExploreEntry, ExploreSection, OmniError, Page, RadioFeed,
    Shelf,
};

pub const LIKED_ID: &str = "liked";
/// `MAX_ROWS` of a playlist or album page.
const MAX_ROWS: u64 = 100;
const MAX_PAGES: u64 = 100;
const SEARCH_ROWS: u32 = 50;
/// `MADE_FOR_ACCOUNT`: the browse page of the lists made for the account.
const MADE_FOR_ACCOUNT: &str = "spotify:page:0JQ5DAt0tbjZptfcdMSKl3";
/// `DAILY_MIX_ID`.
const DAILY_MIX_PREFIX: &str = "37i9dQZF1E3";
const HOME_ROWS: u64 = 10;
/// Home sections that are the account's own listening record (`LISTENING_RECORD_SECTIONS`).
const LISTENING_RECORD: [&str; 2] = ["HomeRecentlyPlayedSectionData", "HomeShortsSectionData"];

/// Walks kept for one search term. Spotify repeats rows across offsets, so a page is only the new ones.
pub struct SearchWalks {
    inner: std::sync::Mutex<std::collections::VecDeque<(String, std::sync::Arc<WalkState>)>>,
}

struct WalkState {
    generation: std::sync::atomic::AtomicU64,
    walk: tokio::sync::Mutex<Walk>,
}

#[derive(Default)]
struct Walk {
    songs: Vec<Track>,
    seen: std::collections::HashSet<String>,
    asked: u32,
    done: bool,
}

impl WalkState {
    fn new() -> Self {
        Self { generation: std::sync::atomic::AtomicU64::new(0), walk: tokio::sync::Mutex::new(Walk::default()) }
    }

    fn generation(&self) -> u64 {
        self.generation.load(std::sync::atomic::Ordering::Acquire)
    }

    fn restart(&self) -> u64 {
        self.generation.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1
    }
}

impl Walk {
    fn absorb(&mut self, rows: Vec<Track>, raw: u32, generation: u64, current: u64, requested: u32) -> bool {
        if current != generation || self.asked != requested {
            return false;
        }
        let mut fresh = 0_u32;
        for song in rows {
            let id = song.online.as_ref().map(|online| online.id.clone()).unwrap_or_default();
            if id.is_empty() || self.seen.insert(id) {
                fresh = fresh.saturating_add(1);
                self.songs.push(song);
            }
        }
        self.asked = self.asked.saturating_add(raw);
        self.done = crate::spotify_search_done(fresh, self.asked);
        true
    }

    fn page(&self, offset: u32, limit: u32) -> Page<Track> {
        let start = offset as usize;
        let end = (start + limit as usize).min(self.songs.len());
        let items = if start < self.songs.len() { self.songs[start..end].to_vec() } else { Vec::new() };
        let (has_more, next_offset) =
            crate::spotify_search_page(self.done, offset, self.songs.len() as u32, items.len() as u32);
        Page { items, total: None, has_more, next_offset }
    }
}

impl SearchWalks {
    pub fn new() -> Self {
        Self { inner: std::sync::Mutex::new(std::collections::VecDeque::new()) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, std::collections::VecDeque<(String, std::sync::Arc<WalkState>)>> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn walk(&self, key: &str) -> std::sync::Arc<WalkState> {
        let mut walks = self.lock();
        if let Some(index) = walks.iter().position(|(name, _)| name == key)
            && let Some((_, state)) = walks.remove(index)
        {
            walks.push_back((key.to_owned(), state.clone()));
            return state;
        }
        let state = std::sync::Arc::new(WalkState::new());
        walks.push_back((key.to_owned(), state.clone()));
        while walks.len() > 8 {
            walks.pop_front();
        }
        state
    }
}

/// `searchTracks`. One page is the new rows a walk from the start has not already kept.
#[cfg(test)]
pub async fn search(
    client: &Client,
    walks: &SearchWalks,
    query: &str,
    limit: u32,
    offset: u32,
) -> Result<Page<Track>, OmniError> {
    search_shared(client, walks, None, query, limit, offset).await
}

/// Production song search shares each combined `track,artist` Web API page with artist search.
pub async fn search_shared(
    client: &Client,
    walks: &SearchWalks,
    combined: Option<&super::catalog::SharedSearches>,
    query: &str,
    limit: u32,
    offset: u32,
) -> Result<Page<Track>, OmniError> {
    let text = query.trim();
    if text.is_empty() {
        return Ok(Page::empty(offset));
    }
    let limit = limit.max(1);
    let state = walks.walk(text);
    let generation = if offset == 0 { state.restart() } else { state.generation() };
    let mut walk = state.walk.lock().await;
    if state.generation() != generation {
        return Ok(Page::empty(offset));
    }
    if offset == 0 {
        *walk = Walk::default();
    }
    for _ in 0..8 {
        if walk.done || walk.songs.len() > offset as usize {
            break;
        }
        let requested = walk.asked;
        let variables = json!({
            "searchTerm": text, "offset": requested, "limit": limit.min(SEARCH_ROWS), "includePreReleases": false,
            "numberOfTopResults": 20, "includeAudiobooks": true, "includeAuthors": false,
        });
        let (raw, rows) = match if let Some(searches) = combined {
            super::catalog::combined_page(client, searches, text, limit.min(SEARCH_ROWS), requested).await.map(
                |answer| {
                    let items = answer.pointer("/tracks/items").and_then(Value::as_array).cloned().unwrap_or_default();
                    (items.len() as u32, items.iter().filter_map(super::catalog::web_song).collect::<Vec<_>>())
                },
            )
        } else {
            client.query("searchTracks", variables, None).await.map(|data| {
                let tracks = data.pointer("/searchV2/tracksV2").cloned().unwrap_or(Value::Null);
                let items = tracks.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
                let rows =
                    items.iter().filter_map(|row| row.pointer("/item/data")).filter_map(song_of).collect::<Vec<_>>();
                (items.len() as u32, rows)
            })
        } {
            Ok(rows) => rows,
            Err(err) => {
                if state.generation() != generation {
                    return Ok(Page::empty(offset));
                }
                return Err(err);
            }
        };
        if !walk.absorb(rows, raw, generation, state.generation(), requested) {
            return Ok(Page::empty(offset));
        }
    }
    if state.generation() != generation {
        return Ok(Page::empty(offset));
    }
    Ok(walk.page(offset, limit))
}

pub async fn product_state(client: &Client, token: Option<&str>) -> Result<Value, OmniError> {
    client
        .call(&format!("{}/melody/v1/product_state?market=from_token", client.spclient_url()), None, token, &[])
        .await?
        .ok_or_else(|| OmniError::Response("Spotify did not answer the account plan".to_owned()))
}

pub fn product_state_is_premium(state: &Value) -> bool {
    let field = |key: &str| state.get(key).and_then(Value::as_str);
    match field("catalogue") {
        Some(catalogue) => catalogue == "premium",
        None => field("product") == Some("premium"),
    }
}

/// `readAccount`: `profileAttributes` for the name and picture, `product_state` for the plan.
pub async fn read_account(client: &Client, token: Option<&str>) -> Result<User, OmniError> {
    let profile = client.query("profileAttributes", json!({}), token).await?;
    let state = product_state(client, token).await?;
    let me = profile
        .pointer("/me/profile")
        .ok_or_else(|| OmniError::Response("Spotify did not name the account".to_owned()))?;
    let username = me
        .get("username")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| OmniError::Response("Spotify did not name the account".to_owned()))?;
    let avatar = me
        .pointer("/avatar/sources")
        .and_then(Value::as_array)
        .and_then(|sources| {
            sources.iter().max_by_key(|source| source.get("width").and_then(Value::as_u64).unwrap_or(0))
        })
        .and_then(|source| source.get("url").and_then(Value::as_str))
        .map(str::to_owned);
    let premium = Some(product_state_is_premium(&state));
    Ok(User {
        id: public_account_id(username),
        nickname: me
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .unwrap_or("Spotify")
            .to_owned(),
        avatar_url: avatar,
        premium,
    })
}

/// `publicAccountId`: the user name never leaves the provider.
fn public_account_id(username: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, format!("folia-spotify:{username}").as_bytes());
    digest.as_ref().iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// `login_status`: the kept account, read again from Spotify.
pub async fn account(client: &Client) -> Result<Option<Account>, OmniError> {
    let Some((session, generation)) = client.session_with_generation() else { return Ok(None) };
    let account_id = session.user.id.clone();
    let token = match client.access_token_in_generation(false, generation).await {
        Ok(token) => token,
        Err(OmniError::SignedOut) => return Ok(None),
        Err(err) => return Err(err),
    };
    let user = match read_account(client, Some(&token)).await {
        Ok(user) => user,
        Err(OmniError::SignedOut) => return Ok(None),
        Err(err) => {
            tracing::warn!(error = &err as &dyn std::error::Error, "spotify account could not be read again");
            session.user
        }
    };
    if !client.update_user_if_generation(generation, &account_id, user.clone()) {
        tracing::debug!("spotify account refresh discarded after the account changed");
    }
    Ok(Some(Account {
        id: user.id,
        nickname: user.nickname,
        avatar_url: user.avatar_url,
        vip: user.premium == Some(true),
    }))
}

/// `color-lyrics`: line-synced lyrics as LRC; Spotify's unsynced lyrics have no times to show them by.
/// Chorus detection reads the LRC built from the lines (`mainText`).
pub async fn lyrics(client: &Client, id: &str) -> Result<Option<ProviderLyrics>, OmniError> {
    let url = format!("{SPCLIENT_URL}/color-lyrics/v2/track/{id}?format=json&vocalRemoval=false&market=from_token");
    let Some(answer) = client.call(&url, None, None, &[("app-platform", "WebPlayer")]).await? else { return Ok(None) };
    let lyrics = answer.get("lyrics").unwrap_or(&Value::Null);
    if lyrics.get("syncType").and_then(Value::as_str) != Some("LINE_SYNCED") {
        return Ok(None);
    }
    let lrc: String = lyrics
        .get("lines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|line| {
            let ms = line.get("startTimeMs").and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok())).unwrap_or(0);
            let words = line.get("words").and_then(Value::as_str).unwrap_or_default();
            format!("[{:02}:{:02}.{:02}]{words}\n", ms / 60_000, ms / 1000 % 60, ms % 1000 / 10)
        })
        .collect();
    let parsed = folia_lyrics::parse(Format::Lrc, &lrc, "", "");
    Ok((!parsed.lines.is_empty()).then_some(ProviderLyrics { is_pure_music: false, lyrics: parsed, source: Some(lrc) }))
}

/// `mutations.likeSong`: the track goes in or out of the account's library.
pub async fn like_song(client: &Client, song: &str, liked: bool) -> Result<(), OmniError> {
    let uri = format!("spotify:track:{song}");
    let name = if liked { "addToLibrary" } else { "removeFromLibrary" };
    client.change(name, json!({ "libraryItemUris": [uri] })).await
}

/// `getLikedSongIds`: every page of the liked songs.
pub async fn liked_song_ids(client: &Client) -> Result<Vec<String>, OmniError> {
    let mut ids = Vec::new();
    for page in 0..MAX_PAGES {
        let data =
            client.query("fetchLibraryTracks", json!({ "offset": page * MAX_ROWS, "limit": MAX_ROWS }), None).await?;
        let tracks = data.pointer("/me/library/tracks").unwrap_or(&Value::Null);
        let items = tracks.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        ids.extend(
            items
                .iter()
                .filter_map(|row| row.pointer("/track/data"))
                .filter_map(song_of)
                .filter_map(|song| song.online.map(|online| online.id)),
        );
        let total = tracks.get("totalCount").and_then(Value::as_u64).unwrap_or(0);
        if items.is_empty() || (page + 1) * MAX_ROWS >= total {
            break;
        }
    }
    Ok(ids)
}

/// `playlist_edit` with `add` (`spotifyApiBridge.cjs`): songs the playlist already holds are skipped, 100 a change.
pub async fn add_to_playlist(client: &Client, playlist: &str, songs: &[String]) -> Result<(), OmniError> {
    let uri = format!("spotify:playlist:{playlist}");
    let held: std::collections::HashSet<String> = playlist_detail(client, playlist)
        .await?
        .tracks
        .into_iter()
        .filter_map(|track| track.online.map(|online| format!("spotify:track:{}", online.id)))
        .collect();
    let mut fresh: Vec<String> = Vec::new();
    for song in songs {
        let song = format!("spotify:track:{song}");
        if !held.contains(&song) && !fresh.contains(&song) {
            fresh.push(song);
        }
    }
    for chunk in fresh.chunks(100) {
        let variables = json!({
            "playlistItemUris": chunk,
            "playlistUri": uri,
            "newPosition": { "moveType": "BOTTOM_OF_PLAYLIST", "fromUid": null },
        });
        client.change("addToPlaylist", variables).await?;
    }
    Ok(())
}

/// `playlist_create`: spclient makes the playlist, then `addItemsToRootlist` puts it in the account's library.
pub async fn create_playlist(client: &Client, name: &str) -> Result<Collection, OmniError> {
    let name = name.trim();
    let body = json!({
        "ops": [{ "kind": "UPDATE_LIST_ATTRIBUTES", "updateListAttributes": { "newAttributes": { "values": { "name": name } } } }]
    });
    let made = client.call(&format!("{SPCLIENT_URL}/playlist/v2/playlist?format=json"), Some(body), None, &[]).await?;
    let uri = made
        .as_ref()
        .and_then(|made| made.get("uri"))
        .and_then(Value::as_str)
        .filter(|uri| uri.starts_with("spotify:playlist:"))
        .ok_or_else(|| OmniError::Response("Spotify did not name the new playlist".to_owned()))?
        .to_owned();
    client.change("addItemsToRootlist", json!({ "uris": [uri] })).await?;
    let id = uri.trim_start_matches("spotify:playlist:").to_owned();
    Ok(Collection {
        updated_at: None,
        tracks_updated_at: None,
        album_count: None,
        provider: super::ID.to_owned(),
        id,
        kind: CollectionKind::Playlist,
        name: name.to_owned(),
        cover_url: None,
        track_count: Some(0),
        creator: None,
        description: None,
        published: None,
        play_count: None,
        owned: true,
        rank_range: None,
    })
}

/// `getUserPlaylists`: the liked songs first, then `libraryV3`'s playlists page by page.
pub async fn user_playlists(client: &Client) -> Result<Vec<Collection>, OmniError> {
    let liked = client.query("fetchLibraryTracks", json!({ "offset": 0, "limit": 1 }), None).await?;
    let tracks = liked.pointer("/me/library/tracks").unwrap_or(&Value::Null);
    let latest = tracks.pointer("/items/0/track/data").and_then(song_of);
    let mut all = vec![Collection {
        updated_at: None,
        tracks_updated_at: None,
        album_count: None,
        provider: super::ID.to_owned(),
        id: LIKED_ID.to_owned(),
        kind: CollectionKind::Playlist,
        name: "Liked Songs".to_owned(),
        cover_url: latest.and_then(|song| song.cover_url),
        track_count: tracks.get("totalCount").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()),
        creator: None,
        description: None,
        published: None,
        play_count: None,
        owned: false,
        rank_range: None,
    }];
    all.extend(library_items(client, "Playlists").await?.iter().filter_map(playlist_of));
    Ok(all)
}

/// `libraryV3` of one kind, every page.
async fn library_items(client: &Client, kind: &str) -> Result<Vec<Value>, OmniError> {
    let mut rows = Vec::new();
    for page in 0..MAX_PAGES {
        let variables = json!({
            "filters": [kind], "order": null, "textFilter": "", "features": [], "limit": 50, "offset": page * 50,
            "flatten": true, "expandedFolders": [], "folderUri": null, "includeFoldersWhenFlattening": true,
        });
        let data = client.query("libraryV3", variables, None).await?;
        let library = data.pointer("/me/libraryV3").unwrap_or(&Value::Null);
        let items: Vec<Value> = library.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let count = items.len() as u64;
        rows.extend(items.iter().filter_map(|row| row.pointer("/item/data").cloned()));
        let total = library.get("totalCount").and_then(Value::as_u64).unwrap_or(0);
        if count == 0 || (page + 1) * 50 >= total {
            break;
        }
    }
    Ok(rows)
}

/// `getUserAlbums`.
pub async fn favorite_albums(client: &Client) -> Result<Vec<Collection>, OmniError> {
    Ok(library_items(client, "Albums").await?.iter().filter_map(album_of).collect())
}

pub async fn collection_detail(client: &Client, collection: &Collection) -> Result<CollectionDetail, OmniError> {
    match collection.kind {
        CollectionKind::Playlist if collection.id == LIKED_ID => {
            Ok(CollectionDetail { tracks: liked_songs(client).await?, ..Default::default() })
        }
        CollectionKind::Playlist => playlist_detail(client, &collection.id).await,
        CollectionKind::Album => album_detail(client, &collection.id).await,
        CollectionKind::DailySongs | CollectionKind::Cloud | CollectionKind::ListeningRank => Ok(CollectionDetail { tracks: daily_songs(client).await?, ..Default::default() }),
        CollectionKind::PersonalFm => Ok(CollectionDetail { tracks: personal_fm(client).await?, ..Default::default() }),
        CollectionKind::Artist => Err(OmniError::Unsupported("artists")),
    }
}

/// `fetchLibraryTracks`, every page.
async fn liked_songs(client: &Client) -> Result<Vec<Track>, OmniError> {
    let mut songs = Vec::new();
    for page in 0..MAX_PAGES {
        let data =
            client.query("fetchLibraryTracks", json!({ "offset": page * MAX_ROWS, "limit": MAX_ROWS }), None).await?;
        let tracks = data.pointer("/me/library/tracks").unwrap_or(&Value::Null);
        let items = tracks
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| OmniError::Response("Spotify liked songs are missing".to_owned()))?;
        songs.extend(items.iter().filter_map(|row| row.pointer("/track/data")).filter_map(song_of));
        let total = tracks.get("totalCount").and_then(Value::as_u64).unwrap_or(0);
        if items.is_empty() || (page + 1) * MAX_ROWS >= total {
            break;
        }
    }
    Ok(songs)
}

/// `fetchPlaylist`, page after page; whether the account follows it, and whether it is the account's own.
async fn playlist_detail(client: &Client, id: &str) -> Result<CollectionDetail, OmniError> {
    let uri = format!("spotify:playlist:{id}");
    let mut songs = Vec::new();
    let mut head = Value::Null;
    for page in 0..MAX_PAGES {
        let variables =
            json!({ "uri": uri, "offset": page * MAX_ROWS, "limit": MAX_ROWS, "enableWatchFeedEntrypoint": false });
        let data = client.query("fetchPlaylist", variables, None).await?;
        let list = data.get("playlistV2").cloned().unwrap_or(Value::Null);
        let content =
            list.get("content").ok_or_else(|| OmniError::Response(format!("Spotify has no playlist {id}")))?;
        let items = content.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        songs.extend(items.iter().filter_map(|row| row.pointer("/itemV2/data")).filter_map(song_of));
        let total = content.get("totalCount").and_then(Value::as_u64).unwrap_or(0);
        if page == 0 {
            head = list;
        }
        if items.is_empty() || (page + 1) * MAX_ROWS >= total {
            break;
        }
    }
    let owned = head.pointer("/currentUserCapabilities/canEditItems").and_then(Value::as_bool) == Some(true);
    let subscribed = if owned { None } else { head.get("following").and_then(Value::as_bool) };
    let owner = client.session().filter(|_| owned).map(|session| session.user.id);
    Ok(CollectionDetail { tracks: songs, subscribed, owner, published: None, ..Default::default() })
}

/// `getAlbum`: its rows name no album, so they get this one's; `areEntitiesInLibrary` for whether it is kept.
async fn album_detail(client: &Client, id: &str) -> Result<CollectionDetail, OmniError> {
    let uri = format!("spotify:album:{id}");
    let mut songs = Vec::new();
    let mut album = Value::Null;
    for page in 0..MAX_PAGES {
        let data = client
            .query("getAlbum", json!({ "uri": uri, "locale": "", "offset": page * MAX_ROWS, "limit": MAX_ROWS }), None)
            .await?;
        let union = data.get("albumUnion").cloned().unwrap_or(Value::Null);
        let rows = union.pointer("/tracksV2/items").and_then(Value::as_array).cloned().unwrap_or_default();
        if page == 0 {
            album = union.clone();
        }
        let card = album_of(&album);
        songs.extend(rows.iter().filter_map(|row| row.get("track")).filter_map(song_of).map(|mut song| {
            if let Some(card) = &card {
                song.album = Some(card.name.clone());
                song.online_info.get_or_insert_default().album_id = card.id.clone();
                song.cover_url = card.cover_url.clone();
            }
            song
        }));
        let total = union.pointer("/tracksV2/totalCount").and_then(Value::as_u64).unwrap_or(0);
        if rows.is_empty() || (page + 1) * MAX_ROWS >= total {
            break;
        }
    }
    let saved = client.query("areEntitiesInLibrary", json!({ "uris": [uri] }), None).await.ok();
    let subscribed = saved.and_then(|answer| answer.pointer("/lookup/0/data/saved").and_then(Value::as_bool));
    let published = album.pointer("/date/isoString").and_then(Value::as_str).and_then(iso_millis).or_else(|| {
        album.pointer("/date/year").and_then(Value::as_i64).map(|year| days_from_civil(year, 1, 1) * 86_400_000)
    });
    Ok(CollectionDetail {
        tracks: songs,
        subscribed,
        owner: None,
        published,
        artists: super::artist_refs(album.pointer("/artists/items")),
    })
}

/// `library`: an album with `addToLibrary`, someone else's playlist with `addItemsToRootlist` (or their removals).
pub async fn set_subscribed(client: &Client, collection: &Collection, subscribed: bool) -> Result<(), OmniError> {
    match collection.kind {
        CollectionKind::Album => {
            let name = if subscribed { "addToLibrary" } else { "removeFromLibrary" };
            client.change(name, json!({ "libraryItemUris": [format!("spotify:album:{}", collection.id)] })).await
        }
        CollectionKind::Playlist if collection.id != LIKED_ID => {
            let uri = format!("spotify:playlist:{}", collection.id);
            let head = client
                .query(
                    "fetchPlaylist",
                    json!({ "uri": uri, "offset": 0, "limit": 1, "enableWatchFeedEntrypoint": false }),
                    None,
                )
                .await?;
            let list = head.get("playlistV2").unwrap_or(&Value::Null);
            if list.pointer("/currentUserCapabilities/canAdministratePermissions").and_then(Value::as_bool)
                == Some(true)
            {
                return Err(OmniError::Response("The playlist is the account's own".to_owned()));
            }
            let name = if subscribed { "addItemsToRootlist" } else { "removeItemsFromRootlist" };
            client.change(name, json!({ "uris": [uri] })).await
        }
        _ => Err(OmniError::Response("this collection cannot be saved".to_owned())),
    }
}

/// `spotifyMadeForAccount`: the playlists of the made-for-you browse page, each once.
async fn made_for_account(client: &Client) -> Result<Vec<Collection>, OmniError> {
    let variables = json!({
        "uri": MADE_FOR_ACCOUNT, "pagePagination": { "offset": 0, "limit": 20 }, "sectionPagination": { "offset": 0, "limit": 20 },
        "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER", "includeEpisodeContentRatingsV2": true,
    });
    let data = client.query("browsePage", variables, None).await?;
    let mut seen = std::collections::HashSet::new();
    Ok(sections_of(data.pointer("/browse/sections/items"))
        .into_iter()
        .flat_map(|section| cards_of(&section))
        .filter_map(|card| match card {
            ExploreEntry::Collection(found) if found.kind == CollectionKind::Playlist => Some(found),
            _ => None,
        })
        .filter(|found| seen.insert(found.id.clone()))
        .collect())
}

/// `getDailySongs`: the first daily mix among the lists made for the account.
async fn daily_songs(client: &Client) -> Result<Vec<Track>, OmniError> {
    let lists = made_for_account(client).await?;
    let Some(daily) = lists.iter().find(|list| list.id.starts_with(DAILY_MIX_PREFIX)) else { return Ok(Vec::new()) };
    Ok(playlist_detail(client, &daily.id).await?.tracks)
}

/// `getPersonalFm`: the radio of a liked song (`inspiredby-mix`).
async fn personal_fm(client: &Client) -> Result<Vec<Track>, OmniError> {
    let liked = client.query("fetchLibraryTracks", json!({ "offset": 0, "limit": 50 }), None).await?;
    let seeds: Vec<String> = liked
        .pointer("/me/library/tracks/items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.pointer("/track/_uri").and_then(Value::as_str))
        .filter_map(|uri| spotify_id(uri, "track"))
        .collect();
    let pick = super::api::now_millis() as usize % seeds.len().max(1);
    for seed in seeds.iter().cycle().skip(pick).take(seeds.len().min(3)) {
        let url =
            format!("{SPCLIENT_URL}/inspiredby-mix/v2/seed_to_playlist/spotify:track:{seed}?response-format=json");
        let Some(answer) = client.call(&url, None, None, &[]).await? else { continue };
        let Some(list) =
            answer.pointer("/mediaItems/0/uri").and_then(Value::as_str).and_then(|uri| spotify_id(uri, "playlist"))
        else {
            continue;
        };
        let songs: Vec<Track> = playlist_detail(client, &list)
            .await?
            .tracks
            .into_iter()
            .filter(|song| song.online.as_ref().is_some_and(|o| o.id != *seed))
            .collect();
        if !songs.is_empty() {
            return Ok(songs);
        }
    }
    Ok(Vec::new())
}

/// `getHomeFeed`: personal FM, the daily mix and the other lists made for the account.
pub async fn radio_feed(client: &Client, limit: u32) -> Result<RadioFeed, OmniError> {
    let fm = personal_fm(client).await;
    let made = made_for_account(client).await;
    let daily = match &made {
        Ok(lists) => match lists.iter().find(|list| list.id.starts_with(DAILY_MIX_PREFIX)) {
            Some(mix) => playlist_detail(client, &mix.id).await.map(|detail| detail.tracks),
            None => Ok(Vec::new()),
        },
        Err(err) => Err(OmniError::Response(err.to_string())),
    };
    if let (Err(err), Err(_)) = (&fm, &made) {
        return Err(OmniError::Response(err.to_string()));
    }
    let partial = fm.is_err() || made.is_err() || daily.is_err();
    let recommended = made
        .unwrap_or_default()
        .into_iter()
        .filter(|list| !list.id.starts_with(DAILY_MIX_PREFIX))
        .take(limit as usize)
        .collect();
    Ok(RadioFeed { personal_fm: fm.unwrap_or_default(), daily_songs: daily.unwrap_or_default(), recommended, partial })
}

/// The explore page's first read: Spotify's home sections (without the listening record), then the new releases
/// of followed artists and the made-for-you sections the home page did not show.
pub async fn explore(client: &Client) -> Result<Vec<ExploreSection>, OmniError> {
    let home = client
        .query("home", json!({ "timeZone": "UTC", "sp_t": "", "facet": "", "sectionItemsLimit": HOME_ROWS }), None)
        .await?;
    let mut sections: Vec<ExploreSection> = sections_of(home.pointer("/home/sectionContainer/sections/items"))
        .into_iter()
        .filter(|row| {
            !LISTENING_RECORD.contains(&row.pointer("/data/__typename").and_then(Value::as_str).unwrap_or_default())
        })
        .filter_map(|row| section_of(&row))
        .collect();
    let releases = client
        .query(
            "queryWhatsNewFeed",
            json!({ "offset": 0, "limit": 50, "onlyUnPlayedItems": false, "includedContentTypes": ["ALBUM"] }),
            None,
        )
        .await;
    match releases {
        Ok(data) => {
            let albums: Vec<ExploreEntry> = data
                .pointer("/whatsNewFeedItems/items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(card_of)
                .collect();
            if !albums.is_empty() {
                sections.push(ExploreSection {
                    key: "spotify-new-releases".to_owned(),
                    shelf: Shelf::Block("New releases from followed artists".to_owned()),
                    entries: albums,
                });
            }
        }
        Err(err) => tracing::warn!(error = &err as &dyn std::error::Error, "spotify new releases unavailable"),
    }
    let variables = json!({
        "uri": MADE_FOR_ACCOUNT, "pagePagination": { "offset": 0, "limit": 20 }, "sectionPagination": { "offset": 0, "limit": 20 },
        "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER", "includeEpisodeContentRatingsV2": true,
    });
    match client.query("browsePage", variables, None).await {
        Ok(data) => {
            for section in sections_of(data.pointer("/browse/sections/items")).iter().filter_map(section_of) {
                if !sections.iter().any(|shown| shown.key == section.key) {
                    sections.push(section);
                }
            }
        }
        Err(err) => tracing::warn!(error = &err as &dyn std::error::Error, "spotify made-for-you page unavailable"),
    }
    Ok(sections)
}

fn sections_of(list: Option<&Value>) -> Vec<Value> {
    list.and_then(Value::as_array).cloned().unwrap_or_default()
}

/// `sectionOf`: a section with the playlists, albums and artists the app shows; none without any.
fn section_of(row: &Value) -> Option<ExploreSection> {
    let key = row.get("uri").and_then(Value::as_str)?;
    let entries = cards_of(row);
    if entries.is_empty() {
        return None;
    }
    let title = row.pointer("/data/title/transformedLabel").and_then(Value::as_str).unwrap_or_default();
    Some(ExploreSection { key: key.to_owned(), shelf: Shelf::Block(title.to_owned()), entries })
}

fn cards_of(row: &Value) -> Vec<ExploreEntry> {
    row.pointer("/sectionItems/items").and_then(Value::as_array).into_iter().flatten().filter_map(card_of).collect()
}

/// `itemOf`: a playlist or an album card (artists have no page here).
fn card_of(card: &Value) -> Option<ExploreEntry> {
    let data = card.pointer("/content/data")?;
    match data.get("__typename").and_then(Value::as_str)? {
        "Playlist" => playlist_of(data).map(ExploreEntry::Collection),
        "Album" => album_of(data).map(ExploreEntry::Collection),
        _ => None,
    }
}

fn iso_millis(text: &str) -> Option<i64> {
    let mut parts = text.get(..10)?.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    Some(days_from_civil(year, month, day) * 86_400_000)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::spotify::api::test_support::{MockHttp, json_server};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn signed_client(query_url: String) -> Client {
        let client = Client::with_urls(
            crate::test_reqwest_client(),
            query_url,
            "http://127.0.0.1:9/".to_owned(),
            "http://127.0.0.1:9/".to_owned(),
        );
        client.set_session(Some(crate::providers::spotify::api::Session {
            tokens: crate::providers::spotify::api::Tokens {
                access_token: "access".to_owned(),
                refresh_token: "refresh".to_owned(),
                expires_at: crate::providers::spotify::api::now_millis() + 3_600_000,
            },
            user: User { id: "user".to_owned(), nickname: "User".to_owned(), avatar_url: None, premium: Some(true) },
        }));
        client
    }

    fn track(index: u32) -> Track {
        let id = format!("track{index:017x}");
        song_of(&json!({
            "__typename": "Track",
            "uri": format!("spotify:track:{id}"),
            "name": format!("Song {index}"),
            "duration": { "totalMilliseconds": 1000 },
            "artists": { "items": [] },
            "albumOfTrack": null
        }))
        .unwrap_or_else(|| panic!("fixture track did not parse"))
    }

    fn search_answer(offset: u32, limit: u32) -> Value {
        let items: Vec<Value> = (offset..offset + limit)
            .map(|index| {
                let id = format!("track{index:017x}");
                json!({
                    "item": {
                        "data": {
                            "__typename": "Track",
                            "uri": format!("spotify:track:{id}"),
                            "name": format!("Song {index}"),
                            "duration": { "totalMilliseconds": 1000 },
                            "artists": { "items": [] },
                            "albumOfTrack": null
                        }
                    }
                })
            })
            .collect();
        json!({ "data": { "searchV2": { "tracksV2": { "items": items } } } })
    }

    fn search_server(hold_first: bool) -> Result<MockHttp, std::io::Error> {
        json_server(hold_first, |body, _| {
            let offset = body.pointer("/variables/offset").and_then(Value::as_u64).unwrap_or(0) as u32;
            let limit = body.pointer("/variables/limit").and_then(Value::as_u64).unwrap_or(1) as u32;
            (200, search_answer(offset, limit))
        })
    }

    async fn wait_for_count(server: &MockHttp, count: usize) {
        for _ in 0..200 {
            if server.request_count() >= count {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("the local server did not receive request {count}");
    }

    #[test]
    fn a_walk_absorbs_only_the_answer_asked_for_in_its_own_generation() {
        let mut walk = Walk::default();
        assert!(!walk.absorb(vec![track(0)], 1, 1, 2, 0), "another generation must be rejected");
        assert!(!walk.absorb(vec![track(0)], 1, 1, 1, 1), "another requested offset must be rejected");
        assert_eq!(walk.asked, 0);
        assert!(walk.songs.is_empty());
        assert!(walk.absorb(vec![track(0)], 1, 1, 1, 0));
        assert_eq!(walk.asked, 1);
        assert_eq!(walk.songs.len(), 1);
    }

    #[tokio::test]
    async fn an_account_refresh_never_writes_the_old_user_into_the_current_session() -> TestResult {
        let profile_server = json_server(true, |_, _| {
            (200, json!({ "data": { "me": { "profile": { "username": "user-a", "name": "User A" } } } }))
        })?;
        let plan_server = json_server(false, |_, _| (200, json!({ "catalogue": "premium" })))?;
        let client = std::sync::Arc::new(Client::with_urls(
            crate::test_reqwest_client(),
            profile_server.url.clone(),
            plan_server.url.clone(),
            "http://127.0.0.1:9/".to_owned(),
        ));
        let write_session = |client: &Client, access: &str, username: &str| {
            client.set_session(Some(crate::providers::spotify::api::Session {
                tokens: crate::providers::spotify::api::Tokens {
                    access_token: access.to_owned(),
                    refresh_token: format!("refresh-{access}"),
                    expires_at: crate::providers::spotify::api::now_millis() + 3_600_000,
                },
                user: User {
                    id: public_account_id(username),
                    nickname: username.to_owned(),
                    avatar_url: None,
                    premium: Some(true),
                },
            }));
        };
        write_session(&client, "access-a", "user-a");
        let refreshing = {
            let client = client.clone();
            tokio::spawn(async move { account(&client).await })
        };
        wait_for_count(&profile_server, 1).await;
        write_session(&client, "access-b", "user-b");
        profile_server.release();
        let refreshed = refreshing.await??;
        assert_eq!(refreshed.map(|account| account.nickname), Some("User A".to_owned()));
        let kept = client.session().ok_or("account B session missing")?;
        assert_eq!(kept.user.id, public_account_id("user-b"));
        assert_eq!(kept.user.nickname, "user-b");
        Ok(())
    }

    #[tokio::test]
    async fn overlapping_pages_are_serialized_instead_of_requesting_one_offset_twice() -> TestResult {
        let server = search_server(true)?;
        let client = std::sync::Arc::new(signed_client(server.url.clone()));
        let walks = std::sync::Arc::new(SearchWalks::new());
        let first = {
            let (client, walks) = (client.clone(), walks.clone());
            tokio::spawn(async move { search(&client, &walks, "beatles", 5, 10).await })
        };
        wait_for_count(&server, 1).await;
        let second = {
            let (client, walks) = (client.clone(), walks.clone());
            tokio::spawn(async move { search(&client, &walks, "beatles", 5, 10).await })
        };
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(
            server.request_count(),
            1,
            "the overlapping page entered the network before the first walk finished"
        );
        server.release();
        let (first, second) = (first.await?, second.await?);
        assert_eq!(first?.items.len(), 5);
        assert_eq!(second?.items.len(), 5);
        let offsets: Vec<u64> = server
            .requests()
            .iter()
            .filter_map(|(_, body)| body.pointer("/variables/offset").and_then(Value::as_u64))
            .collect();
        assert_eq!(offsets, [0, 5, 10], "only the first walk fetches; the second uses the rows it gathered");
        Ok(())
    }

    #[tokio::test]
    async fn a_reset_discards_an_inflight_answer_from_the_previous_generation() -> TestResult {
        let server = search_server(true)?;
        let client = std::sync::Arc::new(signed_client(server.url.clone()));
        let walks = std::sync::Arc::new(SearchWalks::new());
        let old = {
            let (client, walks) = (client.clone(), walks.clone());
            tokio::spawn(async move { search(&client, &walks, "beatles", 5, 10).await })
        };
        wait_for_count(&server, 1).await;
        let restarted = {
            let (client, walks) = (client.clone(), walks.clone());
            tokio::spawn(async move { search(&client, &walks, "beatles", 5, 0).await })
        };
        for _ in 0..20 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        server.release();
        let (old, restarted) = (old.await?, restarted.await?);
        let old = old?;
        assert!(old.items.is_empty(), "the old generation must not serve rows after the restart");
        assert_eq!(old.next_offset, 10);
        assert_eq!(restarted?.items.len(), 5);
        Ok(())
    }
}
