// The signed-in account's library: its playlists, a collection's songs, saved albums and the radio feed.

use folia_core::Track;
use serde_json::{Map, Value, json};

use super::account::object;
use super::eapi::{self, Client};
use super::{collection, tracks};
use crate::{Collection, CollectionDetail, CollectionKind, OmniError, RadioFeed};

const PLAYLIST_PAGE: u64 = 50;
/// `FAVORITE_ALBUMS_PAGE_SIZE`.
const ALBUM_PAGE: u64 = 50;
/// `song_detail` takes this many ids at a time.
const DETAIL_BATCH: usize = 500;

/// `user_playlist`, page after page: the account's own playlists and the ones it saved.
pub async fn user_playlists(client: &Client, user: &str) -> Result<Vec<Collection>, OmniError> {
    let mut all = Vec::new();
    let mut offset = 0;
    loop {
        let params = object(json!({ "uid": user, "limit": PLAYLIST_PAGE, "offset": offset, "includeVideo": true }));
        let answer = client.post("/api/user/playlist", params).await?;
        eapi::check(&answer.body)?;
        let rows = answer.body.get("playlist").and_then(Value::as_array).cloned().unwrap_or_default();
        let count = rows.len() as u64;
        for row in &rows {
            if let Some(mut found) = collection(row, CollectionKind::Playlist) {
                found.owned = row
                    .pointer("/creator/userId")
                    .and_then(Value::as_u64)
                    .map(|creator| creator.to_string())
                    .is_some_and(|creator| creator == user);
                all.push(found);
            }
        }
        let more = answer.body.get("more").and_then(Value::as_bool).unwrap_or(count == PLAYLIST_PAGE);
        if !more || count == 0 {
            return Ok(all);
        }
        offset += count;
    }
}

pub async fn collection_detail(client: &Client, collection: &Collection) -> Result<CollectionDetail, OmniError> {
    match collection.kind {
        CollectionKind::Playlist => playlist_detail(client, &collection.id).await,
        CollectionKind::Album => {
            let id = digits(&collection.id)?;
            let answer = client.post(&format!("/api/v1/album/{id}"), Map::new()).await?;
            eapi::check(&answer.body)?;
            // `album_detail_dynamic`: whether the account saved it.
            let state = client.post("/api/album/detail/dynamic", object(json!({ "id": id }))).await?;
            let subscribed = state.body.get("isSub").and_then(Value::as_bool);
            let published = answer.body.pointer("/album/publishTime").and_then(Value::as_i64).filter(|time| *time > 0);
            let artists = answer
                .body
                .pointer("/album/artists")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|artist| {
                    Some(folia_core::ArtistRef {
                        id: artist.get("id")?.as_u64().filter(|id| *id > 0)?.to_string(),
                        name: artist.get("name")?.as_str()?.to_owned(),
                    })
                })
                .collect();
            Ok(CollectionDetail {
                tracks: tracks(answer.body.get("songs")),
                subscribed,
                owner: None,
                published,
                artists,
            })
        }
        CollectionKind::DailySongs | CollectionKind::Cloud | CollectionKind::ListeningRank => {
            Ok(CollectionDetail { tracks: daily_songs(client).await?, ..CollectionDetail::default() })
        }
        CollectionKind::PersonalFm => {
            Ok(CollectionDetail { tracks: personal_fm(client).await?, ..CollectionDetail::default() })
        }
        CollectionKind::Artist => Err(OmniError::Unsupported("artists")),
    }
}

/// `playlist_subscribe` (`/api/playlist/subscribe` or `unsubscribe`) and `album_sub` (`/api/album/sub` or `unsub`).
pub async fn set_subscribed(client: &Client, collection: &Collection, subscribed: bool) -> Result<(), OmniError> {
    let path = match (collection.kind, subscribed) {
        (CollectionKind::Playlist, true) => "/api/playlist/subscribe",
        (CollectionKind::Playlist, false) => "/api/playlist/unsubscribe",
        (CollectionKind::Album, true) => "/api/album/sub",
        (CollectionKind::Album, false) => "/api/album/unsub",
        (CollectionKind::DailySongs | CollectionKind::Cloud | CollectionKind::ListeningRank | CollectionKind::PersonalFm | CollectionKind::Artist, _) => {
            return Err(OmniError::Response("this collection cannot be saved".to_owned()));
        }
    };
    let answer = client.post(path, object(json!({ "id": digits(&collection.id)? }))).await?;
    eapi::check(&answer.body)
}

/// `mutations`: the heart, the liked ids and the songs of the account's own playlists.
/// The `like` module of the reference API: `/api/radio/like`.
pub async fn like_song(client: &Client, song: &str, liked: bool) -> Result<(), OmniError> {
    let params = object(json!({ "alg": "itembased", "trackId": digits(song)?, "like": liked, "time": "3" }));
    let answer = client.post("/api/radio/like", params).await?;
    eapi::check(&answer.body)
}

/// `getLikedSongIds`, the `likelist` module of the reference API: `/api/song/like/get`.
pub async fn liked_song_ids(client: &Client, user: &str) -> Result<Vec<String>, OmniError> {
    let answer = client.post("/api/song/like/get", object(json!({ "uid": user }))).await?;
    eapi::check(&answer.body)?;
    Ok(answer
        .body
        .get("ids")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.as_u64().map(|id| id.to_string()).or_else(|| row.as_str().map(str::to_owned)))
                .collect()
        })
        .unwrap_or_default())
}

/// `updatePlaylistTracks`: `/api/playlist/manipulate/tracks`, ids as a JSON string.
pub async fn update_playlist_tracks(
    client: &Client,
    playlist: &str,
    tracks: &[String],
    add: bool,
) -> Result<(), OmniError> {
    let ids: Vec<&str> = tracks.iter().filter_map(|track| digits(track).ok()).collect();
    let pid = digits(playlist)?;
    let answer = manipulate_tracks(client, pid, add, &ids).await?;
    // The reference API sends the ids twice when the platform answers 512.
    if eapi::code_of(&answer.body) == 512 {
        let twice: Vec<&str> = ids.iter().chain(ids.iter()).copied().collect();
        let retry = manipulate_tracks(client, pid, add, &twice).await?;
        return eapi::check(&retry.body);
    }
    eapi::check(&answer.body)
}

/// `playlist_tracks`: `trackIds` is a JSON array of id strings.
async fn manipulate_tracks(client: &Client, pid: &str, add: bool, ids: &[&str]) -> Result<eapi::Answer, OmniError> {
    let params = object(json!({
        "op": if add { "add" } else { "del" },
        "pid": pid,
        "trackIds": json!(ids).to_string(),
        "imme": "true",
    }));
    client.post("/api/playlist/manipulate/tracks", params).await
}

/// `playlist_track_all`: the playlist's ids, then their songs in batches, in the playlist's order.
async fn playlist_detail(client: &Client, id: &str) -> Result<CollectionDetail, OmniError> {
    let answer = client.post("/api/v6/playlist/detail", object(json!({ "id": id, "n": 100000, "s": 8 }))).await?;
    eapi::check(&answer.body)?;
    let ids: Vec<u64> = answer
        .body
        .pointer("/playlist/trackIds")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(|row| row.get("id").and_then(Value::as_u64)).collect())
        .unwrap_or_default();
    let subscribed = answer.body.pointer("/playlist/subscribed").and_then(Value::as_bool);
    let owner = answer.body.pointer("/playlist/creator/userId").and_then(Value::as_u64).map(|id| id.to_string());
    let mut songs = Vec::with_capacity(ids.len());
    for batch in ids.chunks(DETAIL_BATCH) {
        let wanted: Vec<Value> = batch.iter().map(|id| json!({ "id": id })).collect();
        let answer =
            client.post("/api/v3/song/detail", object(json!({ "c": Value::Array(wanted).to_string() }))).await?;
        eapi::check(&answer.body)?;
        songs.extend(tracks(answer.body.get("songs")));
    }
    Ok(CollectionDetail {
        tracks: songs,
        subscribed: Some(subscribed.unwrap_or(false)),
        owner,
        published: None,
        ..Default::default()
    })
}

/// `album_sublist`, every page.
pub async fn favorite_albums(client: &Client) -> Result<Vec<Collection>, OmniError> {
    let mut all = Vec::new();
    let mut offset = 0;
    loop {
        let params = object(json!({ "limit": ALBUM_PAGE, "offset": offset, "total": true }));
        let answer = client.post("/api/album/sublist", params).await?;
        eapi::check(&answer.body)?;
        let rows = answer.body.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
        let count = rows.len() as u64;
        all.extend(rows.iter().filter_map(|row| collection(row, CollectionKind::Album)));
        let more = answer.body.get("hasMore").and_then(Value::as_bool).unwrap_or(false);
        if !more || count == 0 {
            return Ok(all);
        }
        offset += count;
    }
}

/// `getHomeFeed`: the three parts each succeed or fail alone; all three failing fails the feed.
pub async fn radio_feed(client: &Client, limit: u32) -> Result<RadioFeed, OmniError> {
    let fm = personal_fm(client).await;
    let daily = daily_songs(client).await;
    let recommended = recommended_playlists(client, limit).await;
    if let (Err(err), Err(_), Err(_)) = (&fm, &daily, &recommended) {
        return Err(OmniError::Response(err.to_string()));
    }
    let partial = fm.is_err() || daily.is_err() || recommended.is_err();
    for err in [fm.as_ref().err(), daily.as_ref().err(), recommended.as_ref().err()].into_iter().flatten() {
        tracing::warn!(error = err as &dyn std::error::Error, "netease home feed part failed");
    }
    Ok(RadioFeed {
        personal_fm: fm.unwrap_or_default(),
        daily_songs: daily.unwrap_or_default(),
        recommended: recommended.unwrap_or_default(),
        partial,
    })
}

/// `personal_fm`: NetEase hands out three songs at a time.
async fn personal_fm(client: &Client) -> Result<Vec<Track>, OmniError> {
    let answer = client.post("/api/v1/radio/get", Map::new()).await?;
    eapi::check(&answer.body)?;
    Ok(tracks(answer.body.get("data")))
}

/// The params `/personal/fm/mode` sends upstream: `mode` always, `submode` only for a scene pick.
/// The port's eapi channel passes them on the radio endpoint itself; an endpoint that cannot serve
/// a mode falls back to the plain batch exactly as upstream's instance-level fallback does.
pub(crate) fn personal_fm_mode_params(options: &crate::PersonalFmRequestOptions) -> Map<String, Value> {
    let mut params = Map::new();
    params.insert("mode".to_owned(), Value::from(options.mode.as_str()));
    if options.mode == "SCENE_RCMD" {
        if let Some(submode) = options.submode.as_deref().filter(|submode| !submode.is_empty()) {
            params.insert("submode".to_owned(), Value::from(submode));
        }
    }
    params
}

/// Upstream `recommendations.getPersonalFm(options)`: the default mode is the plain batch; a real
/// mode goes out with its params and falls back to the plain batch when the answer fails or comes
/// back empty, so a steered radio is never left empty by an instance that cannot serve the mode.
pub(crate) async fn personal_fm_batch(
    client: &Client,
    options: Option<&crate::PersonalFmRequestOptions>,
) -> Result<Vec<Track>, OmniError> {
    let steered = options.filter(|options| options.mode != "DEFAULT");
    let Some(options) = steered else {
        return personal_fm(client).await;
    };
    let answer = client.post("/api/v1/radio/get", personal_fm_mode_params(options)).await;
    let batch = answer
        .and_then(|answer| eapi::check(&answer.body).map(|_| tracks(answer.body.get("data"))))
        .unwrap_or_default();
    if !batch.is_empty() {
        return Ok(batch);
    }
    tracing::warn!(mode = %options.mode, "netease personal fm mode unanswered, falling back");
    personal_fm(client).await
}

/// `recommend_songs`.
pub(super) async fn daily_songs(client: &Client) -> Result<Vec<Track>, OmniError> {
    let answer = client.post("/api/v3/discovery/recommend/songs", Map::new()).await?;
    eapi::check(&answer.body)?;
    let list = answer.body.pointer("/data/dailySongs").or_else(|| answer.body.get("recommend"));
    Ok(tracks(list))
}

/// `personalized`: the recommended playlists.
async fn recommended_playlists(client: &Client, limit: u32) -> Result<Vec<Collection>, OmniError> {
    let params = object(json!({ "limit": limit, "total": true, "n": 1000 }));
    let answer = client.post("/api/personalized/playlist", params).await?;
    eapi::check(&answer.body)?;
    let rows = answer.body.get("result").and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(rows.iter().filter_map(|row| collection(row, CollectionKind::Playlist)).collect())
}

/// An id put into a path: digits only.
fn digits(id: &str) -> Result<&str, OmniError> {
    if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(id)
    } else {
        Err(OmniError::Response(format!("not a NetEase id: {id}")))
    }
}

#[cfg(test)]
mod personal_fm_mode_tests {
    use super::*;

    fn options(mode: &str, submode: Option<&str>) -> crate::PersonalFmRequestOptions {
        crate::PersonalFmRequestOptions { mode: mode.to_owned(), submode: submode.map(str::to_owned), station: None }
    }

    #[test]
    fn scene_pick_carries_mode_and_submode() {
        let params = personal_fm_mode_params(&options("SCENE_RCMD", Some("OCEAN")));
        assert_eq!(params.get("mode").and_then(Value::as_str), Some("SCENE_RCMD"));
        assert_eq!(params.get("submode").and_then(Value::as_str), Some("OCEAN"));
    }

    #[test]
    fn plain_mode_drops_the_submode() {
        // Upstream sets `submode` only for scene picks; a mode like FAMILIAR never carries one,
        // even if a stale selection somehow names a scene.
        let params = personal_fm_mode_params(&options("FAMILIAR", Some("OCEAN")));
        assert_eq!(params.get("mode").and_then(Value::as_str), Some("FAMILIAR"));
        assert!(params.get("submode").is_none());
    }

    #[test]
    fn scene_pick_without_a_scene_sends_no_submode() {
        let params = personal_fm_mode_params(&options("SCENE_RCMD", None));
        assert!(params.get("submode").is_none());
    }
}
