// YouTube Music's InnerTube as a guest (youtubei.js 18.1.0's `YTMUSIC` client), and the mobile app's lyrics page.

use serde_json::{Value, json};

use crate::OmniError;

const ORIGIN: &str = "https://music.youtube.com/youtubei/v1";
/// `Constants.CLIENTS.YTMUSIC`.
const CLIENT_NAME: &str = "WEB_REMIX";
const CLIENT_VERSION: &str = "1.20250219.01.00";
/// `MOBILE_CLIENT`: the web client gives plain lyrics only.
const MOBILE_CLIENT: (&str, &str) = ("ANDROID_MUSIC", "7.21.50");
/// The plain-Android client the stream address used to come from; unlike `ANDROID_MUSIC` it
/// answers guests. Its progressive stream addresses are now capped to the first megabyte —
/// every range ending past it is refused with a bare 403 and a plain GET outright — so it is
/// only the fallback for when the primary client is bot-checked.
const PLAYER_CLIENT: (&str, &str) = ("ANDROID", "20.10.38");
/// The YouTube producer app's iOS client, the primary stream address source. It still hands a
/// guest direct, unciphered stream addresses that googlevideo serves whole: range pieces at any
/// offset answer 206 at full speed, where the same video's Android-client address dies at the
/// megabyte wall (live evidence in the `ytm_probe` harness). This is the migration yt-dlp made
/// for the same reason; the Vision Pro client it prefers bot-checks as a guest here far more
/// often than this one does.
const IOS_PRODUCER_CLIENT: (&str, &str) = ("IOS_PRODUCER", "0.147.945");
const IOS_PRODUCER_USER_AGENT: &str =
    "com.google.ios.youtubeproducer/0.147.945 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)";
/// Android 15 is API level 35; the version string and SDK level are one fingerprint to bot detection.
const ANDROID_RELEASE: &str = "15";
const ANDROID_SDK_VERSION: u32 = 35;
/// `SearchFilter { filters { musicSearchType { song } } }`, base64 then `encodeURIComponent`.
pub const SONG_FILTER: &str = "EgWKAQIIAQ%3D%3D";
/// `SearchFilter { filters { musicSearchType { album } } }`, as youtubei.js encodes it.
pub const ALBUM_FILTER: &str = "EgWKAQIYAQ%3D%3D";
/// `SearchFilter { filters { musicSearchType { playlist } } }`.
pub const PLAYLIST_FILTER: &str = "EgWKAQIoAQ%3D%3D";

fn android_user_agent(package: &str, version: &str) -> String {
    format!("{package}/{version} (Linux; U; Android {ANDROID_RELEASE}) gzip")
}

/// One InnerTube client identity the stream resolution tries: its `client` context fields and
/// the matching user agent, which are one fingerprint to bot detection.
fn player_clients() -> Vec<(Value, String)> {
    vec![
        (
            json!({
                "clientName": IOS_PRODUCER_CLIENT.0,
                "clientVersion": IOS_PRODUCER_CLIENT.1,
                "deviceMake": "Apple",
                "deviceModel": "iPhone16,2",
                "osName": "iPhone",
                "osVersion": "18.3.2.22D82",
                "hl": "en",
                "gl": "US",
            }),
            IOS_PRODUCER_USER_AGENT.to_owned(),
        ),
        (
            json!({
                "clientName": PLAYER_CLIENT.0,
                "clientVersion": PLAYER_CLIENT.1,
                "androidSdkVersion": ANDROID_SDK_VERSION,
                "hl": "en",
                "gl": "US",
            }),
            android_user_agent("com.google.android.youtube", PLAYER_CLIENT.1),
        ),
    ]
}

/// The answer carries at least one directly playable audio stream address — the whole point of
/// the client chain, since YouTube hands them out per client and withdraws them over time.
fn player_has_direct_audio(player: &Value) -> bool {
    let formats = player.pointer("/streamingData/adaptiveFormats").cloned().unwrap_or(Value::Null);
    crate::ytm_best_audio(&formats).is_some()
}

/// How usable a `player` answer is when none carries direct stream addresses: an `OK` answer
/// still describes the real playability (its formats are merely unusable), so it outranks a
/// client-specific bot check.
fn player_response_rank(player: &Value) -> u8 {
    let ok = player.pointer("/playabilityStatus/status").and_then(Value::as_str) == Some("OK");
    if ok { 2 } else { 1 }
}

/// The web sign-in's session: the Cookie header and the SAPISID it is signed with, the
/// browser name the requests go under, and the account as YouTube named it. The cookie is the
/// account — it is never logged and never leaves towards a non-YouTube origin (this client
/// only posts to YouTube, which is upstream's guard by construction).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSession {
    pub version: u32,
    pub cookie: String,
    pub sapisid: String,
    pub user_agent: String,
    #[serde(default)]
    pub user: Option<Value>,
    #[serde(default)]
    pub stored_at: u64,
}

pub type SharedSession = std::sync::Arc<parking_lot::RwLock<Option<WebSession>>>;

pub struct Client {
    http: reqwest::Client,
    origin: String,
    session: SharedSession,
}

impl Client {
    pub fn new(http: reqwest::Client, session: SharedSession) -> Self {
        Self { http, origin: ORIGIN.to_owned(), session }
    }

    /// The shared HTTP client, for the sign-in's one-off account question.
    pub fn http_clone(&self) -> reqwest::Client {
        self.http.clone()
    }

    #[cfg(any(test, feature = "test-utils"))]
    pub fn with_origin(http: reqwest::Client, origin: String) -> Self {
        Self { http, origin, session: std::sync::Arc::new(parking_lot::RwLock::new(None)) }
    }

    /// One InnerTube call as the web music client, in Chinese.
    pub async fn call(&self, endpoint: &str, mut body: Value) -> Result<Value, OmniError> {
        if let Some(map) = body.as_object_mut() {
            map.insert(
                "context".to_owned(),
                json!({ "client": { "clientName": CLIENT_NAME, "clientVersion": CLIENT_VERSION, "hl": "ja", "gl": "JP" } }),
            );
        }
        self.post(endpoint, body).await
    }

    /// Upstream `songInLanguage`: one anonymous `next` call in a given page language. The two
    /// sessions that read YouTube's pages ask in the app's language, and each language renames
    /// some artists; the lyric sources list an artist under one name, and this lookup gives the
    /// other. `hl` is the only context field the language decides — exactly upstream's body.
    pub async fn next_in_language(&self, video_id: &str, hl: &str) -> Result<Value, OmniError> {
        let body = json!({
            "context": { "client": { "clientName": CLIENT_NAME, "clientVersion": CLIENT_VERSION, "hl": hl } },
            "videoId": video_id,
        });
        self.post("next", body).await
    }

    /// The mobile app's browse, for a track's timed lyrics.
    pub async fn mobile_browse(&self, browse_id: &str) -> Result<Value, OmniError> {
        let body = json!({
            "context": { "client": {
                "clientName": MOBILE_CLIENT.0,
                "clientVersion": MOBILE_CLIENT.1,
                "androidSdkVersion": ANDROID_SDK_VERSION,
            } },
            "browseId": browse_id,
        });
        let user_agent = android_user_agent("com.google.android.apps.youtube.music", MOBILE_CLIENT.1);
        self.post_with_user_agent("browse", body, Some(&user_agent)).await
    }

    /// The `player` answer for a video, resolved through the client chain: the first client
    /// whose answer carries a direct stream address wins. When none does, the most usable
    /// answer is kept for the caller's playability evaluation — an `OK` one over a bot check —
    /// and when every client fails on the transport, the first error. None of the clients a
    /// guest can use carries YouTube's `n` challenge on its stream addresses any more (the web
    /// clients that do demand BotGuard's proof-of-origin token up front), so there is no player
    /// JavaScript cipher to solve here. Which client YouTube keeps serving whole stream
    /// addresses to is the moving target yt-dlp keeps chasing; the client versions go stale
    /// over time and have to follow what the real apps report, exactly like yt-dlp's copies.
    pub async fn player(&self, video_id: &str) -> Result<Value, OmniError> {
        let mut best: Option<(u8, Value)> = None;
        let mut first_error: Option<OmniError> = None;
        for (client, user_agent) in player_clients() {
            match self.player_call(&client, &user_agent, video_id).await {
                Ok(player) => {
                    if player_has_direct_audio(&player) {
                        return Ok(player);
                    }
                    let rank = player_response_rank(&player);
                    if best.as_ref().is_none_or(|(kept, _)| rank > *kept) {
                        best = Some((rank, player));
                    }
                }
                Err(err) => {
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
            }
        }
        if let Some((_, player)) = best {
            return Ok(player);
        }
        Err(first_error.unwrap_or(OmniError::Unavailable))
    }

    /// One client identity's `player` call: `youtubei/v1/player` with the client's own context
    /// fields and user agent.
    async fn player_call(&self, client: &Value, user_agent: &str, video_id: &str) -> Result<Value, OmniError> {
        let body = json!({ "context": { "client": client }, "videoId": video_id });
        let response = self
            .http
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::USER_AGENT, user_agent)
            .body(body.to_string())
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(OmniError::Unavailable);
        }
        Ok(response.json().await?)
    }

    async fn post(&self, endpoint: &str, body: Value) -> Result<Value, OmniError> {
        self.post_with_user_agent(endpoint, body, None).await
    }

    async fn post_with_user_agent(
        &self,
        endpoint: &str,
        body: Value,
        user_agent: Option<&str>,
    ) -> Result<Value, OmniError> {
        let mut request = self
            .http
            .post(format!("{}/{endpoint}?prettyPrint=false", self.origin))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ORIGIN, "https://music.youtube.com")
            .body(body.to_string());
        if let Some(user_agent) = user_agent {
            request = request.header(reqwest::header::USER_AGENT, user_agent);
        }
        // The account's headers go with this client's requests to YouTube and nowhere else —
        // this client only ever posts to YouTube origins, which is upstream's guard exact.
        // Signed as youtubei.js signs: the cookie, the SAPISIDHASH of the origin, the authuser.
        // An explicit user agent marks one of the mobile client identities, which is not the
        // web session: the account's web cookies never ride those, exactly as upstream's
        // sessions are separate.
        let session = if user_agent.is_none() { self.session.read().clone() } else { None };
        if let Some(session) = session {
            let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|since| since.as_millis() as u64).unwrap_or(0);
            request = request
                .header(reqwest::header::COOKIE, &session.cookie)
                .header("Authorization", super::browser_signin::sapisid_hash(&session.sapisid, "https://music.youtube.com", millis))
                .header("X-Goog-AuthUser", "0")
                .header(reqwest::header::USER_AGENT, &session.user_agent);
        }
        let response = request.send().await?;
        Ok(response.error_for_status()?.json().await?)
    }
}

/// Every object under `key`, depth first, in document order.
pub fn find_all<'a>(value: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) => {
            for (name, inner) in map {
                if name == key {
                    out.push(inner);
                } else {
                    find_all(inner, key, out);
                }
            }
        }
        Value::Array(rows) => rows.iter().for_each(|row| find_all(row, key, out)),
        _ => {}
    }
}

pub fn find_first<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    let mut found = Vec::new();
    find_all(value, key, &mut found);
    found.into_iter().next()
}

/// The text of a `runs` node.
pub fn runs_text(node: Option<&Value>) -> Option<String> {
    let node = node?;
    if let Some(simple) = node.get("simpleText").and_then(Value::as_str) {
        return Some(simple.to_owned());
    }
    let text: String =
        node.get("runs")?.as_array()?.iter().filter_map(|run| run.get("text").and_then(Value::as_str)).collect();
    (!text.is_empty()).then_some(text)
}

/// `lyricsBrowseId`: the watch page's lyrics tab.
pub fn lyrics_browse_id(watch: &Value) -> Option<String> {
    let tabs = watch.pointer(
        "/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs",
    )?;
    tabs.as_array()?.iter().find_map(|tab| {
        let endpoint = tab.pointer("/tabRenderer/endpoint/browseEndpoint")?;
        let page = endpoint
            .pointer("/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")?
            .as_str()?;
        (page == "MUSIC_PAGE_TYPE_TRACK_LYRICS")
            .then(|| endpoint.get("browseId")?.as_str().map(str::to_owned))
            .flatten()
    })
}

/// `lrcFromLyricsPage`: timed lines as LRC; the `♪` lines without letters or digits are left out.
pub fn lrc_from_lyrics_page(page: &Value) -> Option<String> {
    let timed = page.pointer(
        "/contents/elementRenderer/newElement/type/componentType/model/timedLyricsModel/lyricsData/timedLyricsData",
    )?;
    let lines: Vec<String> = timed
        .as_array()?
        .iter()
        .filter_map(|entry| {
            let text = entry.get("lyricLine").and_then(Value::as_str)?.split_whitespace().collect::<Vec<_>>().join(" ");
            let start = entry
                .pointer("/cueRange/startTimeMilliseconds")
                .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))?;
            text.chars()
                .any(char::is_alphanumeric)
                .then(|| format!("[{:02}:{:06.3}]{text}", start / 60_000, (start % 60_000) as f64 / 1000.0))
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_release_sdk_and_user_agents_are_one_consistent_fingerprint() {
        assert_eq!((ANDROID_RELEASE, ANDROID_SDK_VERSION), ("15", 35));
        assert_eq!(
            android_user_agent("com.google.android.youtube", PLAYER_CLIENT.1),
            format!("com.google.android.youtube/{} (Linux; U; Android 15) gzip", PLAYER_CLIENT.1)
        );
        assert_eq!(
            android_user_agent("com.google.android.apps.youtube.music", MOBILE_CLIENT.1),
            format!("com.google.android.apps.youtube.music/{} (Linux; U; Android 15) gzip", MOBILE_CLIENT.1)
        );
    }

    #[test]
    fn player_clients_are_one_consistent_fingerprint_each() {
        let clients = player_clients();
        assert_eq!(clients.len(), 2, "the producer client first, the capped Android one as the fallback");
        let (producer, agent) = &clients[0];
        assert_eq!(producer.get("clientName").and_then(Value::as_str), Some(IOS_PRODUCER_CLIENT.0));
        assert_eq!(producer.get("clientVersion").and_then(Value::as_str), Some(IOS_PRODUCER_CLIENT.1));
        assert!(agent.contains(IOS_PRODUCER_CLIENT.1), "the user agent carries the same version");
        assert!(agent.contains("iPhone16,2"), "the user agent carries the context's device model");
        let (android, agent) = &clients[1];
        assert_eq!(android.get("clientName").and_then(Value::as_str), Some(PLAYER_CLIENT.0));
        assert!(agent.contains(PLAYER_CLIENT.1) && agent.contains("Android 15"));
    }

    #[test]
    fn direct_audio_requires_a_plain_audio_stream_address() {
        let direct = json!({
            "streamingData": { "adaptiveFormats": [
                { "mimeType": "audio/mp4", "averageBitrate": 129_000, "url": "https://rr1.googlevideo.com/x" },
            ] },
        });
        assert!(player_has_direct_audio(&direct));
        // An answer with formats but no direct addresses — YouTube's current direction for the
        // mobile clients — must not win the chain.
        let addressless = json!({
            "streamingData": { "adaptiveFormats": [
                { "mimeType": "audio/mp4", "averageBitrate": 129_000 },
            ] },
        });
        assert!(!player_has_direct_audio(&addressless));
        assert!(!player_has_direct_audio(&json!({})));
    }

    #[test]
    fn playable_answers_outrank_bot_checks_in_the_fallback_pick() {
        let ok = json!({ "playabilityStatus": { "status": "OK" } });
        let bot_check = json!({ "playabilityStatus": { "status": "LOGIN_REQUIRED" } });
        assert!(player_response_rank(&ok) > player_response_rank(&bot_check));
    }
}
