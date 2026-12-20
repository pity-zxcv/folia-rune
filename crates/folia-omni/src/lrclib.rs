// LRCLIB's metadata-keyed synced-lyrics lookup, conversion and polite request pacing.

use std::time::{Duration, Instant};

use folia_core::Track;
use serde::Deserialize;

use crate::{BoxFuture, OmniError, ProviderLyrics};

const BASE_URL: &str = "https://lrclib.net";
const USER_AGENT: &str = concat!("Folia Rune v", env!("CARGO_PKG_VERSION"), " (https://github.com/pity-zxcv/folia-rune)");
const REQUEST_SPACING: Duration = Duration::from_millis(300);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(300);
const SEARCH_DURATION_TOLERANCE: f64 = 5.0;

/// The metadata LRCLIB matches on; unlike platform providers it has no platform song id to key by.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Query<'a> {
    pub title: &'a str,
    pub artist: Option<&'a str>,
    pub album: Option<&'a str>,
    pub duration: Option<f64>,
}

impl<'a> Query<'a> {
    pub fn of(track: &'a Track) -> Option<Self> {
        let title = nonempty(&track.title)?;
        let artist = track
            .online_info
            .as_ref()
            .and_then(|info| info.artists.first())
            .and_then(|artist| nonempty(&artist.name))
            .or_else(|| track.artist.as_deref().and_then(nonempty));
        let album = track.album.as_deref().and_then(nonempty);
        let duration = (track.duration.is_finite() && track.duration > 0.0).then_some(track.duration);
        Some(Self { title, artist, album, duration })
    }
}

fn nonempty(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Record {
    id: u64,
    #[serde(rename = "trackName")]
    track_name: String,
    #[serde(rename = "artistName")]
    artist_name: String,
    duration: Option<f64>,
    instrumental: bool,
    #[serde(rename = "hasWordSync")]
    has_word_sync: bool,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    lyricsfile: Option<String>,
}

/// What an LRCLIB record means for Folia. Plain text is definite but unusable because Folia's player needs times.
enum RecordOutcome {
    Lyrics(ProviderLyrics),
    Instrumental,
    Plain,
    Empty,
}

impl RecordOutcome {
    fn usable(&self) -> bool {
        matches!(self, RecordOutcome::Lyrics(_) | RecordOutcome::Instrumental)
    }

    fn synced(&self) -> bool {
        matches!(self, RecordOutcome::Lyrics(_))
    }

    fn into_lyrics(self) -> Option<ProviderLyrics> {
        match self {
            RecordOutcome::Lyrics(lyrics) => Some(lyrics),
            _ => None,
        }
    }
}

/// LRCLIB is user-edited: junk records exist, so one probe line is not a lyric sheet.
fn plausible(lyrics: &folia_core::Lyrics) -> bool {
    let mut lines = 0;
    let mut chars = 0;
    for line in &lyrics.lines {
        let text = line.text.trim();
        if text.is_empty() || line.is_interlude() {
            continue;
        }
        lines += 1;
        chars += text.chars().count();
    }
    lines >= 2 || chars >= 24
}

fn plausible_plain(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    lines.len() >= 2 || lines.iter().map(|line| line.chars().count()).sum::<usize>() >= 24
}

/// Converts a record, preferring real word timing from Lyricsfile when LRCLIB says the record has it.
fn record_outcome(record: &Record) -> RecordOutcome {
    if record.instrumental {
        return RecordOutcome::Instrumental;
    }
    if record.has_word_sync
        && let Some(document) = record.lyricsfile.as_deref().filter(|document| !document.trim().is_empty())
        && let Some(lyrics) = folia_lyrics::parse_lyricsfile(document)
        && lyrics.word_timed
        && !lyrics.lines.is_empty()
        && plausible(&lyrics)
    {
        return RecordOutcome::Lyrics(ProviderLyrics { is_pure_music: false, lyrics, source: None });
    }
    if let Some(synced) = record.synced_lyrics.as_deref().filter(|synced| !synced.trim().is_empty()) {
        let lyrics = folia_lyrics::parse(folia_lyrics::Format::detect(synced), synced, "", "");
        if !lyrics.lines.is_empty() && plausible(&lyrics) {
            return RecordOutcome::Lyrics(ProviderLyrics { is_pure_music: false, lyrics, source: Some(synced.to_owned()) });
        }
    }
    if record.plain_lyrics.as_deref().is_some_and(plausible_plain) {
        return RecordOutcome::Plain;
    }
    RecordOutcome::Empty
}

/// Picks like the reference: synced records inside ±5 s win by closest duration, then instrumental records.
fn pick_search(records: &[Record], duration: Option<f64>) -> Option<RecordOutcome> {
    let duration = duration.filter(|duration| duration.is_finite() && *duration > 0.0);
    let mut best_synced: Option<(f64, RecordOutcome)> = None;
    let mut best_other: Option<(f64, RecordOutcome)> = None;
    for record in records {
        let mut diff = 0.0;
        if let Some(duration) = duration {
            let Some(record_duration) = record.duration.filter(|value| value.is_finite() && *value > 0.0) else {
                continue;
            };
            diff = (record_duration - duration).abs();
            if diff > SEARCH_DURATION_TOLERANCE {
                continue;
            }
        }
        let outcome = record_outcome(record);
        if !outcome.usable() {
            continue;
        }
        if outcome.synced() {
            if best_synced.as_ref().is_none_or(|(best, _)| diff < *best) {
                best_synced = Some((diff, outcome));
            }
        } else if best_other.as_ref().is_none_or(|(best, _)| diff < *best) {
            best_other = Some((diff, outcome));
        }
    }
    best_synced.or(best_other).map(|(_, outcome)| outcome)
}

/// The lookup seam lets the fallback chain be tested without any network.
pub(crate) trait LrclibLookup: Send + Sync {
    fn lookup<'a>(&'a self, query: Query<'a>) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>>;
}

pub(crate) struct Lrclib {
    http: reqwest::Client,
    pace: tokio::sync::Mutex<Instant>,
}

impl LrclibLookup for Lrclib {
    fn lookup<'a>(&'a self, query: Query<'a>) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        Box::pin(async move { self.fetch(query).await })
    }
}

impl Lrclib {
    pub fn new(http: reqwest::Client) -> Self {
        let pace = Instant::now().checked_sub(REQUEST_SPACING).unwrap_or_else(Instant::now);
        Self { http, pace: tokio::sync::Mutex::new(pace) }
    }

    /// Exact metadata first; a missing or junk exact record falls through to the duration-aware search.
    async fn fetch(&self, query: Query<'_>) -> Result<Option<ProviderLyrics>, OmniError> {
        if query.artist.is_some()
            && let Some(record) = self.exact(&query).await?
        {
            match record_outcome(&record) {
                RecordOutcome::Lyrics(lyrics) => return Ok(Some(lyrics)),
                // The exact record is authoritative even when Folia cannot show its plain text.
                RecordOutcome::Instrumental | RecordOutcome::Plain => return Ok(None),
                RecordOutcome::Empty => {}
            }
        }
        let records = self.search(&query).await?;
        Ok(pick_search(&records, query.duration).and_then(RecordOutcome::into_lyrics))
    }

    async fn exact(&self, query: &Query<'_>) -> Result<Option<Record>, OmniError> {
        let Some(artist) = query.artist else { return Ok(None) };
        let mut params =
            vec![("track_name".to_owned(), query.title.to_owned()), ("artist_name".to_owned(), artist.to_owned())];
        if let Some(album) = query.album {
            params.push(("album_name".to_owned(), album.to_owned()));
        }
        if let Some(duration) = api_duration(query.duration) {
            params.push(("duration".to_owned(), duration.to_string()));
        }
        let response = self.get("/api/get", &params).await?;
        match response.status().as_u16() {
            200 => response
                .json::<Record>()
                .await
                .map(Some)
                .map_err(|_| OmniError::Response("invalid LRCLIB record".to_owned())),
            400 | 404 => Ok(None),
            status => Err(OmniError::Response(format!("LRCLIB exact lookup answered HTTP {status}"))),
        }
    }

    async fn search(&self, query: &Query<'_>) -> Result<Vec<Record>, OmniError> {
        let mut params = vec![("track_name".to_owned(), query.title.to_owned())];
        if let Some(artist) = query.artist {
            params.push(("artist_name".to_owned(), artist.to_owned()));
        }
        let response = self.get("/api/search", &params).await?;
        match response.status().as_u16() {
            200 => response
                .json::<Vec<Record>>()
                .await
                .map_err(|_| OmniError::Response("invalid LRCLIB search response".to_owned())),
            404 => Ok(Vec::new()),
            status => Err(OmniError::Response(format!("LRCLIB search answered HTTP {status}"))),
        }
    }

    async fn get(&self, path: &str, params: &[(String, String)]) -> Result<reqwest::Response, OmniError> {
        let mut turn = self.wait_turn().await;
        let url = reqwest::Url::parse_with_params(format!("{BASE_URL}{path}").as_str(), params)
            .map_err(|err| OmniError::Response(format!("LRCLIB address: {err}")))?;
        let response = self
            .http
            .get(url)
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .header(reqwest::header::ACCEPT, "application/json")
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(|err| OmniError::Http(err.without_url()))?;
        let status = response.status();
        if matches!(status.as_u16(), 429 | 503) {
            if let Some(wait) = retry_after(&response) {
                let until = Instant::now() + wait.min(MAX_RETRY_AFTER);
                if until > *turn {
                    *turn = until;
                }
            }
            return Err(OmniError::Response(format!("LRCLIB asked for a retry later (HTTP {})", status.as_u16())));
        }
        drop(turn);
        Ok(response)
    }

    /// Requests are sequential: the turn stays held until response headers arrive, and starts keep LRCLIB's spacing.
    async fn wait_turn(&self) -> tokio::sync::MutexGuard<'_, Instant> {
        let mut next = self.pace.lock().await;
        let now = Instant::now();
        if *next > now {
            tokio::time::sleep(next.saturating_duration_since(now)).await;
        }
        *next = Instant::now() + REQUEST_SPACING;
        next
    }
}

fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    let value = response.headers().get(reqwest::header::RETRY_AFTER)?.to_str().ok()?.trim();
    value.parse::<u64>().ok().map(Duration::from_secs)
}

fn api_duration(duration: Option<f64>) -> Option<f64> {
    duration.filter(|duration| duration.is_finite() && (1.0..=3600.0).contains(duration))
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::{ArtistRef, OnlineTrackInfo};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn record(fixture: &str) -> Result<Record, serde_json::Error> {
        serde_json::from_str(match fixture {
            "synced" => include_str!("../tests/fixtures/lrclib_record_synced.json"),
            "word" => include_str!("../tests/fixtures/lrclib_record_word_synced.json"),
            "plain" => include_str!("../tests/fixtures/lrclib_record_plain.json"),
            "instrumental" => include_str!("../tests/fixtures/lrclib_record_instrumental.json"),
            _ => include_str!("../tests/fixtures/lrclib_record_probe.json"),
        })
    }

    #[test]
    fn synced_record_uses_lrc_conversion_and_keeps_source_text() -> TestResult {
        let record = record("synced")?;
        assert_eq!(record.track_name, "Fixture Song");
        assert_eq!(record.artist_name, "Fixture Artist");
        let RecordOutcome::Lyrics(found) = record_outcome(&record) else {
            assert!(false, "synced fixture did not produce lyrics");
            return Ok(());
        };
        assert!(!found.lyrics.word_timed);
        assert_eq!(found.source.as_deref(), record.synced_lyrics.as_deref());
        let lines: Vec<_> = found.lyrics.lines.iter().filter(|line| !line.is_interlude()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "first line");
        assert_eq!(lines[0].start, 1.0);
        Ok(())
    }

    #[test]
    fn word_synced_record_prefers_lyricsfile_real_word_timing() -> TestResult {
        let record = record("word")?;
        let RecordOutcome::Lyrics(found) = record_outcome(&record) else {
            assert!(false, "word-synced fixture did not produce lyrics");
            return Ok(());
        };
        assert!(found.lyrics.word_timed);
        assert_eq!(found.source, None);
        let lines: Vec<_> = found.lyrics.lines.iter().filter(|line| !line.is_interlude()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].words.len(), 2);
        assert_eq!(lines[0].words[0].text, "Hello ");
        assert_eq!(lines[0].words[0].end, 1.2);
        assert_eq!(lines[0].words[1].end, 2.0);
        Ok(())
    }

    #[test]
    fn plain_instrumental_and_junk_records_keep_their_contract() -> TestResult {
        assert!(matches!(record_outcome(&record("plain")?), RecordOutcome::Plain));
        assert!(matches!(record_outcome(&record("instrumental")?), RecordOutcome::Instrumental));
        assert!(matches!(record_outcome(&record("probe")?), RecordOutcome::Empty));
        Ok(())
    }

    #[test]
    fn search_prefers_synced_within_tolerance_over_closer_instrumental() -> TestResult {
        let mut instrumental = record("instrumental")?;
        instrumental.duration = Some(10.0);
        let mut synced = record("synced")?;
        synced.duration = Some(14.0);
        let mut probe = record("probe")?;
        probe.duration = Some(10.0);
        let records = vec![instrumental, synced, probe];
        assert!(matches!(pick_search(&records, Some(10.0)), Some(RecordOutcome::Lyrics(_))));
        Ok(())
    }

    #[test]
    fn search_drops_records_outside_duration_tolerance() -> TestResult {
        let mut synced = record("synced")?;
        synced.duration = Some(20.0);
        let mut instrumental = record("instrumental")?;
        instrumental.duration = Some(11.0);
        assert!(matches!(pick_search(&[synced, instrumental], Some(10.0)), Some(RecordOutcome::Instrumental)));

        let mut far = record("synced")?;
        far.duration = Some(20.0);
        assert!(pick_search(&[far], Some(10.0)).is_none());
        Ok(())
    }

    #[test]
    fn query_uses_structured_primary_artist_and_valid_metadata() {
        let mut track = Track::default();
        track.title = "  Fixture Song  ".to_owned();
        track.artist = Some("Fallback Artist".to_owned());
        track.album = Some("   ".to_owned());
        track.duration = 12.5;
        track.online_info = Some(OnlineTrackInfo {
            album_id: String::new(),
            artists: vec![ArtistRef { id: "1".to_owned(), name: "Primary Artist".to_owned() }],
            audio_id: String::new(),
            isrc: None,
            original_name: None,
            quality_hashes: Default::default(),
        });
        let Some(query) = Query::of(&track) else {
            assert!(false, "valid track produced no LRCLIB query");
            return;
        };
        assert_eq!(query.title, "Fixture Song");
        assert_eq!(query.artist, Some("Primary Artist"));
        assert_eq!(query.album, None);
        assert_eq!(query.duration, Some(12.5));
    }

    #[test]
    fn client_identification_and_duration_bounds_follow_lrclib_docs() {
        assert!(USER_AGENT.starts_with("Folia Rune v"));
        assert!(USER_AGENT.contains("https://github.com/pity-zxcv/folia-rune"));
        assert_eq!(api_duration(Some(0.5)), None);
        assert_eq!(api_duration(Some(1.0)), Some(1.0));
        assert_eq!(api_duration(Some(3600.0)), Some(3600.0));
        assert_eq!(api_duration(Some(3600.1)), None);
    }
}
