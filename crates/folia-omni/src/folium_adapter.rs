// Adapter boundary from a Folium 2 source implementation to Omni's Provider contract.

use std::sync::Arc;

use folia_core::{AudioQuality, OnlineId, Track};

use crate::{
    Account, Artist, AudioSource, BoxFuture, Capabilities, Collection, CollectionDetail, CollectionKind, ExploreSection, LoginCode,
    LoginState, OmniError, Page, Provider, ProviderLyrics, RadioFeed, SongDetailLookup,
};
use serde_json::Value;

/// The first Folium source capabilities exposed through Omni. Other Folium capabilities stay behind the source runtime.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FoliumAdapterCapabilities {
    /// `search@1`.
    pub search: bool,
    /// `playback.audio@1`.
    pub playback_audio: bool,
    /// `lyrics@1`.
    pub lyrics: bool,
    /// `search@1.searchAlbums`.
    pub album_search: bool,
    /// `search@1.searchPlaylists`.
    pub playlist_search: bool,
    /// `catalog@1`.
    pub catalog: bool,
    /// `catalog@1.getAlbumTracks`.
    pub catalog_albums: bool,
    /// `catalog@1.getArtistDetail`.
    pub catalog_artists: bool,
    /// `songs@1`.
    pub songs: bool,
    /// `recommendations@1`.
    pub recommendations: bool,
    /// `explore@1`.
    pub explore: bool,
    /// `covers@1`.
    pub covers: bool,
    /// `auth@1`.
    pub auth: bool,
    /// `library@1`.
    pub library: bool,
    /// `mutations@1`.
    pub mutations: bool,
}

impl FoliumAdapterCapabilities {
    /// Reads the exact capability ids a manifest declares. Other or newer versions stay closed.
    pub fn from_requires(requires: &[String]) -> Self {
        Self {
            search: requires.iter().any(|capability| capability == "search@1"),
            playback_audio: requires.iter().any(|capability| capability == "playback.audio@1"),
            lyrics: requires.iter().any(|capability| capability == "lyrics@1"),
            album_search: requires.iter().any(|capability| capability == "search@1"),
            playlist_search: requires.iter().any(|capability| capability == "search@1"),
            catalog: requires.iter().any(|capability| capability == "catalog@1"),
            catalog_albums: false,
            catalog_artists: false,
            songs: requires.iter().any(|capability| capability == "songs@1"),
            recommendations: requires.iter().any(|capability| capability == "recommendations@1"),
            explore: requires.iter().any(|capability| capability == "explore@1"),
            covers: requires.iter().any(|capability| capability == "covers@1"),
            auth: requires.iter().any(|capability| capability == "auth@1"),
            library: requires.iter().any(|capability| capability == "library@1"),
            mutations: requires.iter().any(|capability| capability == "mutations@1"),
        }
    }
}

/// A runtime-neutral handle to one registered Folium source. The eventual JavaScript runtime implements this trait;
/// tests and native built-ins can use the same boundary without involving JavaScript.
pub trait FoliumSourceBackend: Send + Sync {
    fn availability_configured(&self) -> bool {
        true
    }

    fn refresh_availability<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    fn search_songs<'a>(
        &'a self,
        _query: &'a str,
        _limit: u32,
        _offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source search")) })
    }

    fn search_albums<'a>(
        &'a self,
        _query: &'a str,
        _limit: u32,
        _offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source album search")) })
    }

    fn search_playlists<'a>(
        &'a self,
        _query: &'a str,
        _limit: u32,
        _offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source playlist search")) })
    }

    fn collection_detail<'a>(
        &'a self,
        _collection: &'a Collection,
    ) -> BoxFuture<'a, Result<CollectionDetail, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source catalog")) })
    }

    fn song_detail<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<Option<Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source song lookup")) })
    }

    fn song_details<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Vec<SongDetailLookup>> {
        Box::pin(async move {
            let mut lookups = Vec::with_capacity(ids.len());
            for id in ids {
                lookups.push(match self.song_detail(id).await {
                    Ok(Some(track)) => SongDetailLookup::Found(track),
                    Ok(None) => SongDetailLookup::Missing,
                    Err(error) => SongDetailLookup::Failed(error),
                });
            }
            lookups
        })
    }

    fn song_availability<'a>(&'a self, _track: &'a Track) -> BoxFuture<'a, serde_json::Value> {
        Box::pin(async { serde_json::json!({"state":"unknown"}) })
    }

    fn song_page_url<'a>(&'a self, _track: &'a Track) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    fn album_detail<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<Option<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source album lookup")) })
    }

    fn artist_detail<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<Option<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source artist lookup")) })
    }

    fn album_tracks<'a>(&'a self, _id: &'a str, _limit: u32, _offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source album tracks")) })
    }

    fn playlist_tracks<'a>(&'a self, _id: &'a str, _limit: u32, _offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source playlist tracks")) })
    }

    /// `catalog@1.getCloudTracks` — the account's cloud songs, paged.
    fn cloud_tracks<'a>(&'a self, _limit: u32, _offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source cloud tracks")) })
    }

    /// `catalog@1.getListeningRankTracks` — the listening ranking's songs, paged.
    fn listening_rank_tracks<'a>(&'a self, _range: &'a str, _limit: u32, _offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source listening rank tracks")) })
    }

    /// `catalog@1.getSubscriptionStatus` — whether the account saved this playlist or album.
    fn subscription_status<'a>(&'a self, _kind: &'a str, _id: &'a str) -> BoxFuture<'a, Result<bool, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source subscription status")) })
    }

    /// `catalog@1.resolveSongCatalogRefs` — the source fills in where the song's album and
    /// artists open in its catalog; the song value crosses as JSON exactly as upstream passes it.
    fn resolve_catalog_refs<'a>(&'a self, _song: Value) -> BoxFuture<'a, Result<Value, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source catalog ref resolution")) })
    }

    fn artist_tracks<'a>(&'a self, _id: &'a str, _limit: u32, _offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source artist tracks")) })
    }

    fn artist_albums<'a>(&'a self, _id: &'a str, _limit: u32, _offset: u32) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source artist albums")) })
    }

    fn radio_feed<'a>(&'a self, _limit: u32) -> BoxFuture<'a, Result<RadioFeed, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source recommendations")) })
    }

    fn explore<'a>(&'a self) -> BoxFuture<'a, Result<Vec<ExploreSection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source explore")) })
    }

    /// `explore@1.getSectionItems` — a section's further entries. Absent member answers empty
    /// upstream (`?? { items: [] }`).
    fn explore_section_items<'a>(&'a self, _cursor: &'a str) -> BoxFuture<'a, Result<crate::ExploreItemsPage, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source explore")) })
    }

    /// `recommendations@1.getHistoryEntries` — the days of earlier recommendations, as entries.
    fn recommendation_history_entries<'a>(&'a self) -> BoxFuture<'a, Result<Vec<crate::HistoryEntry>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source recommendations")) })
    }

    /// `recommendations@1.getHistoryDates`.
    fn recommendation_history_dates<'a>(&'a self) -> BoxFuture<'a, Result<Vec<String>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source recommendations")) })
    }

    /// `recommendations@1.getHistorySongs` — the entry crosses as JSON exactly as upstream passes it.
    fn recommendation_history_songs<'a>(&'a self, _entry: &'a serde_json::Value) -> BoxFuture<'a, Result<Vec<folia_core::Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source recommendations")) })
    }

    /// `recommendations@1.getDailyStyleGroups`.
    fn daily_style_groups<'a>(&'a self) -> BoxFuture<'a, Result<Vec<crate::DailyStyleGroup>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source recommendations")) })
    }

    /// `recommendations@1.getDailyStyleSongs`.
    fn daily_style_songs<'a>(&'a self) -> BoxFuture<'a, Result<crate::DailyStyleSongs, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source recommendations")) })
    }

    /// `recommendations@1.setDailyStyle`.
    fn set_daily_style<'a>(&'a self, _selection: &'a crate::DailyStyleSelection) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source recommendations")) })
    }

    /// `recommendations@1.getRecommendationPreferences`.
    fn recommendation_preferences<'a>(&'a self) -> BoxFuture<'a, Result<crate::RecommendationPreferences, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source recommendation preferences")) })
    }

    /// `recommendations@1.saveRecommendationPreferences` — answers `confirmed`.
    fn save_recommendation_preferences<'a>(&'a self, _changes: &'a serde_json::Value) -> BoxFuture<'a, Result<bool, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source recommendation preferences")) })
    }

    fn audio_source<'a>(
        &'a self,
        _song: &'a OnlineId,
        _quality: AudioQuality,
    ) -> BoxFuture<'a, Result<AudioSource, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source audio")) })
    }

    fn lyrics<'a>(&'a self, _song: &'a OnlineId) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source lyrics")) })
    }

    fn chorus_ranges<'a>(&'a self, _song: &'a OnlineId) -> BoxFuture<'a, Result<Vec<folia_core::ChorusRange>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn login_code(&self) -> BoxFuture<'_, Result<LoginCode, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source sign-in")) })
    }

    fn check_login<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<LoginState, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source sign-in")) })
    }

    fn account(&self) -> BoxFuture<'_, Result<Option<Account>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source account")) })
    }

    fn logout(&self) -> BoxFuture<'_, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source account")) })
    }

    fn user_playlists<'a>(&'a self, _user: &'a str) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source library")) })
    }

    fn user_playlists_page<'a>(&'a self, _user: &'a str, _limit: u32, _offset: u32) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source library")) })
    }

    /// `library@1.getCloudCollection` — the entry of the account's cloud songs; null where it has none.
    fn cloud_collection<'a>(&'a self, _account: &'a Account) -> BoxFuture<'a, Result<Option<Collection>, OmniError>> {
        Box::pin(async { Ok(None) })
    }

    /// `library@1.getListeningRankCollections` — the ranking's entries, one a span.
    fn listening_rank_collections<'a>(&'a self, _account: &'a Account) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn favorite_albums(&self) -> BoxFuture<'_, Result<Vec<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source library")) })
    }

    fn liked_song_ids(&self) -> BoxFuture<'_, Result<Option<Vec<String>>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source library")) })
    }

    fn set_subscribed<'a>(
        &'a self,
        _collection: &'a Collection,
        _subscribed: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("source subscriptions")) })
    }

    fn like_song<'a>(&'a self, _song: &'a OnlineId, _liked: bool) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("liking songs")) })
    }

    fn update_playlist_tracks<'a>(
        &'a self,
        _playlist: &'a Collection,
        _songs: &'a [OnlineId],
        _add: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("playlist track mutations")) })
    }

    fn create_playlist<'a>(&'a self, _name: &'a str) -> BoxFuture<'a, Result<Collection, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("creating playlists")) })
    }

    fn sized_cover(&self, _url: &str, _px: u32) -> Option<String> {
        None
    }
}

/// Omni-facing provider for one Folium source. It deliberately exposes only declared capabilities; unsupported
/// parts of the broad Provider contract keep Omni's original `Unsupported` errors instead of pretending to work.
pub struct FoliumProviderAdapter {
    id: &'static str,
    display_name: &'static str,
    short_name: &'static str,
    capabilities: FoliumAdapterCapabilities,
    backend: Arc<dyn FoliumSourceBackend>,
}

impl FoliumProviderAdapter {
    /// `Provider::id` is static because Omni's built-in providers are static. Dynamic Folium registrations live for
    /// the rest of the application once registered, so their two short strings are promoted to that lifetime here.
    pub fn new(
        id: String,
        display_name: String,
        short_name: String,
        capabilities: FoliumAdapterCapabilities,
        backend: Arc<dyn FoliumSourceBackend>,
    ) -> Self {
        Self {
            id: Box::leak(id.into_boxed_str()),
            display_name: Box::leak(display_name.into_boxed_str()),
            short_name: Box::leak(short_name.into_boxed_str()),
            capabilities,
            backend,
        }
    }

    pub fn backend(&self) -> &Arc<dyn FoliumSourceBackend> {
        &self.backend
    }

    fn unsupported<T>(&self, what: &'static str) -> BoxFuture<'_, Result<T, OmniError>> {
        Box::pin(async move { Err(OmniError::Unsupported(what)) })
    }
}

impl Provider for FoliumProviderAdapter {
    fn id(&self) -> &'static str {
        self.id
    }

    fn display_name(&self) -> &'static str {
        self.display_name
    }

    fn short_name(&self) -> &'static str {
        self.short_name
    }

    fn requires_account(&self) -> bool {
        self.capabilities.auth
    }

    fn omni_supports(&self) -> crate::OmniProviderSupports {
        crate::OmniProviderSupports {
            search: self.capabilities.search,
            resolve: self.capabilities.playback_audio && self.capabilities.songs,
            lyrics: self.capabilities.lyrics,
            albums: self.capabilities.catalog_albums,
            artists: self.capabilities.catalog_artists,
            catalog: self.capabilities.catalog,
        }
    }

    fn search_songs<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        if !self.capabilities.search {
            return self.unsupported("source search");
        }
        let result = self.backend.search_songs(query, limit, offset);
        Box::pin(async move {
            let mut page = result.await?;
            for track in &mut page.items {
                if let Some(online) = &mut track.online {
                    online.provider = self.id.to_owned();
                }
            }
            Ok(page)
        })
    }

    fn audio_source<'a>(
        &'a self,
        song: &'a OnlineId,
        quality: AudioQuality,
    ) -> BoxFuture<'a, Result<AudioSource, OmniError>> {
        if self.capabilities.playback_audio {
            self.backend.audio_source(song, quality)
        } else {
            self.unsupported("source audio")
        }
    }

    fn lyrics<'a>(&'a self, song: &'a OnlineId) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        if self.capabilities.lyrics { self.backend.lyrics(song) } else { self.unsupported("source lyrics") }
    }

    fn song_detail<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<Track>, OmniError>> {
        if self.capabilities.songs { self.backend.song_detail(id) } else { self.unsupported("source song lookup") }
    }

    fn song_details<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Vec<SongDetailLookup>> {
        if self.capabilities.songs {
            self.backend.song_details(ids)
        } else {
            Box::pin(async move { ids.iter().map(|_| SongDetailLookup::Failed(OmniError::Unsupported("source song lookup"))).collect() })
        }
    }

    fn song_availability<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, serde_json::Value> {
        if self.capabilities.songs { self.backend.song_availability(track) } else { Box::pin(async { serde_json::json!({"state":"unknown"}) }) }
    }

    fn song_page_url<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Option<String>> {
        if self.capabilities.songs { self.backend.song_page_url(track) } else { Box::pin(async { None }) }
    }

    fn availability_configured(&self) -> bool {
        self.backend.availability_configured()
    }

    fn refresh_availability<'a>(&'a self) -> BoxFuture<'a, ()> {
        self.backend.refresh_availability()
    }

    fn album<'a>(&'a self, album: &'a OnlineId) -> BoxFuture<'a, Result<Collection, OmniError>> {
        if !self.capabilities.catalog_albums {
            return self.unsupported("source album lookup");
        }
        let result = self.backend.album_detail(&album.id);
        Box::pin(async move { result.await?.ok_or(OmniError::Unavailable) })
    }

    fn artist_detail<'a>(&'a self, artist: &'a OnlineId) -> BoxFuture<'a, Result<Artist, OmniError>> {
        if !self.capabilities.catalog_artists {
            return self.unsupported("source artist lookup");
        }
        let result = self.backend.artist_detail(&artist.id);
        Box::pin(async move {
            let collection = result.await?.ok_or(OmniError::Unavailable)?;
            Ok(Artist {
                provider: collection.provider,
                id: collection.id,
                name: collection.name,
                picture_url: collection.cover_url,
                album_count: collection.album_count,
                description: collection.description,
            })
        })
    }

    fn album_tracks<'a>(&'a self, album: &'a OnlineId, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        if self.capabilities.catalog_albums { self.backend.album_tracks(&album.id, limit, offset) } else { self.unsupported("source album tracks") }
    }

    fn artist_tracks<'a>(&'a self, artist: &'a OnlineId, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        if self.capabilities.catalog_artists { self.backend.artist_tracks(&artist.id, limit, offset) } else { self.unsupported("source artist tracks") }
    }

    fn playlist_tracks<'a>(&'a self, collection: &'a Collection, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        if self.capabilities.catalog { self.backend.playlist_tracks(&collection.id, limit, offset) } else { self.unsupported("source playlist tracks") }
    }

    fn cloud_tracks<'a>(&'a self, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        if self.capabilities.catalog { self.backend.cloud_tracks(limit, offset) } else { self.unsupported("source cloud tracks") }
    }

    fn listening_rank_tracks<'a>(&'a self, range: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        if self.capabilities.catalog { self.backend.listening_rank_tracks(range, limit, offset) } else { self.unsupported("source listening rank tracks") }
    }

    fn subscription_status<'a>(&'a self, collection: &'a Collection) -> BoxFuture<'a, Result<bool, OmniError>> {
        let kind = if matches!(collection.kind, CollectionKind::Album) { "album" } else { "playlist" };
        if self.capabilities.catalog { self.backend.subscription_status(kind, &collection.id) } else { self.unsupported("source subscription status") }
    }

    fn resolve_catalog_refs<'a>(&'a self, song: Value) -> BoxFuture<'a, Result<Value, OmniError>> {
        if self.capabilities.catalog { self.backend.resolve_catalog_refs(song) } else { self.unsupported("source catalog ref resolution") }
    }

    fn artist_albums<'a>(&'a self, artist: &'a OnlineId, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        if self.capabilities.catalog_artists { self.backend.artist_albums(&artist.id, limit, offset) } else { self.unsupported("source artist albums") }
    }

    fn chorus_ranges<'a>(&'a self, song: &'a OnlineId) -> BoxFuture<'a, Result<Vec<folia_core::ChorusRange>, OmniError>> {
        if self.capabilities.lyrics { self.backend.chorus_ranges(song) } else { Box::pin(async { Ok(Vec::new()) }) }
    }

    fn login_code(&self) -> BoxFuture<'_, Result<LoginCode, OmniError>> {
        if self.capabilities.auth { self.backend.login_code() } else { self.unsupported("source sign-in") }
    }

    fn check_login<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<LoginState, OmniError>> {
        if self.capabilities.auth { self.backend.check_login(key) } else { self.unsupported("source sign-in") }
    }

    fn account(&self) -> BoxFuture<'_, Result<Option<Account>, OmniError>> {
        if self.capabilities.auth { self.backend.account() } else { Box::pin(async { Ok(None) }) }
    }

    fn logout(&self) -> BoxFuture<'_, Result<(), OmniError>> {
        if self.capabilities.auth { self.backend.logout() } else { Box::pin(async { Ok(()) }) }
    }

    fn session(&self) -> Option<String> {
        None
    }

    fn restore_session(&self, _saved: &str) -> Result<(), OmniError> {
        Err(OmniError::Unsupported("source sessions"))
    }

    fn user_playlists<'a>(&'a self, user: &'a str) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        if self.capabilities.library { self.backend.user_playlists(user) } else { self.unsupported("source library") }
    }

    fn search_albums<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        if self.capabilities.album_search {
            self.backend.search_albums(query, limit, offset)
        } else {
            self.unsupported("source album search")
        }
    }

    fn search_playlists<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        if self.capabilities.playlist_search {
            self.backend.search_playlists(query, limit, offset)
        } else {
            self.unsupported("source playlist search")
        }
    }

    fn collection_detail<'a>(
        &'a self,
        collection: &'a Collection,
    ) -> BoxFuture<'a, Result<CollectionDetail, OmniError>> {
        if self.capabilities.catalog {
            self.backend.collection_detail(collection)
        } else {
            self.unsupported("source catalog")
        }
    }

    fn set_subscribed<'a>(
        &'a self,
        collection: &'a Collection,
        subscribed: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        if self.capabilities.mutations {
            self.backend.set_subscribed(collection, subscribed)
        } else {
            self.unsupported("source subscriptions")
        }
    }

    fn favorite_albums(&self) -> BoxFuture<'_, Result<Vec<Collection>, OmniError>> {
        if self.capabilities.library { self.backend.favorite_albums() } else { self.unsupported("source library") }
    }

    fn radio_feed(&self, limit: u32) -> BoxFuture<'_, Result<RadioFeed, OmniError>> {
        if self.capabilities.recommendations {
            self.backend.radio_feed(limit)
        } else {
            self.unsupported("source recommendations")
        }
    }

    fn explore(&self) -> BoxFuture<'_, Result<Vec<ExploreSection>, OmniError>> {
        if self.capabilities.explore { self.backend.explore() } else { self.unsupported("source explore") }
    }

    fn explore_section_items<'a>(&'a self, cursor: &'a str) -> BoxFuture<'a, Result<crate::ExploreItemsPage, OmniError>> {
        if self.capabilities.explore {
            self.backend.explore_section_items(cursor)
        } else {
            // Upstream's absent-provider-member answer is an empty page, not an error.
            Box::pin(async { Ok(crate::ExploreItemsPage::default()) })
        }
    }

    fn recommendation_history_entries(&self) -> BoxFuture<'_, Result<Vec<crate::HistoryEntry>, OmniError>> {
        if self.capabilities.recommendations { self.backend.recommendation_history_entries() } else { Box::pin(async { Ok(Vec::new()) }) }
    }

    fn recommendation_history_dates(&self) -> BoxFuture<'_, Result<Vec<String>, OmniError>> {
        if self.capabilities.recommendations { self.backend.recommendation_history_dates() } else { Box::pin(async { Ok(Vec::new()) }) }
    }

    fn recommendation_history_songs<'a>(&'a self, entry: &'a serde_json::Value) -> BoxFuture<'a, Result<Vec<folia_core::Track>, OmniError>> {
        if self.capabilities.recommendations { self.backend.recommendation_history_songs(entry) } else { Box::pin(async { Ok(Vec::new()) }) }
    }

    fn daily_style_groups(&self) -> BoxFuture<'_, Result<Vec<crate::DailyStyleGroup>, OmniError>> {
        if self.capabilities.recommendations { self.backend.daily_style_groups() } else { Box::pin(async { Ok(Vec::new()) }) }
    }

    fn daily_style_songs(&self) -> BoxFuture<'_, Result<crate::DailyStyleSongs, OmniError>> {
        if self.capabilities.recommendations { self.backend.daily_style_songs() } else { Box::pin(async { Ok(crate::DailyStyleSongs::default()) }) }
    }

    fn set_daily_style<'a>(&'a self, selection: &'a crate::DailyStyleSelection) -> BoxFuture<'a, Result<(), OmniError>> {
        if self.capabilities.recommendations { self.backend.set_daily_style(selection) } else { self.unsupported("daily-styles") }
    }

    fn recommendation_preferences(&self) -> BoxFuture<'_, Result<crate::RecommendationPreferences, OmniError>> {
        if self.capabilities.recommendations { self.backend.recommendation_preferences() } else { self.unsupported("recommendation-preferences") }
    }

    fn save_recommendation_preferences<'a>(&'a self, changes: &'a serde_json::Value) -> BoxFuture<'a, Result<bool, OmniError>> {
        if self.capabilities.recommendations { self.backend.save_recommendation_preferences(changes) } else { self.unsupported("recommendation-preferences") }
    }

    fn sized_cover(&self, url: &str, px: u32) -> Option<String> {
        if self.capabilities.covers { self.backend.sized_cover(url, px) } else { None }
    }

    fn like_song<'a>(&'a self, song: &'a OnlineId, liked: bool) -> BoxFuture<'a, Result<(), OmniError>> {
        if self.capabilities.mutations { self.backend.like_song(song, liked) } else { self.unsupported("liking songs") }
    }

    fn liked_song_ids(&self) -> BoxFuture<'_, Result<Option<Vec<String>>, OmniError>> {
        if self.capabilities.library { self.backend.liked_song_ids() } else { Box::pin(async { Ok(None) }) }
    }

    fn user_playlists_page<'a>(&'a self, user: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        if self.capabilities.library { self.backend.user_playlists_page(user, limit, offset) } else { self.unsupported("source library") }
    }

    fn cloud_collection<'a>(&'a self, account: &'a Account) -> BoxFuture<'a, Result<Option<Collection>, OmniError>> {
        if self.capabilities.library { self.backend.cloud_collection(account) } else { Box::pin(async { Ok(None) }) }
    }

    fn listening_rank_collections<'a>(&'a self, account: &'a Account) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        if self.capabilities.library { self.backend.listening_rank_collections(account) } else { Box::pin(async { Ok(Vec::new()) }) }
    }

    fn update_playlist_tracks<'a>(
        &'a self,
        playlist: &'a Collection,
        songs: &'a [OnlineId],
        add: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        if self.capabilities.mutations {
            self.backend.update_playlist_tracks(playlist, songs, add)
        } else {
            self.unsupported("playlist track mutations")
        }
    }

    fn create_playlist(&self, name: &str) -> BoxFuture<'_, Result<Collection, OmniError>> {
        if !self.capabilities.mutations {
            return self.unsupported("creating playlists");
        }
        let backend = self.backend.clone();
        let name = name.to_owned();
        Box::pin(async move { backend.create_playlist(&name).await })
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            album_search: self.capabilities.album_search,
            playlist_search: self.capabilities.playlist_search,
            albums: self.capabilities.catalog,
            recommendations: self.capabilities.recommendations,
            ..Capabilities::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[derive(Default)]
    struct Backend {
        searches: AtomicUsize,
    }

    impl FoliumSourceBackend for Backend {
        fn search_songs<'a>(
            &'a self,
            _query: &'a str,
            _limit: u32,
            _offset: u32,
        ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
            self.searches.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                let mut track = Track::default();
                track.online = Some(OnlineId { provider: "runtime-label".to_owned(), id: "1".to_owned() });
                Ok(Page { items: vec![track], ..Page::empty(0) })
            })
        }
    }

    #[tokio::test]
    async fn declared_capabilities_delegate_and_undeclared_ones_fail_closed() -> Result<(), Box<dyn std::error::Error>>
    {
        let backend = Arc::new(Backend::default());
        let adapter = FoliumProviderAdapter::new(
            "folium.test.main".to_owned(),
            "Test source".to_owned(),
            "Test".to_owned(),
            FoliumAdapterCapabilities {
                search: true,
                playback_audio: false,
                lyrics: false,
                ..FoliumAdapterCapabilities::default()
            },
            backend.clone(),
        );
        assert_eq!(adapter.id(), "folium.test.main");
        let page = adapter.search_songs("song", 10, 0).await?;
        assert_eq!(page.items[0].online.as_ref().map(|online| online.provider.as_str()), Some("folium.test.main"));
        assert_eq!(backend.searches.load(Ordering::SeqCst), 1);
        let song = OnlineId { provider: adapter.id().to_owned(), id: "1".to_owned() };
        assert!(matches!(adapter.audio_source(&song, AudioQuality::Standard).await, Err(OmniError::Unsupported(_))));
        assert!(matches!(adapter.lyrics(&song).await, Err(OmniError::Unsupported(_))));
        assert_eq!(adapter.short_name(), "Test");
        assert_eq!(
            adapter.omni_supports(),
            crate::OmniProviderSupports { search: true, resolve: false, lyrics: false, albums: false, artists: false, catalog: false },
        );
        Ok(())
    }
}
