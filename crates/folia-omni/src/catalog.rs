// Exact platform catalog references and the artist navigation facade.

use folia_core::{ArtistRef, OnlineId, Track};

use crate::{Collection, CollectionKind, Omni, OmniError, Page};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Artist {
    pub provider: String,
    pub id: String,
    pub name: String,
    pub picture_url: Option<String>,
    pub album_count: Option<u32>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackCatalog {
    pub artists: Vec<ArtistRef>,
    pub album: Option<Collection>,
}

impl TrackCatalog {
    /// Uses retained platform identifiers without interpreting display credits as identifiers.
    pub fn from_track(track: &Track) -> Self {
        let (Some(song), Some(info)) = (&track.online, &track.online_info) else {
            return Self::default();
        };
        Self {
            artists: info.artists.iter().filter(|artist| !artist.id.is_empty()).cloned().collect(),
            album: (!info.album_id.is_empty()).then(|| Collection {
                updated_at: None,
                tracks_updated_at: None,
                album_count: None,
                provider: song.provider.clone(),
                id: info.album_id.clone(),
                kind: CollectionKind::Album,
                name: track.album.clone().unwrap_or_default(),
                cover_url: track.cover_url.clone(),
                track_count: None,
                creator: track.album_artist.clone().or_else(|| track.artist.clone()),
                description: None,
                published: None,
                play_count: None,
                owned: false,
                rank_range: None,
            }),
        }
    }
}

impl Omni {
    pub async fn search_artists(
        &self,
        provider: &str,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Page<Artist>, OmniError> {
        self.provider(provider)?.search_artists(query, limit, offset).await
    }

    /// Albums found at one provider. As the original's `searchProviderCollections`, a provider
    /// without this search answers an empty page rather than an error, and rows naming another
    /// provider are dropped before the caller sees them.
    pub async fn search_albums(
        &self,
        provider: &str,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Page<Collection>, OmniError> {
        let target = self.provider(provider)?;
        if !target.capabilities().album_search {
            return Ok(Page::empty(offset));
        }
        let mut page = target.search_albums(query, limit, offset).await?;
        page.items.retain(|collection| collection.provider == provider);
        Ok(page)
    }

    /// Playlists found at one provider, with the original's unsupported-kind empty page.
    pub async fn search_playlists(
        &self,
        provider: &str,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Page<Collection>, OmniError> {
        let target = self.provider(provider)?;
        if !target.capabilities().playlist_search {
            return Ok(Page::empty(offset));
        }
        let mut page = target.search_playlists(query, limit, offset).await?;
        page.items.retain(|collection| collection.provider == provider);
        Ok(page)
    }

    pub async fn artist_detail(&self, artist: &OnlineId) -> Result<Artist, OmniError> {
        self.shown_provider(&artist.provider)?.artist_detail(artist).await
    }

    pub async fn artist_tracks(&self, artist: &OnlineId, limit: u32, offset: u32) -> Result<Page<Track>, OmniError> {
        let mut page = self.shown_provider(&artist.provider)?.artist_tracks(artist, limit, offset).await?;
        page.items = self.filter_explicit(page.items);
        Ok(page)
    }

    pub async fn artist_albums(
        &self,
        artist: &OnlineId,
        limit: u32,
        offset: u32,
    ) -> Result<Page<Collection>, OmniError> {
        self.shown_provider(&artist.provider)?.artist_albums(artist, limit, offset).await
    }

    pub async fn track_catalog(&self, track: &Track) -> Result<TrackCatalog, OmniError> {
        let song = track.online.as_ref().ok_or(OmniError::Unavailable)?;
        self.shown_provider(&song.provider)?.track_catalog(track).await
    }

    pub async fn album(&self, album: &OnlineId) -> Result<Collection, OmniError> {
        self.shown_provider(&album.provider)?.album(album).await
    }

    pub async fn album_tracks(&self, album: &OnlineId, limit: u32, offset: u32) -> Result<Page<Track>, OmniError> {
        let mut page = self.shown_provider(&album.provider)?.album_tracks(album, limit, offset).await?;
        page.items = self.filter_explicit(page.items);
        Ok(page)
    }
}
