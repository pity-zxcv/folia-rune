// What is asked of Spotify as the account: pathfinder's persisted queries and spclient (`spotifyApiBridge.cjs`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{OmniError, SessionUpdateHook, SessionUpdateNotifier};

const QUERY_URL: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
pub const SPCLIENT_URL: &str = "https://spclient.wg.spotify.com";
const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const WEB_SEARCH_URL: &str = "https://api.spotify.com/v1/search";
/// A token is renewed this long before Spotify would refuse it (`RENEW_AHEAD_MS`).
const RENEW_AHEAD_MS: u64 = 60 * 1000;

/// `QUERIES` and `CHANGES`: each persisted query with the hash Spotify knows it by (read 2026-10-08).
pub const QUERIES: [(&str, &str); 19] = [
    ("home", "3357ffed7961629ba92b4e0a41514e4d5004a14355c964c23ce442205c9e44a1"),
    ("homeSection", "d62af2714f2623c923cc9eeca4b9545b4363abaa9188a9e94e2b63b823419a2c"),
    ("browsePage", "f5c4e6d668f5716464a231c1cc8b22c1cbf6ad68b09929fd7de813a30581298b"),
    ("queryWhatsNewFeed", "3b53dede3c6054e8b7c962dd280eb6761c5d1c82b06b039f4110d76a62b4966b"),
    ("profileAttributes", "53bcb064f6cd18c23f752bc324a791194d20df612d8e1239c735144ab0399ced"),
    ("libraryV3", "390c78e5b951029bad359785e69b07b536a509c581cbcd0aded5e5067f187455"),
    ("fetchLibraryTracks", "087278b20b743578a6262c2b0b4bcd20d879c503cc359a2285baf083ef944240"),
    ("fetchPlaylist", "cd2275433b29f7316176e7b5b5e098ae7744724e1a52d63549c76636b3257749"),
    ("getAlbum", "b9bfabef66ed756e5e13f68a942deb60bd4125ec1f1be8cc42769dc0259b4b10"),
    ("queryArtistOverview", "7f86ff63e38c24973a2842b672abe44c910c1973978dc8a4a0cb648edef34527"),
    ("queryArtistDiscographyAll", "5e07d323febb57b4a56a42abbf781490e58764aa45feb6e3dc0591564fc56599"),
    ("searchTracks", "bc1ca2fcd0ba1013a0fc88e6cc4f190af501851e3dafd3e1ef85840297694428"),
    ("getTrack", "612585ae06ba435ad26369870deaae23b5c8800a256cd8a57e08eddc25a37294"),
    ("areEntitiesInLibrary", "134337999233cc6fdd6b1e6dbf94841409f04a946c5c7b744b09ba0dfe5a85ed"),
    ("addToLibrary", "896ebcb47815681340860d121cb5d494e157e2a78d3950385cd54e0393c67148"),
    ("removeFromLibrary", "896ebcb47815681340860d121cb5d494e157e2a78d3950385cd54e0393c67148"),
    ("addItemsToRootlist", "bd9c5cae1ee80ebca05d7ed12fd394216f49a20ce72d9dc762868df0f14522ea"),
    ("removeItemsFromRootlist", "3422f1866532820a1d8d0560f88542dbdbd35d0377ee5ecd49593590f5f1e86b"),
    ("addToPlaylist", "47b2a1234b17748d332dd0431534f22450e9ecbb3d5ddcdacbd83368636a0990"),
];

/// The tokens of the sign-in. Never logged.
#[derive(Clone, Serialize, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    /// Milliseconds since the epoch.
    pub expires_at: u64,
}

/// The account as `readAccount` reads it; `id` is `publicAccountId`, not Spotify's user name.
#[derive(Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub nickname: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub premium: Option<bool>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    pub tokens: Tokens,
    pub user: User,
}

pub struct Client {
    pub http: reqwest::Client,
    session: Mutex<Option<Session>>,
    renewing: tokio::sync::Mutex<()>,
    generation: AtomicU64,
    session_updates: SessionUpdateNotifier,
    query_url: String,
    spclient_url: String,
    token_url: String,
    web_search_url: String,
    rate_limited_until: Mutex<Option<Instant>>,
}

impl Client {
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            session: Mutex::new(None),
            renewing: tokio::sync::Mutex::new(()),
            generation: AtomicU64::new(0),
            session_updates: SessionUpdateNotifier::default(),
            query_url: QUERY_URL.to_owned(),
            spclient_url: SPCLIENT_URL.to_owned(),
            token_url: TOKEN_URL.to_owned(),
            web_search_url: WEB_SEARCH_URL.to_owned(),
            rate_limited_until: Mutex::new(None),
        }
    }

    #[cfg(test)]
    pub fn with_urls(http: reqwest::Client, query_url: String, spclient_url: String, token_url: String) -> Self {
        let web_search_url = reqwest::Url::parse(&query_url)
            .map(|mut url| {
                url.set_path("/v1/search");
                url.set_query(None);
                url.to_string()
            })
            .unwrap_or_else(|_| WEB_SEARCH_URL.to_owned());
        Self { query_url, spclient_url, token_url, web_search_url, ..Self::new(http) }
    }

    pub fn web_search_url(&self) -> &str {
        &self.web_search_url
    }

    /// A client-wide Spotify 429 fence. Spotify's Retry-After is a number of seconds; while it
    /// stands, new calls fail immediately instead of multiplying requests against the limiter.
    fn rate_limit_remaining(&self) -> Option<std::time::Duration> {
        self.rate_limited_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .and_then(|until| until.checked_duration_since(Instant::now()))
    }

    fn note_rate_limit(&self, response: &reqwest::Response) {
        let seconds = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(1)
            .min(3600);
        *self.rate_limited_until.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(Instant::now() + std::time::Duration::from_secs(seconds));
    }

    pub fn spclient_url(&self) -> &str {
        &self.spclient_url
    }

    pub fn set_session_update_hook(&self, hook: SessionUpdateHook) {
        self.session_updates.set(hook);
    }

    fn notify_session_update(&self) {
        self.session_updates.notify();
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub fn bump_generation(&self) {
        let _guard = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    pub fn session(&self) -> Option<Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(super) fn session_with_generation(&self) -> Option<(Session, u64)> {
        let kept = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        let generation = self.generation();
        kept.clone().map(|session| (session, generation))
    }

    pub fn set_session(&self, session: Option<Session>) {
        {
            let mut kept = self.session.lock().unwrap_or_else(PoisonError::into_inner);
            *kept = session;
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        self.notify_session_update();
    }

    pub(super) fn set_session_if_generation(&self, generation: u64, session: Session) -> bool {
        let mut kept = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if self.generation() != generation {
            return false;
        }
        *kept = Some(session);
        self.generation.fetch_add(1, Ordering::SeqCst);
        drop(kept);
        self.notify_session_update();
        true
    }

    pub(super) fn update_user_if_generation(&self, generation: u64, account_id: &str, user: User) -> bool {
        let mut kept = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if self.generation() != generation {
            return false;
        }
        let Some(session) = kept.as_mut().filter(|session| session.user.id == account_id) else { return false };
        session.user = user;
        drop(kept);
        self.notify_session_update();
        true
    }

    pub(super) fn update_premium_if_generation(&self, generation: u64, account_id: &str, premium: bool) -> bool {
        let mut kept = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if self.generation() != generation {
            return false;
        }
        let Some(session) = kept.as_mut().filter(|session| session.user.id == account_id) else { return false };
        session.user.premium = Some(premium);
        drop(kept);
        self.notify_session_update();
        true
    }

    fn write_tokens_if_current(&self, generation: u64, expected_access: &str, tokens: Tokens) -> bool {
        let mut kept = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if self.generation() != generation {
            return false;
        }
        let Some(session) = kept.as_mut().filter(|session| session.tokens.access_token == expected_access) else {
            return false;
        };
        session.tokens = tokens;
        drop(kept);
        self.notify_session_update();
        true
    }

    fn clear_session_if_current(&self, generation: u64, expected_access: &str) -> bool {
        let mut kept = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if self.generation() != generation {
            return false;
        }
        if kept.as_ref().is_none_or(|session| session.tokens.access_token != expected_access) {
            return false;
        }
        *kept = None;
        self.generation.fetch_add(1, Ordering::SeqCst);
        drop(kept);
        self.notify_session_update();
        true
    }

    /// `accessToken`: the stored one, renewed once for all who find it old.
    pub(super) async fn access_token_in_generation(&self, fresh: bool, generation: u64) -> Result<String, OmniError> {
        let session = self.session().ok_or(OmniError::SignedOut)?;
        if self.generation() != generation {
            return Err(OmniError::SignedOut);
        }
        if !fresh && session.tokens.expires_at > now_millis() + RENEW_AHEAD_MS {
            return Ok(session.tokens.access_token);
        }
        let _turn = self.renewing.lock().await;
        let current = self.session().ok_or(OmniError::SignedOut)?;
        if self.generation() != generation {
            return Err(OmniError::SignedOut);
        }
        if current.tokens.access_token != session.tokens.access_token {
            return Ok(current.tokens.access_token);
        }
        let expected_access = current.tokens.access_token.clone();
        let refresh = current.tokens.refresh_token.clone();
        match super::signin::tokens_at(
            &self.http,
            &self.token_url,
            &[("grant_type", "refresh_token"), ("refresh_token", &refresh)],
            Some(&refresh),
        )
        .await
        {
            Ok(tokens) => {
                let token = tokens.access_token.clone();
                if self.write_tokens_if_current(generation, &expected_access, tokens) {
                    tracing::info!("spotify token renewed");
                    Ok(token)
                } else {
                    tracing::info!("spotify token renewal discarded after the account changed");
                    Err(OmniError::SignedOut)
                }
            }
            Err(OmniError::SignedOut) => {
                if self.clear_session_if_current(generation, &expected_access) {
                    tracing::warn!("spotify no longer accepts the kept sign-in");
                }
                Err(OmniError::SignedOut)
            }
            Err(err) => Err(err),
        }
    }

    /// `call`: one request as the account; a 401 is asked once more with a renewed token; 404 reads as `None`.
    pub async fn call(
        &self,
        url: &str,
        body: Option<Value>,
        token: Option<&str>,
        extra: &[(&str, &str)],
    ) -> Result<Option<Value>, OmniError> {
        let generation = self.generation();
        let send = |bearer: String| {
            let mut request = match &body {
                Some(body) => {
                    self.http.post(url).header(reqwest::header::CONTENT_TYPE, "application/json").body(body.to_string())
                }
                None => self.http.get(url),
            };
            request = request
                .header(reqwest::header::ACCEPT, "application/json")
                .header(reqwest::header::ACCEPT_LANGUAGE, "en-US")
                .bearer_auth(bearer);
            for (name, value) in extra {
                request = request.header(*name, *value);
            }
            request.send()
        };
        if let Some(remaining) = self.rate_limit_remaining() {
            return Err(OmniError::Response(format!(
                "Spotify is rate limited for {} more seconds",
                remaining.as_secs() + 1
            )));
        }
        let bearer = match token {
            Some(token) => token.to_owned(),
            None => self.access_token_in_generation(false, generation).await?,
        };
        let mut response = send(bearer).await?;
        if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            self.note_rate_limit(&response);
        }
        if response.status() == reqwest::StatusCode::UNAUTHORIZED && token.is_none() {
            let renewed = self.access_token_in_generation(true, generation).await?;
            response = send(renewed).await?;
        }
        if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            self.note_rate_limit(&response);
        }
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(OmniError::SignedOut);
        }
        Ok(Some(response.error_for_status()?.json().await?))
    }

    /// `query`: a persisted query by name; an answer without data fails, one answered in part is logged.
    pub async fn query(&self, name: &str, variables: Value, token: Option<&str>) -> Result<Value, OmniError> {
        let hash = QUERIES
            .iter()
            .find(|(query, _)| *query == name)
            .map(|(_, hash)| *hash)
            .ok_or_else(|| OmniError::Response(format!("unknown Spotify query {name}")))?;
        let body = json!({ "variables": variables, "operationName": name, "extensions": { "persistedQuery": { "version": 1, "sha256Hash": hash } } });
        let answer = self.call(&self.query_url, Some(body), token, &[]).await?.unwrap_or(Value::Null);
        let said: Vec<&str> = answer
            .get("errors")
            .and_then(Value::as_array)
            .map(|errors| errors.iter().filter_map(|e| e.get("message").and_then(Value::as_str)).collect())
            .unwrap_or_default();
        match answer.get("data").filter(|data| !data.is_null()) {
            Some(data) => {
                if !said.is_empty() {
                    tracing::warn!(query = name, said = %said.join(" | "), "spotify answered in part");
                }
                Ok(data.clone())
            }
            None => {
                tracing::warn!(query = name, said = %said.join(" | "), "spotify query failed");
                Err(OmniError::Response(format!("Spotify did not answer the query {name}")))
            }
        }
    }

    /// `change`: a persisted mutation; every result must be there.
    pub async fn change(&self, name: &str, variables: Value) -> Result<(), OmniError> {
        let data = self.query(name, variables, None).await?;
        let results: Vec<&Value> = data.as_object().map(|map| map.values().collect()).unwrap_or_default();
        if results.is_empty() || results.iter().any(|result| result.is_null()) {
            return Err(OmniError::Response(format!("Spotify refused the change {name}")));
        }
        Ok(())
    }
}

pub fn now_millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

#[cfg(test)]
pub(crate) mod test_support {
    use serde_json::Value;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex, PoisonError};

    pub struct MockHttp {
        pub url: String,
        requests: Arc<Mutex<Vec<(String, Value)>>>,
        release: Arc<(Mutex<bool>, Condvar)>,
    }

    impl MockHttp {
        pub fn request_count(&self) -> usize {
            self.requests.lock().unwrap_or_else(PoisonError::into_inner).len()
        }

        pub fn requests(&self) -> Vec<(String, Value)> {
            self.requests.lock().unwrap_or_else(PoisonError::into_inner).clone()
        }

        pub fn release(&self) {
            let (open, wake) = &*self.release;
            *open.lock().unwrap_or_else(PoisonError::into_inner) = true;
            wake.notify_all();
        }
    }

    /// A local JSON server whose first answer can wait for `release`, letting a test change
    /// provider state while one request is in flight. Every connection is answered exactly once.
    pub fn json_server<F>(hold_first: bool, respond: F) -> Result<MockHttp, std::io::Error>
    where
        F: Fn(&Value, usize) -> (u16, Value) + Send + Sync + 'static,
    {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://{}/", listener.local_addr()?);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let count = Arc::new(AtomicUsize::new(0));
        let respond = Arc::new(respond);
        let (server_requests, server_release, server_count) = (requests.clone(), release.clone(), count.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (requests, release, count, respond) =
                    (server_requests.clone(), server_release.clone(), server_count.clone(), respond.clone());
                std::thread::spawn(move || answer(stream, requests, release, count, respond, hold_first));
            }
        });
        Ok(MockHttp { url, requests, release })
    }

    fn answer<F>(
        mut stream: std::net::TcpStream,
        requests: Arc<Mutex<Vec<(String, Value)>>>,
        release: Arc<(Mutex<bool>, Condvar)>,
        count: Arc<AtomicUsize>,
        respond: Arc<F>,
        hold_first: bool,
    ) where
        F: Fn(&Value, usize) -> (u16, Value) + Send + Sync + 'static,
    {
        let Some((target, body)) = read_request(&mut stream) else { return };
        let body = serde_json::from_str(&body).unwrap_or(Value::Null);
        requests.lock().unwrap_or_else(PoisonError::into_inner).push((target, body.clone()));
        let number = count.fetch_add(1, Ordering::SeqCst) + 1;
        if hold_first && number == 1 {
            let (open, wake) = &*release;
            let mut open = open.lock().unwrap_or_else(PoisonError::into_inner);
            while !*open {
                open = wake.wait(open).unwrap_or_else(PoisonError::into_inner);
            }
        }
        let (status, answer) = respond(&body, number);
        let answer = answer.to_string();
        let reason = if status == 200 { "OK" } else { "Error" };
        let head = format!(
            "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            answer.len()
        );
        let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(answer.as_bytes()));
    }

    fn read_request(stream: &mut std::net::TcpStream) -> Option<(String, String)> {
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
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
                Ok(0) | Err(_) => return None,
                Ok(read) => received.extend_from_slice(&chunk[..read]),
            }
        };
        let head_text = String::from_utf8_lossy(&received[..head_len.saturating_sub(4)]).into_owned();
        let target = head_text.lines().next()?.split(' ').nth(1)?.to_owned();
        let body = String::from_utf8_lossy(&received[head_len..head_len + body_len]).into_owned();
        Some((target, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_support::json_server;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn user(id: &str) -> User {
        User { id: id.to_owned(), nickname: id.to_owned(), avatar_url: None, premium: Some(true) }
    }

    fn session(access: &str, id: &str, expires_at: u64) -> Session {
        Session {
            tokens: Tokens { access_token: access.to_owned(), refresh_token: format!("refresh-{access}"), expires_at },
            user: user(id),
        }
    }

    fn client(token_url: String) -> Client {
        Client::with_urls(
            crate::test_reqwest_client(),
            "http://127.0.0.1:9/".to_owned(),
            "http://127.0.0.1:9/".to_owned(),
            token_url,
        )
    }

    async fn wait_for_count(server: &test_support::MockHttp, count: usize) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            if server.request_count() >= count {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("the local server did not receive request {count}");
    }

    #[test]
    fn a_stale_generation_cannot_install_a_session() {
        let client = client("http://127.0.0.1:9/".to_owned());
        let generation = client.generation();
        client.bump_generation();
        assert!(!client.set_session_if_generation(generation, session("access-a", "user-a", now_millis() + 3_600_000)));
        assert!(client.session().is_none());
        let current = client.generation();
        assert!(client.set_session_if_generation(current, session("access-a", "user-a", now_millis() + 3_600_000)));
        assert_eq!(client.session().map(|session| session.user.id), Some("user-a".to_owned()));
    }

    #[test]
    fn writing_rotated_tokens_notifies_the_session_persistence_hook() {
        let client = client("http://127.0.0.1:9/".to_owned());
        client.set_session(Some(session("access-a", "user-a", now_millis() + 3_600_000)));
        let generation = client.generation();
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = calls.clone();
        client.set_session_update_hook(std::sync::Arc::new(move || {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        let rotated = Tokens {
            access_token: "access-a2".to_owned(),
            refresh_token: "refresh-a2".to_owned(),
            expires_at: now_millis() + 3_600_000,
        };
        assert!(client.write_tokens_if_current(generation, "access-a", rotated.clone()));
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(!client.write_tokens_if_current(generation, "access-a", rotated));
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "a rejected stale write must not dirty the session"
        );
    }

    #[tokio::test]
    async fn a_successful_renewal_is_discarded_after_the_account_changes() -> TestResult {
        let token_server = json_server(true, |_, _| (200, json!({ "access_token": "renewed-a", "expires_in": 3600 })))?;
        let client = std::sync::Arc::new(client(token_server.url.clone()));
        client.set_session(Some(session("old-a", "user-a", 0)));
        let generation = client.generation();
        let renewing = {
            let client = client.clone();
            tokio::spawn(async move { client.access_token_in_generation(false, generation).await })
        };
        wait_for_count(&token_server, 1).await;
        client.set_session(Some(session("access-b", "user-b", now_millis() + 3_600_000)));
        token_server.release();
        let result = renewing.await?;
        assert!(matches!(result, Err(OmniError::SignedOut)));
        let kept = client.session().ok_or("account B session missing")?;
        assert_eq!(kept.tokens.access_token, "access-b");
        assert_eq!(kept.user.id, "user-b");
        Ok(())
    }

    #[tokio::test]
    async fn a_failed_renewal_never_clears_another_accounts_session() -> TestResult {
        let token_server = json_server(true, |_, _| (200, json!({ "error": "invalid_grant" })))?;
        let client = std::sync::Arc::new(client(token_server.url.clone()));
        client.set_session(Some(session("old-a", "user-a", 0)));
        let generation = client.generation();
        let renewing = {
            let client = client.clone();
            tokio::spawn(async move { client.access_token_in_generation(false, generation).await })
        };
        wait_for_count(&token_server, 1).await;
        client.set_session(Some(session("access-b", "user-b", now_millis() + 3_600_000)));
        token_server.release();
        let result = renewing.await?;
        assert!(matches!(result, Err(OmniError::SignedOut)));
        let kept = client.session().ok_or("account B session was cleared")?;
        assert_eq!(kept.tokens.access_token, "access-b");
        assert_eq!(kept.user.id, "user-b");
        Ok(())
    }

    #[tokio::test]
    async fn a_429_retry_after_fences_off_immediate_repeated_calls() -> TestResult {
        let server = test_support::json_server(false, |_, _| (429, json!({ "error": "rate limited" })))?;
        let client = Client::with_urls(
            crate::test_reqwest_client(),
            server.url.clone(),
            server.url.clone(),
            "http://127.0.0.1:9/".to_owned(),
        );
        client.set_session(Some(session("access", "user", now_millis() + 3_600_000)));
        assert!(client.call(&server.url, None, None, &[]).await.is_err());
        assert!(client.call(&server.url, None, None, &[]).await.is_err());
        assert_eq!(server.request_count(), 1, "the Retry-After window must stop an immediate second network call");
        Ok(())
    }

    #[tokio::test]
    async fn a_401_retry_does_not_continue_after_the_starting_account_changes() -> TestResult {
        let api_server =
            json_server(
                false,
                |_, number| {
                    if number == 1 { (401, json!({})) } else { (200, json!({ "data": { "ok": true } })) }
                },
            )?;
        let token_server = json_server(true, |_, _| (200, json!({ "access_token": "renewed-a", "expires_in": 3600 })))?;
        let client = std::sync::Arc::new(Client::with_urls(
            crate::test_reqwest_client(),
            api_server.url.clone(),
            "http://127.0.0.1:9/".to_owned(),
            token_server.url.clone(),
        ));
        client.set_session(Some(session("access-a", "user-a", now_millis() + 3_600_000)));
        let requesting = {
            let client = client.clone();
            tokio::spawn(async move { client.query("home", json!({}), None).await })
        };
        wait_for_count(&token_server, 1).await;
        client.set_session(Some(session("access-b", "user-b", now_millis() + 3_600_000)));
        token_server.release();
        let result = requesting.await?;
        assert!(matches!(result, Err(OmniError::SignedOut)));
        assert_eq!(api_server.request_count(), 1, "the retry must never switch to the current account");
        Ok(())
    }
}
