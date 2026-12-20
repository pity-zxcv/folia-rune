//! Async access to `folia-omni` for the pull-based rune host.
//!
//! The iced controller owns online playback through abortable `Task`s. Rune
//! has no task object, so this host keeps a small Tokio runtime behind a
//! channel interface: jobs are started from the UI thread, finish on runtime
//! workers, and are polled by the frame pump. Dropping a job aborts it,
//! matching iced's abort-on-drop handle.

use std::sync::mpsc;
use std::thread;

use folia_core::{AudioInput, AudioQuality, Lyrics, Track};
use folia_omni::{AccountSupply, Collection, Omni, OmniError, Page};

fn wake() {
    if let Some(waker) = crate::SCAN_WAKER.get() {
        waker();
    }
}

/// The provider-session restore seam: `Omni::restore_session` reads the OS keyring and installs
/// the saved payload into the provider. The trait lets the startup wiring be unit-tested without
/// touching the real keyring.
pub(crate) trait SessionRestoreBackend {
    fn restore_session(&self, provider: &str) -> Result<bool, OmniError>;
}

impl SessionRestoreBackend for Omni {
    fn restore_session(&self, provider: &str) -> Result<bool, OmniError> {
        Omni::restore_session(self, provider)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SessionRestoreSummary {
    pub restored: usize,
    pub missing: usize,
    pub failed: usize,
}

/// Restore every available built-in provider from the keyring. A failure on one provider is
/// logged and isolated so the remaining providers still restore; no payload is ever logged.
pub(crate) fn restore_all_sessions<B: SessionRestoreBackend>(backend: &B, providers: &[String]) -> SessionRestoreSummary {
    let mut summary = SessionRestoreSummary::default();
    for provider in providers {
        match backend.restore_session(provider) {
            Ok(true) => summary.restored += 1,
            Ok(false) => summary.missing += 1,
            Err(_error) => {
                summary.failed += 1;
                tracing::warn!(provider = %provider, "provider session restore failed");
            }
        }
    }
    summary
}

struct Job<T> {
    rx: mpsc::Receiver<T>,
    join: tokio::task::JoinHandle<()>,
}

impl<T> Job<T> {
    fn poll(&mut self) -> Option<T> {
        match self.rx.try_recv() {
            Ok(value) => Some(value),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => None,
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.join.abort();
    }
}

/// One radio-feed read answer. `owner_user` pins the answer to the account it was read for:
/// a sign-out or account switch mid-read must not settle another owner's feed (upstream's
/// generation check).
pub struct OnlineRadioFeedAnswer {
    pub provider: String,
    pub owner_user: String,
    pub revision: u64,
    pub result: Result<folia_omni::RadioFeed, OmniError>,
}

/// One settled explore-page read: the provider's recommendation sections, whole.
/// Upstream pages further sections at the list's end; the omni substrate reads the settled
/// page in one shot, so the seam has no continuation — a documented deviation.
/// The artist surface read: the detail header and the first album page together, upstream's
/// artist resource carrying both panes of the surface. The songs pane needs no read of its
/// own — the collection rows already ARE the artist's songs through the ordinary paging.
pub struct OnlineArtistAnswer {
    pub key: String,
    pub provider: String,
    pub artist_id: String,
    pub revision: u64,
    pub detail: Option<folia_omni::Artist>,
    pub albums: Vec<folia_omni::Collection>,
    pub error: Option<String>,
}

/// One finished artist album page beyond the first — upstream's lazy paging of the albums
/// pane: the next page reads when the surface's window reaches the end of what is loaded.
pub struct OnlineAlbumPageAnswer {
    pub key: String,
    pub revision: u64,
    pub offset: u32,
    pub albums: Vec<folia_omni::Collection>,
    pub error: Option<String>,
}

pub struct OnlineExploreAnswer {
    pub provider: String,
    pub owner_user: String,
    pub revision: u64,
    pub result: Result<Vec<folia_omni::ExploreSection>, OmniError>,
}

/// One settled personal-FM top-up batch — the radio feed's FM part read for the lookahead.
/// Upstream calls the lighter `getPersonalFm` directly; the omni port exposes the batch only
/// through the feed read, so the seam reads the feed and takes its FM part (the deviation is
/// cost, not shape: upstream appends exactly these songs either way).
pub struct OnlineFmBeginAnswer {
    pub provider: String,
    pub result: Result<Vec<folia_core::Track>, OmniError>,
}

/// One batch of FM songs for the selection. Modeless providers answer `Unsupported` to the
/// steered read — upstream's refill then is the radio feed's plain batch, so both paths settle
/// on the same songs for them.
async fn fetch_fm_batch(
    omni: &folia_omni::Omni,
    provider: &str,
    options: Option<folia_omni::PersonalFmRequestOptions>,
) -> Result<Vec<folia_core::Track>, OmniError> {
    match omni.personal_fm(provider, options.as_ref()).await {
        Ok(batch) if !batch.is_empty() => return Ok(batch),
        _ => {}
    }
    omni.radio_feed(provider, crate::online_library::HOME_FEED_RECOMMENDATION_LIMIT).await.map(|feed| feed.personal_fm)
}

pub struct OnlineFmTopUpAnswer {
    pub provider: String,
    /// The seam's guards at start: queue revision and the playing song. A batch answering
    /// anything else is dropped, upstream's writes/starts/endings counters.
    pub queue_revision: u64,
    pub from_song_key: String,
    pub result: Result<Vec<folia_core::Track>, OmniError>,
}

/// One settled like-mutation request. Upstream's likePresses settle: the service either took
/// the state it was sent or the request failed; what the press wanted next is the seam's
/// business, not the job's.
pub struct OnlineLikeAnswer {
    pub provider: String,
    pub song: folia_core::OnlineId,
    /// The state this request carried (`sent` upstream).
    pub sent: bool,
    pub result: Result<(), OmniError>,
}

/// One finished collection-entry removal. Upstream removeOnline: the request is the
/// authority — nothing in the resource changes until it confirms; on confirm the rows of
/// the song die and tombstones keep later pages from resurrecting them.
#[derive(Debug)]
pub struct OnlineRemovalAnswer {
    pub collection_key: String,
    pub provider: String,
    pub song: folia_core::OnlineId,
    pub result: Result<(), folia_omni::OmniError>,
}

/// One finished collection-entry addition. Same shape as the removal answer; the two
/// settle differently in the resource (addition re-reads rather than burying rows).
pub struct OnlineAddAnswer {
    pub collection_key: String,
    pub provider: String,
    pub song: folia_core::OnlineId,
    pub result: Result<(), folia_omni::OmniError>,
}

/// One finished subscribe mutation. Upstream subscribeCollection: the star toggles the
/// collection's subscribed standing on the platform.
pub struct OnlineSubscribeAnswer {
    pub collection_key: String,
    pub provider: String,
    pub sent: bool,
    pub result: Result<(), folia_omni::OmniError>,
}

/// One finished collection detail read. Upstream's star polls the detail for the subscribed
/// standing; the port reads it once per open since the descriptor carries no marker.
pub struct OnlineDetailAnswer {
    pub collection_key: String,
    pub subscribed: Option<bool>,
    /// Upstream's detail enrichment: the exact track count and release time
    /// the descriptor only approximates (subscriber count and full description
    /// are not in the omni detail contract — documented substrate gap).
    pub track_count: Option<u32>,
    pub published: Option<i64>,
}

/// One sign-in step — upstream's startLogin/checkLogin pair. `Code` answers
/// the start with the QR (or browser page) to show; `State` answers one poll
/// of the platform's standing for the key.
pub enum OnlineLoginAnswer {
    Code {
        provider: String,
        qr: Option<folia_omni::LoginQr>,
        error: Option<String>,
    },
    State {
        provider: String,
        key: String,
        state: Option<folia_omni::LoginState>,
        error: Option<String>,
    },
}

/// One search page read — upstream `useSearchNavigationStore`'s submit/loadMore:
/// a page of song results for one provider, keyed so stale pages never merge
/// into a newer query's list.
pub struct OnlineSearchAnswer {
    pub key: String,
    pub provider: String,
    pub query: String,
    pub kind: SearchKind,
    pub offset: u32,
    pub tracks: Vec<folia_core::Track>,
    pub collections: Vec<folia_omni::Collection>,
    pub total: Option<u64>,
    pub has_more: bool,
    pub next_offset: u32,
    pub error: Option<String>,
}

/// Upstream SearchKind — the workspace's three kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchKind {
    Song,
    Album,
    Playlist,
}

/// One finished create-with-songs mutation. Upstream createOnlinePlaylistWithSongs: the
/// playlist is created and the song added in one run; the answer carries the created
/// collection so the settle can hold it for the refresh.
pub struct OnlineCreateAnswer {
    pub provider: String,
    pub song: folia_core::OnlineId,
    pub result: Result<folia_omni::Collection, folia_omni::OmniError>,
}

/// One finished daily-dislike write. Upstream removeDaily: the answer decides
/// the row's fate — replacement swaps it, removed drops it, limit reached
/// closes the day's budget.
pub struct OnlineDislikeAnswer {
    pub provider: String,
    pub song: folia_core::OnlineId,
    pub result: Result<folia_omni::DislikeOutcome, folia_omni::OmniError>,
}

/// One finished rename write — upstream routes renames to renamable servers
/// (navidrome) only; the answer carries the collection so the settle can key
/// the refresh.
pub struct OnlineRenameAnswer {
    pub provider: String,
    pub collection_id: String,
    pub name: String,
    pub result: Result<(), folia_omni::OmniError>,
}

/// One finished delete write — same upstream routing as the rename.
pub struct OnlineDeleteAnswer {
    pub provider: String,
    pub collection_id: String,
    pub result: Result<(), folia_omni::OmniError>,
}

/// One finished create-with-songs mutation. Upstream createOnlinePlaylistWithSongs: the
/// playlist is created and the song added in one run; the answer carries the created
/// collection so the settle can hold it for the refresh.

pub struct OnlineFavoriteAlbumsAnswer {
    pub provider: String,
    pub owner_user: String,
    pub revision: u64,
    pub result: Result<Vec<Collection>, OmniError>,
}

pub struct OnlineCollectionPage {
    pub key: String,
    pub generation: u64,
    pub offset: u32,
    pub first: bool,
    /// The page answered from the disk snapshot without touching the network.
    pub from_cache: bool,
    pub result: Result<Page<Track>, OmniError>,
}

pub struct OnlineHost {
    omni: Omni,
    runtime: tokio::runtime::Runtime,
    cache_dir: std::path::PathBuf,
    prefetched: std::collections::HashSet<i64>,
    amll_db: std::sync::Arc<folia_omni::amll_db::AmllDb>,
    audio: Option<(i64, Job<Result<AudioInput, OmniError>>)>,
    lyrics: Option<(i64, Job<Result<Option<Lyrics>, OmniError>>)>,
    auto_match: Option<(i64, Job<Result<Option<(Lyrics, String, bool)>, OmniError>>)>,
    cover: Option<(i64, Job<Result<Option<crate::playback::PortraitPixels>, OmniError>>)>,
    match_search: Option<(u64, Job<(u64, Option<Vec<serde_json::Value>>)>)>,
    match_fetch: Option<(u64, Job<(u64, Option<folia_omni::ProviderLyrics>, String, String)>)>,
    account_supply: Option<(String, Job<(String, Result<Option<AccountSupply>, OmniError>)>)>,
    playlist_refresh: Option<(String, Job<(String, Result<Vec<Collection>, OmniError>)>)>,
    collection_pages: Vec<(String, Job<OnlineCollectionPage>)>,
    cover_files: Vec<(String, Job<(String, Result<std::path::PathBuf, OmniError>)>)>,
    radio_feeds: Vec<(String, Job<OnlineRadioFeedAnswer>)>,
    like_mutations: Vec<(String, Job<OnlineLikeAnswer>)>,
    removal_mutations: Vec<(String, Job<OnlineRemovalAnswer>)>,
    add_mutations: Vec<(String, Job<OnlineAddAnswer>)>,
    subscribe_mutations: Vec<(String, Job<OnlineSubscribeAnswer>)>,
    detail_reads: Vec<(String, Job<OnlineDetailAnswer>)>,
    search_reads: Vec<(String, Job<OnlineSearchAnswer>)>,
    login_reads: Vec<Job<OnlineLoginAnswer>>,
    create_mutations: Vec<(String, Job<OnlineCreateAnswer>)>,
    dislike_mutations: Vec<(String, Job<OnlineDislikeAnswer>)>,
    rename_mutations: Vec<(String, Job<OnlineRenameAnswer>)>,
    delete_mutations: Vec<(String, Job<OnlineDeleteAnswer>)>,
    fm_topups: Vec<(String, Job<OnlineFmTopUpAnswer>)>,
    fm_begins: Vec<(String, Job<OnlineFmBeginAnswer>)>,
    explore_feeds: Vec<(String, Job<OnlineExploreAnswer>)>,
    artist_surfaces: Vec<(String, Job<OnlineArtistAnswer>)>,
    album_pages: Vec<(String, Job<OnlineAlbumPageAnswer>)>,
    favorite_albums: Vec<(String, Job<OnlineFavoriteAlbumsAnswer>)>,
}

impl OnlineHost {
    pub fn new(cache_dir: std::path::PathBuf, keyring_service: String) -> Result<Self, OmniError> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let omni = Omni::new(cache_dir.clone(), keyring_service)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("folia-online")
            .enable_all()
            .build()
            .map_err(|err| OmniError::Response(format!("online runtime unavailable: {err}")))?;
        let amll_db = std::sync::Arc::new(folia_omni::amll_db::AmllDb::new(reqwest::Client::new()));
        Ok(Self { omni, runtime, cache_dir, prefetched: std::collections::HashSet::new(), amll_db, audio: None, lyrics: None, auto_match: None, cover: None, match_search: None, match_fetch: None, account_supply: None, playlist_refresh: None, collection_pages: Vec::new(), cover_files: Vec::new(), radio_feeds: Vec::new(), favorite_albums: Vec::new(), like_mutations: Vec::new(), removal_mutations: Vec::new(), add_mutations: Vec::new(), subscribe_mutations: Vec::new(), detail_reads: Vec::new(), search_reads: Vec::new(), login_reads: Vec::new(), create_mutations: Vec::new(), dislike_mutations: Vec::new(), rename_mutations: Vec::new(), delete_mutations: Vec::new(), fm_topups: Vec::new(), fm_begins: Vec::new(), explore_feeds: Vec::new(), artist_surfaces: Vec::new(), album_pages: Vec::new() })
    }

    pub fn omni(&self) -> &Omni {
        &self.omni
    }

    pub fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.runtime.handle().clone()
    }

    /// Start every enabled custom source on Omni's own workers, off the UI
    /// thread exactly as the iced shell's startup task does.
    pub fn restore_sources(&self, store: folia_store::Store, data_dir: std::path::PathBuf) {
        let omni = self.omni.clone();
        let _ = self.runtime.spawn_blocking(move || {
            if let Err(error) = omni.restore_sources(store, data_dir) {
                tracing::warn!(%error, "custom sources unavailable");
            }
            wake();
        });
    }

    /// Reads restored provider sessions into Omni's cached account rows off the UI thread.
    pub fn refresh_accounts(&self) {
        let omni = self.omni.clone();
        let _ = self.runtime.spawn(async move {
            omni.refresh_provider_accounts().await;
            wake();
        });
    }

    /// Restore every available provider session kept in the OS keyring (including sessions just
    /// written by the Electron first-launch importer) and then refresh the cached account rows.
    /// Blocking keyring reads run on the runtime's blocking pool; payloads never leave the
    /// provider/keyring boundary and are never logged.
    pub fn restore_sessions(&self) {
        let providers: Vec<String> = self
            .omni
            .platforms()
            .into_iter()
            .filter(|platform| platform.available)
            .map(|platform| platform.id.to_owned())
            .collect();
        let omni = self.omni.clone();
        let handle = self.runtime.handle().clone();
        let _ = self.runtime.spawn_blocking(move || {
            let summary = restore_all_sessions(&omni, &providers);
            if summary.restored > 0 || summary.failed > 0 {
                tracing::info!(
                    restored = summary.restored,
                    missing = summary.missing,
                    failed = summary.failed,
                    "provider keyring sessions restored"
                );
            } else {
                tracing::debug!(missing = summary.missing, "no provider keyring sessions to restore");
            }
            let omni_refresh = omni.clone();
            handle.spawn(async move {
                omni_refresh.refresh_provider_accounts().await;
                wake();
            });
            wake();
        });
    }

    /// One listening report, fire-and-forget exactly as upstream's `sendPlaybackReport`: the
    /// gate inside Omni's facade refuses duplicates, bursts and ineligible songs, so nothing
    /// here is waited on or retried.
    pub fn report_listen(&self, track: &Track, played_seconds: f64, total_seconds: f64, quality: AudioQuality) {
        let omni = self.omni.clone();
        let track = track.clone();
        let _ = self.runtime.spawn(async move {
            let report = folia_omni::PlaybackReport { played_seconds, total_seconds, quality };
            if let Err(error) = omni.report_playback(&track, report).await {
                tracing::debug!(%error, "listening report not sent");
            }
        });
    }

    pub fn start_audio(&mut self, track: &Track, quality: AudioQuality) {
        self.audio = None;
        let id = track.id;
        let track = track.clone();
        let omni = self.omni.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = omni.prepare_track_audio_after(&track, quality, &[]).await;
            let _ = tx.send(result);
            wake();
        });
        self.audio = Some((id, Job { rx, join }));
    }

    pub fn poll_audio(&mut self, track_id: i64) -> Option<Result<AudioInput, OmniError>> {
        let (_, job) = self.audio.as_mut().filter(|(id, _)| *id == track_id)?;
        let result = job.poll()?;
        self.audio = None;
        Some(result)
    }

    pub fn audio_pending(&self) -> bool {
        self.audio.is_some()
    }

    pub fn cancel_audio(&mut self) {
        self.audio = None;
    }

    pub fn start_lyrics(&mut self, track: &Track) {
        self.lyrics = None;
        let id = track.id;
        let track = track.clone();
        let omni = self.omni.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = omni.lyrics(&track).await;
            let _ = tx.send(result);
            wake();
        });
        self.lyrics = Some((id, Job { rx, join }));
    }

    pub fn poll_lyrics(&mut self, track_id: i64) -> Option<Result<Option<Lyrics>, OmniError>> {
        let (_, job) = self.lyrics.as_mut().filter(|(id, _)| *id == track_id)?;
        let result = job.poll()?;
        self.lyrics = None;
        Some(result)
    }

    /// The auto-match step of upstream's online-lyrics flow: started when the provider's own
    /// answer is missing or not word-by-word (the caller applies the settings gate), running the
    /// amllDb half of `tryAmllDb` on a runtime worker. Keyed on the track exactly like the
    /// provider job — a stale job's answer never lands because polling filters by the live id.
    /// Upstream `autoMatchBestLyric`'s production drive: the multi-source machine in the
    /// listener's preferred order. `song_has_lyrics` is upstream's option of the same name —
    /// the provider answer's own lyrics suppress the cover-timing last resort. The retry
    /// without the album is upstream's local/Navidrome-only pass: a Navidrome song's album is
    /// the server's own tag, an online song's album is its platform's and seldom finds more.
    pub fn start_auto_match(&mut self, track: &Track, preferred_source: Option<String>, song_has_lyrics: bool) {
        self.auto_match = None;
        let id = track.id;
        let track = track.clone();
        let db = self.amll_db.clone();
        let omni = self.omni.clone();
        let retry_without_album = track.online.as_ref().is_some_and(|online| online.provider == "navidrome");
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = Ok(folia_omni::best_lyric_match::auto_match_best_lyric(
                &omni,
                &db,
                &track,
                preferred_source.as_deref(),
                retry_without_album,
                song_has_lyrics,
            ).await.map(|found| (found.lyrics, found.source, found.is_pure_music)));
            let _ = tx.send(result);
            wake();
        });
        self.auto_match = Some((id, Job { rx, join }));
    }

    /// The lyric match window's manual candidate probe (upstream `searchAmllDbLyricCandidates`
    /// drive): the queries of `buildAmllDbSearchQueries` in order, the first non-empty answer
    /// score-sorted and capped; a failed search aborts the probe rather than firing fallback
    /// requests (#515) — the `None` answer. Keyed on the window's request id: an answer whose
    /// id the window has overtaken is dropped by the poller.
    pub fn start_match_search(&mut self, request: u64, source: String, query_text: String, queries: Vec<serde_json::Value>, target: folia_lyrics::MatchTarget) {
        self.match_search = None;
        let db = self.amll_db.clone();
        let omni = self.omni.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            if source != "amll" {
                // A platform source is searched through that platform's provider, exactly as
                // upstream's lyricMatchSources fallback access; the window's ranking is the
                // same match-score order the automatic pick uses.
                let answer = match omni.search(&source, &query_text, folia_lyrics::MATCH_WINDOW_SEARCH_LIMIT as u32, 0).await {
                    Ok(page) => Some(folia_lyrics::sort_by_match_score(
                        page.items.iter().map(folia_omni::track_to_song_value).collect(),
                        &target,
                        None,
                        false,
                    )),
                    Err(error) => {
                        tracing::warn!(%source, %error, "lyric match platform search failed");
                        None
                    }
                };
                let _ = tx.send((request, answer));
                wake();
                return;
            }
            let mut answer = Some(Vec::new());
            'probe: for query in &queries {
                let params = if let Some(q) = query.get("q").and_then(serde_json::Value::as_str) {
                    folia_lyrics::amll_db_transport::AmllApiSearchParams::Q(q.to_owned())
                } else {
                    folia_lyrics::amll_db_transport::AmllApiSearchParams::Names {
                        music_name: query.get("musicName").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
                        artist_name: query.get("artistName").and_then(serde_json::Value::as_str).map(str::to_owned),
                    }
                };
                let Some(items) = db.search(&params, folia_lyrics::AMLL_DB_SEARCH_PAGE_SIZE).await else {
                    answer = None;
                    break 'probe;
                };
                let candidates = folia_lyrics::to_amll_db_song_results(&items);
                if candidates.is_empty() {
                    continue;
                }
                answer = Some(folia_lyrics::sort_by_match_score(candidates, &target, None, true));
                break 'probe;
            }
            let _ = tx.send((request, answer));
            wake();
        });
        self.match_search = Some((request, Job { rx, join }));
    }

    pub fn poll_match_search(&mut self) -> Option<(u64, Option<Vec<serde_json::Value>>)> {
        let (_, job) = self.match_search.as_mut()?;
        let result = job.poll()?;
        self.match_search = None;
        Some(result)
    }

    /// The window's lyric fetch for one candidate (upstream `fetchAmllDbCandidateLyrics`):
    /// the AMLL lyric under the candidate's platform ids, ncm chorus decoration included.
    /// Carries the platform and probe id so the save path can record provenance.
    pub fn start_match_fetch(&mut self, request: u64, source: String, platform: String, ids: Vec<String>) {
        self.match_fetch = None;
        let db = self.amll_db.clone();
        let omni = self.omni.clone();
        let probe_id = ids.first().cloned().unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            if source != "amll" {
                // A platform candidate's own id is enough for the provider fetch. The
                // search-normalized OnlineId already carries platform-specific key shape
                // (qq mid / kugou hash), so no row re-parsing belongs here.
                let track = folia_core::Track {
                    online: Some(folia_core::OnlineId { provider: source.clone(), id: probe_id.clone() }),
                    ..Default::default()
                };
                let fetched = match omni.provider_lyrics(&track).await {
                    Ok(found) => found,
                    Err(error) => {
                        tracing::warn!(%source, %error, "lyric match platform fetch failed");
                        None
                    }
                };
                let _ = tx.send((request, fetched, platform, probe_id));
                wake();
                return;
            }
            let fetched = db.fetch_lyrics(&platform, &ids).await;
            let mut result = fetched;
            if let Some(lyrics) = result.as_mut()
                && folia_lyrics::amll_chorus_ranges_needed(&platform, lyrics.lyrics.lines.iter().any(|line| line.is_chorus))
            {
                let song = folia_core::OnlineId { provider: "netease".to_owned(), id: probe_id.clone() };
                if let Ok(ranges) = omni.chorus_ranges(&song).await
                    && !ranges.is_empty()
                {
                    folia_lyrics::mark_chorus_ranges(&mut lyrics.lyrics, &ranges);
                }
            }
            let _ = tx.send((request, result, platform, probe_id));
            wake();
        });
        self.match_fetch = Some((request, Job { rx, join }));
    }

    pub fn poll_match_fetch(&mut self) -> Option<(u64, Option<folia_omni::ProviderLyrics>, String, String)> {
        let (_, job) = self.match_fetch.as_mut()?;
        let result = job.poll()?;
        self.match_fetch = None;
        Some(result)
    }

    pub fn poll_auto_match(&mut self, track_id: i64) -> Option<Result<Option<(Lyrics, String, bool)>, OmniError>> {
        let (_, job) = self.auto_match.as_mut().filter(|(id, _)| *id == track_id)?;
        let result = job.poll()?;
        self.auto_match = None;
        Some(result)
    }

    /// True while an auto-match job is in flight for this track — the caller starts one only
    /// once per provider answer.
    pub fn auto_match_pending(&self, track_id: i64) -> bool {
        self.auto_match.as_ref().is_some_and(|(id, _)| *id == track_id)
    }

    /// Upstream's prefetch pipeline slice for lyrics: the next track's lyrics are resolved
    /// before it plays — provider fetch first, the amll auto-match when that is absent or not
    /// word timed — and only the cache and state are written, never the playing surface. Once
    /// per track per boot; the playback-start path then reads the warmed cache exactly as a
    /// replay would.
    pub fn start_prefetch(&mut self, track: &Track, quality: AudioQuality, preferred_source: Option<String>) {
        if track.online.is_none() || self.prefetched.contains(&track.id) {
            return;
        }
        self.prefetched.insert(track.id);
        let track = track.clone();
        let omni = self.omni.clone();
        let db = self.amll_db.clone();
        let cache_dir = self.cache_dir.clone();
        let preferred_source = preferred_source.clone();
        let _ = self.runtime.spawn(async move {
            // Upstream's prefetch warms the audio as well as the lyrics: the stream resolution
            // fills omni's audio cache, so the hop starts without the platform round-trip. The
            // input is dropped unread — warming the cache is the point, exactly upstream's
            // throwaway prefetch pass.
            if let Err(error) = omni.prepare_track_audio(&track, quality).await {
                tracing::debug!(%error, "audio prefetch unavailable");
            }
            let provider = omni.lyrics(&track).await.ok().flatten();
            let word = provider.as_ref().is_some_and(|lyrics| lyrics.word_timed);
            if let Some(lyrics) = provider.filter(|lyrics| !lyrics.lines.is_empty()) {
                crate::lyric_cache_host::write_cached_lyrics(&cache_dir, &track, &lyrics);
            }
            if !word {
                let prefetch_retry_without_album = track.online.as_ref().is_some_and(|online| online.provider == "navidrome");
                if let Some(found) = folia_omni::best_lyric_match::auto_match_best_lyric(
                    &omni,
                    &db,
                    &track,
                    preferred_source.as_deref(),
                    prefetch_retry_without_album,
                    word,
                ).await
                {
                    crate::lyric_cache_host::write_cached_lyrics(&cache_dir, &track, &found.lyrics);
                    let id = track.online.as_ref().map(|online| online.id.clone()).unwrap_or_default();
                    let state = crate::online_lyrics_state_host::matched_state(&found.source, &id, None);
                    crate::online_lyrics_state_host::save_online_lyrics_state(&cache_dir, &track, &state);
                }
            }
            wake();
        });
    }

    pub fn start_cover(&mut self, track: &Track, edge: u32) {
        self.cover = None;
        let (id, Some(url)) = (track.id, track.cover_url.clone()) else { return };
        let omni = self.omni.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = async {
                let cached = omni.fetch_cover(&url, edge).await?;
                let bytes = std::fs::read(cached.as_ref())
                    .map_err(|err| OmniError::Response(format!("cached cover unreadable: {err}")))?;
                drop(cached);
                let decoded = thread::spawn(move || folia_library::cover_uncropped(&bytes, edge)).join();
                Ok(decoded.ok().and_then(Result::ok).map(|cover| crate::playback::PortraitPixels {
                    width: cover.width,
                    height: cover.height,
                    rgba: cover.rgba.into(),
                }))
            }
            .await;
            let _ = tx.send(result);
            wake();
        });
        self.cover = Some((id, Job { rx, join }));
    }

    pub fn poll_cover(&mut self, track_id: i64) -> Option<Result<Option<crate::playback::PortraitPixels>, OmniError>> {
        let (_, job) = self.cover.as_mut().filter(|(id, _)| *id == track_id)?;
        let result = job.poll()?;
        self.cover = None;
        Some(result)
    }


    /// The home entry's account supply read (`readOnlineAccountSupply`). One read per provider
    /// at a time; the answer carries its provider so a provider switch cannot accept stale rows.
    pub fn start_account_supply(&mut self, provider: &str) {
        if provider.is_empty() || self.account_supply.as_ref().is_some_and(|(current, _)| current == provider) {
            return;
        }
        let omni = self.omni.clone();
        let provider = provider.to_owned();
        let (tx, rx) = mpsc::channel();
        let key = provider.clone();
        let job_provider = provider.clone();
        let join = self.runtime.spawn(async move {
            let result = omni.read_account_supply(&job_provider).await;
            match &result {
                Ok(Some(supply)) => tracing::info!(provider = %job_provider, collections = supply.collections.len(), "online account supply read"),
                Ok(None) => tracing::info!(provider = %job_provider, "online account supply read empty"),
                Err(error) => tracing::warn!(provider = %job_provider, %error, "online account supply read failed"),
            }
            let _ = tx.send((key, result));
            wake();
        });
        self.account_supply = Some((provider, Job { rx, join }));
    }

    pub fn poll_account_supply(&mut self) -> Option<(String, Result<Option<AccountSupply>, OmniError>)> {
        let (_, job) = self.account_supply.as_mut()?;
        let result = job.poll()?;
        self.account_supply = None;
        Some(result)
    }

    /// Upstream `readPlaylists`: the home-entry refresh re-reads only type-playlist rows;
    /// cloud/rank entries and liked state are the seam's held supply and stay untouched.
    pub fn start_playlist_refresh(&mut self, provider: &str) {
        if provider.is_empty() || self.playlist_refresh.as_ref().is_some_and(|(current, _)| current == provider) {
            return;
        }
        let omni = self.omni.clone();
        let provider = provider.to_owned();
        let (tx, rx) = mpsc::channel();
        let key = provider.clone();
        let job_provider = provider.clone();
        let join = self.runtime.spawn(async move {
            let result = omni.refresh_account_playlists(&job_provider).await;
            let _ = tx.send((key, result));
            wake();
        });
        self.playlist_refresh = Some((provider, Job { rx, join }));
    }

    pub fn poll_playlist_refresh(&mut self) -> Option<(String, Result<Vec<Collection>, OmniError>)> {
        let (_, job) = self.playlist_refresh.as_mut()?;
        let result = job.poll()?;
        self.playlist_refresh = None;
        Some(result)
    }

    /// The radio tab read (`getHomeFeed`): personal FM, daily songs, recommended playlists.
    /// Pages of upstream's resource machine do not apply — the feed is one whole read.
    pub fn start_radio_feed(&mut self, provider: &str, owner_user: &str, limit: u32, revision: u64) {
        if self.radio_feeds.iter().any(|(current, _)| current == provider) {
            return;
        }
        let omni = self.omni.clone();
        let provider = provider.to_owned();
        let owner_user = owner_user.to_owned();
        let (tx, rx) = mpsc::channel();
        let key = provider.clone();
        let job_provider = provider.clone();
        let join = self.runtime.spawn(async move {
            let result = omni.radio_feed(&job_provider, limit).await;
            match &result {
                Ok(feed) => tracing::info!(provider = %job_provider, fm = feed.personal_fm.len(), daily = feed.daily_songs.len(), recommended = feed.recommended.len(), partial = feed.partial, "online radio feed read"),
                Err(error) => tracing::warn!(provider = %job_provider, %error, "online radio feed read failed"),
            }
            let _ = tx.send(OnlineRadioFeedAnswer { provider: key, owner_user, revision, result });
            wake();
        });
        self.radio_feeds.push((provider, Job { rx, join }));
    }

    pub fn poll_radio_feeds(&mut self) -> Vec<OnlineRadioFeedAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.radio_feeds.len() {
            if let Some(answer) = self.radio_feeds[index].1.poll() {
                ready.push(answer);
                self.radio_feeds.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// One like-mutation request (`mutations.likeSong`). Upstream sends one request at a time
    /// per song; the run machine in the state guarantees that, so a job keyed by the song's
    /// online key never duplicates.
    pub fn start_like_mutation(&mut self, song: &folia_core::OnlineId, liked: bool) {
        let key = format!("{}:{}", song.provider, song.id);
        if self.like_mutations.iter().any(|(current, _)| current == &key) {
            return;
        }
        let omni = self.omni.clone();
        let song = song.clone();
        let (tx, rx) = mpsc::channel();
        let answer_song = song.clone();
        let job_song = song.clone();
        let join = self.runtime.spawn(async move {
            let result = omni.like_song(&job_song, liked).await;
            match &result {
                Ok(()) => tracing::info!(provider = %job_song.provider, id = %job_song.id, liked, "online like mutation taken"),
                Err(error) => tracing::warn!(provider = %job_song.provider, id = %job_song.id, liked, %error, "online like mutation failed"),
            }
            let _ = tx.send(OnlineLikeAnswer { provider: answer_song.provider.clone(), song: answer_song, sent: liked, result });
            wake();
        });
        self.like_mutations.push((key, Job { rx, join }));
    }

    pub fn like_mutation_in_flight(&self, song: &folia_core::OnlineId) -> bool {
        let key = format!("{}:{}", song.provider, song.id);
        self.like_mutations.iter().any(|(current, _)| current == &key)
    }

    pub fn poll_like_mutations(&mut self) -> Vec<OnlineLikeAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.like_mutations.len() {
            if let Some(answer) = self.like_mutations[index].1.poll() {
                ready.push(answer);
                self.like_mutations.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// One removal request in flight per collection+song — upstream busy-dedupes by entry
    /// key with the song as the dedupe scope, which this key reproduces exactly.
    pub fn start_removal_mutation(&mut self, collection_key: &str, collection: &folia_omni::Collection, song: &folia_core::OnlineId, liked_collection: bool) {
        let key = format!("{collection_key}:{}:{}", song.provider, song.id);
        if self.removal_mutations.iter().any(|(current, _)| current == &key) {
            return;
        }
        let omni = self.omni.clone();
        let collection = collection.clone();
        let song = song.clone();
        let answer_key = collection_key.to_owned();
        let (tx, rx) = mpsc::channel();
        let answer_song = song.clone();
        let join = self.runtime.spawn(async move {
            // Upstream removeOnline: a liked collection's removal is the unlike, anything
            // else is the playlist track deletion.
            let result = if liked_collection {
                omni.like_song(&song, false).await
            } else {
                omni.update_collection_tracks(&collection, false, std::slice::from_ref(&song)).await
            };
            match &result {
                Ok(()) => tracing::info!(collection = %answer_key, id = %answer_song.id, "online removal mutation taken"),
                Err(error) => tracing::warn!(collection = %answer_key, id = %answer_song.id, %error, "online removal mutation failed"),
            };
            let _ = tx.send(OnlineRemovalAnswer { collection_key: answer_key, provider: answer_song.provider.clone(), song: answer_song, result });
            wake();
        });
        self.removal_mutations.push((key, Job { rx, join }));
    }

    pub fn removal_in_flight(&self, collection_key: &str, song: &folia_core::OnlineId) -> bool {
        let key = format!("{collection_key}:{}:{}", song.provider, song.id);
        self.removal_mutations.iter().any(|(current, _)| current == &key)
    }

    pub fn poll_removal_mutations(&mut self) -> Vec<OnlineRemovalAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.removal_mutations.len() {
            if let Some(answer) = self.removal_mutations[index].1.poll() {
                ready.push(answer);
                self.removal_mutations.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// One addition in flight per collection+song — upstream busy-dedupes the add by the
    /// same entry-key scope as the removal.
    pub fn start_add_mutation(&mut self, collection_key: &str, collection: &folia_omni::Collection, song: &folia_core::OnlineId) {
        let key = format!("{collection_key}:{}:{}", song.provider, song.id);
        if self.add_mutations.iter().any(|(current, _)| current == &key) {
            return;
        }
        let omni = self.omni.clone();
        let collection = collection.clone();
        let song = song.clone();
        let answer_key = collection_key.to_owned();
        let (tx, rx) = mpsc::channel();
        let answer_song = song.clone();
        let join = self.runtime.spawn(async move {
            let result = omni.update_collection_tracks(&collection, true, std::slice::from_ref(&song)).await;
            match &result {
                Ok(()) => tracing::info!(collection = %answer_key, id = %answer_song.id, "online add mutation taken"),
                Err(error) => tracing::warn!(collection = %answer_key, id = %answer_song.id, %error, "online add mutation failed"),
            }
            let _ = tx.send(OnlineAddAnswer { collection_key: answer_key, provider: answer_song.provider.clone(), song: answer_song, result });
            wake();
        });
        self.add_mutations.push((key, Job { rx, join }));
    }

    pub fn add_in_flight(&self, collection_key: &str, song: &folia_core::OnlineId) -> bool {
        let key = format!("{collection_key}:{}:{}", song.provider, song.id);
        self.add_mutations.iter().any(|(current, _)| current == &key)
    }

    pub fn poll_add_mutations(&mut self) -> Vec<OnlineAddAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.add_mutations.len() {
            if let Some(answer) = self.add_mutations[index].1.poll() {
                ready.push(answer);
                self.add_mutations.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// One subscribe mutation in flight per collection — upstream busy-dedupes the star
    /// the same way it dedupes the entry mutations.
    pub fn start_subscribe_mutation(&mut self, collection_key: &str, collection: &folia_omni::Collection, subscribed: bool) {
        if self.subscribe_mutations.iter().any(|(current, _)| current == collection_key) {
            return;
        }
        let omni = self.omni.clone();
        let collection = collection.clone();
        let answer_key = collection_key.to_owned();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = omni.set_subscribed(&collection, subscribed).await;
            match &result {
                Ok(()) => tracing::info!(collection = %answer_key, subscribed, "online subscribe mutation taken"),
                Err(error) => tracing::warn!(collection = %answer_key, subscribed, %error, "online subscribe mutation failed"),
            }
            let _ = tx.send(OnlineSubscribeAnswer { collection_key: answer_key, provider: collection.provider.clone(), sent: subscribed, result });
            wake();
        });
        self.subscribe_mutations.push((collection_key.to_owned(), Job { rx, join }));
    }

    pub fn subscribe_in_flight(&self, collection_key: &str) -> bool {
        self.subscribe_mutations.iter().any(|(current, _)| current == collection_key)
    }

    pub fn poll_subscribe_mutations(&mut self) -> Vec<OnlineSubscribeAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.subscribe_mutations.len() {
            if let Some(answer) = self.subscribe_mutations[index].1.poll() {
                ready.push(answer);
                self.subscribe_mutations.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// One detail read in flight per collection; only the subscribed standing is consumed.
    pub fn start_detail_read(&mut self, collection_key: &str, collection: &folia_omni::Collection) {
        if self.detail_reads.iter().any(|(current, _)| current == collection_key) {
            return;
        }
        let omni = self.omni.clone();
        let collection = collection.clone();
        let answer_key = collection_key.to_owned();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let detail = omni.collection_detail(&collection).await.ok();
            let answer = match detail {
                Some(detail) => OnlineDetailAnswer {
                    collection_key: answer_key,
                    subscribed: detail.subscribed,
                    track_count: (!detail.tracks.is_empty()).then(|| detail.tracks.len() as u32),
                    published: detail.published,
                },
                None => OnlineDetailAnswer { collection_key: answer_key, subscribed: None, track_count: None, published: None },
            };
            let _ = tx.send(answer);
            wake();
        });
        self.detail_reads.push((collection_key.to_owned(), Job { rx, join }));
    }

    pub fn poll_detail_reads(&mut self) -> Vec<OnlineDetailAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.detail_reads.len() {
            if let Some(answer) = self.detail_reads[index].1.poll() {
                ready.push(answer);
                self.detail_reads.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// A search page read — one in flight per (provider, query) pair; paging
    /// replaces the in-flight page rather than stacking, upstream's loadMore
    /// guard (`isLoadingMore` refuses a second page).
    pub fn start_search_read(&mut self, provider: &str, query: &str, kind: SearchKind, offset: u32) {
        let key = format!("{provider}:{query}:{kind:?}");
        if self.search_reads.iter().any(|(current, _)| current == &key) {
            return;
        }
        let omni = self.omni.clone();
        let provider_owned = provider.to_owned();
        let query_owned = query.to_owned();
        let answer_key = key.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let read = match kind {
                SearchKind::Song => omni.search(&provider_owned, &query_owned, 50, offset).await.map(|page| {
                    (page.items, Vec::new(), page.total, page.has_more, page.next_offset)
                }),
                SearchKind::Album => omni.search_albums(&provider_owned, &query_owned, 50, offset).await.map(|page| {
                    (Vec::new(), page.items, page.total, page.has_more, page.next_offset)
                }),
                SearchKind::Playlist => omni.search_playlists(&provider_owned, &query_owned, 50, offset).await.map(|page| {
                    (Vec::new(), page.items, page.total, page.has_more, page.next_offset)
                }),
            };
            let answer = match read {
                Ok((tracks, collections, total, has_more, next_offset)) => OnlineSearchAnswer {
                    key: answer_key,
                    provider: provider_owned,
                    query: query_owned,
                    kind,
                    offset,
                    tracks,
                    collections,
                    total,
                    has_more,
                    next_offset,
                    error: None,
                },
                Err(error) => OnlineSearchAnswer {
                    key: answer_key,
                    provider: provider_owned,
                    query: query_owned,
                    kind,
                    offset,
                    tracks: Vec::new(),
                    collections: Vec::new(),
                    total: None,
                    has_more: false,
                    next_offset: offset,
                    error: Some(error.to_string()),
                },
            };
            let _ = tx.send(answer);
            wake();
        });
        self.search_reads.push((key, Job { rx, join }));
    }

    /// Upstream startLogin: ask the platform for a sign-in code. One start
    /// per provider at a time — a second press while one is in flight is a no-op.
    pub fn start_login_read(&mut self, provider: &str, method: &str) {
        let omni = self.omni.clone();
        let provider_owned = provider.to_owned();
        let method_owned = method.to_owned();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let answer = match omni.login_qr_with_method(&provider_owned, &method_owned).await {
                Ok(qr) => OnlineLoginAnswer::Code { provider: provider_owned, qr: Some(qr), error: None },
                Err(error) => OnlineLoginAnswer::Code { provider: provider_owned, qr: None, error: Some(error.to_string()) },
            };
            let _ = tx.send(answer);
            wake();
        });
        self.login_reads.push(Job { rx, join });
    }

    /// One poll of the platform's standing for the key — upstream polls while
    /// the code waits; the job itself carries the pacing delay so the frame
    /// pump never blocks.
    pub fn start_login_check(&mut self, provider: &str, key: &str) {
        let omni = self.omni.clone();
        let provider_owned = provider.to_owned();
        let key_owned = key.to_owned();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            let answer = match omni.check_login(&provider_owned, &key_owned).await {
                Ok(state) => OnlineLoginAnswer::State { provider: provider_owned, key: key_owned, state: Some(state), error: None },
                Err(error) => OnlineLoginAnswer::State { provider: provider_owned, key: key_owned, state: None, error: Some(error.to_string()) },
            };
            let _ = tx.send(answer);
            wake();
        });
        self.login_reads.push(Job { rx, join });
    }

    pub fn poll_login_reads(&mut self) -> Vec<OnlineLoginAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.login_reads.len() {
            if let Some(answer) = self.login_reads[index].poll() {
                ready.push(answer);
                self.login_reads.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    pub fn poll_search_reads(&mut self) -> Vec<OnlineSearchAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.search_reads.len() {
            if let Some(answer) = self.search_reads[index].1.poll() {
                ready.push(answer);
                self.search_reads.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// One create in flight per provider — upstream serializes the dialog's submits.
    pub fn start_create_mutation(&mut self, provider: &str, name: &str, song: &folia_core::OnlineId) {
        if self.create_mutations.iter().any(|(current, _)| current == provider) {
            return;
        }
        let omni = self.omni.clone();
        let provider = provider.to_owned();
        let name = name.to_owned();
        let song = song.clone();
        let answer_provider = provider.clone();
        let answer_song = song.clone();
        let push_provider = provider.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            // Upstream createOnlinePlaylistWithSongs: the create and the add are one run —
            // the add only fires when the create answered.
            let result = match omni.create_playlist(&provider, &name).await {
                Ok(collection) => {
                    let mut created = collection.clone();
                    match omni.update_collection_tracks(&collection, true, std::slice::from_ref(&song)).await {
                        Ok(()) => {
                            if let Some(count) = created.track_count.as_mut() {
                                *count += 1;
                            }
                            Ok(created)
                        }
                        Err(error) => {
                            tracing::warn!(provider = %provider, %error, "create-with-songs add failed");
                            Err(error)
                        }
                    }
                }
                Err(error) => Err(error),
            };
            match &result {
                Ok(collection) => tracing::info!(provider = %provider, collection = %collection.id, "online create-with-songs taken"),
                Err(error) => tracing::warn!(provider = %provider, %error, "online create-with-songs failed"),
            }
            let _ = tx.send(OnlineCreateAnswer { provider: answer_provider, song: answer_song, result });
            wake();
        });
        self.create_mutations.push((push_provider, Job { rx, join }));
    }

    pub fn create_in_flight(&self, provider: &str) -> bool {
        self.create_mutations.iter().any(|(current, _)| current == provider)
    }

    pub fn poll_create_mutations(&mut self) -> Vec<OnlineCreateAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.create_mutations.len() {
            if let Some(answer) = self.create_mutations[index].1.poll() {
                ready.push(answer);
                self.create_mutations.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// One dislike in flight per provider+song — upstream's removalScope
    /// `song:<key>` dedupe for the daily-dislike kind.
    pub fn start_dislike_mutation(&mut self, song: &folia_core::OnlineId) {
        let key = format!("{}:{}", song.provider, song.id);
        if self.dislike_mutations.iter().any(|(current, _)| current == &key) {
            return;
        }
        let omni = self.omni.clone();
        let song = song.clone();
        let answer_song = song.clone();
        let answer_provider = song.provider.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = omni.dislike_song(&song).await;
            match &result {
                Ok(outcome) => tracing::info!(provider = %answer_provider, replacement = outcome.replacement.is_some(), removed = outcome.removed, limit = outcome.limit_reached, "online dislike answered"),
                Err(error) => tracing::warn!(provider = %answer_provider, %error, "online dislike failed"),
            }
            let _ = tx.send(OnlineDislikeAnswer { provider: answer_provider, song: answer_song, result });
            wake();
        });
        self.dislike_mutations.push((key, Job { rx, join }));
    }

    pub fn dislike_in_flight(&self, provider: &str, song_id: &str) -> bool {
        let key = format!("{provider}:{song_id}");
        self.dislike_mutations.iter().any(|(current, _)| current == &key)
    }

    pub fn poll_dislike_mutations(&mut self) -> Vec<OnlineDislikeAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.dislike_mutations.len() {
            if let Some(answer) = self.dislike_mutations[index].1.poll() {
                ready.push(answer);
                self.dislike_mutations.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// One rename in flight per collection — upstream serializes source
    /// actions through runSourceAction.
    pub fn start_rename_mutation(&mut self, collection: &folia_omni::Collection, name: &str) {
        let key = format!("{}:{}", collection.provider, collection.id);
        if self.rename_mutations.iter().any(|(current, _)| current == &key) {
            return;
        }
        let omni = self.omni.clone();
        let collection = collection.clone();
        let name = name.to_owned();
        let answer_provider = collection.provider.clone();
        let answer_id = collection.id.clone();
        let answer_name = name.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = omni.rename_collection(&collection, &name).await;
            match &result {
                Ok(()) => tracing::info!(provider = %answer_provider, collection = %answer_id, "online rename taken"),
                Err(error) => tracing::warn!(provider = %answer_provider, %error, "online rename failed"),
            }
            let _ = tx.send(OnlineRenameAnswer { provider: answer_provider, collection_id: answer_id, name: answer_name, result });
            wake();
        });
        self.rename_mutations.push((key, Job { rx, join }));
    }

    pub fn poll_rename_mutations(&mut self) -> Vec<OnlineRenameAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.rename_mutations.len() {
            if let Some(answer) = self.rename_mutations[index].1.poll() {
                ready.push(answer);
                self.rename_mutations.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    pub fn start_delete_mutation(&mut self, collection: &folia_omni::Collection) {
        let key = format!("{}:{}", collection.provider, collection.id);
        if self.delete_mutations.iter().any(|(current, _)| current == &key) {
            return;
        }
        let omni = self.omni.clone();
        let collection = collection.clone();
        let answer_provider = collection.provider.clone();
        let answer_id = collection.id.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = omni.delete_collection(&collection).await;
            match &result {
                Ok(()) => tracing::info!(provider = %answer_provider, collection = %answer_id, "online delete taken"),
                Err(error) => tracing::warn!(provider = %answer_provider, %error, "online delete failed"),
            }
            let _ = tx.send(OnlineDeleteAnswer { provider: answer_provider, collection_id: answer_id, result });
            wake();
        });
        self.delete_mutations.push((key, Job { rx, join }));
    }

    pub fn poll_delete_mutations(&mut self) -> Vec<OnlineDeleteAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.delete_mutations.len() {
            if let Some(answer) = self.delete_mutations[index].1.poll() {
                ready.push(answer);
                self.delete_mutations.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }


    /// The explore page read. One in flight per provider; owner/revision guards live in the
    /// state exactly as the radio feed's.
    pub fn start_explore_feed(&mut self, provider: &str, owner_user: &str, revision: u64) {
        if self.explore_feeds.iter().any(|(current, _)| current == provider) {
            return;
        }
        let omni = self.omni.clone();
        let provider = provider.to_owned();
        let owner_user = owner_user.to_owned();
        let (tx, rx) = mpsc::channel();
        let key = provider.clone();
        let job_provider = provider.clone();
        let join = self.runtime.spawn(async move {
            let result = omni.explore(&job_provider).await;
            match &result {
                Ok(sections) => tracing::info!(provider = %job_provider, sections = sections.len(), "online explore feed read"),
                Err(error) => tracing::warn!(provider = %job_provider, %error, "online explore feed read failed"),
            }
            let _ = tx.send(OnlineExploreAnswer { provider: key, owner_user, revision, result });
            wake();
        });
        self.explore_feeds.push((provider, Job { rx, join }));
    }

    pub fn poll_explore_feeds(&mut self) -> Vec<OnlineExploreAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.explore_feeds.len() {
            if let Some(answer) = self.explore_feeds[index].1.poll() {
                ready.push(answer);
                self.explore_feeds.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// The artist surface read: detail and the first album page (upstream ARTIST_ALBUM_PAGE_SIZE
    /// 50) in one job, keyed by the collection key so repeated opens share one answer. Album
    /// paging beyond the first page is not yet surfaced — upstream pages it lazily.
    pub fn start_artist_surface(&mut self, key: &str, provider: &str, artist_id: &str, revision: u64) {
        if self.artist_surfaces.iter().any(|(current, _)| current == key) {
            return;
        }
        const ARTIST_ALBUM_PAGE_SIZE: u32 = 50;
        let omni = self.omni.clone();
        let key_owned = key.to_owned();
        let provider = provider.to_owned();
        let artist_id = artist_id.to_owned();
        let (tx, rx) = mpsc::channel();
        let answer_key = key_owned.clone();
        let job_provider = provider.clone();
        let job_artist = artist_id.clone();
        let join = self.runtime.spawn(async move {
            let online = folia_core::OnlineId { provider: job_provider.clone(), id: job_artist.clone() };
            let detail = match omni.artist_detail(&online).await {
                Ok(detail) => Some(detail),
                Err(error) => {
                    tracing::warn!(provider = %job_provider, artist = %job_artist, %error, "artist detail read failed");
                    None
                }
            };
            let (albums, error) = match omni.artist_albums(&online, ARTIST_ALBUM_PAGE_SIZE, 0).await {
                Ok(page) => {
                    tracing::info!(provider = %job_provider, artist = %job_artist, albums = page.items.len(), "artist albums read");
                    (page.items, None)
                }
                Err(error) => {
                    tracing::warn!(provider = %job_provider, artist = %job_artist, %error, "artist albums read failed");
                    (Vec::new(), Some(error.to_string()))
                }
            };
            let _ = tx.send(OnlineArtistAnswer { key: answer_key, provider: job_provider, artist_id: job_artist, revision, detail, albums, error });
            wake();
        });
        self.artist_surfaces.push((key_owned, Job { rx, join }));
    }

    pub fn poll_artist_surfaces(&mut self) -> Vec<OnlineArtistAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.artist_surfaces.len() {
            if let Some(answer) = self.artist_surfaces[index].1.poll() {
                ready.push(answer);
                self.artist_surfaces.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// One album page in flight per artist surface — upstream lazy-pages the pane one page
    /// at a time as the window reaches the loaded end.
    pub fn start_artist_album_page(&mut self, key: &str, provider: &str, artist_id: &str, offset: u32, revision: u64) {
        if self.album_pages.iter().any(|(current, _)| current == key) {
            return;
        }
        const ARTIST_ALBUM_PAGE_SIZE: u32 = 50;
        let omni = self.omni.clone();
        let key_owned = key.to_owned();
        let provider = provider.to_owned();
        let artist_id = artist_id.to_owned();
        let answer_key = key_owned.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let online = folia_core::OnlineId { provider: provider.clone(), id: artist_id.clone() };
            let (albums, error) = match omni.artist_albums(&online, ARTIST_ALBUM_PAGE_SIZE, offset).await {
                Ok(page) => {
                    tracing::info!(provider = %provider, artist = %artist_id, offset, albums = page.items.len(), "artist album page read");
                    (page.items, None)
                }
                Err(error) => {
                    tracing::warn!(provider = %provider, artist = %artist_id, offset, %error, "artist album page read failed");
                    (Vec::new(), Some(error.to_string()))
                }
            };
            let _ = tx.send(OnlineAlbumPageAnswer { key: answer_key, revision, offset, albums, error });
            wake();
        });
        self.album_pages.push((key_owned, Job { rx, join }));
    }

    pub fn poll_album_pages(&mut self) -> Vec<OnlineAlbumPageAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.album_pages.len() {
            if let Some(answer) = self.album_pages[index].1.poll() {
                ready.push(answer);
                self.album_pages.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// The personal-FM lookahead read: one in flight per provider, exactly upstream's single
    /// top-up chain. `limit` follows the feed read's recommendation count, which the FM part
    /// does not use; the seam passes the home-feed limit for lack of a separate knob.
    /// The fresh batch an FM activation or a selection change starts playback from — upstream
    /// always reads `getPersonalFm` on start rather than reusing the home feed's batch.
    pub fn start_fm_begin(&mut self, provider: &str, options: Option<folia_omni::PersonalFmRequestOptions>) {
        if self.fm_begins.iter().any(|(current, _)| current == provider) {
            return;
        }
        let omni = self.omni.clone();
        let provider = provider.to_owned();
        let (tx, rx) = mpsc::channel();
        let key = provider.clone();
        let job_provider = provider.clone();
        let join = self.runtime.spawn(async move {
            let result = fetch_fm_batch(&omni, &job_provider, options).await;
            match &result {
                Ok(batch) => tracing::info!(provider = %job_provider, tracks = batch.len(), "online fm begin read"),
                Err(error) => tracing::warn!(provider = %job_provider, %error, "online fm begin read failed"),
            }
            let _ = tx.send(OnlineFmBeginAnswer { provider: key, result });
            wake();
        });
        self.fm_begins.push((provider, Job { rx, join }));
    }

    pub fn poll_fm_begins(&mut self) -> Vec<OnlineFmBeginAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.fm_begins.len() {
            if let Some(answer) = self.fm_begins[index].1.poll() {
                ready.push(answer);
                self.fm_begins.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    pub fn start_fm_topup(&mut self, provider: &str, queue_revision: u64, from_song_key: &str, options: Option<folia_omni::PersonalFmRequestOptions>) {
        if self.fm_topups.iter().any(|(current, _)| current == provider) {
            return;
        }
        let omni = self.omni.clone();
        let provider = provider.to_owned();
        let from_song_key = from_song_key.to_owned();
        let (tx, rx) = mpsc::channel();
        let key = provider.clone();
        let job_provider = provider.clone();
        let join = self.runtime.spawn(async move {
            let result = omni.radio_feed(&job_provider, crate::online_library::HOME_FEED_RECOMMENDATION_LIMIT).await.map(|feed| feed.personal_fm);
            match &result {
                Ok(batch) => tracing::info!(provider = %job_provider, tracks = batch.len(), "online fm top-up read"),
                Err(error) => tracing::warn!(provider = %job_provider, %error, "online fm top-up read failed"),
            }
            let _ = tx.send(OnlineFmTopUpAnswer { provider: key, queue_revision, from_song_key, result });
            wake();
        });
        self.fm_topups.push((provider, Job { rx, join }));
    }

    pub fn fm_topup_in_flight(&self, provider: &str) -> bool {
        self.fm_topups.iter().any(|(current, _)| current == provider)
    }

    pub fn poll_fm_topups(&mut self) -> Vec<OnlineFmTopUpAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.fm_topups.len() {
            if let Some(answer) = self.fm_topups[index].1.poll() {
                ready.push(answer);
                self.fm_topups.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    /// The favorite-albums read. Upstream walks every page inside omni (`loadAllFavoriteAlbums`
    /// is the provider walk); the seam reads the settled list.
    pub fn start_favorite_albums(&mut self, provider: &str, owner_user: &str, revision: u64) {
        if self.favorite_albums.iter().any(|(current, _)| current == provider) {
            return;
        }
        let omni = self.omni.clone();
        let provider = provider.to_owned();
        let owner_user = owner_user.to_owned();
        let (tx, rx) = mpsc::channel();
        let key = provider.clone();
        let job_provider = provider.clone();
        let join = self.runtime.spawn(async move {
            let result = omni.favorite_albums(&job_provider).await;
            match &result {
                Ok(albums) => tracing::info!(provider = %job_provider, albums = albums.len(), "online favorite albums read"),
                Err(error) => tracing::warn!(provider = %job_provider, %error, "online favorite albums read failed"),
            }
            let _ = tx.send(OnlineFavoriteAlbumsAnswer { provider: key, owner_user, revision, result });
            wake();
        });
        self.favorite_albums.push((provider, Job { rx, join }));
    }

    pub fn poll_favorite_albums(&mut self) -> Vec<OnlineFavoriteAlbumsAnswer> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.favorite_albums.len() {
            if let Some(answer) = self.favorite_albums[index].1.poll() {
                ready.push(answer);
                self.favorite_albums.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    pub fn feed_jobs_in_flight(&self) -> bool {
        !self.radio_feeds.is_empty() || !self.favorite_albums.is_empty()
    }

    /// One collection page, keyed by the seam's stable collection key. `first` marks the
    /// upstream first-page-150 read; background continuation pages pass false.
    ///
    /// Cache-first ordering (upstream `load`): a first read checks the disk snapshot before
    /// the network. A snapshot whose `snapshotTime` matches the collection's version answers
    /// the open by itself — rows first, network never touched for the first page — and its
    /// stored cursor resumes the background walk where the snapshot ended. `cache_user` is
    /// the account the cloud suffix is keyed by, exactly upstream's currentUserId.
    pub fn start_collection_page(&mut self, key: String, collection: Collection, limit: u32, offset: u32, first: bool, generation: u64, cache_user: Option<String>) {
        if self.collection_pages.iter().any(|(current, _)| current == &key) {
            return;
        }
        let omni = self.omni.clone();
        let cache_dir = self.cache_dir.clone();
        let (tx, rx) = mpsc::channel();
        let page_key = key.clone();
        let join = self.runtime.spawn(async move {
            if first {
                let suffix = crate::online_collection_cache::cache_suffix(&collection, cache_user.as_deref());
                let path = crate::online_collection_cache::cache_path(&cache_dir, &collection.provider, &suffix);
                if let Some(entry) = crate::online_collection_cache::read_cache(&path)
                    && crate::online_collection_cache::cache_valid(&entry, crate::online_library::collection_target_time(&collection))
                {
                    tracing::info!(collection = %page_key, rows = entry.tracks.len(), "online collection opened from disk snapshot");
                    let page = Page { items: entry.tracks, total: entry.total, has_more: entry.has_more, next_offset: entry.next_offset };
                    let _ = tx.send(OnlineCollectionPage { key: page_key, generation, offset, first, from_cache: true, result: Ok(page) });
                    wake();
                    return;
                }
            }
            // Upstream onlineCollectionSync: a failed background page is retried with backoff
            // [500, 1500, 4000] ms before the interruption is handed to the surface; the first
            // page surfaces its failure at once (upstream has no sync loop for it yet). Pages
            // are paced 100 ms apart upstream — the seam's continuation starts on answer, so
            // the wait lives at the head of each background fetch.
            if !first {
                tokio::time::sleep(std::time::Duration::from_millis(crate::online_library::COLLECTION_SYNC_PAGE_INTERVAL_MS)).await;
            }
            let mut result = omni.collection_tracks(&collection, limit, offset).await;
            if !first {
                for delay_ms in crate::online_library::COLLECTION_SYNC_RETRY_DELAYS_MS {
                    if result.is_ok() {
                        break;
                    }
                    tracing::info!(collection = %page_key, offset, delay_ms, "online collection page failed: backing off before retry");
                    tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                    result = omni.collection_tracks(&collection, limit, offset).await;
                }
            }
            let _ = tx.send(OnlineCollectionPage { key: page_key, generation, offset, first, from_cache: false, result });
            wake();
        });
        self.collection_pages.push((key, Job { rx, join }));
    }

    /// Persists the visible rows of one collection as its disk snapshot, off the UI thread.
    /// Upstream writes on the first page and every continuation page; `snapshotTime` is zero
    /// when rows were removed locally, so the next open refetches instead of resurrecting them.
    pub fn write_collection_cache(&self, collection: Collection, cache_user: Option<String>, tracks: Vec<Track>, next_offset: u32, has_more: bool, total: Option<u64>, tombstoned: bool) {
        let cache_dir = self.cache_dir.clone();
        self.runtime.spawn(async move {
            let suffix = crate::online_collection_cache::cache_suffix(&collection, cache_user.as_deref());
            let path = crate::online_collection_cache::cache_path(&cache_dir, &collection.provider, &suffix);
            let entry = crate::online_collection_cache::OnlineTracksCacheEntry {
                schema_version: crate::online_collection_cache::ONLINE_TRACKS_CACHE_SCHEMA_VERSION,
                snapshot_time: crate::online_collection_cache::snapshot_time_for_write(&collection, tombstoned),
                next_offset,
                has_more,
                total,
                tracks,
            };
            if let Err(error) = crate::online_collection_cache::write_cache(&path, &entry) {
                tracing::warn!(%error, "online collection snapshot could not be written");
            }
        });
    }

    pub fn poll_collection_pages(&mut self) -> Vec<OnlineCollectionPage> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.collection_pages.len() {
            if let Some(answer) = self.collection_pages[index].1.poll() {
                ready.push(answer);
                self.collection_pages.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }


    /// Warm one remote cover into omni's file cache. Unlike the player portrait job this keeps
    /// the file itself: the collection grid's ImageCache decodes paths, not URLs.
    pub fn start_cover_file(&mut self, url: &str, px: u32) {
        if url.is_empty() || self.cover_files.iter().any(|(current, _)| current == url) {
            return;
        }
        let omni = self.omni.clone();
        let url_owned = url.to_owned();
        let (tx, rx) = mpsc::channel();
        let answer_url = url_owned.clone();
        let join = self.runtime.spawn(async move {
            let result = omni.fetch_cover(&url_owned, px).await.map(|cached| {
                let path = cached.as_ref().to_path_buf();
                drop(cached);
                path
            });
            let _ = tx.send((answer_url, result));
            wake();
        });
        self.cover_files.push((url.to_owned(), Job { rx, join }));
    }

    pub fn poll_cover_files(&mut self) -> Vec<(String, Result<std::path::PathBuf, OmniError>)> {
        let mut ready = Vec::new();
        let mut index = 0;
        while index < self.cover_files.len() {
            if let Some(answer) = self.cover_files[index].1.poll() {
                ready.push(answer);
                self.cover_files.remove(index);
            } else {
                index += 1;
            }
        }
        ready
    }

    pub fn cover_file_pending(&self, url: &str) -> bool {
        self.cover_files.iter().any(|(current, _)| current == url)
    }

    /// Whether any library-surface job is still in flight. The rune poll uses this to keep
    /// its short wake chain alive; unlike the track jobs these answers can land on a fully
    /// idle collection home with no visualizer frame producer.
    pub fn library_jobs_pending(&self) -> bool {
        self.account_supply.is_some() || self.playlist_refresh.is_some() || !self.collection_pages.is_empty() || !self.cover_files.is_empty() || !self.radio_feeds.is_empty() || !self.favorite_albums.is_empty() || !self.like_mutations.is_empty() || !self.fm_topups.is_empty() || !self.explore_feeds.is_empty()
    }

    pub fn cancel_track_jobs(&mut self) {
        self.audio = None;
        self.lyrics = None;
        self.auto_match = None;
        self.cover = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeRestore {
        restored: Vec<&'static str>,
        failing: Vec<&'static str>,
    }

    impl SessionRestoreBackend for FakeRestore {
        fn restore_session(&self, provider: &str) -> Result<bool, OmniError> {
            if self.failing.iter().any(|item| *item == provider) {
                return Err(OmniError::Response("synthetic restore failure".to_owned()));
            }
            if self.restored.iter().any(|item| *item == provider) {
                return Ok(true);
            }
            Ok(false)
        }
    }

    #[test]
    fn restore_all_sessions_is_isolated_per_provider() {
        let backend = FakeRestore {
            restored: vec!["spotify", "kugou"],
            failing: vec!["qq"],
            ..Default::default()
        };
        let providers: Vec<String> = ["spotify", "qq", "kugou", "ytm"].into_iter().map(str::to_owned).collect();
        let summary = restore_all_sessions(&backend, &providers);
        assert_eq!(summary.restored, 2);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.missing, 1);
    }

    #[test]
    fn restore_all_sessions_empty_provider_list_is_a_noop() {
        let summary = restore_all_sessions(&FakeRestore::default(), &[]);
        assert_eq!(summary, SessionRestoreSummary::default());
    }
}
