//! `utils/lyrics/providers/amllApi.ts` + `amllDbProvider.ts` transport semantics verbatim: the
//! AMLL TTML DB official API client. Pure decision logic — the host drives actual HTTP and feeds
//! `(status, body)` here; every upstream rule is observable without I/O.
//!
//! Upstream notes carried over: multiple ids of one platform are intersected by the official API,
//! so only one id is queried per request; 404/429/other non-200s mean null with no retry, while
//! network errors, timeouts and non-JSON bodies throw; search distinguishes "nothing found"
//! (empty list) from "the search failed" (null).

use serde_json::Value;

pub const AMLL_API_BASE_URL: &str = "https://api.amll.dev";
pub const AMLL_API_TIMEOUT_MS: u64 = 5000;
pub const AMLL_DB_CACHE_LIMIT: usize = 200;

/// `application/x-www-form-urlencoded` as URLSearchParams encodes it: alphanumerics and
/// `*`, `-`, `.`, `_` pass through, space becomes `+`, everything else percent-encoded UTF-8.
pub fn url_search_params_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(*byte as char),
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn platform_query_key(platform: &str) -> Option<&'static str> {
    match platform {
        "ncm" => Some("ncmMusicId"),
        "qq" => Some("qqMusicId"),
        _ => None,
    }
}

/// One id per request: the official API intersects multiple ids of one platform.
pub fn build_amll_api_lyrics_url(platform: &str, music_id: &str) -> Option<String> {
    let key = platform_query_key(platform)?;
    Some(format!("{AMLL_API_BASE_URL}/v1/lyrics/get?{key}={}", url_search_params_encode(music_id)))
}

#[derive(Debug, Clone, PartialEq)]
pub enum AmllApiSearchParams {
    /// Matches names, artists, albums and lyric text by words, intersected, case- and order-insensitive.
    Q(String),
    /// Fuzzy-contains on the music name (and optionally the artist); never matches lyric text.
    Names { music_name: String, artist_name: Option<String> },
}

pub fn build_amll_api_search_url(params: &AmllApiSearchParams, page_size: u32) -> String {
    let mut pairs: Vec<(String, String)> = Vec::new();
    match params {
        AmllApiSearchParams::Q(q) => {
            if !q.is_empty() {
                pairs.push(("q".to_owned(), q.clone()));
            }
        }
        AmllApiSearchParams::Names { music_name, artist_name } => {
            if !music_name.is_empty() {
                pairs.push(("musicName".to_owned(), music_name.clone()));
            }
            if let Some(artist) = artist_name {
                if !artist.is_empty() {
                    pairs.push(("artistName".to_owned(), artist.clone()));
                }
            }
        }
    }
    pairs.push(("pageSize".to_owned(), page_size.to_string()));
    let query = pairs.iter().map(|(k, v)| format!("{}={}", url_search_params_encode(k), url_search_params_encode(v))).collect::<Vec<_>>().join("&");
    format!("{AMLL_API_BASE_URL}/v1/lyrics/search?{query}")
}

/// The upstream user agent of the Electron path (`Folia/<version>-<commit> (<repo>)`), so the
/// upstream service can tell official builds and forks apart. `None` mirrors the no-build-constants case.
pub fn amll_api_user_agent(version: Option<&str>, commit: Option<&str>, repo: Option<&str>) -> Option<String> {
    let version = version?;
    Some(format!("Folia/{version}-{} ({})", commit.unwrap_or("dev"), repo.unwrap_or("unknown")))
}

/// What `getAmllApiData` does with one response. Not-collected (404), rate-limited (429) and any
/// other non-200 all mean `NotAvailable` with no retry; network errors, timeouts and non-JSON
/// bodies are `Failure` (the caller logs); only outer-200 + inner-`status: 200` + present `data`
/// yields data.
#[derive(Debug, Clone, PartialEq)]
pub enum AmllApiOutcome {
    Data(Value),
    /// Answered, but there is nothing to use — do not retry.
    NotAvailable { rate_limited: bool },
    /// The request itself or the body failed — the caller logs and treats it as an error.
    Failure(String),
}

pub fn classify_amll_api_response(status: u16, body_text: &str) -> AmllApiOutcome {
    if status != 200 {
        return AmllApiOutcome::NotAvailable { rate_limited: status == 429 };
    }
    let Ok(body) = serde_json::from_str::<Value>(body_text) else {
        return AmllApiOutcome::Failure("response body is not JSON".to_owned());
    };
    let inner_ok = body.get("status").and_then(Value::as_i64) == Some(200);
    let data = body.get("data").filter(|data| !data.is_null());
    match (inner_ok, data) {
        (true, Some(data)) => AmllApiOutcome::Data(data.clone()),
        _ => AmllApiOutcome::NotAvailable { rate_limited: false },
    }
}

/// The lyrics fetch's TTML gate verbatim: non-blank and containing a `<tt` element start, or the
/// body is not lyrics at all.
pub fn is_amll_ttml(ttml: &str) -> bool {
    let trimmed = ttml.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(at) = rest.find("<tt") {
        let after = &rest[at + 3..];
        if after.starts_with(|c: char| c.is_whitespace()) || after.starts_with('>') {
            return true;
        }
        rest = after;
    }
    false
}

/// `amllDbProvider`'s per-id cache: keyed `platform:id`, FIFO eviction past 200 entries.
/// Upstream caches the in-flight promise, so failures are cached too — the entry stores the
/// classified outcome, and a cached `Failure` is replayed as the same failure.
pub struct AmllDbLyricsCache {
    entries: std::collections::VecDeque<(String, AmllApiOutcome)>,
}

impl Default for AmllDbLyricsCache {
    fn default() -> Self {
        Self::new()
    }
}

impl AmllDbLyricsCache {
    pub fn new() -> Self {
        Self { entries: std::collections::VecDeque::new() }
    }

    pub fn get(&self, platform: &str, id: &str) -> Option<&AmllApiOutcome> {
        let key = format!("{platform}:{id}");
        self.entries.iter().find(|(k, _)| *k == key).map(|(_, outcome)| outcome)
    }

    pub fn insert(&mut self, platform: &str, id: &str, outcome: AmllApiOutcome) {
        let key = format!("{platform}:{id}");
        if self.entries.iter().any(|(k, _)| *k == key) {
            return;
        }
        self.entries.push_back((key, outcome));
        while self.entries.len() > AMLL_DB_CACHE_LIMIT {
            self.entries.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

/// `normalizeMusicIds` verbatim: stringified, trimmed, blank-dropped, first occurrence kept.
pub fn normalize_music_ids(ids: &[Option<Value>]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let text = match id {
            Some(Value::String(s)) => s.trim().to_owned(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        if !text.is_empty() && !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

/// `fetchAmllDbLyrics`'s multi-id driver as a pure walk: given the ordered ids and a fetch
/// effect, return the first id whose outcome holds lyrics, or nothing. The host performs the
/// effect; ordering and first-hit-wins are upstream's.
pub fn first_lyrics_hit(mut fetch: impl FnMut(&str) -> Option<Value>, ids: &[String]) -> Option<(String, Value)> {
    for id in ids {
        if let Some(lyrics) = fetch(id) {
            return Some((id.clone(), lyrics));
        }
    }
    None
}

/// `searchAmllDbSongs` result semantics: `Some(items)` — possibly empty — when the search
/// answered; `None` when it failed (rate limited, server error, network). The caller
/// distinguishes "nothing found" from "could not search".
pub fn search_result_of(outcome: AmllApiOutcome) -> Option<Vec<Value>> {
    match outcome {
        AmllApiOutcome::Data(data) => Some(data.get("items").and_then(Value::as_array).cloned().unwrap_or_default()),
        AmllApiOutcome::NotAvailable { .. } | AmllApiOutcome::Failure(_) => None,
    }
}
