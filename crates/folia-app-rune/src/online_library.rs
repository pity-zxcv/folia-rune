//! Seam-side online library supply and collection resources.
//!
//! This is the rune half of upstream `buildHomeModel` + `createOnlineCollectionResource`:
//! the account supply owns the home cards; opening a card reads the first 150 rows and
//! then pages the remainder in the background at 1000-row stretches. Versionless playlist,
//! album and artist-song resources are reused for five minutes, as upstream's unversioned
//! memory reuse; cloud and listening-rank reads are never reused.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use folia_omni::{Account, Collection, CollectionKind};
use folia_ui_rune::collection::CollectionTrack;

pub const ONLINE_COLLECTION_FIRST_PAGE_SIZE: u32 = 150;
pub const ONLINE_COLLECTION_BACKGROUND_PAGE_SIZE: u32 = 1000;
/// Upstream COLLECTION_SYNC_PAGE_INTERVAL_MS: successful background pages are paced 100 ms apart.
pub const COLLECTION_SYNC_PAGE_INTERVAL_MS: u64 = 100;
/// Upstream COLLECTION_SYNC_RETRY_DELAYS_MS: a failed background page retries with this backoff
/// before the interruption surfaces.
pub const COLLECTION_SYNC_RETRY_DELAYS_MS: [u64; 3] = [500, 1500, 4000];
pub const UNVERSIONED_COLLECTION_REUSE: Duration = Duration::from_secs(5 * 60);
pub const HOME_WAIT: Duration = Duration::from_secs(5);

/// Upstream `OnlineGridViewCollectionDescriptor.type` strings, verbatim. The
/// collection resource key names rows by the same triple upstream's cache does.
pub fn collection_type_string(kind: CollectionKind) -> &'static str {
    match kind {
        CollectionKind::Playlist => "playlist",
        CollectionKind::Album => "album",
        CollectionKind::Artist => "artist_songs",
        CollectionKind::DailySongs => "daily_recommendations",
        CollectionKind::PersonalFm => "radio",
        CollectionKind::Cloud => "cloud",
        CollectionKind::ListeningRank => "listening_rank",
    }
}

pub fn collection_key(collection: &Collection) -> String {
    format!("online:{}:{}:{}", collection.provider, collection_type_string(collection.kind), collection.id)
}

/// Upstream `collectionRevision`: tracksUpdatedAt, updatedAt or trackCount changing
/// invalidates every loaded row. The strings join exactly as upstream's so log lines
/// compare one-to-one.
pub fn collection_revision(collection: &Collection) -> String {
    format!(
        "{}|{}|{}",
        collection.tracks_updated_at.map(|at| at.to_string()).unwrap_or_default(),
        collection.updated_at.map(|at| at.to_string()).unwrap_or_default(),
        collection.track_count.map(|count| count.to_string()).unwrap_or_default(),
    )
}

/// Upstream `resolveOnlineTracksTargetTime`: the version a disk snapshot of the rows is
/// written against. Zero means the collection exposes no version — a snapshot of it never
/// hits, exactly upstream.
pub fn collection_target_time(collection: &Collection) -> i64 {
    collection.tracks_updated_at.or(collection.updated_at).unwrap_or(0)
}

/// The tombstone/dedupe key a row is buried by. Upstream keys rows by playback key plus
/// the collection's own row name (`collectionRowId`); the omni contract does not expose
/// row names yet, so the online song key — provider and platform id — is the strongest
/// available key, as the append dedupe already documents.
pub fn row_tombstone_key(track: &folia_core::Track) -> Option<String> {
    track.online.as_ref().map(|online| format!("{}:{}", online.provider, online.id))
}

pub fn is_online_collection_key(key: &str) -> bool {
    key.starts_with("online:")
}

fn row_of(track: &folia_core::Track, liked: &std::collections::HashSet<String>) -> CollectionTrack {
    CollectionTrack {
        id: track.id,
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration: track.duration,
        // Remote art enters as a warmed cache file through OnlineHost; ImageCache's native
        // backend does not fetch http(s) itself.
        cover: None,
        file_name: None,
        file_path: None,
        file_last_modified: None,
        disc_number: None,
        track_number: None,
        aliases: Vec::new(),
        translated_names: Vec::new(),
        liked: track.online.as_ref().is_some_and(|online| liked.contains(&online.id)),
        online: track.online.as_ref().map(|online| (online.provider.clone(), online.id.clone())),
        artists: track.online_info.as_ref().map(|info| info.artists.iter().map(|artist| artist.name.clone()).collect()).unwrap_or_default(),
        cover_url: track.cover_url.clone(),
        listen_count: None,
    }
}

/// Rows as the surface shows them: tombstoned rows filtered out (upstream
/// `withoutTombstones`) and hearts marked from the account's liked ids.
pub fn rows_of(tracks: &[folia_core::Track], tombstones: &std::collections::HashSet<String>, liked: &std::collections::HashSet<String>) -> Vec<CollectionTrack> {
    tracks
        .iter()
        .filter(|track| tombstones.is_empty() || row_tombstone_key(track).is_none_or(|key| !tombstones.contains(&key)))
        .map(|track| row_of(track, liked))
        .collect()
}

#[derive(Clone)]
pub struct OnlineSupplySnapshot {
    pub account: Account,
    pub collections: Vec<Collection>,
    pub cloud_failed: bool,
    pub liked: Option<Vec<String>>,
    pub read_at: Instant,
}

/// One online collection resource. `revision` is the seam's generation counter: opening,
/// refreshing or account-supply replacement increments it, so late page answers are dropped.
pub struct OnlineCollectionResource {
    pub collection: Collection,
    /// Upstream `collectionRevision` of the descriptor the rows were read against. A
    /// supply refresh that changes it invalidates the rows and clears the tombstones.
    pub content_revision: String,
    pub tracks: Vec<folia_core::Track>,
    pub rows: Vec<CollectionTrack>,
    pub next_offset: u32,
    pub has_more: bool,
    pub total: Option<u64>,
    pub first_page_ready: bool,
    pub sync_interrupted: bool,
    pub in_flight: bool,
    pub reusable_until: Option<Instant>,
    pub last_page_at: Option<Instant>,
    pub revision: u64,
    pub tombstones: std::collections::HashSet<String>,
}

impl OnlineCollectionResource {
    pub fn new(collection: Collection, revision: u64) -> Self {
        let content_revision = collection_revision(&collection);
        Self {
            collection,
            content_revision,
            tracks: Vec::new(),
            rows: Vec::new(),
            next_offset: 0,
            has_more: false,
            total: None,
            first_page_ready: false,
            sync_interrupted: false,
            in_flight: false,
            reusable_until: None,
            last_page_at: None,
            revision,
            tombstones: std::collections::HashSet::new(),
        }
    }

    /// Upstream canReuse: while the content revision still matches, a versioned collection
    /// (`tracksUpdatedAt`/`updatedAt` present) reuses indefinitely, and an unversioned
    /// playlist/album/artist-song resource reuses for five minutes once ready. Tombstoned
    /// or interrupted resources never reuse; cloud/rank reads have no version and no short
    /// reuse either, so they revalidate every open — exactly upstream's rule shape.
    pub fn reusable_now(&self, now: Instant) -> bool {
        // Upstream canReuse: no tombstones, revision matched (the caller ensures that), and
        // either versioned (reusable indefinitely) or a shortly-reusable kind inside its
        // five minutes. An interrupted sync is reusable too — ensure resumes its walk.
        if !self.tombstones.is_empty() || !self.first_page_ready {
            return false;
        }
        if collection_target_time(&self.collection) > 0 {
            return true;
        }
        matches!(self.collection.kind, CollectionKind::Playlist | CollectionKind::Album | CollectionKind::Artist)
            && self.reusable_until.is_some_and(|until| now < until)
    }

    pub fn rebuild_rows(&mut self, liked: &std::collections::HashSet<String>) {
        self.rows = rows_of(&self.tracks, &self.tombstones, liked);
    }

    pub fn replace_first_page(&mut self, tracks: Vec<folia_core::Track>, next_offset: u32, has_more: bool, total: Option<u64>, liked: &std::collections::HashSet<String>) {
        self.tracks = tracks;
        self.rebuild_rows(liked);
        self.next_offset = next_offset;
        self.has_more = has_more;
        self.total = total.or(self.collection.track_count.map(u64::from));
        self.first_page_ready = true;
        self.sync_interrupted = false;
        self.last_page_at = Some(Instant::now());
        self.reusable_until = Some(Instant::now() + UNVERSIONED_COLLECTION_REUSE);
    }

    pub fn append_page(&mut self, mut page_tracks: Vec<folia_core::Track>, next_offset: u32, has_more: bool, liked: &std::collections::HashSet<String>) {
        // Upstream appendUniqueByKey keyed by playback key. Online track ids already are the
        // stable playback key hash; rows belonging to named collection rows are not exposed by
        // the omni contract yet, so the song key is the strongest available tombstone/dedupe key.
        let mut seen: std::collections::HashSet<i64> = self.tracks.iter().map(|track| track.id).collect();
        page_tracks.retain(|track| seen.insert(track.id));
        self.tracks.extend(page_tracks);
        self.rebuild_rows(liked);
        self.next_offset = self.next_offset.max(next_offset);
        self.has_more = has_more;
        self.last_page_at = Some(Instant::now());
        self.reusable_until = Some(Instant::now() + UNVERSIONED_COLLECTION_REUSE);
    }
}

/// One song's like-press run — the seam's port of upstream likePresses' Run. `wanted` is what
/// the last press asked for; `origin` is what the account held when the run began; `confirmed`
/// is the last state the service took within the run, if any. A failure reverts the shown
/// heart to `confirmed` or `origin` and ends the run.
#[derive(Debug, Clone, Copy)]
pub struct OnlineLikeRun {
    pub wanted: bool,
    pub origin: bool,
    pub confirmed: Option<bool>,
}

/// Owner of a home feed read — the provider plus the signed-in account, exactly upstream's
/// `LibraryHomeFeedOwner`. A feed answering one owner is never shown for another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeFeedOwner {
    pub provider: String,
    pub user: String,
}

/// Upstream `createHomeFeedResource`: one home feed (radio tab or favorite albums) is a
/// resource with an explicit owner. `ensure` reads only when this owner has not yet been
/// read whole; a partial read shows but does not count as read, so the next ensure re-reads
/// it. Generation checks live in the host: late answers land against a revision and the
/// state drops answers whose owner or revision no longer matches.
pub struct HomeFeedResource<T> {
    pub owner: Option<HomeFeedOwner>,
    pub data: Option<T>,
    /// The read completed whole (`isComplete` upstream — a partial radio feed shows what it
    /// has but is re-read next time).
    pub loaded: bool,
    pub in_flight: bool,
    pub revision: u64,
    /// The last read failed — upstream `status: 'error'`. Sticky data stays
    /// visible either way; the failure only surfaces when nothing is held.
    pub failed: bool,
}

impl<T> HomeFeedResource<T> {
    pub fn new() -> Self {
        Self { owner: None, data: None, loaded: false, in_flight: false, revision: 0, failed: false }
    }

    /// Upstream setOwner: a different owner voids the held data; the same owner keeps it.
    pub fn set_owner(&mut self, owner: Option<HomeFeedOwner>) {
        if self.owner == owner {
            return;
        }
        self.owner = owner;
        self.data = None;
        self.loaded = false;
    }

    /// Upstream ensure: read only when this owner has not been read whole yet.
    pub fn needs_read(&self) -> bool {
        self.owner.is_some() && !self.loaded && !self.in_flight
    }
}

impl<T> Default for HomeFeedResource<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// The radio tab's settled feed: personal FM batch, daily songs and the recommended
/// collections, plus the upstream partial marker. Tracks are typed online songs — the
/// personal FM plays them directly and the daily card IS these rows, no further read.
#[derive(Debug, Clone)]
pub struct RadioFeedData {
    pub personal_fm: Vec<folia_core::Track>,
    pub daily_songs: Vec<folia_core::Track>,
    pub recommended: Vec<Collection>,
    pub partial: bool,
}

/// Upstream key/type strings of the two special radio cards (`gridViewCollectionAdapters`).
pub const PERSONAL_FM_CARD_ID: &str = "personal_fm";
pub const DAILY_RECOMMENDATIONS_CARD_ID: &str = "daily_recommendations";
pub const HOME_FEED_RECOMMENDATION_LIMIT: u32 = 35;

/// The collection key a daily-recommendations card opens with. Upstream resolves the card
/// by identity fields, not display name; the seam keeps the type string in the key as with
/// every online collection.
pub fn daily_recommendations_key(provider: &str) -> String {
    format!("online:{provider}:daily_recommendations:{DAILY_RECOMMENDATIONS_CARD_ID}")
}

/// An explore song entry's card key: provider, the section it stands in and the song id.
/// The section keys the play queue — upstream plays the song with its section's songs.
pub fn explore_song_key(provider: &str, section: &str, song: &str) -> String {
    format!("online:{provider}:explore_song:{section}:{song}")
}

pub fn personal_fm_key(provider: &str) -> String {
    format!("online:{provider}:personal_fm:{PERSONAL_FM_CARD_ID}")
}

/// The artist surface beside the collection rows: the detail header answer and the first
/// album page, upstream's artist resource. Keyed by the artist collection's key so repeat
/// opens share the answer; `in_flight` single-flights the read exactly like the feed jobs.
#[derive(Clone, Debug, Default)]
pub struct ArtistSurfaceState {
    pub detail: Option<folia_omni::Artist>,
    pub albums: Vec<folia_omni::Collection>,
    pub loaded: bool,
    pub in_flight: bool,
    pub revision: u64,
    /// A page beyond the first is in flight — upstream lazy-pages one page at a time.
    pub album_page_in_flight: bool,
    /// A short page said the platform has no more; the lazy chain ends.
    pub albums_exhausted: bool,
}

#[derive(Default)]
pub struct OnlineLibraryState {
    pub supplies: HashMap<String, OnlineSupplySnapshot>,
    pub resources: HashMap<String, OnlineCollectionResource>,
    /// The account's liked song ids per provider, shared into row projection. Upstream
    /// keeps them in the account store; a failed liked read (`liked: None`) leaves the
    /// held ids untouched — the hearts stay as they were.
    pub liked: HashMap<String, std::sync::Arc<std::collections::HashSet<String>>>,
    /// Last home-entry account supply read per provider. Upstream refreshes at most once
    /// within HOME_WAIT_MS (5s); the same clock gates startup and re-entry.
    pub home_refresh_at: HashMap<String, Instant>,
    /// Consecutive account-read failures per provider — upstream whoUnknownAt/whoUnknownTimes.
    /// Where nobody is shown because the read failed, the next home entry waits HOME_WAIT
    /// doubled per consecutive failure, capped at WHO_RETRY_MAX_MS; a success clears the run.
    pub read_failures: HashMap<String, (Instant, u64)>,
    /// The radio tab feed (personal FM / daily songs / recommended playlists) per provider —
    /// one resource each, owned by provider+account exactly as upstream.
    pub radio_feeds: HashMap<String, HomeFeedResource<RadioFeedData>>,
    /// The account's favorite albums feed per provider.
    pub favorite_albums: HashMap<String, HomeFeedResource<Vec<Collection>>>,
    /// The explore page per provider — upstream scopes it to provider+account+language; the
    /// port's owner carries the account exactly as the radio feed, and the language is the
    /// app's single runtime language (a language change re-owners nothing upstream either
    /// unless it actually changes: the scope string compares).
    pub explore_feeds: HashMap<String, HomeFeedResource<Vec<folia_omni::ExploreSection>>>,
    pub artist_surfaces: std::collections::HashMap<String, ArtistSurfaceState>,
    pub next_revision: u64,
}

impl OnlineLibraryState {
    pub fn revision(&mut self) -> u64 {
        self.next_revision = self.next_revision.wrapping_add(1).max(1);
        self.next_revision
    }

    /// The liked ids of one provider, or an empty shared set where none were ever read.
    pub fn liked_set(&self, provider: &str) -> std::sync::Arc<std::collections::HashSet<String>> {
        self.liked.get(provider).cloned().unwrap_or_default()
    }

    /// Settles a supply's liked read. `Some` replaces the held ids; `None` keeps them,
    /// upstream's "the hearts stay as they were".
    pub fn apply_liked_read(&mut self, provider: &str, liked: Option<Vec<String>>) -> bool {
        match liked {
            Some(ids) => {
                self.liked.insert(provider.to_owned(), std::sync::Arc::new(ids.into_iter().collect()));
                true
            }
            None => false,
        }
    }

    /// One song's membership of the liked list changes — the optimistic write of a like
    /// press upstream (`wantedLikes` shows at once), or the confirmed settle of its request.
    /// Returns whether the set changed.
    pub fn set_liked(&mut self, provider: &str, song_id: &str, liked: bool) -> bool {
        let mut set = self.liked.get(provider).map(|arc| (**arc).clone()).unwrap_or_default();
        let changed = if liked { set.insert(song_id.to_owned()) } else { set.remove(song_id) };
        if changed {
            self.liked.insert(provider.to_owned(), std::sync::Arc::new(set));
        }
        changed
    }

    pub fn supply_collections(&self, provider: &str) -> &[Collection] {
        self.supplies.get(provider).map(|supply| supply.collections.as_slice()).unwrap_or(&[])
    }

    pub fn collection_for_key(&self, key: &str) -> Option<&Collection> {
        self.resources.get(key).map(|resource| &resource.collection).or_else(|| {
            self.supplies.values().flat_map(|supply| supply.collections.iter()).find(|collection| collection_key(collection) == key)
        }).or_else(|| {
            // Recommended playlists of the radio tab and favorite albums open through the
            // same collection flow; their descriptors live on the feeds, not the supply.
            self.radio_feeds
                .values()
                .filter_map(|resource| resource.data.as_ref())
                .flat_map(|feed| feed.recommended.iter())
                .chain(self.favorite_albums.values().filter_map(|resource| resource.data.as_ref()).flatten())
                .find(|collection| collection_key(collection) == key)
        }).or_else(|| {
            // An artist surface's albums open as ordinary album collections — upstream's
            // open-album action routes to the same collection layer the supply cards use.
            self.artist_surfaces.values().flat_map(|surface| surface.albums.iter()).find(|collection| collection_key(collection) == key)
        })
    }

    /// Replace only the type-playlist rows of a playlists refresh, exactly upstream's
    /// readPlaylists settlement: cloud/rank entries and their held state are untouched.
    pub fn replace_refreshed_playlists(&mut self, provider: &str, playlists: Vec<Collection>) {
        let Some(supply) = self.supplies.get_mut(provider) else { return };
        supply.collections.retain(|collection| collection.kind != CollectionKind::Playlist);
        let mut insert_at = 0;
        for playlist in playlists {
            supply.collections.insert(insert_at, playlist);
            insert_at += 1;
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn collection(kind: CollectionKind) -> Collection {
        Collection {
            updated_at: None,
            tracks_updated_at: None,
            provider: "ytm".into(),
            id: "pl".into(),
            kind,
            name: "Mix".into(),
            cover_url: None,
            track_count: Some(3),
            album_count: None,
            creator: None,
            description: None,
            published: None,
            play_count: None,
            owned: false,
            rank_range: None,
        }
    }

    fn track(id: i64) -> folia_core::Track {
        folia_core::Track { id, title: format!("t{id}"), ..Default::default() }
    }

    fn no_likes() -> std::collections::HashSet<String> {
        std::collections::HashSet::new()
    }

    #[test]
    fn first_page_projects_rows_and_short_reuse_window() {
        let mut resource = OnlineCollectionResource::new(collection(CollectionKind::Playlist), 1);
        resource.replace_first_page(vec![track(-1), track(-2)], 150, true, Some(300), &no_likes());
        assert_eq!(resource.rows.len(), 2);
        assert_eq!(resource.rows[0].id, -1);
        assert!(resource.reusable_now(Instant::now()));
        assert!(!OnlineCollectionResource::new(collection(CollectionKind::Cloud), 1).reusable_now(Instant::now()));
    }

    #[test]
    fn versioned_resources_reuse_indefinitely() {
        // Upstream canReuse: a collection whose version the rows still answer never expires;
        // the five-minute window is only for versionless reads.
        let mut versioned = collection(CollectionKind::Playlist);
        versioned.tracks_updated_at = Some(1_700_000_000_000);
        let mut resource = OnlineCollectionResource::new(versioned, 1);
        resource.replace_first_page(vec![track(-1)], 150, false, Some(1), &no_likes());
        let later = Instant::now() + std::time::Duration::from_secs(60 * 60);
        assert!(resource.reusable_now(later));
        assert_eq!(collection_target_time(&resource.collection), 1_700_000_000_000);
    }

    #[test]
    fn tombstoned_rows_leave_the_projection() {
        let mut resource = OnlineCollectionResource::new(collection(CollectionKind::Playlist), 1);
        let mut online_track = track(-1);
        online_track.online = Some(folia_core::OnlineId { provider: "ytm".into(), id: "song-1".into() });
        resource.replace_first_page(vec![online_track, track(-2)], 150, false, Some(2), &no_likes());
        assert_eq!(resource.rows.len(), 2);
        resource.tombstones.insert("ytm:song-1".to_owned());
        resource.rebuild_rows(&no_likes());
        assert_eq!(resource.rows.len(), 1);
        assert_eq!(resource.rows[0].id, -2);
    }

    #[test]
    fn rows_carry_the_accounts_heart() {
        let mut resource = OnlineCollectionResource::new(collection(CollectionKind::Playlist), 1);
        let mut online_track = track(-1);
        online_track.online = Some(folia_core::OnlineId { provider: "ytm".into(), id: "song-1".into() });
        let liked: std::collections::HashSet<String> = ["song-1".to_owned()].into_iter().collect();
        resource.replace_first_page(vec![online_track, track(-2)], 150, false, Some(2), &liked);
        assert!(resource.rows[0].liked);
        assert!(!resource.rows[1].liked);
    }

    #[test]
    fn failed_liked_read_keeps_the_held_hearts() {
        let mut state = OnlineLibraryState::default();
        assert!(state.apply_liked_read("ytm", Some(vec!["a".to_owned()])));
        assert!(state.liked_set("ytm").contains("a"));
        assert!(!state.apply_liked_read("ytm", None));
        assert!(state.liked_set("ytm").contains("a"));
    }

    #[test]
    fn append_dedupes_by_stable_online_track_id() {
        let mut resource = OnlineCollectionResource::new(collection(CollectionKind::Playlist), 1);
        resource.replace_first_page(vec![track(-1)], 150, true, Some(3), &no_likes());
        resource.append_page(vec![track(-1), track(-2)], 300, false, &no_likes());
        assert_eq!(resource.tracks.iter().map(|track| track.id).collect::<Vec<_>>(), vec![-1, -2]);
        assert_eq!(resource.next_offset, 300);
        assert!(!resource.has_more);
    }

    #[test]
    fn playlist_refresh_preserves_cloud_and_rank_entries() {
        let mut state = OnlineLibraryState::default();
        let mut cloud = collection(CollectionKind::Cloud);
        cloud.id = "cloud".into();
        let mut rank = collection(CollectionKind::ListeningRank);
        rank.id = "rank".into();
        state.supplies.insert("ytm".into(), OnlineSupplySnapshot {
            account: Account { id: "u".into(), nickname: "u".into(), avatar_url: None, vip: false },
            collections: vec![cloud, rank],
            cloud_failed: false,
            liked: None,
            read_at: Instant::now(),
        });
        state.replace_refreshed_playlists("ytm", vec![collection(CollectionKind::Playlist)]);
        let kinds = state.supplies["ytm"].collections.iter().map(|collection| collection.kind).collect::<Vec<_>>();
        assert_eq!(kinds, vec![CollectionKind::Playlist, CollectionKind::Cloud, CollectionKind::ListeningRank]);
    }
    fn owner(provider: &str, user: &str) -> HomeFeedOwner {
        HomeFeedOwner { provider: provider.into(), user: user.into() }
    }

    #[test]
    fn feed_set_owner_resets_data_and_loaded() {
        let mut feed = HomeFeedResource::<Vec<String>>::new();
        feed.set_owner(Some(owner("ytm", "u1")));
        feed.data = Some(vec!["rows".to_string()]);
        feed.loaded = true;
        // Same owner is a no-op: upstream keeps the feed across redundant supply answers.
        feed.set_owner(Some(owner("ytm", "u1")));
        assert!(feed.loaded && feed.data.is_some());
        // A different account voids everything — one owner's feed never shows for another.
        feed.set_owner(Some(owner("ytm", "u2")));
        assert!(!feed.loaded && feed.data.is_none());
        // Sign-out drops the owner and the data.
        feed.data = Some(vec!["rows".to_string()]);
        feed.loaded = true;
        feed.set_owner(None);
        assert!(feed.owner.is_none() && feed.data.is_none() && !feed.loaded);
    }

    #[test]
    fn feed_needs_read_only_for_unread_owner() {
        let mut feed = HomeFeedResource::<u8>::new();
        // No owner (signed out): never read.
        assert!(!feed.needs_read());
        feed.set_owner(Some(owner("ytm", "u1")));
        assert!(feed.needs_read());
        // In flight: no duplicate reads.
        feed.in_flight = true;
        assert!(!feed.needs_read());
        feed.in_flight = false;
        // Read whole: no re-read for this owner.
        feed.loaded = true;
        assert!(!feed.needs_read());
    }

    #[test]
    fn partial_read_shows_but_rereads() {
        // Upstream: a partial radio feed renders what it has yet does not count as read —
        // the next ensure re-reads it.
        let mut feed = HomeFeedResource::<u8>::new();
        feed.set_owner(Some(owner("ytm", "u1")));
        feed.data = Some(1);
        feed.loaded = false; // partial: data present, loaded stays false
        assert!(feed.data.is_some());
        assert!(feed.needs_read());
        feed.loaded = true; // a whole answer settles it
        assert!(!feed.needs_read());
    }

    #[test]
    fn set_liked_mutates_shared_set() {
        let mut state = OnlineLibraryState::default();
        assert!(state.set_liked("ytm", "song-1", true));
        assert!(state.liked_set("ytm").contains("song-1"));
        // Re-adding the same id is not a change; removing it is.
        assert!(!state.set_liked("ytm", "song-1", true));
        assert!(state.set_liked("ytm", "song-1", false));
        assert!(!state.liked_set("ytm").contains("song-1"));
        // A fresh read replaces whatever optimistic presses wrote — upstream's settlement.
        state.apply_liked_read("ytm", Some(vec!["other".to_owned()]));
        assert!(!state.liked_set("ytm").contains("song-1"));
        assert!(state.liked_set("ytm").contains("other"));
    }

}
