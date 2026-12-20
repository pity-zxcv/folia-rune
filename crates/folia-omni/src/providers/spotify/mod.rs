// Spotify: PKCE sign-in in the browser, pathfinder and spclient for the catalogue, librespot for the audio files.

mod api;
mod audio;
mod catalog;
mod library;
mod signin;

use folia_core::{ArtistRef, AudioQuality, OnlineId, OnlineTrackInfo, Track};
use serde_json::Value;

use crate::ProviderLyrics;
use crate::{
    Account, AudioSource, BoxFuture, Capabilities, Collection, CollectionDetail, CollectionKind, ExploreSection,
    LoginCode, LoginState, OmniError, Page, Provider, QrContent, RadioFeed, StreamingAudioFile,
};

const ID: &str = "spotify";

pub struct Spotify {
    client: api::Client,
    attempt: std::sync::Mutex<Option<signin::Attempt>>,
    player: audio::Player,
    rng: ring::rand::SystemRandom,
    searches: library::SearchWalks,
    catalog_searches: catalog::SharedSearches,
}

impl Spotify {
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            client: api::Client::new(http),
            attempt: std::sync::Mutex::default(),
            player: audio::Player::default(),
            rng: ring::rand::SystemRandom::new(),
            searches: library::SearchWalks::new(),
            catalog_searches: catalog::SharedSearches::new(),
        }
    }

    fn attempt(&self) -> std::sync::MutexGuard<'_, Option<signin::Attempt>> {
        self.attempt.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn premium_token(&self) -> Result<String, OmniError> {
        let (session, generation) = self.client.session_with_generation().ok_or(OmniError::SignedOut)?;
        if session.user.premium == Some(false) {
            return Err(OmniError::SubscriptionRequired);
        }
        let account_id = session.user.id.clone();
        let known = session.user.premium;
        let token = self.client.access_token_in_generation(false, generation).await?;
        if known == Some(true) {
            return Ok(token);
        }
        let state = library::product_state(&self.client, Some(&token)).await?;
        let premium = library::product_state_is_premium(&state);
        if !self.client.update_premium_if_generation(generation, &account_id, premium) {
            return Err(OmniError::SignedOut);
        }
        if !premium {
            return Err(OmniError::SubscriptionRequired);
        }
        Ok(token)
    }
}

impl Provider for Spotify {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "Spotify"
    }

    fn search_artists<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<crate::Artist>, OmniError>> {
        Box::pin(catalog::search(&self.client, &self.catalog_searches, query, limit, offset))
    }

    fn artist_detail<'a>(&'a self, artist: &'a OnlineId) -> BoxFuture<'a, Result<crate::Artist, OmniError>> {
        Box::pin(catalog::detail(&self.client, &artist.id))
    }

    fn artist_tracks<'a>(
        &'a self,
        artist: &'a OnlineId,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(catalog::songs(&self.client, &artist.id, limit, offset))
    }

    fn track_catalog<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Result<crate::TrackCatalog, OmniError>> {
        Box::pin(catalog::references(&self.client, track))
    }

    fn artist_albums<'a>(
        &'a self,
        artist: &'a OnlineId,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(catalog::albums(&self.client, &artist.id, limit, offset))
    }

    fn album<'a>(&'a self, album: &'a OnlineId) -> BoxFuture<'a, Result<Collection, OmniError>> {
        Box::pin(catalog::album(&self.client, &album.id))
    }

    fn search_songs<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(library::search_shared(
            &self.client,
            &self.searches,
            Some(&self.catalog_searches),
            query,
            limit,
            offset,
        ))
    }

    /// Spotify's files are encrypted on its CDN: they come whole from `audio_file`.
    fn audio_source<'a>(
        &'a self,
        _song: &'a OnlineId,
        _quality: AudioQuality,
    ) -> BoxFuture<'a, Result<AudioSource, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("a direct audio address")) })
    }

    fn playback_quality_ceiling(&self) -> Option<AudioQuality> {
        let session = self.client.session()?;
        match session.user.premium {
            Some(false) => None,
            _ => Some(AudioQuality::High),
        }
    }

    /// Spotify tells only 160 and 320 kbit/s apart; anything above `high` is asked for as `high`.
    fn audio_quality_levels(&self) -> &'static [AudioQuality] {
        &[AudioQuality::Standard, AudioQuality::High]
    }

    /// `audio`: for Premium accounts only, decrypted progressively instead of buffered whole.
    fn streaming_audio_file<'a>(
        &'a self,
        song: &'a OnlineId,
        quality: AudioQuality,
    ) -> Option<BoxFuture<'a, Result<StreamingAudioFile, OmniError>>> {
        Some(Box::pin(async move {
            let token = self.premium_token().await?;
            self.player.stream(&token, &song.id, quality).await
        }))
    }

    fn track_isrc<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Result<Option<String>, OmniError>> {
        let inline = track.online_info.as_ref().and_then(|info| info.isrc.clone());
        let song = track.online.clone().filter(|online| online.provider == ID);
        Box::pin(async move {
            if inline.is_some() {
                return Ok(inline);
            }
            let Some(song) = song else { return Ok(None) };
            let (_, generation) = self.client.session_with_generation().ok_or(OmniError::SignedOut)?;
            let token = self.client.access_token_in_generation(false, generation).await?;
            self.player.track_isrc(&token, &song.id).await
        })
    }

    fn lyrics<'a>(&'a self, song: &'a OnlineId) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        Box::pin(library::lyrics(&self.client, &song.id))
    }

    /// `login_start`: the authorize page, answered on the loopback port.
    fn login_code(&self) -> BoxFuture<'_, Result<LoginCode, OmniError>> {
        Box::pin(async move {
            self.attempt().take();
            let attempt = signin::start(&self.rng)?;
            self.client.bump_generation();
            let code = LoginCode { key: attempt.key.clone(), content: QrContent::Browser(attempt.page.clone()) };
            *self.attempt() = Some(attempt);
            Ok(code)
        })
    }

    /// `login_check`: the caught code is exchanged and the account read before the sign-in counts.
    fn check_login<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<LoginState, OmniError>> {
        Box::pin(async move {
            let generation = self.client.generation();
            let (outcome, verifier) = {
                let attempt = self.attempt();
                let Some(current) = attempt.as_ref().filter(|attempt| attempt.key == key) else {
                    return Ok(LoginState::Expired);
                };
                if std::time::Instant::now() >= current.until {
                    drop(attempt);
                    self.attempt().take();
                    return Ok(LoginState::Expired);
                }
                let outcome = current.outcome.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                (outcome, current.verifier.clone())
            };
            match outcome {
                None => Ok(LoginState::Waiting),
                Some(signin::Outcome::Error(reason)) => {
                    self.attempt().take();
                    Ok(LoginState::Failed { code: 0, message: Some(reason) })
                }
                Some(signin::Outcome::Code(code)) => {
                    self.attempt().take();
                    let tokens = signin::exchange(&self.client.http, &code, &verifier).await?;
                    let user = library::read_account(&self.client, Some(&tokens.access_token)).await?;
                    if !self.client.set_session_if_generation(generation, api::Session { tokens, user }) {
                        tracing::info!("spotify sign-in discarded after the account changed");
                        return Ok(LoginState::Expired);
                    }
                    self.player.clear().await;
                    tracing::info!("spotify sign-in confirmed");
                    Ok(LoginState::Confirmed)
                }
            }
        })
    }

    fn account(&self) -> BoxFuture<'_, Result<Option<Account>, OmniError>> {
        Box::pin(library::account(&self.client))
    }

    /// `logout`: the sign-in and the audio session go; nothing is sent.
    fn logout(&self) -> BoxFuture<'_, Result<(), OmniError>> {
        Box::pin(async move {
            self.attempt().take();
            self.client.set_session(None);
            self.player.clear().await;
            Ok(())
        })
    }

    fn session(&self) -> Option<String> {
        serde_json::to_string(&self.client.session()?).ok()
    }

    fn set_session_update_hook(&self, hook: crate::SessionUpdateHook) {
        self.client.set_session_update_hook(hook);
    }

    fn restore_session(&self, saved: &str) -> Result<(), OmniError> {
        let session: api::Session =
            serde_json::from_str(saved).map_err(|err| OmniError::Response(format!("kept session: {err}")))?;
        self.client.set_session(Some(session));
        Ok(())
    }

    fn user_playlists<'a>(&'a self, _user: &'a str) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(library::user_playlists(&self.client))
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

    fn explore(&self) -> BoxFuture<'_, Result<Vec<ExploreSection>, OmniError>> {
        Box::pin(library::explore(&self.client))
    }

    /// `likes`, `playlistTrackMutations` and `mutations.createPlaylist`.
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            album_search: false,
            playlist_search: false,
            likes: true,
            playlist_track_mutations: true,
            create_playlist: true,
            recommendations: true,
            personal_fm_modes: false,
            artist_search: true,
            artists: true,
            albums: true,
        }
    }

    fn like_song<'a>(&'a self, song: &'a OnlineId, liked: bool) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(library::like_song(&self.client, &song.id, liked))
    }

    fn liked_song_ids(&self) -> BoxFuture<'_, Result<Option<Vec<String>>, OmniError>> {
        Box::pin(async move { library::liked_song_ids(&self.client).await.map(Some) })
    }

    fn update_playlist_tracks<'a>(
        &'a self,
        playlist: &'a Collection,
        songs: &'a [OnlineId],
        add: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            if !add {
                return Err(OmniError::Unsupported("removing songs from a Spotify playlist"));
            }
            let ids: Vec<String> = songs.iter().map(|song| song.id.clone()).collect();
            library::add_to_playlist(&self.client, &playlist.id, &ids).await
        })
    }

    fn create_playlist(&self, name: &str) -> BoxFuture<'_, Result<Collection, OmniError>> {
        let name = name.to_owned();
        Box::pin(async move { library::create_playlist(&self.client, &name).await })
    }

    fn sized_cover(&self, _url: &str, _px: u32) -> Option<String> {
        None
    }
}

/// `spotifyId`: the 22 base62 characters of a `spotify:<kind>:` URI.
fn spotify_id(uri: &str, kind: &str) -> Option<String> {
    let id = uri.rsplit_once(&format!("{kind}:")).map(|(_, id)| id)?;
    (id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| id.to_owned())
}

/// `pictureOf`: the widest source.
fn picture(sources: Option<&Value>) -> Option<String> {
    sources?
        .as_array()?
        .iter()
        .filter(|source| source.get("url").and_then(Value::as_str).is_some())
        .max_by_key(|source| source.get("width").and_then(Value::as_u64).unwrap_or(0))
        .and_then(|source| source.get("url").and_then(Value::as_str))
        .map(str::to_owned)
}

fn artists(rows: Option<&Value>) -> Vec<String> {
    rows.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.pointer("/profile/name").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

fn artist_refs(rows: Option<&Value>) -> Vec<ArtistRef> {
    rows.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some(ArtistRef {
                id: row
                    .get("uri")
                    .and_then(Value::as_str)
                    .and_then(|uri| spotify_id(uri, "artist"))
                    .unwrap_or_default(),
                name: row.pointer("/profile/name")?.as_str()?.to_owned(),
            })
        })
        .collect()
}

fn external_isrc(track: &Value) -> Option<String> {
    let external = track.get("externalIds").or_else(|| track.get("external_ids"))?;
    if let Some(isrc) = external.get("isrc").and_then(Value::as_str).filter(|id| !id.trim().is_empty()) {
        return Some(isrc.to_owned());
    }
    let rows = external.as_array().or_else(|| external.get("items").and_then(Value::as_array));
    rows.into_iter().flatten().find_map(|row| {
        let kind = row
            .get("type")
            .or_else(|| row.get("external_type"))
            .or_else(|| row.get("externalType"))
            .and_then(Value::as_str)?;
        if !kind.eq_ignore_ascii_case("isrc") {
            return None;
        }
        row.get("id")
            .or_else(|| row.get("value"))
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .map(str::to_owned)
    })
}

/// `spotifySongOf`.
fn song_of(track: &Value) -> Option<Track> {
    if track.get("__typename").and_then(Value::as_str).is_some_and(|kind| kind != "Track") {
        return None;
    }
    let id = spotify_id(track.get("uri").and_then(Value::as_str)?, "track")?;
    let name = track.get("name").and_then(Value::as_str).filter(|name| !name.is_empty())?;
    let mut names = artists(track.pointer("/artists/items"));
    if names.is_empty() {
        names = artists(track.pointer("/firstArtist/items"));
        names.extend(artists(track.pointer("/otherArtists/items")));
    }
    let mut refs = artist_refs(track.pointer("/artists/items"));
    if refs.is_empty() {
        refs = artist_refs(track.pointer("/firstArtist/items"));
        refs.extend(artist_refs(track.pointer("/otherArtists/items")));
    }
    let album = track.get("albumOfTrack").unwrap_or(&Value::Null);
    let ms = track
        .pointer("/duration/totalMilliseconds")
        .or_else(|| track.pointer("/trackDuration/totalMilliseconds"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let explicit = track
        .pointer("/contentRating/label")
        .and_then(Value::as_str)
        .is_some_and(|label| label.eq_ignore_ascii_case("explicit"));
    let online = OnlineId { provider: ID.to_owned(), id };
    Some(Track {
        id: online.track_id(),
        title: name.to_owned(),
        artist: (!names.is_empty()).then(|| names.join(" / ")),
        album: album.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned),
        cover_url: picture(album.pointer("/coverArt/sources")),
        duration: ms.max(0.0) / 1000.0,
        explicit,
        online: Some(online),
        online_info: Some(OnlineTrackInfo {
            isrc: external_isrc(track),
            artists: refs,
            album_id: album
                .get("uri")
                .and_then(Value::as_str)
                .and_then(|uri| spotify_id(uri, "album"))
                .unwrap_or_default(),
            ..Default::default()
        }),
        ..Track::default()
    })
}

/// `spotifyPlaylistOf`.
fn playlist_of(list: &Value) -> Option<Collection> {
    if list.get("__typename").and_then(Value::as_str).is_some_and(|kind| kind != "Playlist") {
        return None;
    }
    let id = spotify_id(list.get("uri").and_then(Value::as_str)?, "playlist")?;
    Some(Collection {
        updated_at: None,
        tracks_updated_at: None,
        album_count: None,
        provider: ID.to_owned(),
        id,
        kind: CollectionKind::Playlist,
        name: list.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
        cover_url: picture(list.pointer("/images/items/0/sources")),
        track_count: list.pointer("/content/totalCount").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()),
        creator: list.pointer("/ownerV2/data/name").and_then(Value::as_str).map(str::to_owned),
        description: list.get("description").and_then(Value::as_str).map(plain_text).filter(|text| !text.is_empty()),
        published: None,
        play_count: None,
        owned: list.pointer("/currentUserCapabilities/canEditItems").and_then(Value::as_bool).unwrap_or(false),
        rank_range: None,
    })
}

/// `spotifyAlbumOf`.
fn album_of(album: &Value) -> Option<Collection> {
    if album.get("__typename").and_then(Value::as_str).is_some_and(|kind| kind != "Album") {
        return None;
    }
    let id = spotify_id(album.get("uri").and_then(Value::as_str)?, "album")?;
    let names = artists(album.pointer("/artists/items"));
    let count =
        album.pointer("/tracksV2/totalCount").or_else(|| album.pointer("/tracks/totalCount")).and_then(Value::as_u64);
    Some(Collection {
        updated_at: None,
        tracks_updated_at: None,
        album_count: None,
        provider: ID.to_owned(),
        id,
        kind: CollectionKind::Album,
        name: album.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
        cover_url: picture(album.pointer("/coverArt/sources")),
        track_count: count.and_then(|n| u32::try_from(n).ok()),
        creator: (!names.is_empty()).then(|| names.join(", ")),
        description: None,
        published: None,
        play_count: None,
        owned: false,
        rank_range: None,
    })
}

/// `plainText`: tags dropped, the common entities read.
fn plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    [("&amp;", "&"), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#x27;", "'"), ("&#39;", "'")]
        .iter()
        .fold(out, |text, (entity, plain)| text.replace(entity, plain))
}

#[cfg(test)]
mod tests {
    use super::*;
    use api::test_support::json_server;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn spotify(client: api::Client) -> Spotify {
        Spotify {
            client,
            attempt: std::sync::Mutex::default(),
            player: audio::Player::default(),
            rng: ring::rand::SystemRandom::new(),
            searches: library::SearchWalks::new(),
            catalog_searches: catalog::SharedSearches::new(),
        }
    }

    fn sign_in(client: &api::Client, premium: Option<bool>) {
        client.set_session(Some(api::Session {
            tokens: api::Tokens {
                access_token: "access".to_owned(),
                refresh_token: "refresh".to_owned(),
                expires_at: api::now_millis() + 3_600_000,
            },
            user: api::User { id: "user".to_owned(), nickname: "User".to_owned(), avatar_url: None, premium },
        }));
    }

    fn client_with_plan(plan_url: String) -> api::Client {
        api::Client::with_urls(
            crate::test_reqwest_client(),
            "http://127.0.0.1:9/".to_owned(),
            plan_url,
            "http://127.0.0.1:9/".to_owned(),
        )
    }

    #[test]
    fn catalog_track_metadata_reads_isrc_in_either_external_id_shape() {
        let row = serde_json::json!({"externalIds": [{"type": "isrc", "id": "USRC12345678"}]});
        assert_eq!(external_isrc(&row).as_deref(), Some("USRC12345678"));
        let row = serde_json::json!({"external_ids": {"isrc": "USRC19999999"}});
        assert_eq!(external_isrc(&row).as_deref(), Some("USRC19999999"));
    }

    #[tokio::test]
    async fn an_unknown_plan_is_refetched_and_a_free_answer_is_rejected() -> TestResult {
        let plan_server = json_server(false, |_, _| (200, serde_json::json!({ "catalogue": "free" })))?;
        let client = client_with_plan(plan_server.url.clone());
        sign_in(&client, None);
        let spotify = spotify(client);
        let result = spotify.premium_token().await;
        assert!(matches!(result, Err(OmniError::SubscriptionRequired)));
        assert_eq!(plan_server.request_count(), 1, "the unknown plan must be read again before any audio connection");
        assert_eq!(spotify.client.session().and_then(|session| session.user.premium), Some(false));
        Ok(())
    }

    #[tokio::test]
    async fn an_unknown_plan_that_proves_premium_is_kept_for_the_same_account() -> TestResult {
        let plan_server = json_server(false, |_, _| (200, serde_json::json!({ "catalogue": "premium" })))?;
        let client = client_with_plan(plan_server.url.clone());
        sign_in(&client, None);
        let spotify = spotify(client);
        let token = spotify.premium_token().await?;
        assert_eq!(token, "access");
        assert_eq!(spotify.client.session().and_then(|session| session.user.premium), Some(true));
        Ok(())
    }

    #[tokio::test]
    async fn account_reading_does_not_turn_a_product_state_failure_into_an_unknown_plan() -> TestResult {
        let profile_server = json_server(false, |_, _| {
            (200, serde_json::json!({ "data": { "me": { "profile": { "username": "user", "name": "User" } } } }))
        })?;
        let plan_server = json_server(false, |_, _| (500, serde_json::json!({})))?;
        let client = api::Client::with_urls(
            crate::test_reqwest_client(),
            profile_server.url.clone(),
            plan_server.url.clone(),
            "http://127.0.0.1:9/".to_owned(),
        );
        sign_in(&client, Some(true));
        let result = library::read_account(&client, None).await;
        assert!(result.is_err(), "a failed plan read must fail closed instead of becoming None");
        assert_eq!(plan_server.request_count(), 1);
        Ok(())
    }
}
