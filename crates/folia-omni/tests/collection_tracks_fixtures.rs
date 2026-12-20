//! Facade `collection_tracks` routing fixtures — upstream `getCollectionTracks` semantics:
//! albums read their album catalogue, playlists their playlist catalogue, artists read in
//! small aligned pages up to ARTIST_SONGS_CAP, other kinds answer empty pages, and provider
//! failures propagate exactly as the page read failed.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use folia_core::{OnlineId, Track};
use folia_omni::{
    Account, AudioSource, BoxFuture, Collection, CollectionDetail, CollectionKind, ExploreSection, LoginCode, LoginState, OmniError,
    Page, Provider, ProviderLyrics, RadioFeed,
};

#[derive(Default)]
struct Calls {
    album: Vec<(u32, u32)>,
    playlist: Vec<(u32, u32)>,
    artist: Vec<(u32, u32)>,
}

struct FakeCatalog {
    calls: Arc<Mutex<Calls>>,
    fail_artists: bool,
}

fn fake_track(provider: &str, id: String) -> Track {
    let mut track = Track { title: format!("Song {id}"), duration: 60.0, ..Track::default() };
    track.online = Some(OnlineId { provider: provider.to_owned(), id });
    track
}

impl Provider for FakeCatalog {
    fn id(&self) -> &'static str {
        "fake"
    }
    fn display_name(&self) -> &'static str {
        "Fake"
    }
    fn search_songs<'a>(&'a self, _query: &'a str, _limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move { Ok(Page::empty(offset)) })
    }
    fn audio_source<'a>(&'a self, _song: &'a OnlineId, _quality: folia_core::AudioQuality) -> BoxFuture<'a, Result<AudioSource, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("fake audio")) })
    }
    fn lyrics<'a>(&'a self, _song: &'a OnlineId) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        Box::pin(async { Ok(None) })
    }
    fn login_code(&self) -> BoxFuture<'_, Result<LoginCode, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("fake login")) })
    }
    fn check_login<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<LoginState, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("fake login")) })
    }
    fn account(&self) -> BoxFuture<'_, Result<Option<Account>, OmniError>> {
        Box::pin(async { Ok(None) })
    }
    fn logout(&self) -> BoxFuture<'_, Result<(), OmniError>> {
        Box::pin(async { Ok(()) })
    }
    fn session(&self) -> Option<String> {
        None
    }
    fn restore_session(&self, _saved: &str) -> Result<(), OmniError> {
        Ok(())
    }
    fn user_playlists<'a>(&'a self, _user: &'a str) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn collection_detail<'a>(&'a self, _collection: &'a Collection) -> BoxFuture<'a, Result<CollectionDetail, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("fake detail")) })
    }
    fn set_subscribed<'a>(&'a self, _collection: &'a Collection, _subscribed: bool) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Ok(()) })
    }
    fn favorite_albums(&self) -> BoxFuture<'_, Result<Vec<Collection>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn radio_feed(&self, _limit: u32) -> BoxFuture<'_, Result<RadioFeed, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("fake radio")) })
    }
    fn explore(&self) -> BoxFuture<'_, Result<Vec<ExploreSection>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn sized_cover(&self, _url: &str, _px: u32) -> Option<String> {
        None
    }

    fn album_tracks<'a>(&'a self, album: &'a OnlineId, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        self.calls.lock().unwrap().album.push((limit, offset));
        let provider = album.provider.clone();
        Box::pin(async move { Ok(Page { items: vec![fake_track(&provider, format!("al-{offset}"))], total: None, has_more: false, next_offset: offset + 1 }) })
    }
    fn playlist_tracks<'a>(&'a self, collection: &'a Collection, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        self.calls.lock().unwrap().playlist.push((limit, offset));
        let provider = collection.provider.clone();
        Box::pin(async move { Ok(Page { items: vec![fake_track(&provider, format!("pl-{offset}"))], total: None, has_more: false, next_offset: offset + 1 }) })
    }
    fn artist_tracks<'a>(&'a self, artist: &'a OnlineId, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        self.calls.lock().unwrap().artist.push((limit, offset));
        let provider = artist.provider.clone();
        let fail = self.fail_artists;
        Box::pin(async move {
            if fail {
                return Err(OmniError::Unavailable);
            }
            // Two hundred songs in total: aligned small pages walk the stretch in chunks.
            if offset >= 200 {
                return Ok(Page { items: vec![], total: Some(200), has_more: false, next_offset: offset });
            }
            let count = limit.min(200 - offset);
            let items = (0..count).map(|n| fake_track(&provider, format!("ar-{}", offset + n))).collect();
            Ok(Page { items, total: Some(200), has_more: offset + count < 200, next_offset: offset + count })
        })
    }
}

fn collection(kind: CollectionKind) -> Collection {
    Collection {
        updated_at: None,
        tracks_updated_at: None,
        provider: "fake".to_owned(),
        id: "c-1".to_owned(),
        kind,
        name: "C".to_owned(),
        cover_url: None,
        track_count: None,
        album_count: None,
        creator: None,
        description: None,
        published: None,
        play_count: None,
        owned: false,
        rank_range: None,
    }
}

fn omni_with(provider: FakeCatalog) -> folia_omni::Omni {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dir = std::env::temp_dir().join(format!("folia-omni-ctfix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let omni = folia_omni::Omni::new(dir, "folia-test-ctfix".to_owned()).unwrap();
    omni.add_provider(Arc::new(provider));
    omni
}

#[tokio::test]
async fn playlist_reads_its_catalogue_paged() {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let omni = omni_with(FakeCatalog { calls: calls.clone(), fail_artists: false });
    let page = omni.collection_tracks(&collection(CollectionKind::Playlist), 30, 60).await.unwrap();
    assert_eq!(page.items[0].online.as_ref().unwrap().id, "pl-60");
    assert_eq!(calls.lock().unwrap().playlist, vec![(30, 60)]);
    assert!(calls.lock().unwrap().album.is_empty());
}

#[tokio::test]
async fn album_reads_its_catalogue() {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let omni = omni_with(FakeCatalog { calls: calls.clone(), fail_artists: false });
    let page = omni.collection_tracks(&collection(CollectionKind::Album), 30, 0).await.unwrap();
    assert_eq!(page.items[0].online.as_ref().unwrap().id, "al-0");
    assert_eq!(calls.lock().unwrap().album, vec![(30, 0)]);
}

#[tokio::test]
async fn artist_reads_in_aligned_small_pages() {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let omni = omni_with(FakeCatalog { calls: calls.clone(), fail_artists: false });
    // A 120-song ask walks aligned 50-chunks — each stretch read once, overshooting to the
    // chunk boundary exactly as upstream's aligned reader does.
    let page = omni.collection_tracks(&collection(CollectionKind::Artist), 120, 0).await.unwrap();
    let reads = calls.lock().unwrap().artist.clone();
    assert_eq!(reads, vec![(50, 0), (50, 50), (50, 100)], "aligned small pages, not one big ask");
    assert_eq!(page.items.len(), 150, "aligned reading overshoots to the chunk boundary");
    assert_eq!(page.items[0].online.as_ref().unwrap().id, "ar-0");
    assert_eq!(page.items[149].online.as_ref().unwrap().id, "ar-149");
}

#[tokio::test]
async fn artist_read_failure_propagates() {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let omni = omni_with(FakeCatalog { calls, fail_artists: true });
    let result = omni.collection_tracks(&collection(CollectionKind::Artist), 120, 0).await;
    assert!(result.is_err(), "upstream: the whole read throws what the page read threw");
}

#[tokio::test]
async fn artist_cap_answers_empty_beyond() {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let omni = omni_with(FakeCatalog { calls: calls.clone(), fail_artists: false });
    let page = omni.collection_tracks(&collection(CollectionKind::Artist), 30, 10_000).await.unwrap();
    assert!(page.items.is_empty());
    assert!(!page.has_more);
    assert!(calls.lock().unwrap().artist.is_empty(), "no provider read at all past the cap");
}

#[tokio::test]
async fn unrouted_kinds_answer_empty() {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let omni = omni_with(FakeCatalog { calls: calls.clone(), fail_artists: false });
    for kind in [CollectionKind::DailySongs, CollectionKind::PersonalFm] {
        let page = omni.collection_tracks(&collection(kind), 30, 0).await.unwrap();
        assert!(page.items.is_empty());
        assert!(!page.has_more);
    }
    let calls = calls.lock().unwrap();
    assert!(calls.album.is_empty() && calls.playlist.is_empty() && calls.artist.is_empty());
}
