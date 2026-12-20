//! Facade `read_account_supply` fixtures — upstream `readAccount` supply semantics: the
//! playlists are walked in pages of PLAYLIST_PAGE_SIZE never past PLAYLIST_OFFSET_LIMIT, the
//! cloud entry and the ranking's entries append in upstream order, each part failing isolated
//! except the playlists, whose failure fails the read and skips the liked songs.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use folia_core::{OnlineId, Track};
use folia_omni::{
    Account, AudioSource, BoxFuture, Collection, CollectionDetail, CollectionKind, ExploreSection, LoginCode, LoginState, OmniError,
    Page, Provider, ProviderLyrics, RadioFeed,
};

fn collection(provider: &str, kind: CollectionKind, id: &str) -> Collection {
    Collection {
        updated_at: None,
        tracks_updated_at: None,
        provider: provider.to_owned(),
        id: id.to_owned(),
        kind,
        name: format!("Collection {id}"),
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

struct FakeLibrary {
    calls: Arc<Mutex<Vec<(u32, u32)>>>,
    playlist_count: u32,
    cloud: Option<Collection>,
    fail_cloud: bool,
    fail_playlists: bool,
    rank_entries: Vec<Collection>,
    liked: Option<Vec<String>>,
    liked_asked: Arc<Mutex<bool>>,
}

impl Default for FakeLibrary {
    fn default() -> Self {
        FakeLibrary {
            calls: Arc::new(Mutex::new(Vec::new())),
            playlist_count: 0,
            cloud: None,
            fail_cloud: false,
            fail_playlists: false,
            rank_entries: Vec::new(),
            liked: None,
            liked_asked: Arc::new(Mutex::new(false)),
        }
    }
}

impl Provider for FakeLibrary {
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
        Box::pin(async { Ok(Some(Account { id: "u-1".to_owned(), nickname: "User".to_owned(), avatar_url: None, vip: false })) })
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
    fn user_playlists_page<'a>(&'a self, _user: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        let calls = self.calls.clone();
        let count = self.playlist_count;
        let fail = self.fail_playlists;
        Box::pin(async move {
            calls.lock().unwrap().push((limit, offset));
            if fail {
                return Err(OmniError::Response("playlists refused".to_owned()));
            }
            if offset >= count {
                return Ok(Page { items: Vec::new(), total: Some(u64::from(count)), has_more: false, next_offset: offset });
            }
            let end = (offset + limit).min(count);
            let items = (offset..end).map(|n| collection("fake", CollectionKind::Playlist, &format!("pl-{n}"))).collect::<Vec<_>>();
            let has_more = end < count;
            Ok(Page { items, total: Some(u64::from(count)), has_more, next_offset: end })
        })
    }
    fn cloud_collection<'a>(&'a self, _account: &'a Account) -> BoxFuture<'a, Result<Option<Collection>, OmniError>> {
        let cloud = self.cloud.clone();
        let fail = self.fail_cloud;
        Box::pin(async move {
            if fail {
                return Err(OmniError::Response("cloud refused".to_owned()));
            }
            Ok(cloud)
        })
    }
    fn listening_rank_collections<'a>(&'a self, _account: &'a Account) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        let ranks = self.rank_entries.clone();
        Box::pin(async move { Ok(ranks) })
    }
    fn liked_song_ids(&self) -> BoxFuture<'_, Result<Option<Vec<String>>, OmniError>> {
        let liked = self.liked.clone();
        let asked = self.liked_asked.clone();
        Box::pin(async move {
            *asked.lock().unwrap() = true;
            Ok(liked)
        })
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
}

fn omni_with<P: Provider + 'static>(provider: P, tag: &str) -> folia_omni::Omni {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dir = std::env::temp_dir().join(format!("folia-omni-supplyfix-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let omni = folia_omni::Omni::new(dir, format!("folia-test-supplyfix-{tag}")).unwrap();
    omni.add_provider(Arc::new(provider));
    omni
}

#[tokio::test]
async fn playlists_walk_in_pages_of_fifty_until_done() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let omni = omni_with(FakeLibrary { playlist_count: 120, calls: calls.clone(), ..FakeLibrary::default() }, "walk");
    let supply = omni.read_account_supply("fake").await.unwrap().unwrap();
    let playlists = supply.collections.iter().filter(|entry| entry.kind == CollectionKind::Playlist).count();
    assert_eq!(playlists, 120);
    // 120 playlists at 50 a page: offsets 0, 50, 100 — then has_more false ends the walk.
    assert_eq!(*calls.lock().unwrap(), vec![(50, 0), (50, 50), (50, 100)]);
}

#[tokio::test]
async fn walk_stops_at_the_offset_limit() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let omni = omni_with(FakeLibrary { playlist_count: 5000, calls: calls.clone(), ..FakeLibrary::default() }, "cap");
    let supply = omni.read_account_supply("fake").await.unwrap().unwrap();
    let playlists = supply.collections.iter().filter(|entry| entry.kind == CollectionKind::Playlist).count();
    assert_eq!(playlists, 1000, "the walk never reads past PLAYLIST_OFFSET_LIMIT");
    let asked = calls.lock().unwrap();
    assert_eq!(asked.len(), 20);
    assert_eq!(asked.last().copied(), Some((50, 950)));
}

#[tokio::test]
async fn cloud_and_rank_entries_append_after_playlists_in_order() {
    let mut rank = collection("fake", CollectionKind::ListeningRank, "listening-rank-week-u-1");
    rank.rank_range = Some("week".to_owned());
    let fake = FakeLibrary {
        playlist_count: 3,
        cloud: Some(collection("fake", CollectionKind::Cloud, "cloud")),
        rank_entries: vec![rank],
        liked: Some(vec!["s-1".to_owned()]),
        ..FakeLibrary::default()
    };
    let omni = omni_with(fake, "order");
    let supply = omni.read_account_supply("fake").await.unwrap().unwrap();
    let kinds = supply.collections.iter().map(|entry| entry.kind).collect::<Vec<_>>();
    assert_eq!(
        kinds,
        vec![
            CollectionKind::Playlist,
            CollectionKind::Playlist,
            CollectionKind::Playlist,
            CollectionKind::Cloud,
            CollectionKind::ListeningRank,
        ],
        "upstream push order: playlists, then the cloud entry, then the ranking entries"
    );
    assert!(!supply.cloud_failed);
    assert_eq!(supply.liked.as_deref(), Some(&["s-1".to_owned()][..]));
}

#[tokio::test]
async fn cloud_failure_is_isolated_and_reported() {
    let fake = FakeLibrary {
        playlist_count: 2,
        cloud: Some(collection("fake", CollectionKind::Cloud, "cloud")),
        fail_cloud: true,
        liked: Some(vec!["s-1".to_owned()]),
        ..FakeLibrary::default()
    };
    let omni = omni_with(fake, "cloudfail");
    let supply = omni.read_account_supply("fake").await.unwrap().unwrap();
    assert!(supply.cloud_failed);
    assert!(supply.collections.iter().all(|entry| entry.kind != CollectionKind::Cloud));
    assert_eq!(supply.collections.len(), 2);
    assert!(supply.liked.is_some(), "the liked songs are still read");
}

#[tokio::test]
async fn playlist_failure_fails_the_read_and_skips_the_liked() {
    let liked_asked = Arc::new(Mutex::new(false));
    let fake = FakeLibrary {
        playlist_count: 5,
        fail_playlists: true,
        liked: Some(vec!["s-1".to_owned()]),
        liked_asked: liked_asked.clone(),
        ..FakeLibrary::default()
    };
    let omni = omni_with(fake, "plfail");
    assert!(omni.read_account_supply("fake").await.is_err());
    assert!(!*liked_asked.lock().unwrap(), "the liked songs are not attempted when the playlists fail");
}

#[tokio::test]
async fn refresh_playlists_reads_the_walk_alone() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let omni = omni_with(FakeLibrary { playlist_count: 60, calls: calls.clone(), ..FakeLibrary::default() }, "refresh");
    let playlists = omni.refresh_account_playlists("fake").await.unwrap();
    assert_eq!(playlists.len(), 60);
    assert_eq!(*calls.lock().unwrap(), vec![(50, 0), (50, 50)]);
}

struct RankCatalog {
    spans: Arc<Mutex<Vec<String>>>,
    reads: Arc<std::sync::atomic::AtomicUsize>,
}

impl Provider for RankCatalog {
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
    fn listening_rank_tracks<'a>(&'a self, range: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        let spans = self.spans.clone();
        let reads = self.reads.clone();
        Box::pin(async move {
            spans.lock().unwrap().push(range.to_owned());
            reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(Page::empty(offset + limit))
        })
    }
}

#[tokio::test]
async fn listening_rank_tracks_read_the_entry_span() {
    use std::sync::atomic::Ordering;
    let spans = Arc::new(Mutex::new(Vec::new()));
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let omni = omni_with(RankCatalog { spans: spans.clone(), reads: reads.clone() }, "rank");

    let mut entry = collection("fake", CollectionKind::ListeningRank, "listening-rank-week-u-1");
    entry.rank_range = Some("week".to_owned());
    omni.collection_tracks(&entry, 30, 0).await.unwrap();
    assert_eq!(spans.lock().unwrap().as_slice(), &["week".to_owned()][..]);

    // An entry naming no span is not one this build made: there is nothing to read for it.
    let spanless = collection("fake", CollectionKind::ListeningRank, "listening-rank-unknown");
    let page = omni.collection_tracks(&spanless, 30, 0).await.unwrap();
    assert!(page.items.is_empty());
    assert_eq!(reads.load(Ordering::SeqCst), 1, "the spanless entry never reaches the provider");
}
