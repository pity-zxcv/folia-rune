// The AMLL TTML DB live client: `utils/lyrics/providers/amllDbProvider.ts`'s actual HTTP half,
// driving the pure decision logic of `folia_lyrics::amll_db_transport` over reqwest.
//
// Upstream semantics carried over: one id per request (the official API intersects multiples),
// ids walked in order with first-hit-wins, per-id FIFO-200 cache keyed `platform:id` where
// failures are cached too (upstream caches the in-flight promise, and the uncached fetch
// catches its own errors into null — so a failed id never errors the walk, it is a miss),
// the `<tt`-element TTML gate, and parse-via-the-TTML-parser with empty-lines meaning no lyrics.
// Search keeps the found-vs-failed distinction: `Ok(Some(items))` answered — possibly empty —
// while `Ok(None)` is "could not search" (rate limited, server error, network, non-JSON).

use std::sync::Mutex;

use folia_lyrics::amll_db_transport::{
    amll_api_user_agent, build_amll_api_lyrics_url, build_amll_api_search_url, classify_amll_api_response,
    is_amll_ttml, AmllApiOutcome, AmllApiSearchParams, AmllDbLyricsCache, AMLL_API_BASE_URL, AMLL_API_TIMEOUT_MS,
};
use serde_json::Value;

use crate::{OmniError, ProviderLyrics};

pub struct AmllDb {
    http: reqwest::Client,
    cache: Mutex<AmllDbLyricsCache>,
    user_agent: Option<String>,
    /// `api.amll.dev` in production; loopback in tests. URL construction stays upstream's —
    /// only the origin is swapped, exactly the `with_origin_for_tests` pattern of the ytm provider.
    origin: String,
}

impl AmllDb {
    pub fn new(http: reqwest::Client) -> Self {
        Self::with_origin(http, AMLL_API_BASE_URL.to_owned())
    }

    pub fn with_origin(http: reqwest::Client, origin: String) -> Self {
        let user_agent = amll_api_user_agent(Some(env!("CARGO_PKG_VERSION")), None, None);
        Self { http, cache: Mutex::new(AmllDbLyricsCache::new()), user_agent, origin }
    }

    pub fn with_user_agent(mut self, user_agent: Option<String>) -> Self {
        self.user_agent = user_agent;
        self
    }

    fn rebase(&self, url: String) -> String {
        url.replacen(AMLL_API_BASE_URL, &self.origin, 1)
    }

    /// `fetchAmllDbLyrics`: normalized ids walked in order, first hit wins; every per-id failure
    /// is a cached miss, never an error of the walk.
    pub async fn fetch_lyrics(&self, platform: &str, ids: &[String]) -> Option<ProviderLyrics> {
        for id in ids {
            if let Some(lyrics) = self.fetch_one(platform, id).await {
                return Some(lyrics);
            }
        }
        None
    }

    async fn fetch_one(&self, platform: &str, id: &str) -> Option<ProviderLyrics> {
        let cached = self.cache.lock().unwrap().get(platform, id).cloned();
        let outcome = match cached {
            Some(outcome) => outcome,
            None => {
                let outcome = self.request(platform, id).await;
                self.cache.lock().unwrap().insert(platform, id, outcome.clone());
                outcome
            }
        };
        let AmllApiOutcome::Data(data) = outcome else { return None };
        let ttml = data.get("lyrics").and_then(Value::as_str)?;
        if !is_amll_ttml(ttml) {
            return None;
        }
        let lyrics = folia_lyrics::parse(folia_lyrics::Format::Ttml, ttml, "", "");
        if lyrics.lines.is_empty() {
            return None;
        }
        Some(ProviderLyrics { is_pure_music: false, lyrics, source: Some(ttml.to_owned()) })
    }

    async fn request(&self, platform: &str, id: &str) -> AmllApiOutcome {
        let Some(url) = build_amll_api_lyrics_url(platform, id) else {
            return AmllApiOutcome::NotAvailable { rate_limited: false };
        };
        match self.get(&self.rebase(url)).await {
            Ok((status, body)) => classify_amll_api_response(status, &body),
            Err(error) => AmllApiOutcome::Failure(error),
        }
    }

    /// `searchAmllDbSongs`: `Some(items)` — possibly empty — when the search answered,
    /// `None` when it failed; the caller distinguishes "nothing found" from "could not search".
    pub async fn search(&self, params: &AmllApiSearchParams, page_size: u32) -> Option<Vec<Value>> {
        let url = self.rebase(build_amll_api_search_url(params, page_size));
        let (status, body) = self.get(&url).await.ok()?;
        folia_lyrics::amll_db_transport::search_result_of(classify_amll_api_response(status, &body))
    }

    async fn get(&self, url: &str) -> Result<(u16, String), String> {
        let mut request = self
            .http
            .get(url)
            .header(reqwest::header::ACCEPT, "application/json")
            .timeout(std::time::Duration::from_millis(AMLL_API_TIMEOUT_MS));
        if let Some(user_agent) = &self.user_agent {
            request = request.header(reqwest::header::USER_AGENT, user_agent.clone());
        }
        let response = request.send().await.map_err(|error| error.without_url().to_string())?;
        let status = response.status().as_u16();
        let body = response.text().await.map_err(|error| error.without_url().to_string())?;
        Ok((status, body))
    }

    /// `clearAmllDbLyricsCache` — test and settings-reset seam.
    pub fn clear_cache(&self) {
        self.cache.lock().unwrap().clear();
    }

    #[cfg(test)]
    pub(crate) fn cache_len(&self) -> usize {
        self.cache.lock().unwrap().len()
    }
}
