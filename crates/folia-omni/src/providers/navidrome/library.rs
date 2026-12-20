use folia_core::{ArtistRef, OnlineId, Track};
use serde::Deserialize;

use crate::catalog::Artist;
use crate::{Account, Collection, CollectionDetail, CollectionKind, OmniError, Page, PlaybackReport};

use super::catalog;
use super::client::{NavidromeClient, param, repeated_param};
use super::types::{
    NavidromeArtistCard, NavidromeHomeData, SubsonicAlbum, SubsonicArtist, SubsonicPlaylist, SubsonicSong,
};

// Account library, playlist writes, virtual collections and listening reports.

pub const RANDOM_PLAYLIST_ID: &str = "__navi_random__";
pub const FAVORITES_PLAYLIST_ID: &str = "__navi_favorites__";
const RANDOM_SONG_COUNT: u32 = 100;
pub const ALBUM_PAGE_SIZE: u32 = 500;
pub const MAX_ALBUM_PAGES: u32 = 20;
pub const RECENT_ALBUM_LIMIT: u32 = 500;

#[derive(Debug, Deserialize)]
struct Empty {}

#[derive(Debug, Deserialize)]
struct PlaylistsPayload {
    playlists: Option<Playlists>,
}

#[derive(Debug, Deserialize)]
struct Playlists {
    playlist: Option<Vec<SubsonicPlaylist>>,
}

#[derive(Debug, Deserialize)]
struct PlaylistPayload {
    playlist: Option<SubsonicPlaylist>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RandomSongsPayload {
    random_songs: Option<SongList>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StarredPayload {
    starred2: Option<Starred>,
}

#[derive(Debug, Deserialize)]
struct Starred {
    song: Option<Vec<SubsonicSong>>,
    album: Option<Vec<SubsonicAlbum>>,
}

#[derive(Debug, Deserialize)]
struct SongList {
    song: Option<Vec<SubsonicSong>>,
}

#[derive(Debug, Deserialize)]
struct UserPayload {
    user: Option<super::types::NavidromeUserProfile>,
}

pub async fn playlists(client: &NavidromeClient) -> Result<Vec<SubsonicPlaylist>, OmniError> {
    let payload: PlaylistsPayload = client.fetch("getPlaylists", &[]).await?;
    Ok(payload.playlists.and_then(|playlists| playlists.playlist).unwrap_or_default())
}

pub async fn playlist(client: &NavidromeClient, id: &str) -> Result<SubsonicPlaylist, OmniError> {
    let payload: PlaylistPayload = client.fetch("getPlaylist", &[param("id", id)]).await?;
    payload.playlist.ok_or(OmniError::Response("playlist missing".to_owned()))
}

pub async fn create_playlist(
    client: &NavidromeClient,
    name: &str,
    song_ids: &[String],
) -> Result<SubsonicPlaylist, OmniError> {
    let payload: PlaylistPayload =
        client.fetch("createPlaylist", &[param("name", name), repeated_param("songId", song_ids.to_vec())]).await?;
    payload.playlist.ok_or(OmniError::Response("created playlist missing".to_owned()))
}

pub async fn delete_playlist(client: &NavidromeClient, id: &str) -> Result<(), OmniError> {
    client.fetch::<Empty>("deletePlaylist", &[param("id", id)]).await?;
    Ok(())
}

pub async fn random_songs(client: &NavidromeClient, size: u32) -> Result<Vec<SubsonicSong>, OmniError> {
    let payload: RandomSongsPayload = client.fetch("getRandomSongs", &[param("size", size)]).await?;
    Ok(payload.random_songs.and_then(|songs| songs.song).unwrap_or_default())
}

pub async fn starred_songs(client: &NavidromeClient) -> Result<Vec<SubsonicSong>, OmniError> {
    let payload: StarredPayload = client.fetch("getStarred2", &[]).await?;
    Ok(payload.starred2.and_then(|starred| starred.song).unwrap_or_default())
}

pub async fn starred_albums(client: &NavidromeClient) -> Result<Vec<SubsonicAlbum>, OmniError> {
    let payload: StarredPayload = client.fetch("getStarred2", &[]).await?;
    Ok(payload.starred2.and_then(|starred| starred.album).unwrap_or_default())
}

/// Reads every alphabetical album page: a short page ends the walk and twenty pages are the upstream safety cap.
pub async fn all_albums(client: &NavidromeClient) -> Result<Vec<SubsonicAlbum>, OmniError> {
    let mut albums = Vec::new();
    for page in 0..MAX_ALBUM_PAGES {
        let offset = page * ALBUM_PAGE_SIZE;
        let rows = catalog::album_list(client, "alphabeticalByName", ALBUM_PAGE_SIZE, offset).await?;
        let full = rows.len() == ALBUM_PAGE_SIZE as usize;
        albums.extend(rows);
        if !full {
            break;
        }
    }
    Ok(albums)
}

fn home_album_collection(
    client: &NavidromeClient,
    config: &super::types::NavidromeConnection,
    album: &SubsonicAlbum,
) -> Option<Collection> {
    let mut collection = catalog::album_collection(client, config, album)?;
    // Home cards use the original's 600px art; catalogue/search rows use the smaller 300px form.
    collection.cover_url = catalog::cover(client, config, album.cover_art.as_deref(), 600);
    collection.description = None;
    Some(collection)
}

fn home_playlist_collection(
    client: &NavidromeClient,
    config: &super::types::NavidromeConnection,
    playlist: &SubsonicPlaylist,
    account: Option<&str>,
) -> Option<Collection> {
    let mut collection = catalog::playlist_collection(client, config, playlist, account)?;
    collection.cover_url = catalog::cover(client, config, playlist.cover_art.as_deref(), 600);
    collection.description = None;
    Some(collection)
}

fn artist_card(
    client: &NavidromeClient,
    config: &super::types::NavidromeConnection,
    artist: &SubsonicArtist,
) -> Option<NavidromeArtistCard> {
    if artist.id.is_empty() || artist.name.is_empty() {
        return None;
    }
    Some(NavidromeArtistCard {
        id: artist.id.clone(),
        name: artist.name.clone(),
        cover_url: catalog::cover(client, config, artist.cover_art.as_deref(), 600)
            .or_else(|| artist.artist_image_url.clone()),
        track_count: artist.album_count,
    })
}

/// `pickRandomSongCoverUrl`: up to three random candidates, accepting the first with cover art.
fn random_song_cover(
    client: &NavidromeClient,
    config: &super::types::NavidromeConnection,
    songs: &[SubsonicSong],
) -> Option<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    if songs.is_empty() {
        return None;
    }
    let random = SystemRandom::new();
    let mut pool: Vec<usize> = (0..songs.len()).collect();
    for _ in 0..3 {
        if pool.is_empty() {
            break;
        }
        let mut bytes = [0u8; 8];
        let position =
            if random.fill(&mut bytes).is_ok() { (u64::from_le_bytes(bytes) % pool.len() as u64) as usize } else { 0 };
        let index = pool.swap_remove(position);
        if let Some(cover) = songs[index].cover_art.as_deref().filter(|cover| !cover.is_empty()) {
            return client.cover_url_for(config, cover, Some(600)).ok();
        }
    }
    None
}

/// The original overview read: all alphabetical albums first, then the two recent album feeds, playlists,
/// artists, 100 random songs and starred songs in parallel. A failed part fails the overview, preserving the
/// previously committed home data in the UI.
pub async fn home(client: &NavidromeClient) -> Result<NavidromeHomeData, OmniError> {
    let config = client.config()?;
    let album_rows = all_albums(client).await?;
    let (recently_added, recently_played, playlist_rows, artist_rows, random_rows, favorite_rows) = tokio::try_join!(
        catalog::album_list(client, "newest", RECENT_ALBUM_LIMIT, 0),
        catalog::album_list(client, "recent", RECENT_ALBUM_LIMIT, 0),
        playlists(client),
        catalog::artists(client),
        random_songs(client, RANDOM_SONG_COUNT),
        starred_songs(client),
    )?;
    Ok(NavidromeHomeData {
        albums: album_rows.iter().filter_map(|album| home_album_collection(client, &config, album)).collect(),
        recently_added_albums: recently_added
            .iter()
            .filter_map(|album| home_album_collection(client, &config, album))
            .collect(),
        recently_played_albums: recently_played
            .iter()
            .filter_map(|album| home_album_collection(client, &config, album))
            .collect(),
        playlists: playlist_rows
            .iter()
            .filter_map(|playlist| home_playlist_collection(client, &config, playlist, Some(&config.username)))
            .collect(),
        artists: artist_rows.iter().filter_map(|artist| artist_card(client, &config, artist)).collect(),
        random_cover_url: random_song_cover(client, &config, &random_rows),
        random_track_count: random_rows.len() as u32,
        favorites_cover_url: random_song_cover(client, &config, &favorite_rows),
        favorites_track_count: favorite_rows.len() as u32,
    })
}

pub async fn star(client: &NavidromeClient, id: &str, starred: bool) -> Result<(), OmniError> {
    let endpoint = if starred { "star" } else { "unstar" };
    client.fetch::<Empty>(endpoint, &[param("id", id)]).await?;
    Ok(())
}

pub async fn scrobble(client: &NavidromeClient, id: &str, time_ms: u64, submission: bool) -> Result<(), OmniError> {
    client
        .fetch::<Empty>("scrobble", &[param("id", id), param("time", time_ms), param("submission", submission)])
        .await?;
    Ok(())
}

pub async fn account(client: &NavidromeClient) -> Result<Account, OmniError> {
    let config = client.config()?;
    let payload: UserPayload = client.fetch("getUser", &[param("username", config.username)]).await?;
    let user = payload.user.ok_or(OmniError::SignedOut)?;
    Ok(Account { id: user.username.clone(), nickname: user.username, avatar_url: None, vip: false })
}

fn collection_tracks(client: &NavidromeClient, rows: &[SubsonicSong]) -> Result<Vec<Track>, OmniError> {
    let config = client.config()?;
    Ok(catalog::tracks(client, &config, rows))
}

fn album_artists(album: &SubsonicAlbum) -> Vec<ArtistRef> {
    let artists = album
        .artists
        .iter()
        .filter(|artist| !artist.id.is_empty() && !artist.name.is_empty())
        .map(|artist| ArtistRef { id: artist.id.clone(), name: artist.name.clone() })
        .collect::<Vec<_>>();
    if !artists.is_empty() {
        return artists;
    }
    match (&album.artist_id, &album.artist) {
        (Some(id), Some(name)) if !id.is_empty() && !name.is_empty() => {
            vec![ArtistRef { id: id.clone(), name: name.clone() }]
        }
        _ => Vec::new(),
    }
}

pub async fn collection_detail(
    client: &NavidromeClient,
    collection: &Collection,
) -> Result<CollectionDetail, OmniError> {
    match collection.kind {
        CollectionKind::Album => {
            let album = catalog::album(client, &collection.id).await?;
            Ok(CollectionDetail {
                artists: album_artists(&album),
                tracks: collection_tracks(client, &album.song)?,
                subscribed: Some(album.starred.is_some()),
                owner: None,
                published: catalog::album_publish_metadata(&album).0,
            })
        }
        CollectionKind::Playlist if collection.id == RANDOM_PLAYLIST_ID => {
            let rows = random_songs(client, RANDOM_SONG_COUNT).await?;
            Ok(CollectionDetail { tracks: collection_tracks(client, &rows)?, subscribed: None, ..Default::default() })
        }
        CollectionKind::Playlist if collection.id == FAVORITES_PLAYLIST_ID => {
            let rows = starred_songs(client).await?;
            Ok(CollectionDetail { tracks: collection_tracks(client, &rows)?, subscribed: None, ..Default::default() })
        }
        CollectionKind::Playlist => {
            let playlist = playlist(client, &collection.id).await?;
            let config = client.config()?;
            Ok(CollectionDetail {
                tracks: collection_tracks(client, &playlist.entry)?,
                subscribed: None,
                owner: playlist.owner.filter(|owner| owner != &config.username),
                ..Default::default()
            })
        }
        _ => Err(OmniError::Unsupported("this Navidrome collection")),
    }
}

pub async fn user_playlists(client: &NavidromeClient) -> Result<Vec<Collection>, OmniError> {
    let config = client.config()?;
    let rows = playlists(client).await?;
    Ok(rows
        .iter()
        .filter_map(|row| catalog::playlist_collection(client, &config, row, Some(&config.username)))
        .collect())
}

/// Playlists whose name contains the query, filtered client-side exactly as the original does.
pub async fn search_playlists(
    client: &NavidromeClient,
    query: &str,
    limit: u32,
    offset: u32,
) -> Result<Page<Collection>, OmniError> {
    let config = client.config()?;
    let needle = query.to_lowercase();
    let rows = playlists(client)
        .await?
        .into_iter()
        .filter(|playlist| playlist.name.to_lowercase().contains(&needle))
        .collect::<Vec<_>>();
    let total = rows.len() as u64;
    let start = offset as usize;
    let end = start.saturating_add(limit as usize).min(rows.len());
    let items = if start >= rows.len() {
        Vec::new()
    } else {
        rows[start..end]
            .iter()
            .filter_map(|row| catalog::playlist_collection(client, &config, row, Some(&config.username)))
            .collect()
    };
    Ok(Page { items, total: Some(total), has_more: end < rows.len(), next_offset: end as u32 })
}

pub async fn artist_detail(client: &NavidromeClient, artist_id: &OnlineId) -> Result<Artist, OmniError> {
    let config = client.config()?;
    let raw = catalog::artist_detail_raw(client, &artist_id.id).await?;
    catalog::artist(client, &config, &raw).ok_or(OmniError::Response("artist missing".to_owned()))
}

/// Album songs in the artist's album order; a failed album read fails the page rather than silently truncating.
pub async fn artist_tracks(
    client: &NavidromeClient,
    artist_id: &OnlineId,
    limit: u32,
    offset: u32,
) -> Result<Page<Track>, OmniError> {
    if offset > 0 {
        return Ok(Page::empty(offset));
    }
    let raw = catalog::artist_detail_raw(client, &artist_id.id).await?;
    let mut rows = Vec::new();
    for album in &raw.album {
        rows.extend(catalog::album(client, &album.id).await?.song);
    }
    let tracks = collection_tracks(client, &rows)?;
    Ok(Page {
        items: tracks.into_iter().take(limit as usize).collect(),
        total: None,
        has_more: false,
        next_offset: offset,
    })
}

pub async fn artist_albums(
    client: &NavidromeClient,
    artist_id: &OnlineId,
    limit: u32,
    offset: u32,
) -> Result<Page<Collection>, OmniError> {
    let config = client.config()?;
    let raw = catalog::artist_detail_raw(client, &artist_id.id).await?;
    let all =
        raw.album.iter().filter_map(|album| catalog::album_collection(client, &config, album)).collect::<Vec<_>>();
    let start = offset as usize;
    let end = start.saturating_add(limit as usize).min(all.len());
    let items = if start >= all.len() { Vec::new() } else { all[start..end].to_vec() };
    Ok(Page { items, total: Some(all.len() as u64), has_more: end < all.len(), next_offset: end as u32 })
}

pub async fn favorite_albums(client: &NavidromeClient) -> Result<Vec<Collection>, OmniError> {
    let config = client.config()?;
    let rows = starred_albums(client).await?;
    Ok(rows.iter().filter_map(|album| catalog::album_collection(client, &config, album)).collect())
}

pub async fn liked_song_ids(client: &NavidromeClient) -> Result<Vec<String>, OmniError> {
    Ok(starred_songs(client).await?.into_iter().map(|song| song.id).filter(|id| !id.is_empty()).collect())
}

pub async fn like_song(client: &NavidromeClient, song: &OnlineId, liked: bool) -> Result<(), OmniError> {
    if song.provider != catalog::ID {
        return Err(OmniError::Unsupported("a song from another provider"));
    }
    star(client, &song.id, liked).await
}

/// Adds and removes playlist entries. Removal indexes are read from the live playlist first, as in the original.
/// Renames a playlist — upstream navidromeService `updatePlaylist(config, playlistId, { name })`:
/// the same subsonic `updatePlaylist` write the track mutations use, with only the name parameter.
pub async fn rename_playlist(client: &NavidromeClient, playlist_id: &str, name: &str) -> Result<(), OmniError> {
    client.fetch::<Empty>("updatePlaylist", &[param("playlistId", playlist_id), param("name", name)]).await?;
    Ok(())
}

pub async fn update_playlist_tracks(
    client: &NavidromeClient,
    playlist_id: &str,
    add: &[String],
    remove: &[String],
) -> Result<(), OmniError> {
    let mut remove_indexes = Vec::new();
    if !remove.is_empty() {
        let playlist = playlist(client, playlist_id).await?;
        let mut used = vec![false; playlist.entry.len()];
        for id in remove {
            let position = playlist
                .entry
                .iter()
                .enumerate()
                .find(|(index, song)| !used[*index] && song.id == *id)
                .map(|(index, _)| index);
            let Some(position) = position else {
                return Err(OmniError::Response(format!("song {id} is not in the playlist")));
            };
            used[position] = true;
            remove_indexes.push(position as u32);
        }
        remove_indexes.sort_unstable();
    }
    let mut params = vec![param("playlistId", playlist_id)];
    if !add.is_empty() {
        params.push(repeated_param("songIdToAdd", add.to_vec()));
    }
    if !remove_indexes.is_empty() {
        params.push(repeated_param(
            "songIndexToRemove",
            remove_indexes.into_iter().map(|index| index.to_string()).collect(),
        ));
    }
    client.fetch::<Empty>("updatePlaylist", &params).await?;
    Ok(())
}

pub fn virtual_playlist(
    id: &str,
    name: String,
    description: Option<String>,
    cover_url: Option<String>,
    track_count: u32,
) -> Collection {
    Collection {
        updated_at: None,
        tracks_updated_at: None,
        album_count: None,
        provider: catalog::ID.to_owned(),
        id: id.to_owned(),
        kind: CollectionKind::Playlist,
        name,
        cover_url,
        track_count: Some(track_count),
        creator: None,
        description,
        published: None,
        play_count: None,
        owned: false,
        rank_range: None,
    }
}

pub async fn report_playback(
    client: &NavidromeClient,
    track: &Track,
    _report: PlaybackReport,
) -> Result<(), OmniError> {
    let song = track
        .online
        .as_ref()
        .filter(|song| song.provider == catalog::ID)
        .ok_or(OmniError::Unsupported("this listening report"))?;
    let time_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);
    scrobble(client, &song.id, time_ms, true).await
}
