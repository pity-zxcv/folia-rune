//! `utils/lyrics/autoMatchBestLyric.ts` control flow, with provider/network access host-injected.
//! The port keeps upstream ordering, fallback, alias-round, AMLL DB, cover-timing, and outcome accounting.

use crate::{
    AUTO_MATCH_MIN_SCORE, MatchAliases, MatchScorePurpose, MatchTarget, build_kugou_lyric_search_query,
    build_lyric_search_query, build_lyric_source_order, calculate_match_score_details, has_renderable_lyrics,
    is_cover_singers_recording, is_same_song_title_version, metadata_identity_of, normalize_lyric_match_duration_ms,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

pub const PROVIDER_SEARCH_TIMEOUT_MS: u64 = 3500;
pub const PROVIDER_LYRIC_TIMEOUT_MS: u64 = 5000;
pub const AUTO_MATCH_SEARCH_LIMIT: usize = 10;
pub const AMLL_DB_SEARCH_END_SLACK_MS: f64 = 10_000.0;
pub const AMLL_DB_SEARCH_MIN_END_RATIO: f64 = 0.6;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum HostOutcome<T> {
    Answer(T),
    Failure,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SourceScenario {
    #[serde(default)]
    pub platform: bool,
    #[serde(default)]
    pub lines_only: bool,
    #[serde(default)]
    pub offered: bool,
    #[serde(default)]
    pub prefers_own_word_timing: bool,
    #[serde(default)]
    pub marks_chorus_on_fetch: bool,
    #[serde(default)]
    pub shares_chorus_ranges: bool,
    #[serde(default)]
    pub has_artist_aliases: bool,
    #[serde(default)]
    pub artist_aliases: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub has_known_by_id: bool,
    #[serde(default)]
    pub known_ids: HashMap<String, Value>,
    #[serde(default)]
    pub searches: Vec<HostOutcome<Vec<Value>>>,
    #[serde(default)]
    pub fetches: HashMap<String, Vec<HostOutcome<Value>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataCandidateScenario {
    pub source: String,
    #[serde(rename = "songId")]
    pub song_id: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderCandidateScenario {
    #[serde(rename = "providerId")]
    pub provider_id: String,
    pub song: Value,
    #[serde(rename = "lyricsResult")]
    pub lyrics_result: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchAliasScenario {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AutoMatchScenario {
    pub title: String,
    pub artist: String,
    #[serde(rename = "durationMs")]
    pub duration_ms: f64,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub preferred_source: Option<String>,
    #[serde(default, alias = "exactMatchOnly")]
    pub exact_match_only: bool,
    #[serde(default)]
    pub only_source: Option<String>,
    #[serde(default)]
    pub retry_without_album: bool,
    #[serde(default)]
    pub keep_own_word_timing: Option<bool>,
    #[serde(default)]
    pub song_has_lyrics: bool,
    #[serde(default, alias = "metadataCandidate")]
    pub metadata_candidate: Option<MetadataCandidateScenario>,
    #[serde(default, alias = "providerCandidate")]
    pub provider_candidate: Option<ProviderCandidateScenario>,
    #[serde(default)]
    pub source_order: Vec<String>,
    #[serde(default)]
    pub sources: HashMap<String, SourceScenario>,
    #[serde(default = "default_true")]
    pub sources_settled: bool,
    #[serde(default)]
    pub fallback_paused: bool,
    #[serde(default)]
    pub search_alias: Option<SearchAliasScenario>,
    #[serde(default)]
    pub alternate_artist: Option<String>,
    #[serde(default)]
    pub amll_search: Option<HostOutcome<Vec<Value>>>,
    #[serde(default)]
    pub amll_fetches: HashMap<String, HostOutcome<Value>>,
    #[serde(default)]
    pub amll_platform_chorus: HashMap<String, Vec<Value>>,
    #[serde(default)]
    pub randoms: Vec<f64>,
}
fn default_true() -> bool { true }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AutoMatchTrace {
    pub result: Value,
    pub outcome: String,
    pub calls: Vec<Value>,
}

#[derive(Debug, Clone, Default)]
struct RunState {
    amll_db_searched: bool,
    answered: bool,
    failed: bool,
}

struct RoundState {
    shared_chorus_ranges: Vec<Value>,
    shared_chorus_source: Option<String>,
    shared_chorus_song_id: Option<String>,
    best_candidates: HashMap<String, Option<Value>>,
    cover_timing_candidates: HashMap<String, Value>,
    line_by_line_fallback: Option<Value>,
}

pub fn get_amll_db_music_ids(platform: &str, song: &Value) -> Vec<String> {
    let mut ids: Vec<&Value> = Vec::new();
    if platform == "qq" {
        if let Some(mid) = song.get("qqMid") { ids.push(mid); }
        if let Some(id) = song.get("id") { ids.push(id); }
        if let Some(song_id) = song.get("sourceRef").and_then(|source| source.get("providerData")).and_then(|data| data.get("songId")) { ids.push(song_id); }
    } else if let Some(id) = song.get("id") { ids.push(id); }
    let mut out = Vec::<String>::new();
    for id in ids {
        let text = match id {
            Value::String(text) => text.trim().to_string(),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        };
        if !text.is_empty() && !out.contains(&text) { out.push(text); }
    }
    out
}

fn js_max_duration_end(lines: &[Value]) -> f64 {
    let mut end: f64 = 0.0;
    for line in lines {
        let line_end = line.get("endTime").and_then(Value::as_f64).unwrap_or(f64::NAN);
        end = if end.is_nan() || line_end.is_nan() { f64::NAN } else { end.max(line_end) };
    }
    end
}

pub fn fits_song_duration(lyrics: &Value, duration_ms: f64) -> bool {
    if duration_ms <= 0.0 { return true; }
    let empty = Vec::new();
    let lines = lyrics.get("lines").and_then(Value::as_array).unwrap_or(&empty);
    let end_ms = js_max_duration_end(lines) * 1000.0;
    end_ms <= duration_ms + AMLL_DB_SEARCH_END_SLACK_MS && end_ms >= duration_ms * AMLL_DB_SEARCH_MIN_END_RATIO
}

pub fn has_own_lyric_answer(lyrics: &Value, is_pure_music: bool) -> bool {
    has_renderable_lyrics(lyrics) || is_pure_music
}

fn identity_of_song(source: &str, song: &Value) -> String {
    match metadata_identity_of(source, song) {
        Value::String(text) => text,
        Value::Number(number) => number.to_string(),
        other => other.to_string(),
    }
}

fn is_selected_metadata_candidate(source: &str, song: &Value, candidate: Option<&MetadataCandidateScenario>) -> bool {
    let Some(candidate) = candidate else { return false };
    if candidate.source != source { return false; }
    let identity = metadata_identity_of(source, song);
    if identity.to_string() == candidate.song_id.to_string() { return true; }
    identity_of_song(source, song) == identity_of_song(source, &json!({"id": candidate.song_id}))
}

fn is_near_alias_candidate(details: &crate::MatchScoreDetails) -> bool {
    details.duration_matched == Some(true) && details.title_matched && !details.artist_matched
}

fn score_details(target: &MatchTarget, song: &Value, aliases: Option<&MatchAliases>) -> crate::MatchScoreDetails {
    calculate_match_score_details(target, song, MatchScorePurpose::Lyrics, aliases)
}

pub fn select_best_candidate(source: &str, songs: &[Value], target: &MatchTarget, aliases: Option<&MatchAliases>) -> (Option<Value>, Option<Value>) {
    let mut scored: Vec<(usize, Value, crate::MatchScoreDetails, bool)> = songs.iter().take(AUTO_MATCH_SEARCH_LIMIT).cloned().enumerate().map(|(index, song)| {
        let details = score_details(target, &song, aliases);
        let accepted = details.title_matched && details.identity_matched && details.score >= AUTO_MATCH_MIN_SCORE;
        (index, song.clone(), details, accepted && is_cover_singers_recording(target, &song))
    }).collect();
    scored.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| b.2.score.cmp(&a.2.score)).then_with(|| a.0.cmp(&b.0)));
    let reliable = |details: &crate::MatchScoreDetails| details.title_matched && details.identity_matched;
    let accepted = |details: &crate::MatchScoreDetails| reliable(details) && details.score >= AUTO_MATCH_MIN_SCORE;
    let best_pos = scored.iter().position(|item| reliable(&item.2)).or(if scored.is_empty() { None } else { Some(0) });
    let cover_timing = scored.iter().enumerate().find(|(position, item)| {
        item.2.cover_timing_matched && !(Some(*position) == best_pos && accepted(&item.2))
    }).map(|(_, item)| item.1.clone());
    let Some(best_pos) = best_pos else { return (None, cover_timing) };
    let best = &scored[best_pos];
    if !accepted(&best.2) { return (None, cover_timing); }
    let _ = source;
    (Some(best.1.clone()), cover_timing)
}

pub fn select_amll_db_search_candidate(songs: &[Value], target: &MatchTarget) -> Option<Value> {
    let mut passing: Vec<(usize, Value, i64)> = Vec::new();
    for (index, song) in songs.iter().take(AUTO_MATCH_SEARCH_LIMIT).cloned().enumerate() {
        if !is_same_song_title_version(target, &song) { continue; }
        let artists = song.get("artists").and_then(Value::as_array).cloned().unwrap_or_default();
        let artists = if artists.is_empty() { vec![json!({"id":0,"name":""})] } else { artists };
        let mut best: Option<crate::MatchScoreDetails> = None;
        for alias in artists {
            let mut solo = song.clone();
            solo["artists"] = json!([alias]);
            let details = calculate_match_score_details(target, &solo, MatchScorePurpose::Metadata, None);
            if details.title_matched && details.artist_matched && best.as_ref().is_none_or(|old| details.score > old.score) {
                best = Some(details);
            }
        }
        if let Some(details) = best { passing.push((index, song, details.score)); }
    }
    passing.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    passing.first().map(|(_, song, _)| song.clone())
}

fn apply_chorus_ranges_by_time(lyrics: &Value, ranges: &[Value], randoms: &mut Vec<f64>, origin: &str) -> Value {
    if ranges.is_empty() { return lyrics.clone(); }
    let effects = ["bars", "circles", "beams"];
    let range_effects: Vec<&str> = ranges.iter().map(|_| {
        let random = if randoms.is_empty() { 0.0 } else { randoms.remove(0) };
        effects[(random * effects.len() as f64).floor() as usize % effects.len()]
    }).collect();
    let mut changed = vec![false];
    let mut out = lyrics.clone();
    if let Some(lines) = lyrics.get("lines").and_then(Value::as_array) {
        let new_lines: Vec<Value> = lines.iter().map(|line| {
            let Some(start) = line.get("startTime").and_then(Value::as_f64) else { return line.clone() };
            let Some(end) = line.get("endTime").and_then(Value::as_f64) else { return line.clone() };
            let mut matched = None;
            for (index, range) in ranges.iter().enumerate() {
                let range_start = range.get("startTime").and_then(Value::as_f64).unwrap_or(f64::NAN);
                let range_end = range.get("endTime").and_then(Value::as_f64).unwrap_or(f64::NAN);
                if start < range_end && end > range_start { matched = Some(index); break; }
            }
            let Some(index) = matched else { return line.clone() };
            changed[0] = true;
            let mut decorated = line.clone();
            decorated["isChorus"] = json!(true);
            decorated["chorusEffect"] = json!(range_effects[index]);
            decorated["chorusOrigin"] = json!(origin);
            decorated
        }).collect();
        out["lines"] = json!(new_lines);
    }
    if changed[0] && origin == "source" {
        out["sourceChorusRanges"] = json!(ranges.iter().map(|range| json!({"startTime":range["startTime"],"endTime":range["endTime"]})).collect::<Vec<_>>());
    }
    out
}

fn result_match(lyrics: Value, source: &str, song: &Value, extra: &[(&str, Value)]) -> Value {
    let mut out = json!({
        "lyrics": lyrics,
        "source": source,
        "id": song.get("id").cloned().unwrap_or(Value::Null),
        "song": song,
    });
    if let Some(mid) = song.get("qqMid") { out["qqMid"] = mid.clone(); }
    if let Some(hash) = song.get("kgHash") { out["kgHash"] = hash.clone(); }
    for (key, value) in extra { out[*key] = value.clone(); }
    out
}

fn pure_result(source: &str, song: &Value) -> Value {
    json!({"isPureMusic":true,"source":source,"id":song.get("id").cloned().unwrap_or(Value::Null)})
}

fn is_last_resort(result: &Value) -> bool {
    !result.is_null() && result.get("isPureMusic") != Some(&Value::Bool(true)) && result.get("coverTimingOnly") == Some(&Value::Bool(true))
}

pub struct AutoMatchRunner {
    scenario: AutoMatchScenario,
    sources: HashMap<String, SourceScenario>,
    run: RunState,
    calls: Vec<Value>,
    randoms: Vec<f64>,
    amll_search_used: bool,
}

impl AutoMatchRunner {
    pub fn new(scenario: AutoMatchScenario) -> Self {
        let sources = scenario.sources.clone();
        let randoms = scenario.randoms.clone();
        Self { scenario, sources, run: RunState::default(), calls: Vec::new(), randoms, amll_search_used: false }
    }

    pub fn run(mut self) -> AutoMatchTrace {
        let result = self.match_under_names(&self.scenario.title.clone(), &self.scenario.artist.clone(), self.scenario.duration_ms, self.scenario.album.clone(), true);
        let out_for_now = !self.scenario.sources_settled || self.scenario.fallback_paused;
        let outcome = if !result.is_null() { "found" } else if self.run.answered && !self.run.failed && !out_for_now { "none" } else { "unreached" };
        AutoMatchTrace { result, outcome: outcome.to_string(), calls: self.calls }
    }

    fn source(&self, id: &str) -> SourceScenario {
        self.sources.get(id).cloned().unwrap_or_default()
    }
    fn source_mut(&mut self, id: &str) -> &mut SourceScenario {
        self.sources.entry(id.to_string()).or_default()
    }
    fn offered(&self, id: &str) -> bool {
        self.scenario.provider_candidate.as_ref().is_some_and(|candidate| candidate.provider_id == id) || self.sources.get(id).is_some_and(|source| source.offered)
    }
    fn song_key(&self, source: &str, song: &Value) -> String { identity_of_song(source, song) }

    fn consume_search(&mut self, source: &str, query: &str) -> Option<Vec<Value>> {
        self.calls.push(json!({"type":"search","source":source,"query":query}));
        let outcome = if self.source_mut(source).searches.is_empty() { HostOutcome::Failure } else { self.source_mut(source).searches.remove(0) };
        match outcome {
            HostOutcome::Answer(songs) => {
                self.run.answered = true;
                Some(songs)
            }
            HostOutcome::Failure => {
                self.run.failed = true;
                None
            }
        }
    }

    fn consume_fetch(&mut self, source: &str, song: &Value) -> Option<Value> {
        let key = self.song_key(source, song);
        self.calls.push(json!({"type":"fetch","source":source,"key":key}));
        let outcome = self.source_mut(source).fetches.get_mut(&key).and_then(|answers| if answers.is_empty() { None } else { Some(answers.remove(0)) });
        match outcome {
            Some(HostOutcome::Answer(processed)) => {
                self.run.answered = true;
                if processed.is_null() { None } else { Some(processed) }
            }
            Some(HostOutcome::Failure) => {
                self.run.failed = true;
                None
            }
            None => {
                self.run.answered = true;
                None
            }
        }
    }

    fn match_under_names(&mut self, title: &str, artist: &str, duration_ms: f64, album: Option<String>, first_round: bool) -> Value {
        let initial = self.match_under_artist(title, artist, duration_ms, album.clone(), first_round && self.scenario.retry_without_album);
        let own_words_after_asking = !initial.is_null()
            && initial.get("isPureMusic") != Some(&Value::Bool(true))
            && self.scenario.provider_candidate.as_ref().is_some_and(|candidate| initial.get("source").and_then(Value::as_str) == Some(candidate.provider_id.as_str()))
            && initial.get("source").and_then(Value::as_str).is_some_and(|source| self.source(source).prefers_own_word_timing)
            && self.asks_before_own(initial.get("source").and_then(Value::as_str).unwrap_or_default());
        let mut best = initial;
        if !best.is_null()
            && (best.get("isPureMusic") == Some(&Value::Bool(true)) || best.get("lyrics").and_then(|lyrics| lyrics.get("isWordByWord")) == Some(&Value::Bool(true)))
            && !own_words_after_asking && !is_last_resort(&best)
        {
            return best;
        }
        if let Some(alias) = self.scenario.search_alias.clone() {
            let instrumental = regex::Regex::new(r"(?i)instrumental|\binst\b|off\s*vocal|karaoke|伴奏|カラオケ|インスト").unwrap();
            let drops_instrumental = instrumental.is_match(title) && !instrumental.is_match(&alias.title);
            if alias.title != title && !drops_instrumental {
                let alias_album = alias.album.clone().or(album.clone());
                let result = self.match_under_artist(&alias.title, &alias.artist, duration_ms, alias_album, false);
                if is_last_resort(&result) {
                    if best.is_null() { best = result; }
                } else if !result.is_null()
                    && (best.is_null() || is_last_resort(&best) || (result.get("isPureMusic") != Some(&Value::Bool(true)) && result.get("lyrics").and_then(|lyrics| lyrics.get("isWordByWord")) == Some(&Value::Bool(true))))
                {
                    return result;
                }
            }
        }
        if (!best.is_null() && !is_last_resort(&best)) || self.scenario.alternate_artist.is_none() { return best; }
        let Some(alternate) = self.scenario.alternate_artist.clone() else { return best };
        if alternate == artist { return best; }
        let alternate_match = self.match_under_artist(title, &alternate, duration_ms, album, false);
        if !alternate_match.is_null() && !is_last_resort(&alternate_match) { alternate_match } else if !best.is_null() { best } else { alternate_match }
    }

    fn asks_before_own(&self, own_source: &str) -> bool {
        let order = self.search_order();
        let first = order.iter().find(|source| *source == own_source || self.offered(source));
        first.is_some_and(|first| first != own_source && !self.source(first).lines_only)
    }

    fn search_order(&self) -> Vec<String> {
        let preferred = self.scenario.preferred_source.as_deref().filter(|source| {
            self.scenario.provider_candidate.as_ref().is_some_and(|candidate| candidate.provider_id == *source) || self.offered(source)
        });
        if let Some(only) = &self.scenario.only_source { return vec![only.clone()]; }
        if self.scenario.exact_match_only {
            if let Some(candidate) = &self.scenario.metadata_candidate { return vec![candidate.source.clone()]; }
        }
        if preferred.is_some() {
            build_lyric_source_order(preferred, &self.scenario.source_order.iter().map(String::as_str).collect::<Vec<_>>())
        } else {
            self.scenario.source_order.clone()
        }
    }

    fn match_under_artist(&mut self, title: &str, artist: &str, duration_ms: f64, album: Option<String>, searches_without_album: bool) -> Value {
        let search_query = build_lyric_search_query(Some(title), Some(artist), album.as_deref());
        let albumless_query = build_lyric_search_query(Some(title), Some(artist), None);
        let query_without_album = if searches_without_album && albumless_query != search_query { Some(albumless_query) } else { None };
        let normalized_duration_ms = normalize_lyric_match_duration_ms(duration_ms);
        let target = MatchTarget { title: title.to_string(), artist: artist.to_string(), duration_ms: normalized_duration_ms, album: album.clone() };
        let mut round = RoundState {
            shared_chorus_ranges: Vec::new(), shared_chorus_source: None, shared_chorus_song_id: None,
            best_candidates: HashMap::new(), cover_timing_candidates: HashMap::new(), line_by_line_fallback: None,
        };
        let song_has_lyrics = self.scenario.song_has_lyrics || self.scenario.provider_candidate.as_ref().is_some_and(|candidate| {
            has_own_lyric_answer(candidate.lyrics_result.get("lyrics").unwrap_or(&Value::Null), candidate.lyrics_result.get("isPureMusic").and_then(Value::as_bool).unwrap_or(false))
        });
        let search_order = self.search_order();

        if let Some(provider_candidate) = self.scenario.provider_candidate.clone() {
            let own_lyrics = provider_candidate.lyrics_result.get("lyrics").cloned().unwrap_or(Value::Null);
            let keeps = self.source(&provider_candidate.provider_id).prefers_own_word_timing
                && self.scenario.keep_own_word_timing != Some(false)
                && own_lyrics.get("isWordByWord") == Some(&Value::Bool(true));
            if keeps && !own_lyrics.is_null() {
                let first = search_order.iter().find(|source| **source == provider_candidate.provider_id || self.offered(source)).cloned();
                if let Some(first) = first {
                    if first != provider_candidate.provider_id && !self.source(&first).lines_only {
                        let preferred = self.try_source(&first, &target, &search_query, query_without_album.as_deref(), artist, title, normalized_duration_ms, album.as_deref(), &mut round);
                        if !preferred.is_null()
                            && preferred.get("isPureMusic") != Some(&Value::Bool(true))
                            && preferred.get("lyrics").and_then(|lyrics| lyrics.get("isWordByWord")) == Some(&Value::Bool(true))
                        {
                            return preferred;
                        }
                    }
                }
                return result_match(own_lyrics, &provider_candidate.provider_id, &provider_candidate.song, &[]);
            }
        }

        for source in &search_order {
            let settled = self.try_source(source, &target, &search_query, query_without_album.as_deref(), artist, title, normalized_duration_ms, album.as_deref(), &mut round);
            if !settled.is_null() { return settled; }
        }
        if let Some(fallback) = round.line_by_line_fallback.clone() { return fallback; }

        if !song_has_lyrics {
            for source in &search_order {
                let Some(song) = round.cover_timing_candidates.get(source).cloned() else { continue };
                if let Some(processed) = self.get_processed(source, &song, &round) {
                    if processed.get("isPureMusic").and_then(Value::as_bool).unwrap_or(false) { continue; }
                    let lyrics = processed.get("lyrics").cloned().unwrap_or(Value::Null);
                    if !has_renderable_lyrics(&lyrics) { continue; }
                    let made = self.platform_match(source, &song, &processed, lyrics, &round);
                    let mut result = made;
                    result["coverTimingOnly"] = json!(true);
                    return result;
                }
            }
        }
        Value::Null
    }

    fn try_source(&mut self, source: &str, target: &MatchTarget, search_query: &str, query_without_album: Option<&str>, artist: &str, title: &str, normalized_duration_ms: f64, album: Option<&str>, round: &mut RoundState) -> Value {
        if self.source(source).platform {
            self.try_platform_source(source, target, search_query, query_without_album, artist, title, normalized_duration_ms, album, round)
        } else if source == "amll" {
            self.try_amll_db(target, search_query, normalized_duration_ms, round)
        } else { Value::Null }
    }

    fn get_best_candidate(&mut self, source: &str, target: &MatchTarget, search_query: &str, query_without_album: Option<&str>, artist: &str, title: &str, normalized_duration_ms: f64, album: Option<&str>, round: &mut RoundState) -> Option<Value> {
        if let Some(found) = round.best_candidates.get(source) { return found.clone(); }
        let candidate = self.find_best_candidate(source, target, search_query, query_without_album, artist, title, normalized_duration_ms, album, round);
        round.best_candidates.insert(source.to_string(), candidate.clone());
        candidate
    }

    fn find_best_candidate(&mut self, source: &str, target: &MatchTarget, search_query: &str, query_without_album: Option<&str>, artist: &str, title: &str, normalized_duration_ms: f64, album: Option<&str>, round: &mut RoundState) -> Option<Value> {
        if let Some(provider) = &self.scenario.provider_candidate {
            if provider.provider_id == source { return Some(provider.song.clone()); }
        }
        if !self.offered(source) { return None; }
        let spec = self.source(source);
        let picked = self.scenario.metadata_candidate.as_ref().filter(|candidate| candidate.source == source).cloned();
        if let Some(picked) = &picked {
            if spec.has_known_by_id {
                let key = picked.song_id.to_string().trim_matches('"').to_string();
                return match spec.known_ids.get(&key) {
                    Some(Value::Null) | None => None,
                    Some(song_id) => Some(json!({
                        "id": song_id,
                        "name": title,
                        "artists": if artist.is_empty() { json!([]) } else { json!([{"id":0,"name":artist}]) },
                        "album": {"id":0,"name":album.unwrap_or("")},
                        "durationMs": if normalized_duration_ms.fract() == 0.0 { json!(normalized_duration_ms as i64) } else { json!(normalized_duration_ms) },
                        "sourceRef":{"kind":"online","providerId":source,"mediaId":song_id.to_string()},
                    })),
                };
            }
        }

        let pick_among = |runner: &mut Self, songs: &[Value], round: &mut RoundState| -> Option<Value> {
            if let Some(picked) = &picked {
                let exact = songs.iter().find(|song| is_selected_metadata_candidate(source, song, Some(picked))).cloned();
                if exact.is_some() || runner.scenario.exact_match_only { return exact; }
            }
            let (song, cover_timing) = select_best_candidate(source, songs, target, None);
            if let Some(cover) = cover_timing.clone() {
                round.cover_timing_candidates.entry(source.to_string()).or_insert(cover);
            }
            if song.is_some() || !spec.has_artist_aliases || artist.trim().is_empty() { return song; }
            let near: Vec<Value> = songs.iter().take(AUTO_MATCH_SEARCH_LIMIT).cloned().filter(|song| {
                is_near_alias_candidate(&score_details(target, song, None))
            }).collect();
            if near.is_empty() { return None; }
            let aliases = MatchAliases { artists: spec.artist_aliases.clone() };
            runner.calls.push(json!({"type":"artistAliases","source":source,"songs":near.iter().filter_map(|song| song.get("id").cloned()).collect::<Vec<_>>()}));
            select_best_candidate(source, songs, target, Some(&aliases)).0
        };

        let songs = self.consume_search(source, search_query)?;
        let found = pick_among(self, &songs, round);
        if found.is_some() || query_without_album.is_none() { return found; }
        let songs_without_album = self.consume_search(source, query_without_album?)?;
        pick_among(self, &songs_without_album, round)
    }

    fn get_processed(&mut self, source: &str, song: &Value, round: &RoundState) -> Option<Value> {
        if let Some(provider) = &self.scenario.provider_candidate {
            if provider.provider_id == source && self.song_key(source, &provider.song) == self.song_key(source, song) {
                return Some(provider.lyrics_result.clone());
            }
        }
        let _lent = if self.scenario.provider_candidate.as_ref().and_then(|candidate| candidate.lyrics_result.get("chorusRanges")).and_then(Value::as_array).is_some_and(|ranges| !ranges.is_empty()) {
            self.scenario.provider_candidate.as_ref().and_then(|candidate| candidate.lyrics_result.get("chorusRanges")).and_then(Value::as_array).cloned().unwrap_or_default()
        } else { round.shared_chorus_ranges.clone() };
        self.consume_fetch(source, song)
    }

    fn platform_match(&mut self, source: &str, song: &Value, processed: &Value, lyrics: Value, round: &RoundState) -> Value {
        let resolved = if self.source(source).marks_chorus_on_fetch { lyrics } else {
            self.resolve_matched_lyrics(lyrics, processed, source, song, round)
        };
        result_match(resolved, source, song, &[])
    }

    fn resolve_matched_lyrics(&mut self, lyrics: Value, source_result: &Value, _source: &str, _song: &Value, round: &RoundState) -> Value {
        let has_marks = lyrics.get("lines").and_then(Value::as_array).is_some_and(|lines| lines.iter().any(|line| line.get("isChorus") == Some(&Value::Bool(true))));
        if has_marks { return lyrics; }
        let ranges = source_result.get("chorusRanges").and_then(Value::as_array).cloned().unwrap_or_else(|| round.shared_chorus_ranges.clone());
        if ranges.is_empty() { lyrics } else { apply_chorus_ranges_by_time(&lyrics, &ranges, &mut self.randoms, "source") }
    }

    fn try_platform_source(&mut self, source: &str, target: &MatchTarget, search_query: &str, query_without_album: Option<&str>, artist: &str, title: &str, normalized_duration_ms: f64, album: Option<&str>, round: &mut RoundState) -> Value {
        let lines_only = self.source(source).lines_only;
        if lines_only && round.line_by_line_fallback.is_some() { return Value::Null; }
        let Some(song) = self.get_best_candidate(source, target, search_query, query_without_album, artist, title, normalized_duration_ms, album, round) else { return Value::Null };
        let Some(processed) = self.get_processed(source, &song, round) else { return Value::Null };
        if !lines_only {
            if processed.get("isPureMusic").and_then(Value::as_bool).unwrap_or(false) { return pure_result(source, &song); }
            let ranges = processed.get("chorusRanges").and_then(Value::as_array).cloned().unwrap_or_default();
            if self.source(source).shares_chorus_ranges && !ranges.is_empty() {
                round.shared_chorus_ranges = ranges;
                round.shared_chorus_source = Some(source.to_string());
                round.shared_chorus_song_id = Some(song.get("id").map(|id| if id.is_string() { id.as_str().unwrap().to_string() } else { id.to_string() }).unwrap_or_default());
            }
        }
        let lyrics = processed.get("lyrics").cloned().unwrap_or(Value::Null);
        if !has_renderable_lyrics(&lyrics) { return Value::Null; }
        let made = self.platform_match(source, &song, &processed, lyrics, round);
        let accepts_exact_non_word = self.scenario.exact_match_only && is_selected_metadata_candidate(source, &song, self.scenario.metadata_candidate.as_ref());
        if !lines_only && (made.get("lyrics").and_then(|lyrics| lyrics.get("isWordByWord")) == Some(&Value::Bool(true)) || accepts_exact_non_word || self.scenario.only_source.as_deref() == Some(source)) {
            return made;
        }
        if round.line_by_line_fallback.is_none() { round.line_by_line_fallback = Some(made); }
        Value::Null
    }

    fn amll_fetch(&mut self, platform: &str, song: &Value) -> Option<Value> {
        let ids = get_amll_db_music_ids(platform, song);
        let trace_id = ids.first().cloned().unwrap_or_default();
        self.calls.push(json!({"type":"amllFetch","platform":platform,"id":trace_id,"musicIds":ids.clone()}));
        let keys = ids.into_iter().map(|id| format!("{platform}:{id}")).collect::<Vec<_>>();
        for key in keys {
            if let Some(outcome) = self.scenario.amll_fetches.get(&key).cloned() {
                return match outcome {
                    HostOutcome::Answer(lyrics) => if has_renderable_lyrics(&lyrics) { Some(lyrics) } else { None },
                    HostOutcome::Failure => None,
                };
            }
        }
        None
    }

    fn try_amll_db_candidate(&mut self, platform: &str, song: &Value, round: &RoundState) -> Option<Value> {
        let lyrics = self.amll_fetch(platform, song)?;
        let has_chorus = lyrics.get("lines").and_then(Value::as_array).is_some_and(|lines| lines.iter().any(|line| line.get("isChorus") == Some(&Value::Bool(true))));
        let mut ranges = Vec::new();
        if !has_chorus {
            if let Some(active) = self.scenario.provider_candidate.as_ref().and_then(|candidate| candidate.lyrics_result.get("chorusRanges")).and_then(Value::as_array).filter(|ranges| !ranges.is_empty()) {
                ranges = active.clone();
            } else if platform == "ncm" {
                let id_value = song.get("id").cloned().unwrap_or(Value::Null);
                self.calls.push(json!({"type":"amllPlatformChorus","platform":platform,"id":id_value}));
                let id_text = song.get("id").map(|id| if id.is_string() { id.as_str().unwrap().to_string() } else { id.to_string() }).unwrap_or_default();
                let key = format!("{platform}:{id_text}");
                ranges = self.scenario.amll_platform_chorus.get(&key).cloned().unwrap_or_else(|| round.shared_chorus_ranges.clone());
            }
        }
        let decorated = if ranges.is_empty() { lyrics } else { apply_chorus_ranges_by_time(&lyrics, &ranges, &mut self.randoms, "source") };
        Some(result_match(decorated, "amll", song, &[("matchedLyricsProviderPlatform", json!(platform))]))
    }

    fn select_amll_candidate_from_search(&self, songs: &[Value], target: &MatchTarget) -> Option<Value> {
        select_amll_db_search_candidate(songs, target)
    }

    fn find_amll_db_search_candidate(&mut self, target: &MatchTarget, search_query: &str) -> Option<Value> {
        if target.title.trim().is_empty() || target.artist.trim().is_empty() { return None; }
        if self.run.amll_db_searched || self.amll_search_used { return None; }
        self.run.amll_db_searched = true;
        self.amll_search_used = true;
        self.calls.push(json!({"type":"amllSearch","query":search_query}));
        match self.scenario.amll_search.clone()? {
            HostOutcome::Answer(songs) => self.select_amll_candidate_from_search(&songs, target),
            HostOutcome::Failure => {
                self.run.failed = true;
                None
            }
        }
    }

    fn try_amll_db(&mut self, target: &MatchTarget, search_query: &str, normalized_duration_ms: f64, round: &mut RoundState) -> Value {
        let mut line_fallback: Option<Value> = None;
        let mut probe = |runner: &mut Self, platform: &str, song: &Value, fits: bool, round: &RoundState| -> Option<Value> {
            let found = runner.try_amll_db_candidate(platform, song, round)?;
            if fits && !fits_song_duration(&found["lyrics"], normalized_duration_ms) { return None; }
            if found.get("lyrics").and_then(|lyrics| lyrics.get("isWordByWord")) != Some(&Value::Bool(true)) {
                if line_fallback.is_none() { line_fallback = Some(found.clone()); }
            }
            Some(found)
        };
        let mut platform_candidate_has_lyrics = false;

        if self.scenario.metadata_candidate.as_ref().is_some_and(|candidate| candidate.source == "qq") {
            if let Some(qq_candidate) = self.get_best_candidate("qq", target, search_query, None, &target.artist, &target.title, normalized_duration_ms, target.album.as_deref(), round) {
                if is_selected_metadata_candidate("qq", &qq_candidate, self.scenario.metadata_candidate.as_ref()) {
                    let result = probe(self, "qq", &qq_candidate, false, round);
                    if result.as_ref().is_some_and(|result| result.get("lyrics").and_then(|lyrics| lyrics.get("isWordByWord")) == Some(&Value::Bool(true))) { return result.unwrap(); }
                    platform_candidate_has_lyrics |= result.is_some();
                }
            }
        }

        if let Some(netease_candidate) = self.get_best_candidate("netease", target, search_query, None, &target.artist, &target.title, normalized_duration_ms, target.album.as_deref(), round) {
            let result = probe(self, "ncm", &netease_candidate, false, round);
            if result.as_ref().is_some_and(|result| result.get("lyrics").and_then(|lyrics| lyrics.get("isWordByWord")) == Some(&Value::Bool(true))) { return result.unwrap(); }
            platform_candidate_has_lyrics |= result.is_some();
        }
        if platform_candidate_has_lyrics {
            return line_fallback.unwrap_or(Value::Null);
        }
        let Some(searched) = self.find_amll_db_search_candidate(target, search_query) else { return line_fallback.unwrap_or(Value::Null) };
        let Some(platform) = searched.get("amllDbPlatform").and_then(Value::as_str).map(str::to_string) else { return line_fallback.unwrap_or(Value::Null) };
        let result = probe(self, &platform, &searched, true, round);
        if result.as_ref().is_some_and(|result| result.get("lyrics").and_then(|lyrics| lyrics.get("isWordByWord")) == Some(&Value::Bool(true))) { return result.unwrap(); }
        line_fallback.unwrap_or(Value::Null)
    }
}

pub fn run_auto_match_scenario(scenario: AutoMatchScenario) -> AutoMatchTrace {
    AutoMatchRunner::new(scenario).run()
}

pub fn build_kugou_query_for_fixture(keyword: &str) -> String { build_kugou_lyric_search_query(keyword) }
