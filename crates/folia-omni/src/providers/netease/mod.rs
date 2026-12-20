// NetEase Cloud Music over eapi with the kept session: search, song URLs, lyrics, QR sign-in and the account's library.

mod account;
mod catalog;
mod eapi;
mod explore;
mod library;
mod ncbl;
mod report;

use folia_core::{AudioQuality, ChorusRange, OnlineId, Track};
use folia_lyrics::Format;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{
    Account, AudioSource, BoxFuture, Capabilities, Collection, CollectionDetail, CollectionKind, ExploreSection,
    LoginCode, LoginState, OmniError, Page, Provider, ProviderLyrics, RadioFeed,
};

const ID: &str = "netease";

pub struct Netease {
    client: eapi::Client,
    explore: std::sync::Mutex<explore::Memory>,
    /// `neteaseChorusRangesCache`: answers by song id, an empty one after a failed request too.
    chorus: std::sync::Mutex<std::collections::HashMap<String, Vec<ChorusRange>>>,
}

#[derive(Deserialize)]
struct SearchResponse {
    result: Option<SearchResult>,
}

#[derive(Deserialize)]
struct SearchResult {
    #[serde(default)]
    songs: Vec<Song>,
    #[serde(rename = "songCount")]
    song_count: Option<u64>,
}

/// A song in either of NetEase's shapes: `ar`/`al`/`dt`, or the older `artists`/`album`/`duration`.
#[derive(Deserialize)]
struct Song {
    id: u64,
    name: String,
    #[serde(default, alias = "artists")]
    ar: Vec<Named>,
    #[serde(alias = "album")]
    al: Option<Album>,
    #[serde(default, alias = "duration")]
    dt: u64,
}

#[derive(Deserialize)]
struct Named {
    id: Option<u64>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Album {
    id: Option<u64>,
    name: Option<String>,
    #[serde(rename = "picUrl")]
    pic_url: Option<String>,
}

#[derive(Deserialize)]
struct UrlResponse {
    #[serde(default)]
    data: Vec<UrlEntry>,
}

#[derive(Deserialize)]
struct UrlEntry {
    code: Option<i64>,
    fee: Option<i64>,
    url: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(rename = "freeTrialInfo")]
    free_trial: Option<serde_json::Value>,
    /// NetEase's ReplayGain-style track gain, in dB.
    gain: Option<f64>,
    /// The quality the answer actually carries when NetEase degrades silently.
    level: Option<String>,
    br: Option<u64>,
}

#[derive(Deserialize)]
struct LyricResponse {
    #[serde(rename = "pureMusic", default)]
    pure_music: bool,
    lrc: Option<LyricText>,
    tlyric: Option<LyricText>,
    romalrc: Option<LyricText>,
    yrc: Option<LyricText>,
}

#[derive(Deserialize)]
struct LyricText {
    lyric: Option<String>,
}

impl Netease {
    /// `searchAlbums` and `searchPlaylists`: cloudsearch types 10 and 1000. The collection
    /// walk stops on an empty row batch even when the count would otherwise leave room.
    async fn search_collections(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
        kind: CollectionKind,
    ) -> Result<Page<Collection>, OmniError> {
        let (search_type, rows_key, count_key) = match kind {
            CollectionKind::Album => (10, "albums", "albumCount"),
            CollectionKind::Playlist => (1000, "playlists", "playlistCount"),
            _ => return Err(OmniError::Unsupported("collection search kind")),
        };
        let params = json!({ "s": query, "type": search_type, "limit": limit, "offset": offset, "total": true });
        let response: Value = self.post("/api/cloudsearch/pc", params).await?;
        let result = response.get("result").unwrap_or(&Value::Null);
        let rows = result.get(rows_key).and_then(Value::as_array).cloned().unwrap_or_default();
        let len = rows.len() as u32;
        let items: Vec<Collection> = rows.iter().filter_map(|row| collection(row, kind)).collect();
        let count = result
            .get(count_key)
            .and_then(|value| {
                value.as_u64().or_else(|| value.as_str()?.parse().ok()).or_else(|| value.as_f64().map(|n| n as u64))
            })
            .filter(|count| *count != 0)
            .unwrap_or(u64::from(len));
        let (has_more, next_offset, total) = crate::netease_collection_search_page(offset, len, Some(count));
        Ok(Page { items, total: Some(total), has_more, next_offset })
    }

    pub fn new(http: reqwest::Client) -> Self {
        Self {
            client: eapi::Client::new(http),
            explore: std::sync::Mutex::default(),
            chorus: std::sync::Mutex::default(),
        }
    }

    /// Posts to the client API with the session, so signed-in songs resolve, and decodes a code-200 answer.
    async fn post<T: DeserializeOwned>(&self, path: &str, params: Value) -> Result<T, OmniError> {
        let answer = self.client.post(path, account::object(params)).await?;
        eapi::check(&answer.body)?;
        serde_json::from_value(answer.body).map_err(|err| OmniError::Response(err.to_string()))
    }
}

impl Provider for Netease {
    fn playback_reporting_ready(&self) -> bool {
        self.client.session().signed_in()
    }

    fn can_report_playback(&self, track: &Track) -> bool {
        report::eligible(track)
    }

    fn report_playback<'a>(
        &'a self,
        track: &'a Track,
        report: crate::PlaybackReport,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(report::send(self, track, report))
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "网易云音乐"
    }

    fn search_artists<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<crate::Artist>, OmniError>> {
        Box::pin(catalog::search(self, query, limit, offset))
    }

    fn artist_detail<'a>(&'a self, artist: &'a OnlineId) -> BoxFuture<'a, Result<crate::Artist, OmniError>> {
        Box::pin(catalog::detail(self, &artist.id))
    }

    fn artist_tracks<'a>(
        &'a self,
        artist: &'a OnlineId,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(catalog::songs(self, &artist.id, limit, offset))
    }

    fn artist_albums<'a>(
        &'a self,
        artist: &'a OnlineId,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(catalog::albums(self, &artist.id, limit, offset))
    }

    fn track_catalog<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Result<crate::TrackCatalog, OmniError>> {
        Box::pin(catalog::track_catalog(self, track))
    }

    fn album<'a>(&'a self, album: &'a OnlineId) -> BoxFuture<'a, Result<Collection, OmniError>> {
        Box::pin(catalog::album(self, &album.id))
    }

    fn lx_music_info(&self, track: &Track) -> Option<crate::lx::MusicInfo> {
        let mut info = crate::lx::MusicInfo::track("wy", track);
        info.data["songmid"] = json!(track.online.as_ref()?.id.parse::<u64>().ok()?);
        if let Some(album) = track.online_info.as_ref().and_then(|i| i.album_id.parse::<u64>().ok()) {
            info.data["albumId"] = json!(album);
        }
        Some(info)
    }

    fn search_songs<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move {
            let params = json!({ "s": query, "type": 1, "limit": limit, "offset": offset, "total": true });
            let response: SearchResponse = self.post("/api/cloudsearch/pc", params).await?;
            let result = response.result.unwrap_or(SearchResult { songs: Vec::new(), song_count: Some(0) });
            let items: Vec<Track> = result.songs.into_iter().map(track).collect();
            let (has_more, next_offset, total) =
                crate::netease_search_page(offset, items.len() as u32, result.song_count);
            Ok(Page { items, total: Some(total), has_more, next_offset })
        })
    }

    fn search_albums<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move { self.search_collections(query, limit, offset, CollectionKind::Album).await })
    }

    fn search_playlists<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move { self.search_collections(query, limit, offset, CollectionKind::Playlist).await })
    }

    fn playback_quality_ceiling(&self) -> Option<AudioQuality> {
        if self.client.session().vip == Some(true) { Some(AudioQuality::Hires) } else { Some(AudioQuality::Lossless) }
    }

    fn audio_source<'a>(
        &'a self,
        song: &'a OnlineId,
        quality: AudioQuality,
    ) -> BoxFuture<'a, Result<AudioSource, OmniError>> {
        Box::pin(async move {
            // `song_url_v1`, as `getSongUrl` asks for it. NetEase sometimes answers a lower tier
            // silently and sometimes answers none at all; walk down the tier chain in the second case.
            for candidate in quality_chain(quality) {
                let params =
                    json!({ "ids": format!("[{}]", song.id), "level": level(*candidate), "encodeType": "flac" });
                let response: UrlResponse = self.post("/api/song/enhance/player/url/v1", params).await?;
                let Some(entry) = response.data.into_iter().next() else { continue };
                if entry.code == Some(-110) && entry.fee == Some(1) {
                    return Err(OmniError::SubscriptionRequired);
                }
                let Some(url) = entry.url.as_ref().filter(|url| !url.is_empty()).cloned() else { continue };
                let extension =
                    entry.kind.as_ref().map(|kind| kind.to_ascii_lowercase()).unwrap_or_else(|| "mp3".to_owned());
                let gain = entry.gain.filter(|gain| gain.is_finite()).map(|gain| folia_core::ReplayGain {
                    track_db: Some(gain as f32),
                    album_db: None,
                    track_peak: None,
                    album_peak: None,
                });
                return Ok(AudioSource {
                    url: https(url),
                    extension,
                    preview: entry.free_trial.as_ref().is_some_and(|info| !info.is_null()),
                    clip_start_ms: None,
                    level: actual_level(&entry, *candidate),
                    replay_gain: gain,
                });
            }
            Err(OmniError::Unavailable)
        })
    }

    fn lyrics<'a>(&'a self, song: &'a OnlineId) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        Box::pin(async move {
            // `lyric_new`, as `getLyric` asks for it.
            let params =
                json!({ "id": song.id, "cp": false, "tv": 0, "lv": 0, "rv": 0, "kv": 0, "yv": 0, "ytv": 0, "yrv": 0 });
            let response: LyricResponse = self.post("/api/song/lyric/v1", params).await?;
            Ok(lyrics(response))
        })
    }

    /// `getNeteaseChorusRanges`: `/song/chorus`, kept per song.
    fn chorus_ranges<'a>(&'a self, song: &'a OnlineId) -> BoxFuture<'a, Result<Vec<ChorusRange>, OmniError>> {
        Box::pin(async move {
            let cache = || self.chorus.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(kept) = cache().get(&song.id) {
                return Ok(kept.clone());
            }
            let ids = Value::from(json!([song.id]).to_string());
            let ranges = match self.client.post("/api/song/chorus", account::object(json!({ "ids": ids }))).await {
                Ok(answer) => chorus_ranges(&answer.body),
                Err(err) => {
                    tracing::warn!(song = %song.id, error = &err as &dyn std::error::Error, "netease chorus ranges unavailable");
                    Vec::new()
                }
            };
            cache().insert(song.id.clone(), ranges.clone());
            Ok(ranges)
        })
    }

    fn login_code(&self) -> BoxFuture<'_, Result<LoginCode, OmniError>> {
        Box::pin(account::login_code(&self.client))
    }

    fn check_login<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<LoginState, OmniError>> {
        Box::pin(account::check_login(&self.client, key))
    }

    fn account(&self) -> BoxFuture<'_, Result<Option<Account>, OmniError>> {
        Box::pin(account::account(&self.client))
    }

    fn logout(&self) -> BoxFuture<'_, Result<(), OmniError>> {
        Box::pin(account::logout(&self.client))
    }

    fn session(&self) -> Option<String> {
        let session = self.client.session();
        if !session.signed_in() {
            return None;
        }
        serde_json::to_string(&session).ok()
    }

    fn set_session_update_hook(&self, hook: crate::SessionUpdateHook) {
        self.client.set_session_update_hook(hook);
    }

    fn restore_session(&self, saved: &str) -> Result<(), OmniError> {
        let session: eapi::Session =
            serde_json::from_str(saved).map_err(|err| OmniError::Response(format!("kept session: {err}")))?;
        self.client.set_session(session);
        Ok(())
    }

    fn user_playlists<'a>(&'a self, user: &'a str) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(library::user_playlists(&self.client, user))
    }

    fn collection_detail<'a>(
        &'a self,
        collection: &'a Collection,
    ) -> BoxFuture<'a, Result<CollectionDetail, OmniError>> {
        Box::pin(library::collection_detail(&self.client, collection))
    }

    fn set_subscribed<'a>(
        &'a self,
        collection: &'a Collection,
        subscribed: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(library::set_subscribed(&self.client, collection, subscribed))
    }

    fn favorite_albums(&self) -> BoxFuture<'_, Result<Vec<Collection>, OmniError>> {
        Box::pin(library::favorite_albums(&self.client))
    }

    fn radio_feed(&self, limit: u32) -> BoxFuture<'_, Result<RadioFeed, OmniError>> {
        Box::pin(library::radio_feed(&self.client, limit))
    }

    fn personal_fm<'a>(
        &'a self,
        options: Option<&'a crate::PersonalFmRequestOptions>,
    ) -> BoxFuture<'a, Result<Vec<crate::Track>, OmniError>> {
        Box::pin(library::personal_fm_batch(&self.client, options))
    }

    fn personal_fm_catalog(&self) -> crate::PersonalFmCatalogRef {
        crate::default_personal_fm_catalog_ref()
    }

    fn explore(&self) -> BoxFuture<'_, Result<Vec<ExploreSection>, OmniError>> {
        Box::pin(explore::first_page(&self.client, &self.explore))
    }

    /// `likes` and `playlistTrackMutations`; the account's liked list is `/api/song/like/list`.
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            likes: true,
            playlist_track_mutations: true,
            create_playlist: false,
            recommendations: true,
            personal_fm_modes: true,
            artist_search: true,
            album_search: true,
            playlist_search: true,
            artists: true,
            albums: true,
        }
    }

    fn like_song<'a>(&'a self, song: &'a OnlineId, liked: bool) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(library::like_song(&self.client, &song.id, liked))
    }

    fn liked_song_ids(&self) -> BoxFuture<'_, Result<Option<Vec<String>>, OmniError>> {
        Box::pin(async move {
            let account = account::account(&self.client).await?;
            let Some(account) = account else { return Ok(None) };
            library::liked_song_ids(&self.client, &account.id).await.map(Some)
        })
    }

    fn update_playlist_tracks<'a>(
        &'a self,
        playlist: &'a Collection,
        songs: &'a [OnlineId],
        add: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            let ids: Vec<String> = songs.iter().map(|song| song.id.clone()).collect();
            library::update_playlist_tracks(&self.client, &playlist.id, &ids, add).await
        })
    }

    /// `getSizedCoverUrl` for `126.net`: the query is replaced by `param=<px>y<px>`.
    fn sized_cover(&self, url: &str, px: u32) -> Option<String> {
        let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
        let host = rest.split('/').next()?;
        host.contains("126.net").then(|| format!("{}?param={px}y{px}", url.split(['?', '#']).next().unwrap_or(url)))
    }
}

/// Prefers word-timed YRC, falling back to LRC; translations and romanizations are LRC tracks.
/// Instrumentals only carry a placeholder line, so they get no lyrics.
/// The parsed lyrics; chorus detection reads the LRC (`mainLrc`), else the YRC.
fn lyrics(response: LyricResponse) -> Option<ProviderLyrics> {
    if response.pure_music {
        return None;
    }
    let text = |track: Option<LyricText>| track.and_then(|t| t.lyric).filter(|lyric| !lyric.trim().is_empty());
    let translation = text(response.tlyric).unwrap_or_default();
    let romanization = text(response.romalrc).unwrap_or_default();
    let (yrc, lrc) = (text(response.yrc), text(response.lrc));
    let parsed = match (&yrc, &lrc) {
        (Some(yrc), _) => folia_lyrics::parse(Format::Yrc, yrc, &translation, &romanization),
        (None, Some(lrc)) => folia_lyrics::parse(Format::detect(lrc), lrc, &translation, &romanization),
        (None, None) => return None,
    };
    (!parsed.lines.is_empty()).then_some(ProviderLyrics { is_pure_music: false, lyrics: parsed, source: lrc.or(yrc) })
}

/// `parseNeteaseChorusRanges`: `chorus` (or `data`) in milliseconds, kept when finite and not empty.
fn chorus_ranges(answer: &Value) -> Vec<ChorusRange> {
    if answer.get("code").and_then(Value::as_i64) != Some(200) {
        return Vec::new();
    }
    let rows = answer.get("chorus").filter(|rows| truthy(rows)).or_else(|| answer.get("data"));
    let seconds = |row: &Value, key: &str| row.get(key).and_then(Value::as_f64).unwrap_or(0.0) / 1000.0;
    rows.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| ChorusRange { start: seconds(row, "startTime"), end: seconds(row, "endTime") })
        .filter(|range| range.start.is_finite() && range.end.is_finite() && range.end > range.start)
        .collect()
}

/// JavaScript truthiness of a JSON value, for `a || b`.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn track(song: Song) -> Track {
    let online = OnlineId { provider: ID.to_owned(), id: song.id.to_string() };
    let artists: Vec<String> = song.ar.iter().filter_map(|artist| artist.name.clone()).collect();
    let references = song
        .ar
        .into_iter()
        .filter_map(|artist| {
            Some(folia_core::ArtistRef {
                id: artist.id.filter(|id| *id > 0).map(|id| id.to_string()).unwrap_or_default(),
                name: artist.name?,
            })
        })
        .collect();
    let album = song.al;
    Track {
        id: online.track_id(),
        title: song.name,
        artist: (!artists.is_empty()).then(|| artists.join(" / ")),
        album: album.as_ref().and_then(|album| album.name.clone()),
        online_info: Some(folia_core::OnlineTrackInfo {
            artists: references,
            album_id: album
                .as_ref()
                .and_then(|a| a.id)
                .filter(|id| *id > 0)
                .map(|id| id.to_string())
                .unwrap_or_default(),
            ..Default::default()
        }),
        cover_url: album.and_then(|album| album.pic_url).map(https),
        duration: song.dt as f64 / 1000.0,
        online: Some(online),
        ..Track::default()
    }
}

/// The songs of a JSON list, skipping rows that are not songs.
fn tracks(list: Option<&Value>) -> Vec<Track> {
    list.and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(|row| Song::deserialize(row).ok()).map(track).collect())
        .unwrap_or_default()
}

/// A playlist or album row: `coverImgUrl`/`picUrl`, `trackCount`/`size`, the creator or the artists.
pub(crate) fn collection(row: &Value, kind: CollectionKind) -> Option<Collection> {
    let id = match row.get("id")? {
        Value::Number(number) => number.to_string(),
        Value::String(text) if !text.is_empty() => text.clone(),
        _ => return None,
    };
    let text = |key: &str| row.get(key).and_then(Value::as_str).filter(|value| !value.is_empty()).map(str::to_owned);
    let name = text("name")?;
    let artists: Vec<String> = row
        .get("artists")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter().filter_map(|artist| artist.get("name").and_then(Value::as_str)).map(str::to_owned).collect()
        })
        .unwrap_or_default();
    let singular = row.pointer("/artist/name").and_then(Value::as_str).map(str::to_owned);
    let creator = row.pointer("/creator/nickname").and_then(Value::as_str).map(str::to_owned);
    let count = row.get("trackCount").or_else(|| row.get("size")).and_then(Value::as_u64);
    Some(Collection {
        updated_at: None,
        tracks_updated_at: None,
        album_count: None,
        provider: ID.to_owned(),
        id,
        kind,
        name,
        cover_url: text("coverUrl").or_else(|| text("coverImgUrl")).or_else(|| text("picUrl")).map(https),
        track_count: count.and_then(|count| u32::try_from(count).ok()),
        creator: if artists.is_empty() { singular.or(creator) } else { Some(artists.join(", ")) },
        description: text("description")
            .or_else(|| text("briefDesc"))
            .or_else(|| text("briefDescription"))
            .or_else(|| text("copywriter")),
        published: row
            .get("publishTime")
            .or_else(|| row.get("publishedAt"))
            .and_then(Value::as_i64)
            .filter(|time| *time > 0),
        play_count: row.get("playCount").or_else(|| row.get("playcount")).and_then(Value::as_u64),
        owned: false,
        rank_range: None,
    })
}

fn https(url: String) -> String {
    url.strip_prefix("http://").map(|rest| format!("https://{rest}")).unwrap_or(url)
}

/// NetEase's quality descent for a request: never above the requested tier, then the nearest lower
/// playable tier. `ultra` has no NetEase counterpart and is resolved to `high` before this is called.
fn quality_chain(quality: AudioQuality) -> &'static [AudioQuality] {
    match quality {
        AudioQuality::Standard => &[AudioQuality::Standard],
        AudioQuality::High | AudioQuality::Ultra => &[AudioQuality::High, AudioQuality::Standard],
        AudioQuality::Lossless => &[AudioQuality::Lossless, AudioQuality::High, AudioQuality::Standard],
        AudioQuality::Hires => {
            &[AudioQuality::Hires, AudioQuality::Lossless, AudioQuality::High, AudioQuality::Standard]
        }
    }
}

/// The tier NetEase says the file is, else the tier implied by its bitrate, else the requested one.
fn actual_level(entry: &UrlEntry, requested: AudioQuality) -> AudioQuality {
    match entry.level.as_deref() {
        Some("hires") => return AudioQuality::Hires,
        Some("lossless") => return AudioQuality::Lossless,
        Some("exhigh" | "higher") => return AudioQuality::High,
        Some("standard") => return AudioQuality::Standard,
        _ => {}
    }
    match entry.br.unwrap_or(0) {
        1_200_000.. => AudioQuality::Hires,
        500_000..=1_199_999 => AudioQuality::Lossless,
        200_000..=499_999 => AudioQuality::High,
        1..=199_999 => AudioQuality::Standard,
        _ => requested,
    }
}

/// `getSongUrl`'s `level` for each quality (`mapQuality`).
fn level(quality: AudioQuality) -> &'static str {
    match quality {
        AudioQuality::Standard => "standard",
        AudioQuality::High => "exhigh",
        other => other.id(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_fallback_never_exceeds_the_requested_tier() {
        assert_eq!(
            quality_chain(AudioQuality::Hires),
            [AudioQuality::Hires, AudioQuality::Lossless, AudioQuality::High, AudioQuality::Standard]
        );
        assert_eq!(quality_chain(AudioQuality::High), [AudioQuality::High, AudioQuality::Standard]);
        assert_eq!(level(AudioQuality::High), "exhigh");
    }

    #[test]
    fn returned_level_and_gain_are_read_from_the_answer() {
        let entry: UrlEntry = serde_json::from_value(json!({
            "url":"https://music.163.test/song.flac", "type":"flac", "level":"lossless", "br":900000, "gain":-4.5
        }))
        .unwrap();
        assert_eq!(actual_level(&entry, AudioQuality::Hires), AudioQuality::Lossless);
        assert!(entry.gain.is_some_and(|gain| (gain + 4.5).abs() < f64::EPSILON));
        let degraded: UrlEntry = serde_json::from_value(json!({"url":"https://x","type":"mp3","br":320000})).unwrap();
        assert_eq!(actual_level(&degraded, AudioQuality::Lossless), AudioQuality::High);
    }
}
