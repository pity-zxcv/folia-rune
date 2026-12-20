//! Facade fixtures for the collection write primitives upstream's collection mutation controller
//! (`collectionMutations.service.ts`) consumes:
//!
//! - `dislike_song` is upstream `omni.dislikeSong` (omni.ts:1802): gated on `canDislikeSong` —
//!   the source must be shown, the provider must carry the `recommendations` capability, and the
//!   provider must implement the mutation — then delegates with the song's media id and returns
//!   `{ replacement?, limitReached?, removed? }` exactly as the provider answered.
//! - `rename_collection`/`delete_collection` have NO omni-level primitive upstream: upstream routes
//!   them through the library mutation ports (local folia playlist storage; navidrome's
//!   `updatePlaylist`/`deletePlaylist` subsonic calls), and online-provider playlists cannot be
//!   renamed or deleted at all. The Rust port keeps navidrome inside folia-omni, so the facade
//!   exposes the operations as provider capabilities: providers that cannot rename or delete a
//!   collection answer Unsupported, which is exactly the shape upstream's optional port methods
//!   (`renamePlaylist?`/`deletePlaylist?`) produce when absent.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use folia_core::{OnlineId, Track};
use folia_omni::{
    Account, AudioSource, BoxFuture, Capabilities, Collection, CollectionDetail, CollectionKind, DislikeOutcome, ExploreSection, LoginCode,
    LoginState, OmniError, Page, Provider, ProviderLyrics, RadioFeed,
};

#[derive(Default)]
struct Calls {
    dislikes: Vec<String>,
    renames: Vec<(String, String)>,
    deletes: Vec<String>,
}

struct FakeWrites {
    calls: Arc<Mutex<Calls>>,
    recommendations: bool,
    dislike_fails: bool,
    outcome: DislikeOutcome,
}

fn song(provider: &str, id: &str) -> OnlineId {
    OnlineId { provider: provider.to_owned(), id: id.to_owned() }
}

impl Provider for FakeWrites {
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
        Capabilities { recommendations: self.recommendations, ..Capabilities::default() }
    }
    fn dislike_song<'a>(&'a self, song: &'a OnlineId) -> BoxFuture<'a, Result<DislikeOutcome, OmniError>> {
        self.calls.lock().unwrap().dislikes.push(song.id.clone());
        let outcome = self.outcome.clone();
        let fails = self.dislike_fails;
        Box::pin(async move {
            if fails {
                return Err(OmniError::Response("platform said no".to_owned()));
            }
            Ok(outcome)
        })
    }
    fn rename_playlist<'a>(&'a self, playlist: &'a Collection, name: &'a str) -> BoxFuture<'a, Result<(), OmniError>> {
        self.calls.lock().unwrap().renames.push((playlist.id.clone(), name.to_owned()));
        Box::pin(async { Ok(()) })
    }
    fn delete_playlist<'a>(&'a self, playlist: &'a Collection) -> BoxFuture<'a, Result<(), OmniError>> {
        self.calls.lock().unwrap().deletes.push(playlist.id.clone());
        Box::pin(async { Ok(()) })
    }
}

/// A provider implementing none of the writes — upstream's absent optional port methods.
struct BareProvider;

impl Provider for BareProvider {
    fn id(&self) -> &'static str {
        "bare"
    }
    fn display_name(&self) -> &'static str {
        "Bare"
    }
    fn search_songs<'a>(&'a self, _query: &'a str, _limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move { Ok(Page::empty(offset)) })
    }
    fn audio_source<'a>(&'a self, _song: &'a OnlineId, _quality: folia_core::AudioQuality) -> BoxFuture<'a, Result<AudioSource, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("bare audio")) })
    }
    fn lyrics<'a>(&'a self, _song: &'a OnlineId) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        Box::pin(async { Ok(None) })
    }
    fn login_code(&self) -> BoxFuture<'_, Result<LoginCode, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("bare login")) })
    }
    fn check_login<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<LoginState, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("bare login")) })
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
        Box::pin(async { Err(OmniError::Unsupported("bare detail")) })
    }
    fn set_subscribed<'a>(&'a self, _collection: &'a Collection, _subscribed: bool) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Ok(()) })
    }
    fn favorite_albums(&self) -> BoxFuture<'_, Result<Vec<Collection>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn radio_feed(&self, _limit: u32) -> BoxFuture<'_, Result<RadioFeed, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("bare radio")) })
    }
    fn explore(&self) -> BoxFuture<'_, Result<Vec<ExploreSection>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn sized_cover(&self, _url: &str, _px: u32) -> Option<String> {
        None
    }
}

fn collection(provider: &str) -> Collection {
    Collection {
        updated_at: None,
        tracks_updated_at: None,
        provider: provider.to_owned(),
        id: "c-1".to_owned(),
        kind: CollectionKind::Playlist,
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

fn omni_with<P: Provider + 'static>(provider: P) -> folia_omni::Omni {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dir = std::env::temp_dir().join(format!("folia-omni-writefix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let omni = folia_omni::Omni::new(dir, "folia-test-writefix".to_owned()).unwrap();
    omni.add_provider(Arc::new(provider));
    omni
}

fn fake(recommendations: bool) -> (folia_omni::Omni, Arc<Mutex<Calls>>) {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let outcome = DislikeOutcome { replacement: None, limit_reached: false, removed: false };
    (omni_with(FakeWrites { calls: calls.clone(), recommendations, dislike_fails: false, outcome }), calls)
}

// ---- dislike_song: upstream omni.dislikeSong ----

#[tokio::test]
async fn dislike_delegates_with_the_media_id() {
    let (omni, calls) = fake(true);
    omni.dislike_song(&song("fake", "s-1")).await.unwrap();
    assert_eq!(calls.lock().unwrap().dislikes, vec!["s-1".to_owned()], "provider.recommendations.dislikeSong(song.id)");
}

#[tokio::test]
async fn dislike_outcome_passes_through_exactly() {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let replacement = Track { online: Some(song("fake", "s-2")), title: "replacement".to_owned(), ..Track::default() };
    let outcome = DislikeOutcome { replacement: Some(replacement), limit_reached: true, removed: true };
    let omni = omni_with(FakeWrites { calls: calls.clone(), recommendations: true, dislike_fails: false, outcome });
    let result = omni.dislike_song(&song("fake", "s-1")).await.unwrap();
    assert!(result.limit_reached && result.removed, "{result:?}");
    assert_eq!(result.replacement.and_then(|track| track.online).map(|id| id.id), Some("s-2".to_owned()));
}

#[tokio::test]
async fn dislike_refuses_without_the_recommendations_capability() {
    let (omni, calls) = fake(false);
    let result = omni.dislike_song(&song("fake", "s-1")).await;
    assert!(matches!(result, Err(OmniError::Unsupported(_))), "unsupported(provider, 'recommendation-dislike'): {result:?}");
    assert!(calls.lock().unwrap().dislikes.is_empty(), "the gate refuses before any provider call");
}

#[tokio::test]
async fn dislike_refuses_for_a_provider_without_the_mutation() {
    // Upstream `Boolean(provider?.recommendations?.dislikeSong)`: the absent optional method makes
    // the gate unsupported — the Rust default trait method plays that role.
    let omni = omni_with(BareProvider);
    let result = omni.dislike_song(&song("bare", "s-1")).await;
    assert!(matches!(result, Err(OmniError::Unsupported(_))), "{result:?}");
}

#[tokio::test]
async fn dislike_failure_propagates_unchanged() {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let outcome = DislikeOutcome { replacement: None, limit_reached: false, removed: false };
    let omni = omni_with(FakeWrites { calls, recommendations: true, dislike_fails: true, outcome });
    let result = omni.dislike_song(&song("fake", "s-1")).await;
    assert!(matches!(result, Err(OmniError::Response(_))), "{result:?}");
}

// ---- rename/delete: the navidrome-shaped provider capability ----

#[tokio::test]
async fn rename_delegates_with_id_and_name() {
    let (omni, calls) = fake(true);
    omni.rename_collection(&collection("fake"), "new name").await.unwrap();
    assert_eq!(calls.lock().unwrap().renames, vec![("c-1".to_owned(), "new name".to_owned())]);
}

#[tokio::test]
async fn delete_delegates_with_id() {
    let (omni, calls) = fake(true);
    omni.delete_collection(&collection("fake")).await.unwrap();
    assert_eq!(calls.lock().unwrap().deletes, vec!["c-1".to_owned()]);
}

#[tokio::test]
async fn rename_and_delete_refuse_for_providers_without_them() {
    // Upstream has no omni-level rename/delete at all: online-provider playlists can never be
    // renamed or deleted. Only port-backed sources (navidrome; local folia storage outside omni)
    // implement the operations, so the bare provider answers Unsupported exactly as upstream's
    // absent `renamePlaylist?`/`deletePlaylist?` port methods leave the action unsupported.
    let omni = omni_with(BareProvider);
    let renamed = omni.rename_collection(&collection("bare"), "x").await;
    assert!(matches!(renamed, Err(OmniError::Unsupported(_))), "{renamed:?}");
    let deleted = omni.delete_collection(&collection("bare")).await;
    assert!(matches!(deleted, Err(OmniError::Unsupported(_))), "{deleted:?}");
}
