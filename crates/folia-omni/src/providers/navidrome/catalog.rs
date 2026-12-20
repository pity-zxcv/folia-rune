use folia_core::{ArtistRef, OnlineId, OnlineTrackInfo, ReplayGain, Track};
use serde::Deserialize;

use crate::catalog::Artist;
use crate::{Collection, CollectionKind, OmniError, Page};

use super::client::{NavidromeClient, param};
use super::types::{
    NavidromeConnection, SubsonicAlbum, SubsonicArtist, SubsonicItemDate, SubsonicPlaylist, SubsonicSong,
};

// Conversion and catalogue reads over `search3`, artist and album endpoints.

pub const ID: &str = "navidrome";

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchResult {
    pub artist: Vec<SubsonicArtist>,
    pub album: Vec<SubsonicAlbum>,
    pub song: Vec<SubsonicSong>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPayload {
    search_result3: Option<SearchResult>,
}

#[derive(Debug, Deserialize)]
struct ArtistsPayload {
    artists: Option<ArtistIndexes>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArtistIndexes {
    index: Option<Vec<ArtistIndex>>,
}

#[derive(Debug, Deserialize)]
struct ArtistIndex {
    artist: Option<Vec<SubsonicArtist>>,
}

#[derive(Debug, Deserialize)]
struct ArtistPayload {
    artist: Option<SubsonicArtist>,
}

#[derive(Debug, Deserialize)]
struct AlbumPayload {
    album: Option<SubsonicAlbum>,
}

#[derive(Debug, Deserialize)]
struct AlbumListPayload {
    #[serde(rename = "albumList2")]
    album_list2: Option<AlbumList>,
}

#[derive(Debug, Deserialize)]
struct AlbumList {
    album: Option<Vec<SubsonicAlbum>>,
}

pub fn cover(
    client: &NavidromeClient,
    config: &NavidromeConnection,
    cover_art: Option<&str>,
    size: u32,
) -> Option<String> {
    cover_art.filter(|id| !id.is_empty()).and_then(|id| client.cover_url_for(config, id, Some(size)).ok())
}

fn replay_gain(raw: &SubsonicSong) -> Option<ReplayGain> {
    raw.replay_gain.as_ref().and_then(|gain| {
        let track_db = gain.track_gain.map(|gain| gain as f32);
        let album_db = gain.album_gain.map(|gain| gain as f32);
        (track_db.is_some() || album_db.is_some()).then_some(ReplayGain {
            track_db,
            album_db,
            track_peak: gain.track_peak.map(|peak| peak as f32),
            album_peak: gain.album_peak.map(|peak| peak as f32),
        })
    })
}

pub fn track(client: &NavidromeClient, config: &NavidromeConnection, raw: &SubsonicSong) -> Option<Track> {
    if raw.id.is_empty() || raw.is_video {
        return None;
    }
    let online = OnlineId { provider: ID.to_owned(), id: raw.id.clone() };
    let mut artists = raw
        .artists
        .iter()
        .filter(|artist| !artist.id.is_empty() && !artist.name.is_empty())
        .map(|artist| ArtistRef { id: artist.id.clone(), name: artist.name.clone() })
        .collect::<Vec<_>>();
    if artists.is_empty()
        && let (Some(id), Some(name)) = (&raw.artist_id, &raw.artist)
        && !id.is_empty()
        && !name.is_empty()
    {
        artists.push(ArtistRef { id: id.clone(), name: name.clone() });
    }
    let artist = raw
        .display_artist
        .clone()
        .filter(|artist| !artist.is_empty())
        .or_else(|| {
            (!artists.is_empty())
                .then(|| artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(", "))
        })
        .or_else(|| raw.artist.clone());
    let cover_url = cover(client, config, raw.cover_art.as_deref(), 300);
    Some(Track {
        id: online.track_id(),
        title: raw.title.clone(),
        artist,
        album: raw.album.clone().filter(|album| !album.is_empty()),
        album_artist: raw.display_album_artist.clone().filter(|artist| !artist.is_empty()),
        track_no: raw.track.filter(|track| *track > 0),
        disc_no: raw.disc_number.filter(|disc| *disc > 0),
        duration: raw.duration.unwrap_or(0.0),
        online: Some(online),
        online_info: Some(OnlineTrackInfo {
            album_id: raw.album_id.clone().unwrap_or_default(),
            artists,
            audio_id: raw.id.clone(),
            isrc: None,
            original_name: None,
            quality_hashes: Default::default(),
        }),
        cover_url,
        replay_gain: replay_gain(raw),
        bpm: raw.bpm.filter(|bpm| *bpm > 0).map(|bpm| bpm as f32),
        explicit: raw.explicit_status.as_deref().is_some_and(|status| status == "explicit"),
        ..Default::default()
    })
}

pub fn tracks(client: &NavidromeClient, config: &NavidromeConnection, rows: &[SubsonicSong]) -> Vec<Track> {
    rows.iter().filter_map(|row| track(client, config, row)).collect()
}

fn album_creator(raw: &SubsonicAlbum) -> Option<String> {
    let credited =
        raw.artists.iter().map(|artist| artist.name.as_str()).filter(|name| !name.is_empty()).collect::<Vec<_>>();
    if !credited.is_empty() {
        return Some(credited.join(", "));
    }
    raw.display_artist.clone().filter(|artist| !artist.is_empty()).or_else(|| raw.artist.clone())
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn item_date_millis(date: &SubsonicItemDate) -> Option<i64> {
    let year = i64::from(date.year?);
    let month = i64::from(date.month.unwrap_or(1)).clamp(1, 12);
    let day = i64::from(date.day.unwrap_or(1)).clamp(1, 28);
    Some(days_from_civil(year, month, day) * 86_400_000)
}

/// Album release metadata in the contract's millisecond form: OpenSubsonic's precise date wins,
/// then the legacy year, and the server's album play count comes along for search rows.
pub fn album_publish_metadata(raw: &SubsonicAlbum) -> (Option<i64>, Option<u64>) {
    let published = raw
        .original_release_date
        .as_ref()
        .and_then(item_date_millis)
        .or_else(|| raw.release_date.as_ref().and_then(item_date_millis))
        .or_else(|| raw.year.map(|year| days_from_civil(i64::from(year), 1, 1) * 86_400_000));
    (published, raw.play_count.map(u64::from))
}

pub fn album_collection(
    client: &NavidromeClient,
    config: &NavidromeConnection,
    raw: &SubsonicAlbum,
) -> Option<Collection> {
    if raw.id.is_empty() {
        return None;
    }
    Some(Collection {
        updated_at: None,
        tracks_updated_at: None,
        album_count: None,
        provider: ID.to_owned(),
        id: raw.id.clone(),
        kind: CollectionKind::Album,
        name: if raw.name.is_empty() { raw.title.clone() } else { raw.name.clone() },
        cover_url: cover(client, config, raw.cover_art.as_deref(), 300),
        track_count: raw.song_count,
        creator: album_creator(raw),
        description: raw.comment.clone(),
        published: album_publish_metadata(raw).0,
        play_count: album_publish_metadata(raw).1,
        owned: false,
        rank_range: None,
    })
}

pub fn playlist_collection(
    client: &NavidromeClient,
    config: &NavidromeConnection,
    raw: &SubsonicPlaylist,
    account: Option<&str>,
) -> Option<Collection> {
    if raw.id.is_empty() {
        return None;
    }
    Some(Collection {
        updated_at: None,
        tracks_updated_at: None,
        album_count: None,
        provider: ID.to_owned(),
        id: raw.id.clone(),
        kind: CollectionKind::Playlist,
        name: raw.name.clone(),
        cover_url: cover(client, config, raw.cover_art.as_deref(), 300),
        track_count: raw.song_count,
        creator: raw.owner.clone(),
        description: raw.comment.clone(),
        published: None,
        play_count: None,
        owned: account.is_some_and(|account| raw.owner.as_deref() == Some(account)),
        rank_range: None,
    })
}

pub fn artist(client: &NavidromeClient, config: &NavidromeConnection, raw: &SubsonicArtist) -> Option<Artist> {
    if raw.id.is_empty() || raw.name.is_empty() {
        return None;
    }
    let picture_url = cover(client, config, raw.cover_art.as_deref(), 300).or_else(|| raw.artist_image_url.clone());
    Some(Artist { provider: ID.to_owned(), id: raw.id.clone(), name: raw.name.clone(), picture_url, album_count: raw.album_count.map(|count| count as u32), description: None })
}

pub async fn search(
    client: &NavidromeClient,
    query: &str,
    artist_count: u32,
    album_count: u32,
    song_count: u32,
    song_offset: u32,
    album_offset: u32,
) -> Result<SearchResult, OmniError> {
    let payload: SearchPayload = client
        .fetch(
            "search3",
            &[
                param("query", query),
                param("artistCount", artist_count),
                param("artistOffset", 0),
                param("albumCount", album_count),
                param("songCount", song_count),
                param("songOffset", song_offset),
                param("albumOffset", album_offset),
            ],
        )
        .await?;
    Ok(payload.search_result3.unwrap_or_default())
}

pub async fn search_songs(
    client: &NavidromeClient,
    query: &str,
    limit: u32,
    offset: u32,
) -> Result<Page<Track>, OmniError> {
    let config = client.config()?;
    let result = search(client, query, 0, 0, limit, offset, 0).await?;
    let items = tracks(client, &config, &result.song);
    let has_more = result.song.len() as u32 == limit && limit > 0;
    Ok(Page { items, total: None, has_more, next_offset: offset.saturating_add(limit) })
}

pub async fn search_albums(
    client: &NavidromeClient,
    query: &str,
    limit: u32,
    offset: u32,
) -> Result<Page<Collection>, OmniError> {
    let config = client.config()?;
    let result = search(client, query, 0, limit, 0, 0, offset).await?;
    let items = result.album.iter().filter_map(|album| album_collection(client, &config, album)).collect::<Vec<_>>();
    let has_more = result.album.len() as u32 == limit && limit > 0;
    Ok(Page { items, total: None, has_more, next_offset: offset.saturating_add(limit) })
}

pub async fn search_artists(
    client: &NavidromeClient,
    query: &str,
    limit: u32,
    offset: u32,
) -> Result<Page<Artist>, OmniError> {
    if offset > 0 {
        return Ok(Page::empty(offset));
    }
    let config = client.config()?;
    let result = search(client, query, limit, 0, 0, 0, 0).await?;
    let items = result.artist.iter().filter_map(|row| artist(client, &config, row)).collect::<Vec<_>>();
    Ok(Page { items, total: None, has_more: false, next_offset: offset })
}

pub async fn album(client: &NavidromeClient, id: &str) -> Result<SubsonicAlbum, OmniError> {
    let payload: AlbumPayload = client.fetch("getAlbum", &[param("id", id)]).await?;
    payload.album.ok_or(OmniError::Response("album missing".to_owned()))
}

pub async fn artist_detail_raw(client: &NavidromeClient, id: &str) -> Result<SubsonicArtist, OmniError> {
    let payload: ArtistPayload = client.fetch("getArtist", &[param("id", id)]).await?;
    payload.artist.ok_or(OmniError::Response("artist missing".to_owned()))
}

pub async fn artists(client: &NavidromeClient) -> Result<Vec<SubsonicArtist>, OmniError> {
    let payload: ArtistsPayload = client.fetch("getArtists", &[]).await?;
    Ok(payload
        .artists
        .and_then(|artists| artists.index)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|index| index.artist)
        .flatten()
        .collect())
}

pub async fn album_list(
    client: &NavidromeClient,
    kind: &str,
    size: u32,
    offset: u32,
) -> Result<Vec<SubsonicAlbum>, OmniError> {
    let payload: AlbumListPayload =
        client.fetch("getAlbumList2", &[param("type", kind), param("size", size), param("offset", offset)]).await?;
    Ok(payload.album_list2.and_then(|list| list.album).unwrap_or_default())
}
