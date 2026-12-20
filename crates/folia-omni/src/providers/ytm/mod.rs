// YouTube Music as a guest of InnerTube: search, timed lyrics, album and public playlist pages. The original signs
// in through Google's web page in a browser it controls and plays with BotGuard tokens; neither exists here.

mod browser_signin;
mod catalog;
mod library_pages;
mod web_explore;
mod web_saves;
mod decipher;
mod innertube;

use folia_core::{AudioQuality, OnlineId, OnlineTrackInfo, Track};
use folia_lyrics::Format;
use serde_json::{Value, json};

use innertube::{find_all, find_first, runs_text};

use crate::{
    Account, AudioSource, BoxFuture, Collection, CollectionDetail, CollectionKind, ExploreSection, LoginCode, QrContent,
    LoginState, OmniError, Page, Provider, ProviderLyrics, RadioFeed,
};

const ID: &str = "ytm";

/// One web sign-in under way or the last one's outcome — upstream's `current` in
/// createYtmWebSignIn. The settle chain runs in a spawned task and moves the state.
struct WebLogin {
    key: String,
    state: WebLoginState,
    /// The account as YouTube named it once confirmed.
    user: Option<serde_json::Value>,
    /// The fixed upstream failure text after an error; never cookie content.
    failure: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WebLoginState {
    Waiting,
    Confirmed,
    Expired,
    Error,
}

/// The folder the sign-in browser runs on: per-user local app data of the app, user-private
/// exactly as upstream's userData placement.
fn sign_in_folder() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("folia").join("ytm-sign-in")
}

/// Upstream's `settle`: runs once the browser of a sign-in has ended, however it ended. The
/// folder is read as after a closed window (or a stopped one whose time ran out), removed
/// either way; the account is asked of YouTube before anything is kept, and nothing is kept
/// for a sign-in that was cancelled or replaced meanwhile.
async fn settle_web_login(
    web_login: std::sync::Arc<std::sync::Mutex<Option<WebLogin>>>,
    session: innertube::SharedSession,
    http: reqwest::Client,
    updates: std::sync::Arc<crate::SessionUpdateNotifier>,
    run: browser_signin::SignInRun,
    browser: std::path::PathBuf,
    profile_dir: std::path::PathBuf,
    key: String,
) {
    // The window's time is upstream's SIGN_IN_LIMIT_MS: over that, the browser is ended and
    // the folder is read as it was left — the same settle, marked so an unsigned read expires.
    const SIGN_IN_LIMIT: std::time::Duration = std::time::Duration::from_millis(10 * 60 * 1000);
    let waiting = run.wait();
    let outcome = match tokio::time::timeout(SIGN_IN_LIMIT, waiting).await {
        Ok(outcome) => outcome,
        Err(_) => {
            run.stop().await;
            // The forced end is waited briefly; what does not end is left to the sweep.
            browser_signin::Outcome::Stopped
        }
    };
    let still_waiting = |state: &Option<WebLogin>, key: &str| {
        state.as_ref().is_some_and(|login| login.key == key && login.state == WebLoginState::Waiting)
    };
    let mut cookies = Vec::new();
    let mut read_failure: Option<browser_signin::ReadFailure> = None;
    let should_read = {
        let state = web_login.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        still_waiting(&*state, &key) && outcome == browser_signin::Outcome::Closed
    };
    if should_read {
        match browser_signin::read_cookies(&browser, &profile_dir).await {
            Ok(found) => cookies = found,
            Err(failure) => read_failure = Some(failure),
        }
    }
    // The folder is removed however the sign-in ended — it holds the whole Google session.
    browser_signin::remove_profile(&profile_dir).await;

    let conclude = |web_login: &std::sync::Arc<std::sync::Mutex<Option<WebLogin>>>, key: &str, state: WebLoginState, failure: Option<String>, user: Option<serde_json::Value>| {
        let mut guard = web_login.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(login) = guard.as_mut() {
            if login.key == key && login.state == WebLoginState::Waiting {
                login.state = state;
                login.failure = failure;
                login.user = user;
            }
        }
    };

    // 'at-once' is nobody closing a window: a running browser holds the folder, or the browser
    // cannot start. A cancel/replace has already moved the state and concludes nothing here.
    if outcome == browser_signin::Outcome::AtOnce {
        conclude(&web_login, &key, WebLoginState::Error, Some("the browser ended before it could be used".to_owned()), None);
        return;
    }
    if let Some(failure) = read_failure {
        conclude(&web_login, &key, WebLoginState::Error, Some(format!("the browser profile could not be read ({})", failure.code())), None);
        return;
    }
    if outcome == browser_signin::Outcome::Stopped {
        // Cancelled or run out: nothing is read into a sign-in — the state was already moved
        // by cancel, or expires here as upstream's runOut settle does when unsigned.
        conclude(&web_login, &key, WebLoginState::Expired, None, None);
        return;
    }
    let kept = browser_signin::youtube_cookies(&cookies);
    if !browser_signin::is_signed_in(&kept) {
        conclude(&web_login, &key, WebLoginState::Expired, None, None);
        return;
    }
    let Some(sapisid) = browser_signin::sapisid_of(&kept) else {
        conclude(&web_login, &key, WebLoginState::Expired, None, None);
        return;
    };
    let header = browser_signin::cookie_header_of(&kept);
    // A cookie with a character no header may carry is refused before the header is used or stored.
    if !header.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
        conclude(&web_login, &key, WebLoginState::Error, Some("the browser gave an answer that could not be used".to_owned()), None);
        return;
    }
    // YouTube is asked whose the cookies are before anything is kept — upstream accountOf over
    // /account/accounts_list, signed exactly as the session's later requests are.
    let candidate = innertube::WebSession {
        version: 1,
        cookie: header,
        sapisid,
        user_agent: desktop_chrome_name(),
        user: None,
        stored_at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|since| since.as_secs()).unwrap_or(0),
    };
    match ask_account(&http, &candidate).await {
        Ok(user) => {
            let mut final_session = candidate.clone();
            final_session.user = Some(user.clone());
            // Cancelled or replaced while YouTube was asked: nothing is kept.
            let mut guard = web_login.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.as_ref().is_some_and(|login| login.key == key && login.state == WebLoginState::Waiting) {
                *session.write() = Some(final_session);
                if let Some(login) = guard.as_mut() {
                    login.state = WebLoginState::Confirmed;
                    login.user = Some(user);
                }
                drop(guard);
                // The keyring save is the hook's debounced pass — upstream's persist.
                updates.notify();
            }
        }
        Err(failure) => {
            conclude(&web_login, &key, WebLoginState::Error, Some(failure), None);
        }
    }
}


/// The browser name the account's requests are sent under — upstream desktopChromeName: a
/// desktop Chrome of one fixed system, the major version alone.
fn desktop_chrome_name() -> String {
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36".to_owned()
}

/// YouTube asked whose the cookies are: `/account/accounts_list` signed as the session signs.
/// The answer's GFEEDBACK logged_in mark must say the cookies were taken; the account is the
/// selected (or first) account item, exactly upstream's accountFromList.
async fn ask_account(http: &reqwest::Client, session: &innertube::WebSession) -> Result<serde_json::Value, String> {
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|since| since.as_millis() as u64).unwrap_or(0);
    let body = serde_json::json!({
        "context": { "client": { "clientName": "WEB_REMIX", "clientVersion": "1.20250219.01.00", "hl": "en" } },
    });
    let answer = tokio::time::timeout(std::time::Duration::from_millis(45_000), async {
        http.post("https://music.youtube.com/youtubei/v1/account/accounts_list?prettyPrint=false")
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ORIGIN, "https://music.youtube.com")
            .header(reqwest::header::COOKIE, &session.cookie)
            .header("Authorization", browser_signin::sapisid_hash(&session.sapisid, "https://music.youtube.com", millis))
            .header("X-Goog-AuthUser", "0")
            .header(reqwest::header::USER_AGENT, &session.user_agent)
            .body(body.to_string())
            .send()
            .await
    })
    .await
    .map_err(|_| "YouTube Music did not answer".to_owned())?
    .map_err(|_| "YouTube Music did not answer".to_owned())?;
    if !answer.status().is_success() {
        return Err("YouTube Music did not take the sign-in".to_owned());
    }
    let data: serde_json::Value = answer.json().await.map_err(|_| "YouTube Music account is missing".to_owned())?;
    // signedInMarkOf: the GFEEDBACK service tracking param `logged_in` must be '1'.
    let mark = data
        .pointer("/responseContext/serviceTrackingParams")
        .and_then(serde_json::Value::as_array)
        .and_then(|services| {
            services.iter().find(|service| service.get("service").and_then(serde_json::Value::as_str) == Some("GFEEDBACK"))
        })
        .and_then(|feedback| feedback.get("params"))
        .and_then(serde_json::Value::as_array)
        .and_then(|params| params.iter().find(|param| param.get("key").and_then(serde_json::Value::as_str) == Some("logged_in")))
        .and_then(|param| param.get("value"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    if mark.as_deref() != Some("1") {
        return Err("YouTube Music did not take the sign-in".to_owned());
    }
    // accountFromList: the account items under the multi-page menu sections.
    let mut accounts = Vec::new();
    if let Some(actions) = data.get("actions").and_then(serde_json::Value::as_array) {
        for action in actions {
            let Some(sections) = action.pointer("/getMultiPageMenuAction/menu/multiPageMenuRenderer/sections").and_then(serde_json::Value::as_array) else { continue };
            for section in sections {
                let Some(groups) = section.pointer("/accountSectionListRenderer/contents").and_then(serde_json::Value::as_array) else { continue };
                for group in groups {
                    let Some(entries) = group.pointer("/accountItemSectionRenderer/contents").and_then(serde_json::Value::as_array) else { continue };
                    for entry in entries {
                        if let Some(item) = entry.get("accountItem") {
                            accounts.push(item.clone());
                        }
                    }
                }
            }
        }
    }
    let account = accounts
        .iter()
        .find(|item| item.get("isSelected").and_then(serde_json::Value::as_bool).unwrap_or(false))
        .or_else(|| accounts.first())
        .cloned();
    let Some(account) = account else { return Err("YouTube Music account is missing".to_owned()) };
    let nickname = account
        .pointer("/accountName/simpleText")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            account.pointer("/accountName/runs").and_then(serde_json::Value::as_array).map(|runs| {
                runs.iter().filter_map(|run| run.get("text").and_then(serde_json::Value::as_str)).collect::<String>()
            })
        });
    let Some(nickname) = nickname.filter(|name| !name.is_empty()) else {
        return Err("YouTube Music account is missing".to_owned());
    };
    let gaia = account
        .pointer("/serviceEndpoint/selectActiveIdentityEndpoint/supportedTokens")
        .and_then(serde_json::Value::as_array)
        .and_then(|tokens| {
            tokens.iter().filter_map(|token| token.pointer("/accountStateToken/obfuscatedGaiaId").and_then(serde_json::Value::as_str)).next()
        })
        .map(str::to_owned);
    let avatar = account
        .pointer("/accountPhoto/thumbnails")
        .and_then(serde_json::Value::as_array)
        .and_then(|thumbs| thumbs.last().cloned())
        .and_then(|thumb| thumb.get("url").and_then(serde_json::Value::as_str).map(str::to_owned))
        .unwrap_or_default();
    Ok(serde_json::json!({
        "id": gaia.unwrap_or_else(|| nickname.clone()),
        "nickname": nickname,
        "avatarUrl": avatar,
        "premium": false,
    }))
}

/// One tab of the account's library walked whole: pages of its grid followed by continuation
/// until the token runs out. The rows are YouTube's own; a repeated token ends the walk as a
/// guard, exactly as the search walks end.
async fn library_tab(client: &innertube::Client, tab: &str) -> Result<Vec<crate::Collection>, OmniError> {
    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut token: Option<String> = None;
    loop {
        let body = match &token {
            Some(token) => serde_json::json!({ "continuation": token }),
            None => serde_json::json!({ "browseId": tab }),
        };
        let answer = client.call("browse", body).await?;
        let read = library_pages::read_grid(&answer);
        for row in &read.rows {
            if let Some(collection) = library_pages::collection_from_row(row) {
                items.push(collection);
            }
        }
        match read.continuation {
            Some(next) if seen.insert(next.clone()) => token = Some(next),
            _ => break,
        }
    }
    Ok(items)
}

/// The answer's GFEEDBACK logged_in mark — upstream signedInMarkOf.
fn signed_in_mark(data: &Value) -> Option<String> {
    data.pointer("/responseContext/serviceTrackingParams")
        .and_then(Value::as_array)
        .and_then(|services| {
            services.iter().find(|service| service.get("service").and_then(Value::as_str) == Some("GFEEDBACK"))
        })
        .and_then(|feedback| feedback.get("params"))
        .and_then(Value::as_array)
        .and_then(|params| params.iter().find(|param| param.get("key").and_then(Value::as_str) == Some("logged_in")))
        .and_then(|param| param.get("value"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// One write as the account of the web sign-in — upstream `changeWeb`: the answer carries no
/// success field, so only an answer marked as given to the account is taken for made.
async fn change_web(client: &innertube::Client, endpoint: &str, body: Value) -> Result<Value, OmniError> {
    let data = client.call(endpoint, body).await?;
    if signed_in_mark(&data).as_deref() != Some("1") {
        return Err(OmniError::Response("YouTube Music did not answer as the account".to_owned()));
    }
    Ok(data)
}

/// Whether a playlist's own page shows it as the account's — upstream `playlistOwnershipOf`:
/// the editable detail header says yes, either plain playlist header without it says no, and
/// anything else does not say.
fn playlist_ownership_of(data: &Value) -> Option<bool> {
    let mut headers: Vec<&Value> = Vec::new();
    if let Some(header) = data.get("header") {
        headers.push(header);
    }
    let browse = data
        .pointer("/contents/twoColumnBrowseResultsRenderer")
        .or_else(|| data.pointer("/contents/singleColumnBrowseResultsRenderer"));
    if let Some(tabs) = browse.and_then(|browse| browse.get("tabs")).and_then(Value::as_array) {
        for tab in tabs {
            if let Some(contents) = tab.pointer("/tabRenderer/content/sectionListRenderer/contents").and_then(Value::as_array) {
                headers.extend(contents.iter());
            }
        }
    }
    if headers.iter().any(|header| header.get("musicEditablePlaylistDetailHeaderRenderer").is_some()) {
        return Some(true);
    }
    if headers.iter().any(|header| {
        header.get("musicResponsiveHeaderRenderer").is_some() || header.get("musicDetailHeaderRenderer").is_some()
    }) {
        return Some(false);
    }
    None
}

/// The lists the account did not make itself are refused by their ids, exactly as upstream.
const ACCOUNT_LISTS: [&str; 3] = ["LM", "LL", "WL"];

pub struct Ytm {
    client: innertube::Client,
    decipherer: decipher::Decipherer,
    /// The web session the account's requests sign with, shared with the client.
    session: innertube::SharedSession,
    session_updates: std::sync::Arc<crate::SessionUpdateNotifier>,
    web_login: std::sync::Arc<std::sync::Mutex<Option<WebLogin>>>,
    ticket: std::sync::atomic::AtomicU64,
    /// One search walk: YouTube pages with a continuation token, Folia with an offset. The
    /// asynchronous mutex serializes overlapping searches because the continuation cursor itself
    /// is one shared mutable walk; clearing it for a new query must not erase another in flight.
    search: tokio::sync::Mutex<Option<SearchWalk>>,
    /// Album and playlist continuation walks, one filter and query at a time.
    collection_search: tokio::sync::Mutex<Option<CollectionSearchWalk>>,
    /// Ownership re-reads of public playlists, upstream's per-session cache with its
    /// five-minute TTL; cleared when the stored session changes, as upstream's is per session.
    ownership: std::sync::Mutex<std::collections::HashMap<String, (bool, std::time::Instant)>>,
}

struct SearchWalk {
    query: String,
    items: Vec<Track>,
    ids: std::collections::HashSet<String>,
    token: Option<String>,
    done: bool,
}

impl SearchWalk {
    fn new(query: String) -> Self {
        Self { query, items: Vec::new(), ids: std::collections::HashSet::new(), token: None, done: false }
    }

    /// Continuation pages often repeat their boundary row; a video id is kept once in walk order.
    fn absorb(&mut self, batch: Vec<Track>, next: Option<String>) {
        for track in batch {
            let duplicate = track.online.as_ref().is_some_and(|online| !self.ids.insert(online.id.clone()));
            if !duplicate {
                self.items.push(track);
            }
        }
        let repeated = next.as_ref().is_some_and(|next| self.token.as_ref() == Some(next));
        self.done = crate::ytm_walk_done(next.is_some(), repeated);
        self.token = next;
    }
}

struct CollectionSearchWalk {
    key: String,
    items: Vec<Collection>,
    token: Option<String>,
    done: bool,
}

impl CollectionSearchWalk {
    fn new(key: String) -> Self {
        Self { key, items: Vec::new(), token: None, done: false }
    }

    /// Unlike songs, collection rows are not deduplicated: the original pager appends YouTube's
    /// rows exactly and detects only a missing or repeated continuation.
    fn absorb(&mut self, batch: Vec<Collection>, next: Option<String>) {
        self.items.extend(batch);
        let repeated = next.as_ref().is_some_and(|next| self.token.as_ref() == Some(next));
        self.done = crate::ytm_walk_done(next.is_some(), repeated);
        self.token = next;
    }
}

impl Ytm {
    pub fn new(http: reqwest::Client) -> Self {
        let session: innertube::SharedSession = std::sync::Arc::new(parking_lot::RwLock::new(None));
        Self {
            client: innertube::Client::new(http.clone(), session.clone()),
            decipherer: decipher::Decipherer::new(http),
            session,
            session_updates: std::sync::Arc::new(crate::SessionUpdateNotifier::default()),
            web_login: std::sync::Arc::new(std::sync::Mutex::new(None)),
            ticket: std::sync::atomic::AtomicU64::new(0),
            search: tokio::sync::Mutex::new(None),
            collection_search: tokio::sync::Mutex::new(None),
            ownership: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    #[cfg(feature = "test-utils")]
    pub fn with_origin_for_tests(http: reqwest::Client, origin: String) -> Self {
        Self {
            client: innertube::Client::with_origin(http.clone(), origin),
            decipherer: decipher::Decipherer::new(http),
            search: tokio::sync::Mutex::new(None),
            collection_search: tokio::sync::Mutex::new(None),
            ownership: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// The folder the sign-in browser runs on — the app's own, user-private. Upstream keeps
    /// it under the app's userData; here it is the per-user local app data of this app, the
    /// same truth on Windows.
    fn client_http(&self) -> reqwest::Client {
        self.client.http_clone()
    }

    /// The settle task clones the shared state — no borrow of `self` crosses the spawn.
    fn web_login_handle(&self) -> std::sync::Arc<std::sync::Mutex<Option<WebLogin>>> {
        self.web_login.clone()
    }

    /// `searchYtmCollections`: filtered album/playlist shelves, walked by continuation and
    /// sliced to Folia's offset pages. The first call reads only until one row exists, as
    /// `createYtmPager` does; follow-up offsets gather at most 100 rows past the offset.
    async fn search_collections(
        &self,
        kind: CollectionKind,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Page<Collection>, OmniError> {
        let query: String = query.trim().chars().take(200).collect();
        if query.is_empty() {
            return Ok(Page { items: Vec::new(), total: Some(0), has_more: false, next_offset: offset });
        }
        let key = format!("{}:{query}", if kind == CollectionKind::Album { "album" } else { "playlist" });
        let mut search = self.collection_search.lock().await;
        if offset == 0 {
            *search = None;
        }
        let wanted = offset.saturating_add(if offset == 0 { 1 } else { limit.min(100).max(1) });
        for _ in 0..400 {
            let (len, done, token) = match search.as_ref().filter(|walk| walk.key == key) {
                Some(walk) => (walk.items.len(), walk.done, walk.token.clone()),
                None => (0, false, None),
            };
            if done || len >= wanted as usize {
                break;
            }
            let answer = self.client.call("search", collection_search_body(&query, kind, token.as_deref())).await?;
            let (batch, next) = collection_search_batch(&answer, kind);
            let entry = search.get_or_insert_with(|| CollectionSearchWalk::new(key.clone()));
            if entry.key != key {
                *entry = CollectionSearchWalk::new(key.clone());
            }
            entry.absorb(batch, next);
        }
        let Some(walk) = search.as_ref().filter(|walk| walk.key == key) else {
            return Ok(Page::empty(offset));
        };
        if !walk.done && walk.items.len() <= offset as usize {
            return Err(OmniError::Response("YouTube Music list could not be read this far".to_owned()));
        }
        let start = (offset as usize).min(walk.items.len());
        let end = start.saturating_add(limit as usize).min(walk.items.len());
        let items = walk.items[start..end].to_vec();
        let (has_more, next_offset, total) =
            crate::ytm_search_page(walk.done, offset, walk.items.len() as u32, items.len() as u32);
        Ok(Page { items, total, has_more, next_offset })
    }

    async fn resolve_audio_url(&self, audio: &crate::YtmAudio) -> Result<String, decipher::DecipherError> {
        let Some(cipher) = audio.signature_cipher.as_deref() else { return Ok(audio.url.clone()) };
        decipher_url(&self.decipherer, cipher).await
    }
}

impl Provider for Ytm {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "YouTube Music"
    }

    /// `search_songs`: the songs shelf, walked by continuation and sliced to the offset (`createYtmPager`).
    fn search_artists<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<crate::Artist>, OmniError>> {
        Box::pin(catalog::search(&self.client, query, limit, offset))
    }

    // Upstream `lyrics.getAlternateArtistName`: each language's pages rename some artists — the
    // Chinese pages give a few Western acts a Chinese name, the English ones romanise Chinese
    // names — and the lyric sources list an artist under one of the two. A name not in Latin
    // letters is looked up on the English page, any other on the Chinese one; the name itself
    // decides, because a song may have been read in another language. One anonymous `next` call,
    // never a session.
    fn alternate_artist_name<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Result<Option<String>, OmniError>> {
        Box::pin(async move {
            let Some(online) = track.online.as_ref() else { return Ok(None) };
            if !is_video_id(&online.id) {
                return Ok(None);
            }
            let current: Vec<String> = track
                .online_info
                .as_ref()
                .map(|info| info.artists.iter().map(|artist| artist.name.clone()).collect())
                .unwrap_or_else(|| track.artist.clone().into_iter().collect());
            if current.is_empty() {
                return Ok(None);
            }
            use unicode_script::{Script, UnicodeScript};
            let non_latin = |name: &str| {
                name.chars().any(|ch| {
                    let script = ch.script();
                    script != Script::Latin && script != Script::Common && script != Script::Inherited
                })
            };
            let english = current.iter().any(|name| non_latin(name));
            let hl = if english { "en" } else { "zh-CN" };
            let answer = self.client.next_in_language(&online.id, hl).await?;
            let mut videos = Vec::new();
            find_all(&answer, "playlistPanelVideoRenderer", &mut videos);
            let Some(row) = videos.iter().find(|row| row.get("videoId").and_then(Value::as_str) == Some(online.id.as_str())) else {
                return Ok(None);
            };
            let names = catalog::queue_artist_names(row);
            if names.is_empty() {
                return Ok(None);
            }
            let other = names.join(", ");
            // A playlist row names two artists in one string ("A & B") where the song page lists
            // them apart. The same letters in the same order are the same name, not another one.
            let letters = |names: &str| {
                names.to_lowercase().chars().filter(|ch| ch.is_alphanumeric()).collect::<String>()
            };
            let same = letters(&other) == letters(&current.join(", "));
            Ok((!same).then_some(other))
        })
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

    fn capabilities(&self) -> crate::Capabilities {
        crate::Capabilities {
            artist_search: true,
            album_search: true,
            playlist_search: true,
            artists: true,
            albums: true,
            recommendations: true,
            likes: true,
            playlist_track_mutations: true,
            ..Default::default()
        }
    }

    fn search_songs<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move {
            let query: String = query.trim().chars().take(200).collect();
            if query.is_empty() {
                return Ok(Page::empty(offset));
            }
            let mut search = self.search.lock().await;
            if offset == 0 {
                *search = None;
            }
            let page_size = search_page_size(limit);
            let wanted = offset.saturating_add(page_size);
            for _ in 0..8 {
                let (len, done, token) = match search.as_ref().filter(|walk| walk.query == query) {
                    Some(walk) => (walk.items.len(), walk.done, walk.token.clone()),
                    None => (0, false, None),
                };
                if done || len >= wanted as usize {
                    break;
                }
                let answer = self.client.call("search", search_body(&query, token.as_deref())).await?;
                let (batch, next) = search_batch(&answer);
                let entry = search.get_or_insert_with(|| SearchWalk::new(query.clone()));
                if entry.query != query {
                    *entry = SearchWalk::new(query.clone());
                }
                entry.absorb(batch, next);
            }
            let Some(walk) = search.as_ref().filter(|walk| walk.query == query) else {
                return Ok(Page::empty(offset));
            };
            if !walk.done && walk.items.len() <= offset as usize {
                return Err(OmniError::Response("YouTube Music list could not be read this far".to_owned()));
            }
            let start = (offset as usize).min(walk.items.len());
            let end = start.saturating_add(page_size as usize).min(walk.items.len());
            let items = walk.items[start..end].to_vec();
            let (has_more, next_offset, total) =
                crate::ytm_search_page(walk.done, offset, walk.items.len() as u32, items.len() as u32);
            Ok(Page { items, total, has_more, next_offset })
        })
    }

    fn search_albums<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move { self.search_collections(CollectionKind::Album, query, limit, offset).await })
    }

    fn search_playlists<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move { self.search_collections(CollectionKind::Playlist, query, limit, offset).await })
    }

    /// The `player` client chain's answer hands a guest direct, unciphered stream addresses;
    /// the web clients do not, since they demand BotGuard's proof-of-origin token. The producer
    /// client's addresses are served whole at any offset, where the plain-Android client's die
    /// at the megabyte wall. This is the moving target yt-dlp keeps chasing: when YouTube
    /// withdraws direct addresses from the whole chain too, playback degrades to `Unavailable`
    /// and the browser handoff remains as the stable path.
    fn audio_source<'a>(
        &'a self,
        song: &'a OnlineId,
        quality: AudioQuality,
    ) -> BoxFuture<'a, Result<AudioSource, OmniError>> {
        Box::pin(async move {
            if !is_video_id(&song.id) {
                return Err(OmniError::Response("Invalid track id".to_owned()));
            }
            let player = self.client.player(&song.id).await?;
            if let Some(error) = playability_error(&player) {
                return Err(error);
            }
            let formats = player.pointer("/streamingData/adaptiveFormats").cloned().unwrap_or(Value::Null);
            let format_count = formats.as_array().map_or(0, Vec::len);
            let mut rejected = std::collections::BTreeSet::new();
            for _ in 0..format_count.max(1) {
                let Some(audio) = crate::stream::ytm_audio_for_quality_skipping(&formats, quality, &rejected) else {
                    break;
                };
                let url = match self.resolve_audio_url(&audio).await {
                    Ok(url) => url,
                    Err(error) => {
                        tracing::debug!(target: "folia_omni::ytm", %error, "YouTube stream candidate could not be deciphered");
                        rejected.insert(audio.format_index);
                        continue;
                    }
                };
                // Guests cap out at the medium tier (~128 kbit/s); higher tiers are the members'.
                let level = if audio.bitrate >= 200_000 { AudioQuality::High } else { AudioQuality::Standard };
                let loudness = crate::ytm_loudness_db(&player, audio.loudness_db);
                return Ok(AudioSource {
                    url,
                    extension: audio.extension.to_owned(),
                    preview: false,
                clip_start_ms: None,
                    level,
                    replay_gain: crate::ytm_replay_gain(loudness),
                });
            }
            Err(OmniError::Unavailable)
        })
    }

    /// A guest really is offered two distinct tiers: standard is the ~64 kbit/s Opus stream and
    /// high the ~128 kbit/s best stream. Ultra is a member tier and sign-in does not exist here.
    fn audio_quality_levels(&self) -> &'static [AudioQuality] {
        &[AudioQuality::Standard, AudioQuality::High]
    }

    /// `lyrics`: the watch page names the lyrics page; the mobile app's copy of it carries the line times.
    fn lyrics<'a>(&'a self, song: &'a OnlineId) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        Box::pin(async move {
            if !is_video_id(&song.id) {
                return Err(OmniError::Response("Invalid track id".to_owned()));
            }
            let watch = self.client.call("next", json!({ "videoId": song.id })).await?;
            let Some(browse_id) = innertube::lyrics_browse_id(&watch) else { return Ok(None) };
            let page = self.client.mobile_browse(&browse_id).await?;
            let Some(lrc) = innertube::lrc_from_lyrics_page(&page) else { return Ok(None) };
            let parsed = folia_lyrics::parse(Format::Lrc, &lrc, "", "");
            Ok((!parsed.lines.is_empty()).then_some(ProviderLyrics { is_pure_music: false, lyrics: parsed, source: Some(lrc) }))
        })
    }

    /// Upstream startLogin → web_login_start: the browser sign-in begins at once — discovery,
    /// the folder sweep, then the sign-in window on the app's own profile folder. The answer's
    /// `Browser` content is the page itself; the window is already open by then, which is why
    /// upstream's provider says opensLoginPageItself.
    fn login_code(&self) -> BoxFuture<'_, Result<LoginCode, OmniError>> {
        Box::pin(async {
            let profile_dir = sign_in_folder();
            let browser = tokio::task::spawn_blocking(browser_signin::find_browser)
                .await
                .ok()
                .flatten();
            let Some((_name, browser)) = browser else {
                return Err(OmniError::Unsupported("sign-in: no browser for the YouTube Music sign-in was found"));
            };
            // A second start takes the place of one under way: it expires upstream-exact.
            if let Some(previous) = self.web_login.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
                if previous.state == WebLoginState::Waiting {
                    previous.state = WebLoginState::Expired;
                }
            }
            // The folder an earlier run left is ended and removed before a browser is started
            // on it; a folder still in use refuses the start.
            let ended = browser_signin::end_left_browsers(&profile_dir).await;
            let cleared = browser_signin::remove_profile(&profile_dir).await && ended;
            if !cleared {
                return Err(OmniError::Unavailable);
            }
            let run = browser_signin::open_sign_in(&browser, &profile_dir)?;
            let ticket = self.ticket.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            let key = format!("web-{ticket}");
            {
                let mut login = self.web_login.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                *login = Some(WebLogin { key: key.clone(), state: WebLoginState::Waiting, user: None, failure: None });
            }
            // The settle chain — upstream's `lastSettled`: the browser's end decides, the
            // folder is read as it was left, the account is asked before anything is kept.
            let web_login = self.web_login_handle();
            let session = self.session.clone();
            let http = self.client_http();
            let updates = self.session_updates.clone();
            let settle_key = key.clone();
            tokio::spawn(async move {
                settle_web_login(web_login, session, http, updates, run, browser, profile_dir, settle_key).await;
            });
            Ok(LoginCode { key, content: QrContent::Browser(browser_signin::SIGN_IN_URL.to_owned()) })
        })
    }

    /// Upstream checkLogin: the sign-in's standing for exactly this key — a replaced or absent
    /// sign-in is expired, a failure carries its fixed text.
    fn check_login<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<LoginState, OmniError>> {
        Box::pin(async move {
            let login = self.web_login.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(login) = login.as_ref() else { return Ok(LoginState::Expired) };
            if login.key != key {
                return Ok(LoginState::Expired);
            }
            Ok(match login.state {
                WebLoginState::Waiting => LoginState::Waiting,
                WebLoginState::Confirmed => LoginState::Confirmed,
                WebLoginState::Expired => LoginState::Expired,
                WebLoginState::Error => LoginState::Failed { code: 0, message: login.failure.clone() },
            })
        })
    }

    /// Closing the window ends the sign-in upstream: nothing in its folder is read.
    fn cancel_login(&self) {
        let mut login = self.web_login.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(current) = login.as_mut() {
            if current.state == WebLoginState::Waiting {
                current.state = WebLoginState::Expired;
            }
        }
    }

    /// The account of the stored web session, or none — upstream login_status.
    fn account(&self) -> BoxFuture<'_, Result<Option<Account>, OmniError>> {
        Box::pin(async {
            let session = self.session.read().clone();
            let Some(user) = session.and_then(|session| session.user) else { return Ok(None) };
            let avatar = user.get("avatarUrl").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
            Ok(Some(Account {
                id: user.get("id").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
                nickname: user.get("nickname").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
                avatar_url: (!avatar.is_empty()).then_some(avatar),
                vip: user.get("premium").and_then(serde_json::Value::as_bool).unwrap_or(false),
            }))
        })
    }

    /// Upstream logout: the session is forgotten; the host's save pass deletes the kept one.
    fn logout(&self) -> BoxFuture<'_, Result<(), OmniError>> {
        Box::pin(async {
            *self.session.write() = None;
            self.session_updates.notify();
            Ok(())
        })
    }

    fn set_session_update_hook(&self, hook: crate::SessionUpdateHook) {
        self.session_updates.set(hook);
    }

    /// The kept web session as upstream stores it (`version:1`); the system keyring is the
    /// port's seal — the cookie never touches a plaintext file.
    fn session(&self) -> Option<String> {
        let session = self.session.read().clone()?;
        serde_json::to_string(&session).ok()
    }

    fn restore_session(&self, saved: &str) -> Result<(), OmniError> {
        let parsed: innertube::WebSession = serde_json::from_str(saved).map_err(|_| OmniError::Response("stored ytm session unreadable".to_owned()))?;
        if parsed.version != 1 || parsed.cookie.is_empty() || parsed.sapisid.is_empty() {
            return Err(OmniError::Response("stored ytm session is not a web session".to_owned()));
        }
        *self.session.write() = Some(parsed);
        self.ownership.lock().unwrap().clear();
        self.session_updates.notify();
        Ok(())
    }

    /// The account's library playlists tab, as upstream's user_playlists: a guest is signed
    /// out — YouTube Music answers its library tabs for the account alone.
    fn user_playlists<'a>(&'a self, _user: &'a str) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(async move {
            if self.session.read().is_none() {
                return Err(OmniError::SignedOut);
            }
            let mut items = library_tab(&self.client, library_pages::PLAYLISTS_TAB).await?;
            // Upstream's ownership re-read: a public playlist the grid's menu does not mark
            // is asked of its own page, four reads abreast and 2500ms at most, the answers
            // cached five minutes. A read that says nothing changes nothing, exactly as upstream.
            let ttl = std::time::Duration::from_secs(300);
            {
                let cache = self.ownership.lock().unwrap();
                for item in items.iter_mut() {
                    if item.kind == crate::CollectionKind::Playlist && !item.owned && item.id.starts_with("PL") {
                        if let Some((owned, at)) = cache.get(&item.id) {
                            if at.elapsed() < ttl {
                                item.owned = *owned;
                            }
                        }
                    }
                }
            }
            let unknown: Vec<String> = items
                .iter()
                .filter(|item| item.kind == crate::CollectionKind::Playlist && !item.owned && item.id.starts_with("PL") && is_entity_id(&item.id))
                .map(|item| item.id.clone())
                .collect();
            if !unknown.is_empty() {
                // One shared 2500ms deadline, exactly as upstream: a chunk answered inside it
                // applies, one the deadline overtakes does not — the rows stay unmarked.
                let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(2500);
                let mut reads: Vec<(String, bool)> = Vec::new();
                // Four abreast, exactly as upstream's worker count.
                for chunk in unknown.chunks(4) {
                    let wait = deadline.saturating_duration_since(tokio::time::Instant::now());
                    if wait.is_zero() {
                        break;
                    }
                    let answers = match tokio::time::timeout(
                        wait,
                        futures_util::future::join_all(chunk.iter().map(|id| async move {
                            let read = self.client.call("browse", json!({ "browseId": format!("VL{id}") })).await.ok();
                            (id.clone(), read.as_ref().and_then(playlist_ownership_of))
                        })),
                    )
                    .await
                    {
                        Ok(answers) => answers,
                        Err(_) => break,
                    };
                    for (id, owned) in answers {
                        if let Some(owned) = owned {
                            reads.push((id, owned));
                        }
                    }
                }
                if !reads.is_empty() {
                    let mut cache = self.ownership.lock().unwrap();
                    for (id, owned) in &reads {
                        cache.insert(id.clone(), (*owned, std::time::Instant::now()));
                    }
                    for item in items.iter_mut() {
                        if let Some((_, owned)) = reads.iter().find(|(id, _)| *id == item.id).map(|(id, owned)| (id, owned)) {
                            item.owned = *owned;
                        }
                    }
                }
            }
            Ok(items)
        })
    }

    fn collection_detail<'a>(
        &'a self,
        collection: &'a Collection,
    ) -> BoxFuture<'a, Result<CollectionDetail, OmniError>> {
        Box::pin(async move {
            match collection.kind {
                CollectionKind::Album => self.album_tracks(&collection.id).await,
                CollectionKind::Playlist => self.playlist(&collection.id).await,
                CollectionKind::DailySongs | CollectionKind::PersonalFm | CollectionKind::Artist | CollectionKind::Cloud | CollectionKind::ListeningRank => {
                    Err(OmniError::SignedOut)
                }
            }
        })
    }

    /// Adds songs to one of the account's own playlists, or removes them from it — upstream
    /// `playlist_edit`. Documented divergence: the omni mutation carries no row ids, so a
    /// removal goes by the song's own id with every row of it (upstream's fallback where the
    /// row is not known); the asShown video pairing has no substrate in the port. The account
    /// lists are refused by their ids, the add dedupes exactly as YouTube Music's own client.
    fn update_playlist_tracks<'a>(
        &'a self,
        playlist: &'a Collection,
        songs: &'a [OnlineId],
        add: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            if self.session.read().is_none() {
                return Err(OmniError::SignedOut);
            }
            let id = playlist.id.as_str();
            if id.is_empty() || ACCOUNT_LISTS.contains(&id) || songs.is_empty() || songs.len() > 100 {
                return Err(OmniError::Response("Invalid playlist change".to_owned()));
            }
            let mut actions = Vec::new();
            for song in songs {
                if !is_video_id(&song.id) {
                    return Err(OmniError::Response("Invalid playlist change".to_owned()));
                }
                actions.push(if add {
                    // Without the option YouTube adds a second copy of a song the list has.
                    json!({ "action": "ACTION_ADD_VIDEO", "addedVideoId": song.id, "dedupeOption": "DEDUPE_OPTION_DROP_DUPLICATE" })
                } else {
                    json!({ "action": "ACTION_REMOVE_VIDEO_BY_VIDEO_ID", "removedVideoId": song.id })
                });
            }
            let answer = change_web(&self.client, "browse/edit_playlist", json!({ "playlistId": id, "actions": actions })).await?;
            if answer.get("status").and_then(Value::as_str) != Some("STATUS_SUCCEEDED") {
                return Err(OmniError::Unavailable);
            }
            Ok(())
        })
    }

    /// Likes a song as YouTube Music's web client, or takes the like back — upstream
    /// `song_like`: the song joins the account's liked music, or leaves it. Documented
    /// divergence: the asShown video pairing (a like taken back from a song shown in place of
    /// a music video is taken back from the video too) has no substrate in the port — the
    /// port reads no song-version mapping, so only the id named is changed.
    fn like_song<'a>(&'a self, song: &'a OnlineId, liked: bool) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            if self.session.read().is_none() {
                return Err(OmniError::SignedOut);
            }
            if !is_video_id(&song.id) {
                return Err(OmniError::Response("Invalid song like".to_owned()));
            }
            let endpoint = if liked { "like/like" } else { "like/removelike" };
            change_web(&self.client, endpoint, json!({ "target": { "videoId": song.id } })).await?;
            Ok(())
        })
    }

    /// The ids the account's liked list holds — upstream `ytmLibrary.getLikedSongIds`: the
    /// liked-music list read page by page to its end (the port's playlist read already walks
    /// every continuation, fifty requests at most, exactly upstream's bound).
    fn liked_song_ids(&self) -> BoxFuture<'_, Result<Option<Vec<String>>, OmniError>> {
        Box::pin(async {
            if self.session.read().is_none() {
                return Err(OmniError::SignedOut);
            }
            let songs = playlist_tracks(&self.client, "LM").await?;
            Ok(Some(songs.into_iter().filter_map(|song| song.online.map(|online| online.id)).collect()))
        })
    }

    /// Saves an album, or a playlist that is somebody else's, to the account's library, or
    /// takes it out — upstream `list_save`: a like of the list the page's own save button
    /// names, after which the change is done once the list's page shows it. The liked-music
    /// list is refused by its id, exactly as upstream. Documented divergences: the omni
    /// collection carries the album's own page id (MPRE) where upstream's renderer sends the
    /// list id plus the page id separately, which is the same page read; a refused sign-in
    /// during the settling reads is told by the answer's status (401/403) rather than a
    /// distinct error kind.
    fn set_subscribed<'a>(
        &'a self,
        collection: &'a Collection,
        subscribed: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            if self.session.read().is_none() {
                return Err(OmniError::SignedOut);
            }
            let id = collection.id.as_str();
            if id.is_empty() || id == "LM" {
                return Err(OmniError::Response("YouTube Music does not offer to save this list".to_string()));
            }
            // An album's save button is on the album's own page; a playlist's on `VL` + its id.
            let browse_id = match collection.kind {
                crate::CollectionKind::Album => id.to_string(),
                _ => format!("VL{id}"),
            };
            let page = self.client.call("browse", serde_json::json!({ "browseId": browse_id })).await?;
            let Some(shown) = web_saves::saved_state_of(&page) else {
                return Err(OmniError::Response("YouTube Music does not offer to save this list".to_string()));
            };
            if shown == subscribed {
                // The change was made in another client, or by an earlier request that
                // YouTube showed too late — nothing is sent, exactly as upstream.
                return Ok(());
            }
            let command = web_saves::save_command_of(&page, subscribed);
            // The list's own id stands in for a like the button does not name only where the
            // page read is that list's; an album's own page is not.
            if command.is_none() && browse_id != format!("VL{id}") {
                return Err(OmniError::Response("YouTube Music does not offer to save this list".to_string()));
            }
            let target = command.as_ref().map(|command| command.playlist_id.clone()).unwrap_or_else(|| id.to_string());
            let mut body = serde_json::json!({ "target": { "playlistId": target } });
            if let Some(params) = command.as_ref().and_then(|command| command.params.clone()) {
                body["target"]["params"] = serde_json::json!(params);
            }
            // Upstream sends `params` beside the target, not inside it.
            if let Some(params) = body.pointer("/target/params").cloned() {
                body.as_object_mut().unwrap().insert("params".to_string(), params);
                body.pointer_mut("/target").unwrap().as_object_mut().unwrap().remove("params");
            }
            let endpoint = if subscribed { "like/like" } else { "like/removelike" };
            self.client.call(endpoint, body).await?;
            // The answer to the like says nothing, so the change is done once the list's page
            // shows it — upstream's settling reads, 500ms apart, twenty at most.
            for _ in 0..20 {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                let shown = match self.client.call("browse", serde_json::json!({ "browseId": browse_id })).await {
                    Ok(page) => web_saves::saved_state_of(&page),
                    Err(error) => {
                        // A refused sign-in is not a read to wait on; anything else has not
                        // shown the change, like a read that shows the old state.
                        let refused = matches!(&error, OmniError::Http(http) if matches!(http.status().map(|status| status.as_u16()), Some(401) | Some(403)));
                        if refused {
                            return Err(error);
                        }
                        None
                    }
                };
                if shown == Some(subscribed) {
                    return Ok(());
                }
            }
            Err(OmniError::Unavailable)
        })
    }

    /// Whether the list is in the account's library, read off the save button of its page —
    /// upstream `list_saved`. A page without that button (an own playlist's) does not say.
    fn subscription_status<'a>(&'a self, collection: &'a Collection) -> BoxFuture<'a, Result<bool, OmniError>> {
        Box::pin(async move {
            if self.session.read().is_none() {
                return Err(OmniError::SignedOut);
            }
            let browse_id = match collection.kind {
                crate::CollectionKind::Album => collection.id.clone(),
                _ => format!("VL{}", collection.id),
            };
            let page = self.client.call("browse", serde_json::json!({ "browseId": browse_id })).await?;
            web_saves::saved_state_of(&page).ok_or_else(|| OmniError::Response("YouTube Music did not say whether the list is saved".to_string()))
        })
    }

    /// The account's library albums tab — upstream user_albums, the same grid in another tab.
    fn favorite_albums(&self) -> BoxFuture<'_, Result<Vec<Collection>, OmniError>> {
        Box::pin(async {
            if self.session.read().is_none() {
                return Err(OmniError::SignedOut);
            }
            library_tab(&self.client, library_pages::ALBUMS_TAB).await
        })
    }

    /// The original's radio tab is the account's music page and liked songs.
    fn radio_feed(&self, _limit: u32) -> BoxFuture<'_, Result<RadioFeed, OmniError>> {
        Box::pin(async { Err(OmniError::SignedOut) })
    }

    /// The original asks for the explore shelves as the account alone: a guest's are the same for everybody.
    /// The explore page of the account of the web sign-in — upstream webExplore: the home
    /// feed's parts by continuation, then the explore and charts pages by name, shelves met
    /// before left out. A page YouTube refuses after the feed is passed over, exactly as
    /// upstream; a network failure is not. A guest is signed out: the feed answers for the
    /// account alone (a guest's feed would not be the account's, and upstream never reads one).
    fn explore(&self) -> BoxFuture<'_, Result<Vec<ExploreSection>, OmniError>> {
        Box::pin(async {
            if self.session.read().is_none() {
                return Err(OmniError::SignedOut);
            }
            let mut walk = web_explore::WebExplore::new();
            let mut asked_with: Option<String> = None;
            loop {
                let body = match &asked_with {
                    Some(token) if web_explore::LATER_PAGES.contains(&token.as_str()) => serde_json::json!({ "browseId": token }),
                    Some(token) => serde_json::json!({ "continuation": token }),
                    None => serde_json::json!({ "browseId": web_explore::HOME }),
                };
                let answer = match self.client.call("browse", body).await {
                    Ok(answer) => answer,
                    Err(error) => {
                        let is_later = asked_with.as_deref().is_some_and(|token| web_explore::LATER_PAGES.contains(&token));
                        if is_later && !matches!(error, OmniError::Http(_)) {
                            // One of the pages after the feed that YouTube will not give is
                            // passed over, exactly as upstream; the next name still follows.
                            let next = web_explore::LATER_PAGES.iter().position(|name| Some(*name) == asked_with.as_deref())
                                .and_then(|index| web_explore::LATER_PAGES.get(index + 1)).map(|name| name.to_string());
                            match next {
                                Some(name) => { asked_with = Some(name); continue; }
                                None => break,
                            }
                        }
                        return Err(error);
                    }
                };
                match walk.fold(&answer, asked_with.as_deref()) {
                    Some(next) => asked_with = Some(next),
                    None => break,
                }
            }
            Ok(web_explore::into_sections(walk))
        })
    }

    /// `thumbnailUrl`: Google's image hosts take the size after `=`.
    fn sized_cover(&self, url: &str, px: u32) -> Option<String> {
        let rest = url.strip_prefix("https://")?;
        let host = rest.split('/').next()?;
        if !(host.ends_with("googleusercontent.com") || host.ends_with("ggpht.com")) {
            return None;
        }
        let base = url.split_once('=').map_or(url, |(base, _)| base);
        Some(format!("{base}=w{px}-h{px}-l90-rj"))
    }
}

impl Ytm {
    /// `album`: the header's title, artists, picture and year; its rows take the album's name and picture.
    async fn album_tracks(&self, id: &str) -> Result<CollectionDetail, OmniError> {
        if !id.starts_with("MPRE") || !is_entity_id(id) {
            return Err(OmniError::Response("Invalid album id".to_owned()));
        }
        let mut page = self.client.call("browse", json!({ "browseId": id })).await?;
        let (name, cover, year, artists) = {
            let header = find_first(&page, "musicResponsiveHeaderRenderer")
                .or_else(|| find_first(&page, "musicDetailHeaderRenderer"));
            let name = header.and_then(|h| runs_text(h.get("title")));
            let cover = header.and_then(|h| thumbnail(h.get("thumbnail")));
            let year = header.and_then(|h| runs_text(h.get("subtitle"))).and_then(|text| {
                text.split(|c: char| !c.is_ascii_digit())
                    .find(|part| part.len() == 4)
                    .and_then(|y| y.parse::<i64>().ok())
            });
            (name, cover, year, header.map(catalog::artist_refs).unwrap_or_default())
        };
        let published = year.map(|year| days_from_civil(year) * 86_400_000);
        let mut tracks = Vec::new();
        let mut cursors = std::collections::HashSet::new();
        for _ in 0..100 {
            let shelf = music_shelf(&page);
            tracks.extend(rows(shelf.unwrap_or(&page), Some((name.clone(), cover.clone()))).into_iter().map(
                |mut track| {
                    let info = track.online_info.get_or_insert_default();
                    info.album_id = id.to_owned();
                    if info.artists.is_empty() {
                        info.artists = artists.clone();
                    }
                    track
                },
            ));
            let Some(token) = continuation_token(&page) else {
                let mut seen = std::collections::HashSet::new();
                tracks.retain(|track| seen.insert(track.online.clone()));
                return Ok(CollectionDetail { tracks, subscribed: None, owner: None, published, artists });
            };
            if !cursors.insert(token.clone()) {
                return Err(OmniError::Response("YouTube Music album cursor repeated".to_owned()));
            }
            page = self.client.call("browse", json!({ "continuation": token })).await?;
        }
        Err(OmniError::Response("YouTube Music album page limit reached".to_owned()))
    }

    /// `public_playlist`: the list as a guest sees it, page after page.
    async fn playlist(&self, id: &str) -> Result<CollectionDetail, OmniError> {
        let songs = playlist_tracks(&self.client, id).await?;
        Ok(CollectionDetail { tracks: songs, ..Default::default() })
    }
}

/// InnerTube browse ids carry the `VL` playlist prefix themselves; bare public playlist ids need it added.
fn playlist_browse_id(id: &str) -> String {
    if id.starts_with("VL") { id.to_owned() } else { format!("VL{id}") }
}

/// A playlist's rows across every continuation page, in the order YouTube sends them.
async fn playlist_tracks(client: &innertube::Client, id: &str) -> Result<Vec<Track>, OmniError> {
    if !is_entity_id(id) {
        return Err(OmniError::Response("Invalid playlist id".to_owned()));
    }
    let browse_id = playlist_browse_id(id);
    if !is_entity_id(&browse_id) {
        return Err(OmniError::Response("Invalid playlist id".to_owned()));
    }
    let mut page = client.call("browse", json!({ "browseId": browse_id })).await?;
    let mut songs = Vec::new();
    let mut cursors = std::collections::HashSet::new();
    for _ in 0..50 {
        let shelf = find_first(&page, "musicPlaylistShelfRenderer")
            .or_else(|| find_first(&page, "musicPlaylistShelfContinuation"))
            .or_else(|| music_shelf(&page));
        songs.extend(rows(shelf.unwrap_or(&page), None));
        let Some(token) = continuation_token(&page) else {
            let mut seen = std::collections::HashSet::new();
            songs.retain(|song| seen.insert(song.online.clone()));
            return Ok(songs);
        };
        if !cursors.insert(token.clone()) {
            return Err(OmniError::Response("YouTube Music playlist cursor repeated".to_owned()));
        }
        page = client.call("browse", json!({ "continuation": token })).await?;
    }
    Err(OmniError::Response("YouTube Music playlist page limit reached".to_owned()))
}

/// One search page size, used both for how far the walk reads and how much of it is sliced out.
fn search_page_size(limit: u32) -> u32 {
    limit.clamp(1, 100)
}

/// A continuation token always selects the continuation call, even when the previous batch read as zero rows.
fn search_body(query: &str, token: Option<&str>) -> Value {
    match token {
        Some(token) => json!({ "continuation": token }),
        None => json!({ "query": query, "params": innertube::SONG_FILTER }),
    }
}

fn collection_search_body(query: &str, kind: CollectionKind, token: Option<&str>) -> Value {
    match token {
        Some(token) => json!({ "continuation": token }),
        None => json!({
            "query": query,
            "params": if kind == CollectionKind::Album { innertube::ALBUM_FILTER } else { innertube::PLAYLIST_FILTER },
        }),
    }
}

fn collection_search_batch(answer: &Value, kind: CollectionKind) -> (Vec<Collection>, Option<String>) {
    let shelf = music_shelf(answer).unwrap_or(answer);
    let mut rows = Vec::new();
    find_all(shelf, "musicResponsiveListItemRenderer", &mut rows);
    (rows.into_iter().filter_map(|row| collection_row(row, kind)).collect(), continuation_token(answer))
}

/// `albumFromSearchItem` and `playlistFromSearchItem`: the row's browse endpoint decides both
/// the id and kind. YouTube's search rows expose no track count.
pub(crate) fn collection_row(item: &Value, kind: CollectionKind) -> Option<Collection> {
    let endpoint = item.pointer("/navigationEndpoint/browseEndpoint")?;
    let page_type = endpoint
        .pointer("/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
        .and_then(Value::as_str);
    let browse_id = endpoint.get("browseId").and_then(Value::as_str)?;
    let (id, expected) = match kind {
        CollectionKind::Album => (browse_id, "MUSIC_PAGE_TYPE_ALBUM"),
        CollectionKind::Playlist => (browse_id.strip_prefix("VL").unwrap_or_default(), "MUSIC_PAGE_TYPE_PLAYLIST"),
        _ => return None,
    };
    if page_type != Some(expected) || id.is_empty() || (kind == CollectionKind::Album && !id.starts_with("MPRE")) {
        return None;
    }
    let columns: Vec<&Value> =
        item.get("flexColumns").and_then(Value::as_array).map(|c| c.iter().collect()).unwrap_or_default();
    let text_at =
        |index: usize| columns.get(index).and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"));
    let title = runs_text(text_at(0))?;
    let artists: Vec<String> = text_at(1)
        .and_then(|text| text.get("runs"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|run| {
            run.pointer("/navigationEndpoint/browseEndpoint/browseId")
                .and_then(Value::as_str)
                .is_some_and(|id| id.starts_with("UC"))
        })
        .filter_map(|run| run.get("text").and_then(Value::as_str).map(str::to_owned))
        .collect();
    Some(Collection {
        updated_at: None,
        tracks_updated_at: None,
        album_count: None,
        provider: ID.to_owned(),
        id: id.to_owned(),
        kind,
        name: title,
        cover_url: collection_thumbnail(item.get("thumbnail")),
        track_count: None,
        creator: (!artists.is_empty()).then(|| artists.join(", ")),
        description: None,
        published: text_at(1)
            .and_then(|node| runs_text(Some(node)))
            .and_then(|text| {
                text.split(|ch: char| !ch.is_ascii_digit())
                    .filter(|part| part.len() == 4)
                    .filter_map(|part| part.parse::<i64>().ok())
                    .find(|year| (1900..=2099).contains(year))
            })
            .map(|year| days_from_civil(year) * 86_400_000),
        play_count: None,
        owned: false,
        rank_range: None,
    })
}

/// The first search answer carries `musicShelfRenderer`; its continuation answers carry `musicShelfContinuation`.
fn search_batch(answer: &Value) -> (Vec<Track>, Option<String>) {
    (rows(music_shelf(answer).unwrap_or(answer), None), continuation_token(answer))
}

fn music_shelf(page: &Value) -> Option<&Value> {
    find_first(page, "musicShelfRenderer").or_else(|| find_first(page, "musicShelfContinuation"))
}

fn continuation_token(page: &Value) -> Option<String> {
    find_first(page, "continuationCommand")
        .and_then(|command| command.get("token"))
        .or_else(|| find_first(page, "nextContinuationData").and_then(|data| data.get("continuation")))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Why a `player` answer cannot be played. Premium's refusal is a distinct product state; sign-in,
/// age and region refusals remain plain unavailability because a guest cannot remedy them here.
/// Rebuild one playable googlevideo URL from YouTube's URL-encoded `signatureCipher` triple.
/// The order matters and mirrors yt-dlp: decipher `s` into the `sp` parameter first, then solve
/// and replace the URL's `n` challenge.
async fn decipher_url(decipherer: &decipher::Decipherer, cipher: &str) -> Result<String, decipher::DecipherError> {
    if cipher.len() > 16 * 1024 {
        return Err(decipher::DecipherError::new("YouTube signature cipher is oversized"));
    }
    let mut encrypted_sig = None;
    let mut embedded_url = None;
    let mut signature_param = "signature".to_owned();
    for (key, value) in url::form_urlencoded::parse(cipher.as_bytes()) {
        match key.as_ref() {
            "s" => encrypted_sig = Some(value.into_owned()),
            "url" => embedded_url = Some(value.into_owned()),
            "sp" if !value.is_empty() => signature_param = value.into_owned(),
            _ => {}
        }
    }
    let encrypted_sig = encrypted_sig
        .filter(|sig| !sig.is_empty())
        .ok_or_else(|| decipher::DecipherError::new("YouTube signature cipher has no s parameter"))?;
    let embedded_url =
        embedded_url.ok_or_else(|| decipher::DecipherError::new("YouTube signature cipher has no url parameter"))?;
    let mut parsed = url::Url::parse(&embedded_url)
        .map_err(|_| decipher::DecipherError::new("YouTube ciphered stream URL is invalid"))?;
    if parsed.scheme() != "https" {
        return Err(decipher::DecipherError::new("YouTube ciphered stream URL is not HTTPS"));
    }
    let n_challenge = parsed.query_pairs().find(|(key, _)| key == "n").map(|(_, value)| value.into_owned());
    let solution = decipherer.solve(Some(&encrypted_sig), n_challenge.as_deref()).await?;
    let sig = solution
        .sig
        .filter(|sig| !sig.is_empty())
        .ok_or_else(|| decipher::DecipherError::new("YouTube player did not solve the signature"))?;
    if n_challenge.is_some() && solution.n.as_deref().is_none_or(str::is_empty) {
        return Err(decipher::DecipherError::new("YouTube player did not solve the n challenge"));
    }
    let mut pairs: Vec<(String, String)> =
        parsed.query_pairs().map(|(key, value)| (key.into_owned(), value.into_owned())).collect();
    upsert_query(&mut pairs, &signature_param, &sig);
    if n_challenge.is_some() {
        if let Some(n) = solution.n {
            upsert_query(&mut pairs, "n", &n);
        }
    }
    parsed.set_query(None);
    if !pairs.is_empty() {
        parsed.query_pairs_mut().extend_pairs(pairs.iter().map(|(key, value)| (key.as_str(), value.as_str())));
    }
    let solved = parsed.to_string();
    if solved.len() > 8192 {
        return Err(decipher::DecipherError::new("YouTube deciphered stream URL is oversized"));
    }
    Ok(solved)
}

fn upsert_query(pairs: &mut Vec<(String, String)>, key: &str, value: &str) {
    if let Some((_, existing)) = pairs.iter_mut().find(|(existing_key, _)| existing_key == key) {
        *existing = value.to_owned();
    } else {
        pairs.push((key.to_owned(), value.to_owned()));
    }
}

fn playability_error(player: &Value) -> Option<OmniError> {
    let Some(playability) = player.get("playabilityStatus") else {
        return Some(OmniError::Unavailable);
    };
    let status = playability.get("status").and_then(Value::as_str);
    if status == Some("OK") {
        return None;
    }
    if matches!(status, Some("LOGIN_REQUIRED" | "AGE_CHECK")) {
        return Some(OmniError::Unavailable);
    }
    let reasons: Vec<String> = playability_reasons(playability).iter().map(|text| text.to_ascii_lowercase()).collect();
    let region = reasons.iter().any(|text| {
        text.contains("country")
            || text.contains("region")
            || text.contains("where you are")
            || text.contains("your location")
    });
    if region {
        return Some(OmniError::Unavailable);
    }
    let premium = reasons.iter().any(|text| {
        text.contains("premium") || text.contains("paid membership") || text.contains("membership required")
    });
    Some(if premium { OmniError::SubscriptionRequired } else { OmniError::Unavailable })
}

fn playability_reasons(playability: &Value) -> Vec<String> {
    let mut nodes = Vec::new();
    find_all(playability, "reason", &mut nodes);
    find_all(playability, "subreason", &mut nodes);
    nodes.into_iter().filter_map(|node| node.as_str().map(str::to_owned).or_else(|| runs_text(Some(node)))).collect()
}

/// `VIDEO_ID`.
fn is_video_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `entityId`.
fn is_entity_id(id: &str) -> bool {
    (2..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `thumbnailUrl` for search collections: the broadest image no wider than 1200px (or the
/// smallest when all are broader), then YouTube's square-art suffix lifted to 544px.
fn collection_thumbnail(node: Option<&Value>) -> Option<String> {
    let mut lists = Vec::new();
    find_all(node?, "thumbnails", &mut lists);
    let mut thumbs: Vec<(u64, &str)> = lists
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|thumb| {
            Some((thumb.get("width").and_then(Value::as_u64).unwrap_or(0), thumb.get("url").and_then(Value::as_str)?))
        })
        .collect();
    thumbs.sort_by_key(|(width, _)| *width);
    let url =
        thumbs.iter().filter(|(width, _)| *width <= 1200).last().or_else(|| thumbs.first()).map(|(_, url)| *url)?;
    Some(square_art(url))
}

/// `squareArt`: square artwork smaller than 544px is served at 544 by changing its size suffix.
fn square_art(url: &str) -> String {
    let Some(start) = url.rfind("=w") else { return url.to_owned() };
    let suffix = &url[start + 2..];
    let width_len = suffix.bytes().take_while(u8::is_ascii_digit).count();
    if width_len == 0 || !suffix[width_len..].starts_with("-h") {
        return url.to_owned();
    }
    let height_at = width_len + 2;
    let height_len = suffix[height_at..].bytes().take_while(u8::is_ascii_digit).count();
    if height_len == 0 {
        return url.to_owned();
    }
    let rest = &suffix[height_at + height_len..];
    if !(rest.is_empty() || rest.starts_with('-')) || rest.contains('/') {
        return url.to_owned();
    }
    let (Ok(width), Ok(height)) =
        (suffix[..width_len].parse::<u32>(), suffix[height_at..height_at + height_len].parse::<u32>())
    else {
        return url.to_owned();
    };
    if width == height && width < 544 { format!("{}=w544-h544{}", &url[..start], rest) } else { url.to_owned() }
}

/// The widest thumbnail of a `musicThumbnailRenderer` or a plain `thumbnails` list.
fn thumbnail(node: Option<&Value>) -> Option<String> {
    let mut lists = Vec::new();
    find_all(node?, "thumbnails", &mut lists);
    lists
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .max_by_key(|thumb| thumb.get("width").and_then(Value::as_u64).unwrap_or(0))
        .and_then(|thumb| thumb.get("url").and_then(Value::as_str))
        .map(str::to_owned)
}

/// `songFromListItem` for every `musicResponsiveListItemRenderer` under `shelf`; album rows get `album`'s name and
/// picture, which they do not carry.
fn rows(shelf: &Value, album: Option<(Option<String>, Option<String>)>) -> Vec<Track> {
    let mut items = Vec::new();
    find_all(shelf, "musicResponsiveListItemRenderer", &mut items);
    items.into_iter().filter_map(|item| song(item, album.as_ref())).collect()
}

fn song(item: &Value, album: Option<&(Option<String>, Option<String>)>) -> Option<Track> {
    let id = item
        .pointer("/playlistItemData/videoId")
        .or_else(|| item.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"))
        .and_then(Value::as_str)
        .filter(|id| is_video_id(id))?;
    let columns: Vec<&Value> =
        item.get("flexColumns").and_then(Value::as_array).map(|c| c.iter().collect()).unwrap_or_default();
    let column =
        |index: usize| columns.get(index).and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"));
    let title = runs_text(column(0))?;
    let mut artists = Vec::new();
    let mut album_name = album.and_then(|(name, _)| name.clone());
    let mut album_id = String::new();
    let mut duration = None;
    for run in columns
        .iter()
        .skip(1)
        .filter_map(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .filter_map(Value::as_array)
        .flatten()
    {
        let text = run.get("text").and_then(Value::as_str).unwrap_or_default();
        match run.pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType").and_then(Value::as_str) {
            Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL") => artists.push(text.to_owned()),
            Some("MUSIC_PAGE_TYPE_ALBUM") => {
                album_name = Some(text.to_owned());
                album_id = run.pointer("/navigationEndpoint/browseEndpoint/browseId").and_then(Value::as_str).filter(|id| id.starts_with("MPRE")).unwrap_or_default().to_owned();
            }
            _ => {
                if let Some(seconds) = clock(text) {
                    duration = Some(seconds);
                }
            }
        }
    }
    let fixed = item.pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text");
    if let Some(seconds) = runs_text(fixed).and_then(|text| clock(&text)) {
        duration = Some(seconds);
    }
    let cover = thumbnail(item.get("thumbnail")).or_else(|| album.and_then(|(_, cover)| cover.clone()));
    let explicit = item.get("badges").and_then(Value::as_array).is_some_and(|badges| {
        badges.iter().any(|badge| {
            badge.pointer("/musicInlineBadgeRenderer/icon/iconType").and_then(Value::as_str)
                == Some("MUSIC_EXPLICIT_BADGE")
        })
    });
    let online = OnlineId { provider: ID.to_owned(), id: id.to_owned() };
    Some(Track {
        id: online.track_id(),
        title,
        artist: (!artists.is_empty()).then(|| artists.join(" / ")),
        album: album_name,
        cover_url: cover,
        duration: duration.unwrap_or(0.0),
        explicit,
        online: Some(online),
        online_info: Some(OnlineTrackInfo { artists: catalog::artist_refs(item), album_id, ..Default::default() }),
        ..Track::default()
    })
}

/// `m:ss` or `h:mm:ss` in seconds.
fn clock(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if !(2..=3).contains(&parts.len()) || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    Some(parts.iter().fold(0.0, |total, part| total * 60.0 + part.parse::<f64>().unwrap_or(0.0)))
}

/// Days from 1970-01-01 to January 1st of `year`.
fn days_from_civil(year: i64) -> i64 {
    let y = year - 1;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * 10 + 2) / 5;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

#[cfg(test)]
mod tests {
    #[test]
    fn playlist_ownership_is_the_editable_header_or_the_plain_one() {
        let editable = json!({ "header": { "musicEditablePlaylistDetailHeaderRenderer": {} } });
        assert_eq!(playlist_ownership_of(&editable), Some(true));
        let plain = json!({
            "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [
                { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
                    { "musicResponsiveHeaderRenderer": {} }
                ] } } } }
            ] } }
        });
        assert_eq!(playlist_ownership_of(&plain), Some(false));
        assert_eq!(playlist_ownership_of(&json!({ "contents": {} })), None);
    }

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// A one-response-at-a-time local InnerTube server. Answers close their connections so each
    /// scripted response lines up exactly with one provider request.
    fn mock_client(
        responses: Vec<Value>,
    ) -> Result<(innertube::Client, std::sync::Arc<std::sync::Mutex<Vec<Value>>>), std::io::Error> {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let responses = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(responses)));
        let server_requests = requests.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut received = Vec::new();
                let mut chunk = [0_u8; 8192];
                let (head_len, body_len) = loop {
                    if let Some(head) = received.windows(4).position(|end| end == b"\r\n\r\n") {
                        let head_text = String::from_utf8_lossy(&received[..head]);
                        let content_length = head_text
                            .split("\r\n")
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if received.len() >= head + 4 + content_length {
                            break (head + 4, content_length);
                        }
                    }
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => return,
                        Ok(read) => received.extend_from_slice(&chunk[..read]),
                    }
                };
                let body = String::from_utf8_lossy(&received[head_len..head_len + body_len]).into_owned();
                let body = serde_json::from_str(&body).unwrap_or(Value::Null);
                server_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(body);
                let answer = responses
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .pop_front()
                    .unwrap_or_else(|| json!({}));
                let answer = answer.to_string();
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    answer.len()
                );
                if stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(answer.as_bytes())).is_err() {
                    return;
                }
            }
        });
        Ok((innertube::Client::with_origin(crate::test_reqwest_client(), format!("http://{address}")), requests))
    }

    fn ytm(client: innertube::Client) -> Ytm {
        Ytm {
            client,
            decipherer: decipher::Decipherer::new(crate::test_reqwest_client()),
            session: std::sync::Arc::new(parking_lot::RwLock::new(None)),
            session_updates: std::sync::Arc::new(crate::SessionUpdateNotifier::default()),
            web_login: std::sync::Arc::new(std::sync::Mutex::new(None)),
            ticket: std::sync::atomic::AtomicU64::new(0),
            search: tokio::sync::Mutex::new(None),
            collection_search: tokio::sync::Mutex::new(None),
            ownership: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    fn row(id: &str, title: &str) -> Value {
        json!({
            "musicResponsiveListItemRenderer": {
                "trackingParams": "tracking",
                "playlistItemData": { "videoId": id },
                "overlay": {
                    "musicItemThumbnailOverlayRenderer": {
                        "content": {
                            "musicPlayButtonRenderer": {
                                "playNavigationEndpoint": { "watchEndpoint": { "videoId": id } }
                            }
                        }
                    }
                },
                "flexColumns": [
                    {
                        "musicResponsiveListItemFlexColumnRenderer": {
                            "text": { "runs": [{ "text": title }] }
                        }
                    },
                    {
                        "musicResponsiveListItemFlexColumnRenderer": {
                            "text": { "runs": [
                                {
                                    "text": "Artist",
                                    "navigationEndpoint": {
                                        "browseEndpoint": {
                                            "browseId": "UC0123456789012345678901",
                                            "browseEndpointContextSupportedConfigs": {
                                                "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" }
                                            }
                                        }
                                    }
                                },
                                { "text": " • " },
                                { "text": "3:21" }
                            ] }
                        }
                    }
                ]
            }
        })
    }

    fn track(id: &str, title: &str) -> Track {
        rows(&row(id, title), None).remove(0)
    }

    fn continuation_list(token: Option<&str>) -> Vec<Value> {
        token
            .into_iter()
            .map(|token| json!({ "nextContinuationData": { "continuation": token, "clickTrackingParams": "click" } }))
            .collect()
    }

    /// The first answer's real nesting: tabbed search results, one songs shelf, shelf continuations.
    fn first_search_page(contents: Vec<Value>, token: &str) -> Value {
        first_search_page_maybe(contents, Some(token))
    }

    fn first_search_page_maybe(contents: Vec<Value>, token: Option<&str>) -> Value {
        let continuations = continuation_list(token);
        json!({
            "responseContext": {},
            "contents": {
                "tabbedSearchResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "selected": true,
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicShelfRenderer": {
                                            "title": { "runs": [{ "text": "Songs" }] },
                                            "contents": contents,
                                            "continuations": continuations,
                                            "trackingParams": "tracking"
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            },
            "trackingParams": "tracking"
        })
    }

    /// The continuation answer's real nesting: no `musicShelfRenderer`, only `musicShelfContinuation`.
    fn continuation_search_page(contents: Vec<Value>, token: &str) -> Value {
        continuation_search_page_maybe(contents, Some(token))
    }

    fn continuation_search_page_maybe(contents: Vec<Value>, token: Option<&str>) -> Value {
        let continuations = continuation_list(token);
        json!({
            "responseContext": {},
            "continuationContents": {
                "musicShelfContinuation": {
                    "contents": contents,
                    "continuations": continuations,
                    "trackingParams": "tracking",
                    "shelfDivider": { "musicShelfDividerRenderer": { "hidden": false } }
                }
            },
            "trackingParams": "tracking"
        })
    }

    fn album_page(contents: Vec<Value>, token: Option<&str>) -> Value {
        json!({
            "responseContext": {},
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [
                                        {
                                            "musicResponsiveHeaderRenderer": {
                                                "title": { "runs": [{ "text": "Long Album" }] },
                                                "subtitle": { "runs": [{ "text": "Album • 2024" }] },
                                                "thumbnail": {
                                                    "musicThumbnailRenderer": {
                                                        "thumbnail": { "thumbnails": [{ "url": "https://img.example/album.jpg", "width": 120, "height": 120 }] }
                                                    }
                                                }
                                            }
                                        },
                                        {
                                            "musicShelfRenderer": {
                                                "contents": contents,
                                                "continuations": continuation_list(token),
                                                "trackingParams": "tracking"
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    }]
                }
            }
        })
    }

    fn playlist_page(contents: Vec<Value>, token: Option<&str>) -> Value {
        json!({
            "responseContext": {},
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicPlaylistShelfRenderer": {
                                            "contents": contents,
                                            "continuations": continuation_list(token),
                                            "trackingParams": "tracking"
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        })
    }

    fn playlist_continuation_page(contents: Vec<Value>, token: Option<&str>) -> Value {
        json!({
            "responseContext": {},
            "continuationContents": {
                "musicPlaylistShelfContinuation": {
                    "contents": contents,
                    "continuations": continuation_list(token),
                    "trackingParams": "tracking"
                }
            }
        })
    }

    /// The action-shaped continuation InnerTube also uses for browse shelves.
    fn appended_rows_page(mut contents: Vec<Value>, token: Option<&str>) -> Value {
        if let Some(token) = token {
            contents.push(json!({
                "continuationItemRenderer": {
                    "continuationEndpoint": { "continuationCommand": { "token": token } }
                }
            }));
        }
        json!({
            "responseContext": {},
            "onResponseReceivedActions": [{
                "appendContinuationItemsAction": {
                    "targetId": "browse-feed",
                    "continuationItems": contents
                }
            }]
        })
    }

    fn artist_songs_page(contents: Vec<Value>, bottom_playlist: &str) -> Value {
        json!({
            "responseContext": {},
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicShelfRenderer": {
                                            "title": { "runs": [{ "text": "Songs" }] },
                                            "contents": contents,
                                            "bottomText": { "runs": [{ "text": "Show all" }] },
                                            "bottomEndpoint": {
                                                "browseEndpoint": {
                                                    "browseId": bottom_playlist,
                                                    "params": "ggMCCAI%3D",
                                                    "browseEndpointContextSupportedConfigs": {
                                                        "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_PLAYLIST" }
                                                    }
                                                }
                                            },
                                            "trackingParams": "tracking"
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        })
    }

    #[test]
    fn search_batch_reads_the_first_page_shelf() {
        let answer = first_search_page(vec![row("video000001", "First")], "cursor-a");
        let (batch, next) = search_batch(&answer);
        assert_eq!(next.as_deref(), Some("cursor-a"));
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].title, "First");
        assert_eq!(batch[0].online.as_ref().map(|online| online.id.as_str()), Some("video000001"));
        assert_eq!(batch[0].duration, 201.0);
    }

    #[test]
    fn search_batch_reads_music_shelf_continuations() {
        let answer = continuation_search_page(vec![row("video000002", "Continued")], "cursor-b");
        assert!(answer.get("continuationContents").is_some());
        assert!(find_first(&answer, "musicShelfRenderer").is_none());
        let (batch, next) = search_batch(&answer);
        assert_eq!(next.as_deref(), Some("cursor-b"));
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].title, "Continued");
        assert_eq!(batch[0].online.as_ref().map(|online| online.id.as_str()), Some("video000002"));
    }

    #[test]
    fn search_page_size_is_clamped_once_for_walking_and_slicing() {
        assert_eq!(search_page_size(0), 1);
        assert_eq!(search_page_size(1), 1);
        assert_eq!(search_page_size(100), 100);
        assert_eq!(search_page_size(150), 100);
    }

    #[test]
    fn a_saved_cursor_dispatches_a_continuation_even_after_an_empty_batch() {
        assert_eq!(search_body("beatles", Some("cursor-a")), json!({ "continuation": "cursor-a" }));
        assert_eq!(search_body("beatles", None), json!({ "query": "beatles", "params": innertube::SONG_FILTER }));
    }

    #[test]
    fn walk_dedups_boundary_rows_and_finishes_on_a_repeated_cursor() {
        let mut walk = SearchWalk::new("beatles".to_owned());
        walk.absorb(vec![track("video000001", "One")], Some("cursor-a".to_owned()));
        assert!(!walk.done);
        walk.absorb(
            vec![track("video000001", "One repeated"), track("video000002", "Two")],
            Some("cursor-a".to_owned()),
        );
        let ids: Vec<&str> =
            walk.items.iter().filter_map(|track| track.online.as_ref().map(|online| online.id.as_str())).collect();
        assert_eq!(ids, ["video000001", "video000002"]);
        assert_eq!(walk.items[0].title, "One");
        assert!(walk.done);
    }

    #[tokio::test]
    async fn search_walk_continues_after_empty_batches_and_dedups_boundary_rows() -> TestResult {
        let (client, requests) = mock_client(vec![
            first_search_page(vec![row("video000001", "One"), row("video000002", "Two")], "cursor-a"),
            continuation_search_page(Vec::new(), "cursor-b"),
            continuation_search_page_maybe(vec![row("video000002", "Two repeated"), row("video000003", "Three")], None),
        ])?;
        let page = Provider::search_songs(&ytm(client), "beatles", 3, 0).await?;
        let ids: Vec<&str> =
            page.items.iter().filter_map(|track| track.online.as_ref().map(|online| online.id.as_str())).collect();
        assert_eq!(ids, ["video000001", "video000002", "video000003"]);
        let requests = requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0].get("query").and_then(Value::as_str), Some("beatles"));
        assert_eq!(requests[1].get("continuation").and_then(Value::as_str), Some("cursor-a"));
        assert_eq!(requests[2].get("continuation").and_then(Value::as_str), Some("cursor-b"));
        Ok(())
    }

    #[tokio::test]
    async fn overlapping_first_page_searches_do_not_erase_each_other() -> TestResult {
        let (client, _requests) = mock_client(vec![
            first_search_page_maybe(vec![row("video000001", "One")], None),
            first_search_page_maybe(vec![row("video000002", "Two")], None),
        ])?;
        let ytm = ytm(client);
        let (alpha, beta) =
            tokio::join!(Provider::search_songs(&ytm, "alpha", 1, 0), Provider::search_songs(&ytm, "beta", 1, 0),);
        assert_eq!(alpha?.items.len(), 1);
        assert_eq!(beta?.items.len(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn album_rows_follow_music_shelf_continuations_with_the_album_fallback_metadata() -> TestResult {
        let (client, requests) = mock_client(vec![
            album_page(vec![row("video000001", "One")], Some("album-cursor")),
            appended_rows_page(
                vec![row("video000001", "One repeated at the page boundary"), row("video000002", "Two")],
                None,
            ),
        ])?;
        let detail = ytm(client).album_tracks("MPREalbum").await?;
        assert_eq!(
            detail.tracks.len(),
            2,
            "the boundary row repeated by the continuation must not duplicate the album track"
        );
        assert!(detail.tracks.iter().all(|track| track.album.as_deref() == Some("Long Album")));
        assert!(detail.tracks.iter().all(|track| track.cover_url.as_deref() == Some("https://img.example/album.jpg")));
        assert!(
            detail
                .tracks
                .iter()
                .all(|track| track.online_info.as_ref().is_some_and(|info| info.album_id == "MPREalbum"))
        );
        let requests = requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].get("browseId").and_then(Value::as_str), Some("MPREalbum"));
        assert_eq!(requests[1].get("continuation").and_then(Value::as_str), Some("album-cursor"));
        Ok(())
    }

    #[tokio::test]
    async fn playlist_rejects_a_repeated_cursor_and_does_not_double_prefix_vl_ids() -> TestResult {
        let (client, requests) = mock_client(vec![
            playlist_page(Vec::new(), Some("repeating-cursor")),
            playlist_continuation_page(Vec::new(), Some("repeating-cursor")),
        ])?;
        let result = playlist_tracks(&client, "VLOLlist").await;
        assert!(matches!(result, Err(OmniError::Response(_))), "a repeated playlist cursor must be an error");
        let Err(OmniError::Response(message)) = result else { return Ok(()) };
        assert!(message.contains("cursor repeated"), "{message}");
        let requests = requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].get("browseId").and_then(Value::as_str), Some("VLOLlist"));
        assert_eq!(requests[1].get("continuation").and_then(Value::as_str), Some("repeating-cursor"));
        Ok(())
    }

    #[tokio::test]
    async fn artist_songs_follow_the_bottom_endpoint_playlist_and_merge_without_duplicates() -> TestResult {
        let hot = vec![
            row("video000001", "One"),
            row("video000002", "Two"),
            row("video000003", "Three"),
            row("video000004", "Four"),
            row("video000005", "Five"),
        ];
        let full = vec![
            row("video000004", "Four repeated"),
            row("video000005", "Five repeated"),
            row("video000006", "Six"),
            row("video000007", "Seven"),
        ];
        let playlist = "VLOLAK5uy_test_playlist";
        let artist = "UC0123456789012345678901";
        let (client, requests) = mock_client(vec![artist_songs_page(hot, playlist), playlist_page(full, None)])?;
        let page = catalog::songs(&client, artist, 20, 0).await?;
        let ids: Vec<&str> =
            page.items.iter().filter_map(|track| track.online.as_ref().map(|online| online.id.as_str())).collect();
        assert_eq!(
            ids,
            ["video000001", "video000002", "video000003", "video000004", "video000005", "video000006", "video000007"]
        );
        assert_eq!(page.total, Some(7));
        let requests = requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].get("browseId").and_then(Value::as_str), Some(artist));
        assert_eq!(requests[1].get("browseId").and_then(Value::as_str), Some(playlist));
        Ok(())
    }

    #[test]
    fn playlist_browse_id_does_not_double_prefix() {
        assert_eq!(playlist_browse_id("PLlist"), "VLPLlist");
        assert_eq!(playlist_browse_id("VLOLlist"), "VLOLlist");
    }

    #[test]
    fn playability_maps_music_premium_refusals_to_subscription_required() {
        let player = json!({
            "playabilityStatus": {
                "status": "ERROR",
                "reason": "This video is only available to Music Premium members"
            }
        });
        assert!(matches!(playability_error(&player), Some(OmniError::SubscriptionRequired)));
    }

    #[test]
    fn playability_reads_premium_text_from_the_error_screen_subreason() {
        let player = json!({
            "playabilityStatus": {
                "status": "ERROR",
                "reason": "This video is not available",
                "errorScreen": {
                    "playerErrorMessageRenderer": {
                        "subreason": { "runs": [{ "text": "Only available to YouTube Premium members." }] }
                    }
                }
            }
        });
        assert!(matches!(playability_error(&player), Some(OmniError::SubscriptionRequired)));
    }

    #[test]
    fn playability_keeps_login_age_and_region_blocks_unavailable() {
        for (status, reason) in [
            ("LOGIN_REQUIRED", "Sign in to confirm your age"),
            ("AGE_CHECK", "This video may be inappropriate for some users"),
            ("ERROR", "This video is not available in your country"),
            ("UNPLAYABLE", "This video is unavailable"),
        ] {
            let player = json!({ "playabilityStatus": { "status": status, "reason": reason } });
            assert!(matches!(playability_error(&player), Some(OmniError::Unavailable)), "{status}: {reason}");
        }
        let login_with_premium_copy = json!({
            "playabilityStatus": { "status": "LOGIN_REQUIRED", "reason": "Sign in to confirm YouTube Premium access" }
        });
        assert!(matches!(playability_error(&login_with_premium_copy), Some(OmniError::Unavailable)));
        let playable = json!({ "playabilityStatus": { "status": "OK", "playableInEmbed": true } });
        assert!(playability_error(&playable).is_none());
        assert!(matches!(playability_error(&json!({})), Some(OmniError::Unavailable)));
    }

    fn watch_page(video_id: &str, artist_names: &[&str]) -> Value {
        let mut runs: Vec<Value> = Vec::new();
        for (index, name) in artist_names.iter().enumerate() {
            if index > 0 {
                runs.push(json!({ "text": ", " }));
            }
            runs.push(json!({
                "text": name,
                "navigationEndpoint": { "browseEndpoint": { "browseId": format!("UC{video_id}{index}") } }
            }));
        }
        json!({
            "contents": {
                "singleColumnMusicWatchNextResultsRenderer": {
                    "tabbedRenderer": {
                        "watchNextTabbedResultsRenderer": {
                            "tabs": [{
                                "tabRenderer": {
                                    "content": {
                                        "musicQueueRenderer": {
                                            "content": {
                                                "playlistPanelRenderer": {
                                                    "contents": [{
                                                        "playlistPanelVideoRenderer": {
                                                            "videoId": video_id,
                                                            "title": { "runs": [{ "text": "Song" }] },
                                                            "shortBylineText": { "runs": runs }
                                                        }
                                                    }]
                                                }
                                            }
                                        }
                                    }
                                }
                            }]
                        }
                    }
                }
            }
        })
    }

    fn alternate_track(video_id: &str, artist: &str) -> Track {
        let mut track = Track::default();
        track.title = "Song".to_owned();
        track.artist = Some(artist.to_owned());
        track.online = Some(OnlineId { provider: "ytm".to_owned(), id: video_id.to_owned() });
        track.online_info = Some(OnlineTrackInfo {
            artists: vec![folia_core::ArtistRef { id: String::new(), name: artist.to_owned() }],
            ..Default::default()
        });
        track
    }

    #[tokio::test]
    async fn alternate_artist_reads_the_chinese_page_for_a_latin_name() -> TestResult {
        let (client, requests) = mock_client(vec![watch_page("video000001", &["绿洲合唱团"])])?;
        let track = alternate_track("video000001", "Oasis");
        let answer = Provider::alternate_artist_name(&ytm(client), &track).await?;
        assert_eq!(answer.as_deref(), Some("绿洲合唱团"));
        let requests = requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(requests.len(), 1);
        let hl = requests[0].pointer("/context/client/hl").and_then(Value::as_str);
        assert_eq!(hl, Some("zh-CN"), "a Latin-lettered artist is looked up on the Chinese page");
        Ok(())
    }

    #[tokio::test]
    async fn alternate_artist_reads_the_english_page_for_a_non_latin_name() -> TestResult {
        let (client, requests) = mock_client(vec![watch_page("video000001", &["Eason Chan"])])?;
        let track = alternate_track("video000001", "陳奕迅");
        let answer = Provider::alternate_artist_name(&ytm(client), &track).await?;
        assert_eq!(answer.as_deref(), Some("Eason Chan"));
        let requests = requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let hl = requests[0].pointer("/context/client/hl").and_then(Value::as_str);
        assert_eq!(hl, Some("en"), "a non-Latin artist is looked up on the English page");
        Ok(())
    }

    #[tokio::test]
    async fn same_letters_in_the_same_order_are_not_another_name() -> TestResult {
        let (client, _requests) = mock_client(vec![watch_page("video000001", &["A", "B"])])?;
        // A playlist row names two artists in one string ("A & B") where the page lists them apart.
        let track = alternate_track("video000001", "A & B");
        let answer = Provider::alternate_artist_name(&ytm(client), &track).await?;
        assert_eq!(answer, None);
        Ok(())
    }

    #[tokio::test]
    async fn accented_latin_names_stay_on_the_chinese_lookup() -> TestResult {
        let (client, requests) = mock_client(vec![watch_page("video000001", &["Beyoncé"])])?;
        let track = alternate_track("video000001", "Beyoncé");
        let _ = Provider::alternate_artist_name(&ytm(client), &track).await?;
        let requests = requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let hl = requests[0].pointer("/context/client/hl").and_then(Value::as_str);
        assert_eq!(hl, Some("zh-CN"), "é is a Latin-script letter, not a non-Latin one");
        Ok(())
    }

}
