mod catalog;
mod client;
mod library;
mod playback;
mod types;

pub use types::{
    MusicFolder, NavidromeArtistCard, NavidromeCapabilities, NavidromeConnection, NavidromeHifiStream,
    NavidromeHomeData, NavidromeLicense, NavidromeServerProfile, NavidromeUserProfile, OpenSubsonicExtension,
};

use folia_core::{AudioQuality, OnlineId, Track};

use crate::catalog::Artist;
use crate::{
    Account, AudioSource, Capabilities, Collection, CollectionDetail, CollectionKind, LoginCode, LoginState, OmniError,
    Page, PlaybackReport, Provider, ProviderLyrics, RadioFeed,
};

// The self-hosted Subsonic-compatible provider. It is an independent source, not one of the QR sign-in platforms.

pub(crate) struct Navidrome {
    client: client::NavidromeClient,
}

impl Navidrome {
    pub fn new(http: reqwest::Client) -> Self {
        Self { client: client::NavidromeClient::new(http) }
    }

    /// Tests the connection and, only after `ping` succeeds, adopts the session in memory.
    pub async fn connect(&self, connection: NavidromeConnection) -> Result<NavidromeServerProfile, OmniError> {
        self.client.test_and_set_session(connection).await
    }

    pub async fn server_profile(&self) -> Result<NavidromeServerProfile, OmniError> {
        self.client.server_profile().await
    }

    pub fn configured(&self) -> bool {
        self.client.configured()
    }

    pub fn connection(&self) -> Option<NavidromeConnection> {
        self.client.session()
    }

    /// The original five-section home overview.
    pub async fn home(&self) -> Result<NavidromeHomeData, OmniError> {
        library::home(&self.client).await
    }

    /// Credentialed original-file stream for the HiFi engine. The URL stays inside the Omni/HiFi
    /// process boundary and is never written to playback logs or mpv argv.
    pub async fn hifi_stream(&self, song_id: &str) -> Result<NavidromeHifiStream, OmniError> {
        let song = playback::song(&self.client, song_id).await?;
        let url = self.client.stream_url(&song.id, Some("raw"))?;
        let file_name =
            song.suffix.as_deref().filter(|suffix| !suffix.is_empty()).map(|suffix| format!("{}.{}", song.id, suffix));
        Ok(NavidromeHifiStream {
            url,
            file_name,
            suffix: song.suffix,
            content_type: song.content_type,
            bit_rate: song.bit_rate,
            bit_depth: song.bit_depth,
            sampling_rate: song.sampling_rate,
            channel_count: song.channel_count,
        })
    }
}

impl Provider for Navidrome {
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn playback_reporting_ready(&self) -> bool {
        self.client.configured()
    }

    fn can_report_playback(&self, track: &Track) -> bool {
        self.client.configured() && track.online.as_ref().is_some_and(|song| song.provider == catalog::ID)
    }

    fn report_playback<'a>(
        &'a self,
        track: &'a Track,
        report: PlaybackReport,
    ) -> crate::BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move { library::report_playback(&self.client, track, report).await })
    }

    fn id(&self) -> &'static str {
        catalog::ID
    }

    fn display_name(&self) -> &'static str {
        "Navidrome"
    }

    fn availability_configured(&self) -> bool {
        self.client.configured()
    }

    fn search_songs<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> crate::BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move { catalog::search_songs(&self.client, query, limit, offset).await })
    }

    fn search_artists<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> crate::BoxFuture<'a, Result<Page<Artist>, OmniError>> {
        Box::pin(async move { catalog::search_artists(&self.client, query, limit, offset).await })
    }

    fn search_albums<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> crate::BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move { catalog::search_albums(&self.client, query, limit, offset).await })
    }

    fn search_playlists<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> crate::BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move { library::search_playlists(&self.client, query, limit, offset).await })
    }

    fn artist_detail<'a>(&'a self, artist: &'a OnlineId) -> crate::BoxFuture<'a, Result<Artist, OmniError>> {
        Box::pin(async move { library::artist_detail(&self.client, artist).await })
    }

    fn artist_tracks<'a>(
        &'a self,
        artist: &'a OnlineId,
        limit: u32,
        offset: u32,
    ) -> crate::BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move { library::artist_tracks(&self.client, artist, limit, offset).await })
    }

    fn artist_albums<'a>(
        &'a self,
        artist: &'a OnlineId,
        limit: u32,
        offset: u32,
    ) -> crate::BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move { library::artist_albums(&self.client, artist, limit, offset).await })
    }

    fn album<'a>(&'a self, album: &'a OnlineId) -> crate::BoxFuture<'a, Result<Collection, OmniError>> {
        Box::pin(async move {
            if album.provider != catalog::ID {
                return Err(OmniError::Unsupported("an album from another provider"));
            }
            let raw = catalog::album(&self.client, &album.id).await?;
            let config = self.client.config()?;
            catalog::album_collection(&self.client, &config, &raw)
                .ok_or(OmniError::Response("album missing".to_owned()))
        })
    }

    fn audio_source<'a>(
        &'a self,
        song: &'a OnlineId,
        _quality: AudioQuality,
    ) -> crate::BoxFuture<'a, Result<AudioSource, OmniError>> {
        Box::pin(async move { playback::audio_source(&self.client, song).await })
    }

    fn lyrics<'a>(&'a self, song: &'a OnlineId) -> crate::BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        Box::pin(async move { playback::lyrics(&self.client, song).await })
    }

    fn login_code(&self) -> crate::BoxFuture<'_, Result<LoginCode, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("Navidrome QR sign-in")) })
    }

    fn check_login<'a>(&'a self, _key: &'a str) -> crate::BoxFuture<'a, Result<LoginState, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("Navidrome QR sign-in")) })
    }

    fn account(&self) -> crate::BoxFuture<'_, Result<Option<Account>, OmniError>> {
        Box::pin(async move {
            if !self.client.configured() {
                return Ok(None);
            }
            library::account(&self.client).await.map(Some)
        })
    }

    fn logout(&self) -> crate::BoxFuture<'_, Result<(), OmniError>> {
        Box::pin(async {
            self.client.set_session(None);
            Ok(())
        })
    }

    fn session(&self) -> Option<String> {
        self.client.session().and_then(|session| serde_json::to_string(&session).ok())
    }

    fn restore_session(&self, saved: &str) -> Result<(), OmniError> {
        let session: NavidromeConnection = serde_json::from_str(saved).map_err(|_| OmniError::SessionVault)?;
        self.client.set_session(Some(session));
        Ok(())
    }

    fn user_playlists<'a>(&'a self, _user: &'a str) -> crate::BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(async move { library::user_playlists(&self.client).await })
    }

    fn collection_detail<'a>(
        &'a self,
        collection: &'a Collection,
    ) -> crate::BoxFuture<'a, Result<CollectionDetail, OmniError>> {
        Box::pin(async move { library::collection_detail(&self.client, collection).await })
    }

    fn set_subscribed<'a>(
        &'a self,
        collection: &'a Collection,
        subscribed: bool,
    ) -> crate::BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            match collection.kind {
                CollectionKind::Album => {
                    // Subsonic stars albums through the albumId parameter rather than the song id parameter.
                    #[derive(serde::Deserialize)]
                    struct Empty {}
                    let endpoint = if subscribed { "star" } else { "unstar" };
                    self.client.fetch::<Empty>(endpoint, &[client::param("albumId", &collection.id)]).await?;
                    Ok(())
                }
                _ => Err(OmniError::Unsupported("saving this Navidrome collection")),
            }
        })
    }

    fn favorite_albums(&self) -> crate::BoxFuture<'_, Result<Vec<Collection>, OmniError>> {
        Box::pin(async move { library::favorite_albums(&self.client).await })
    }

    fn radio_feed(&self, _limit: u32) -> crate::BoxFuture<'_, Result<RadioFeed, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("Navidrome radio")) })
    }

    fn has_daily_songs(&self) -> bool {
        false
    }

    fn explore(&self) -> crate::BoxFuture<'_, Result<Vec<crate::ExploreSection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("Navidrome explore")) })
    }

    fn sized_cover(&self, url: &str, px: u32) -> Option<String> {
        self.client.sized_cover_url(url, px)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            artist_search: false,
            album_search: true,
            playlist_search: true,
            artists: true,
            albums: true,
            likes: true,
            playlist_track_mutations: true,
            create_playlist: true,
            recommendations: false,
            personal_fm_modes: false,
        }
    }

    fn like_song<'a>(&'a self, song: &'a OnlineId, liked: bool) -> crate::BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move { library::like_song(&self.client, song, liked).await })
    }

    fn liked_song_ids(&self) -> crate::BoxFuture<'_, Result<Option<Vec<String>>, OmniError>> {
        Box::pin(async move { library::liked_song_ids(&self.client).await.map(Some) })
    }

    fn update_playlist_tracks<'a>(
        &'a self,
        playlist: &'a Collection,
        songs: &'a [OnlineId],
        add: bool,
    ) -> crate::BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            if playlist.provider != catalog::ID {
                return Err(OmniError::Unsupported("a playlist from another provider"));
            }
            let ids = songs
                .iter()
                .filter(|song| song.provider == catalog::ID)
                .map(|song| song.id.clone())
                .collect::<Vec<_>>();
            if add {
                library::update_playlist_tracks(&self.client, &playlist.id, &ids, &[]).await
            } else {
                library::update_playlist_tracks(&self.client, &playlist.id, &[], &ids).await
            }
        })
    }

    fn rename_playlist<'a>(
        &'a self,
        playlist: &'a Collection,
        name: &'a str,
    ) -> crate::BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            if playlist.provider != catalog::ID {
                return Err(OmniError::Unsupported("a playlist from another provider"));
            }
            library::rename_playlist(&self.client, &playlist.id, name).await
        })
    }

    fn delete_playlist<'a>(&'a self, playlist: &'a Collection) -> crate::BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            if playlist.provider != catalog::ID {
                return Err(OmniError::Unsupported("a playlist from another provider"));
            }
            library::delete_playlist(&self.client, &playlist.id).await
        })
    }

    fn create_playlist(&self, name: &str) -> crate::BoxFuture<'_, Result<Collection, OmniError>> {
        let name = name.to_owned();
        Box::pin(async move {
            let raw = library::create_playlist(&self.client, &name, &[]).await?;
            let config = self.client.config()?;
            catalog::playlist_collection(&self.client, &config, &raw, Some(&config.username))
                .ok_or(OmniError::Response("created playlist missing".to_owned()))
        })
    }
}
