// Spotify artist search and exact catalog navigation through the signed-in client.

use folia_core::Track;
use serde_json::{Value, json};

use super::api::Client;
use super::{album_of, picture, plain_text, song_of, spotify_id};
use crate::{Artist, Collection, OmniError, Page, TrackCatalog};

/// Combined Web API search pages shared by song and artist search. Spotify accepts comma-separated
/// `type` values, so one `track,artist` answer feeds either tab instead of one request per tab.
pub struct SharedSearches {
    inner: std::sync::Mutex<std::collections::VecDeque<(String, std::sync::Arc<SearchState>)>>,
}

struct SearchState {
    serialize: tokio::sync::Mutex<()>,
    pages: std::sync::Mutex<std::collections::HashMap<(u32, u32), Value>>,
}

impl SharedSearches {
    pub fn new() -> Self {
        Self { inner: std::sync::Mutex::new(std::collections::VecDeque::new()) }
    }

    fn state(&self, query: &str) -> std::sync::Arc<SearchState> {
        let mut walks = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(index) = walks.iter().position(|(name, _)| name == query)
            && let Some((_, state)) = walks.remove(index)
        {
            walks.push_back((query.to_owned(), state.clone()));
            return state;
        }
        let state = std::sync::Arc::new(SearchState {
            serialize: tokio::sync::Mutex::new(()),
            pages: std::sync::Mutex::new(std::collections::HashMap::new()),
        });
        walks.push_back((query.to_owned(), state.clone()));
        while walks.len() > 8 {
            walks.pop_front();
        }
        state
    }
}

/// The official `/v1/search` contract: `type` is a comma-separated list, here `track,artist`.
/// Pages are cached by exact offset and limit; the mutex coalesces simultaneous tab requests.
pub async fn combined_page(
    client: &Client,
    searches: &SharedSearches,
    query: &str,
    limit: u32,
    offset: u32,
) -> Result<Value, OmniError> {
    let text = query.trim();
    let state = searches.state(text);
    let _serialize = state.serialize.lock().await;
    let key = (limit, offset);
    if let Some(answer) = state.pages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key).cloned() {
        return Ok(answer);
    }
    let url = reqwest::Url::parse_with_params(
        client.web_search_url(),
        &[
            ("q", text.to_owned()),
            ("type", "track,artist".to_owned()),
            ("market", "from_token".to_owned()),
            ("limit", limit.clamp(1, 50).to_string()),
            ("offset", offset.to_string()),
        ],
    )
    .map_err(|error| OmniError::Response(error.to_string()))?;
    let answer = client.call(url.as_str(), None, None, &[]).await?.ok_or(OmniError::Unavailable)?;
    state.pages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key, answer.clone());
    Ok(answer)
}

/// Converts the Web API track shape into the GraphQL shape `song_of` already validates.
pub fn web_song(row: &Value) -> Option<Track> {
    let id = row.get("id")?.as_str()?;
    let artists: Vec<Value> = row
        .get("artists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|artist| {
            Some(json!({
                "uri": format!("spotify:artist:{}", artist.get("id")?.as_str()?),
                "profile": { "name": artist.get("name")?.as_str()? }
            }))
        })
        .collect();
    let album = row.get("album").cloned().unwrap_or(Value::Null);
    let album_id = album.get("id").and_then(Value::as_str).unwrap_or_default();
    let shaped = json!({
        "uri": format!("spotify:track:{id}"),
        "name": row.get("name").and_then(Value::as_str)?,
        "duration": { "totalMilliseconds": row.get("duration_ms").and_then(Value::as_f64).unwrap_or(0.0) },
        "artists": { "items": artists },
        "albumOfTrack": {
            "uri": format!("spotify:album:{album_id}"),
            "name": album.get("name").and_then(Value::as_str).unwrap_or_default(),
            "coverArt": { "sources": album.get("images").cloned().unwrap_or(Value::Array(Vec::new())) }
        },
        "contentRating": { "label": if row.get("explicit").and_then(Value::as_bool) == Some(true) { "explicit" } else { "" } },
        "externalIds": { "isrc": row.pointer("/external_ids/isrc").and_then(Value::as_str).unwrap_or_default() }
    });
    song_of(&shaped)
}

pub async fn search(
    client: &Client,
    searches: &SharedSearches,
    query: &str,
    limit: u32,
    offset: u32,
) -> Result<Page<Artist>, OmniError> {
    if query.trim().is_empty() {
        return Ok(Page::empty(offset));
    }
    let answer = combined_page(client, searches, query, limit, offset).await?;
    let rows = answer
        .pointer("/artists/items")
        .and_then(Value::as_array)
        .ok_or_else(|| OmniError::Response("Spotify artist search is missing".to_owned()))?;
    let items = rows
        .iter()
        .filter_map(|row| {
            Some(Artist {
                album_count: None,
                provider: super::ID.to_owned(),
                id: row.get("id")?.as_str()?.to_owned(),
                name: row.get("name")?.as_str()?.to_owned(),
                picture_url: picture(row.get("images")),
                description: None,
            })
        })
        .collect();
    Ok(page(items, offset, rows.len(), answer.pointer("/artists/total").and_then(Value::as_u64)))
}

async fn overview(client: &Client, id: &str) -> Result<Value, OmniError> {
    client
        .query(
            "queryArtistOverview",
            json!({ "uri": format!("spotify:artist:{id}"), "locale": "", "preReleaseV2": false }),
            None,
        )
        .await
}

pub async fn detail(client: &Client, id: &str) -> Result<Artist, OmniError> {
    let answer = overview(client, id).await?;
    let row = answer.get("artistUnion").ok_or(OmniError::Unavailable)?;
    let id = row
        .get("uri")
        .and_then(Value::as_str)
        .and_then(|uri| spotify_id(uri, "artist"))
        .filter(|found| found == id)
        .ok_or(OmniError::Unavailable)?;
    Ok(Artist {
        album_count: None,
        provider: super::ID.to_owned(),
        id,
        name: row.pointer("/profile/name").and_then(Value::as_str).ok_or(OmniError::Unavailable)?.to_owned(),
        picture_url: picture(row.pointer("/visuals/avatarImage/sources")),
        description: row
            .pointer("/profile/biography/text")
            .and_then(Value::as_str)
            .map(plain_text)
            .filter(|text| !text.is_empty()),
    })
}

pub async fn songs(client: &Client, id: &str, limit: u32, offset: u32) -> Result<Page<Track>, OmniError> {
    let answer = overview(client, id).await?;
    let rows = answer
        .pointer("/artistUnion/discography/topTracks/items")
        .and_then(Value::as_array)
        .ok_or_else(|| OmniError::Response("Spotify artist tracks are missing".to_owned()))?;
    let selected: Vec<_> = rows.iter().skip(offset as usize).take(limit.clamp(1, 100) as usize).collect();
    let items = selected.iter().filter_map(|row| row.get("track")).filter_map(song_of).collect();
    Ok(page(items, offset, selected.len(), Some(rows.len() as u64)))
}

pub async fn albums(client: &Client, id: &str, limit: u32, offset: u32) -> Result<Page<Collection>, OmniError> {
    let answer = client.query("queryArtistDiscographyAll", json!({ "uri": format!("spotify:artist:{id}"), "offset": offset, "limit": limit.clamp(1, 100), "order": "DATE_DESC" }), None).await?;
    let all = answer.pointer("/artistUnion/discography/all").ok_or(OmniError::Unavailable)?;
    let rows = all
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| OmniError::Response("Spotify artist albums are missing".to_owned()))?;
    let items = rows.iter().filter_map(|row| row.pointer("/releases/items/0")).filter_map(album_of).collect();
    Ok(page(items, offset, rows.len(), all.get("totalCount").and_then(Value::as_u64)))
}

pub async fn album(client: &Client, id: &str) -> Result<Collection, OmniError> {
    let answer = client
        .query("getAlbum", json!({ "uri": format!("spotify:album:{id}"), "locale": "", "offset": 0, "limit": 1 }), None)
        .await?;
    answer.get("albumUnion").and_then(album_of).filter(|album| album.id == id).ok_or(OmniError::Unavailable)
}

pub async fn references(client: &Client, song: &Track) -> Result<TrackCatalog, OmniError> {
    if song.online_info.as_ref().is_some_and(|info| {
        !info.artists.is_empty() && info.artists.iter().all(|artist| !artist.id.is_empty()) && !info.album_id.is_empty()
    }) {
        return Ok(TrackCatalog::from_track(song));
    }
    let id = &song.online.as_ref().ok_or(OmniError::Unavailable)?.id;
    let answer = client.query("getTrack", json!({ "uri": format!("spotify:track:{id}") }), None).await?;
    let resolved = answer
        .get("trackUnion")
        .and_then(song_of)
        .filter(|track| track.online.as_ref().is_some_and(|online| online.id == *id))
        .ok_or(OmniError::Unavailable)?;
    Ok(TrackCatalog::from_track(&resolved))
}

fn page<T>(items: Vec<T>, offset: u32, count: usize, total: Option<u64>) -> Page<T> {
    let next_offset = offset.saturating_add(count as u32);
    let has_more = count > 0 && next_offset > offset && total.is_none_or(|total| u64::from(next_offset) < total);
    Page { items, total, has_more, next_offset }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::spotify::api::{Session, Tokens, now_millis, test_support::json_server};
    use crate::providers::spotify::library::{SearchWalks, search_shared};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn signed_client(url: String) -> Client {
        let client = Client::with_urls(
            crate::test_reqwest_client(),
            url,
            "http://127.0.0.1:9/".to_owned(),
            "http://127.0.0.1:9/".to_owned(),
        );
        client.set_session(Some(Session {
            tokens: Tokens {
                access_token: "access".to_owned(),
                refresh_token: "refresh".to_owned(),
                expires_at: now_millis() + 3_600_000,
            },
            user: crate::providers::spotify::api::User {
                id: "user".to_owned(),
                nickname: "User".to_owned(),
                avatar_url: None,
                premium: Some(true),
            },
        }));
        client
    }

    #[tokio::test]
    async fn song_and_artist_search_share_one_combined_web_api_request() -> TestResult {
        let track_id = "abcdefghijklmnopqrstuv";
        let artist_id = "123456789abcdefghijklm";
        let server = json_server(false, move |_, _| {
            (
                200,
                json!({
                    "tracks": { "total": 1, "items": [{
                        "id": track_id, "name": "Song", "duration_ms": 1000, "explicit": false,
                        "artists": [{ "id": artist_id, "name": "Artist" }],
                        "album": { "id": "albumalbumalbumalbum12", "name": "Album", "images": [] },
                        "external_ids": { "isrc": "ISRC" }
                    }] },
                    "artists": { "total": 1, "items": [{ "id": artist_id, "name": "Artist", "images": [] }] }
                }),
            )
        })?;
        let client = signed_client(server.url.clone());
        let searches = SharedSearches::new();
        let artists = search(&client, &searches, "beatles", 30, 0).await?;
        let walks = SearchWalks::new();
        let songs = search_shared(&client, &walks, Some(&searches), "beatles", 30, 0).await?;
        assert_eq!(artists.items.len(), 1);
        assert_eq!(songs.items.len(), 1);
        assert_eq!(server.request_count(), 1, "the artist tab must reuse the combined song-search answer");
        let (target, _) = server.requests().into_iter().next().ok_or("missing search request")?;
        let url = reqwest::Url::parse(&format!("http://local{target}"))?;
        let types: Vec<_> =
            url.query_pairs().filter(|(name, _)| name == "type").map(|(_, value)| value.into_owned()).collect();
        assert_eq!(types, ["track,artist"]);
        Ok(())
    }

    #[test]
    fn web_api_tracks_are_converted_with_catalog_metadata() {
        let song = web_song(&json!({
            "id": "abcdefghijklmnopqrstuv",
            "name": "Song",
            "duration_ms": 61000,
            "explicit": true,
            "artists": [{ "id": "123456789abcdefghijklm", "name": "Artist" }],
            "album": { "id": "albumalbumalbumalbum12", "name": "Album", "images": [] },
            "external_ids": { "isrc": "ISRC" }
        }))
        .expect("web track should convert");
        assert_eq!(song.title, "Song");
        assert_eq!(song.artist.as_deref(), Some("Artist"));
        assert_eq!(song.duration, 61.0);
        assert!(song.explicit);
        assert_eq!(song.online_info.and_then(|info| info.isrc).as_deref(), Some("ISRC"));
    }
}
