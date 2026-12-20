//! Facade `update_collection_tracks` fixtures — upstream `omni.updateCollectionTracks` semantics
//! exactly: read-only list types refuse before any provider call, the mutation capability gate
//! answers unsupported, every other collection kind delegates to the provider's
//! `mutations.updatePlaylistTracks` with the operation and tracks as given (the same-provider and
//! playlist-kind validation lives in the caller layer upstream — `addSongsToPlaylist` — not here),
//! and provider failures propagate unchanged.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use folia_core::{OnlineId, Track};
use folia_omni::{
    Account, AudioSource, BoxFuture, Capabilities, Collection, CollectionDetail, CollectionKind, ExploreSection, LoginCode, LoginState, OmniError,
    Page, Provider, ProviderLyrics, RadioFeed,
};

#[derive(Default)]
struct MutationCalls {
    updates: Vec<(String, Vec<String>, bool)>,
}

struct FakeMutations {
    calls: Arc<Mutex<MutationCalls>>,
    capable: bool,
    fail: bool,
}

fn song(provider: &str, id: &str) -> OnlineId {
    OnlineId { provider: provider.to_owned(), id: id.to_owned() }
}

impl Provider for FakeMutations {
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
    fn capabilities(&self) -> Capabilities {
        Capabilities { playlist_track_mutations: self.capable, ..Capabilities::default() }
    }
    fn update_playlist_tracks<'a>(
        &'a self,
        playlist: &'a Collection,
        songs: &'a [OnlineId],
        add: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        self.calls.lock().unwrap().updates.push((
            playlist.id.clone(),
            songs.iter().map(|song| song.id.clone()).collect(),
            add,
        ));
        let fail = self.fail;
        Box::pin(async move {
            if fail {
                return Err(OmniError::Response("platform said no".to_owned()));
            }
            Ok(())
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

fn omni_with(provider: FakeMutations) -> folia_omni::Omni {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dir = std::env::temp_dir().join(format!("folia-omni-mutfix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let omni = folia_omni::Omni::new(dir, "folia-test-mutfix".to_owned()).unwrap();
    omni.add_provider(Arc::new(provider));
    omni
}

fn fake(capable: bool, fail: bool) -> (folia_omni::Omni, Arc<Mutex<MutationCalls>>) {
    let calls = Arc::new(Mutex::new(MutationCalls::default()));
    (omni_with(FakeMutations { calls: calls.clone(), capable, fail }), calls)
}

#[tokio::test]
async fn add_delegates_with_operation_and_tracks_in_order() {
    let (omni, calls) = fake(true, false);
    let songs = vec![song("fake", "s-1"), song("fake", "s-2")];
    omni.update_collection_tracks(&collection(CollectionKind::Playlist), true, &songs).await.unwrap();
    assert_eq!(calls.lock().unwrap().updates, vec![("c-1".to_owned(), vec!["s-1".to_owned(), "s-2".to_owned()], true)]);
}

#[tokio::test]
async fn del_passes_the_remove_operation() {
    let (omni, calls) = fake(true, false);
    omni.update_collection_tracks(&collection(CollectionKind::Playlist), false, &[song("fake", "s-1")]).await.unwrap();
    assert_eq!(calls.lock().unwrap().updates[0].2, false, "operation 'del' reaches the provider as removal");
}

#[tokio::test]
async fn read_only_list_types_refuse_before_any_provider_call() {
    let (omni, calls) = fake(true, false);
    let result = omni.update_collection_tracks(&collection(CollectionKind::ListeningRank), true, &[song("fake", "s-1")]).await;
    assert!(matches!(result, Err(OmniError::Unsupported(_))), "upstream isReadOnlyListType: {result:?}");
    assert!(calls.lock().unwrap().updates.is_empty(), "no provider call for a read-only list");
}

#[tokio::test]
async fn capability_gate_refuses_without_playlist_track_mutations() {
    let (omni, calls) = fake(false, false);
    let result = omni.update_collection_tracks(&collection(CollectionKind::Playlist), true, &[song("fake", "s-1")]).await;
    assert!(matches!(result, Err(OmniError::Unsupported(_))), "{result:?}");
    assert!(calls.lock().unwrap().updates.is_empty());
}

#[tokio::test]
async fn non_readonly_kinds_delegate_exactly_as_upstream() {
    // Upstream `updateCollectionTracks` refuses only listening_rank/artist_songs: every other kind
    // reaches the provider, which decides. The playlist-kind restriction lives in the caller layer.
    let (omni, calls) = fake(true, false);
    omni.update_collection_tracks(&collection(CollectionKind::Cloud), true, &[song("fake", "s-9")]).await.unwrap();
    assert_eq!(calls.lock().unwrap().updates.len(), 1, "cloud kind reaches the provider exactly as upstream passes it through");
}

#[tokio::test]
async fn mixed_provider_songs_are_not_checked_at_this_layer() {
    // Upstream validates song-provider alignment in `addSongsToPlaylist`, not in
    // `updateCollectionTracks`: this primitive passes the tracks as given.
    let (omni, calls) = fake(true, false);
    let songs = vec![song("fake", "s-1"), song("other", "x-1")];
    omni.update_collection_tracks(&collection(CollectionKind::Playlist), true, &songs).await.unwrap();
    assert_eq!(calls.lock().unwrap().updates[0].1, vec!["s-1".to_owned(), "x-1".to_owned()]);
}

#[tokio::test]
async fn provider_failure_propagates_unchanged() {
    let (omni, _calls) = fake(true, true);
    let result = omni.update_collection_tracks(&collection(CollectionKind::Playlist), true, &[song("fake", "s-1")]).await;
    assert!(matches!(result, Err(OmniError::Response(_))), "the mutation failure reaches the caller exactly: {result:?}");
}
