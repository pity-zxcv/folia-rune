//! Port of the decision layer of `utils/lyrics/lyricMatchSources.ts` — the manual candidate
//! probe the lyric match window runs. The IO is the host's (provider search, AMLL DB
//! transport, alias fetching); what is here is exactly what upstream decides around it:
//! the AMLL probe's query iteration (stop at the first answer, a failure aborts rather than
//! falling through), the window's ranking pass, and when the artist-alias pass runs at all.

use serde_json::Value;

use crate::match_score::{MatchTarget, calculate_match_score, calculate_match_score_details};

/// `AMLL_DB_SEARCH_PAGE_SIZE`.
pub const AMLL_DB_SEARCH_PAGE_SIZE: u32 = 50;
/// `AMLL_DB_MAX_RESULTS`.
pub const AMLL_DB_MAX_RESULTS: usize = 20;
/// `MATCH_WINDOW_SEARCH_LIMIT`.
pub const MATCH_WINDOW_SEARCH_LIMIT: u32 = 50;

/// What the host's AMLL DB search answered for one query of `buildAmllDbSearchQueries`.
pub enum AmllProbeAnswer {
    /// Songs found (already converted through `toAmllDbSongResults`).
    Found(Vec<Value>),
    /// An empty list: nothing there for this query — the probe tries the next.
    Empty,
    /// Not searched (a rate limit, a server error, the network): not "nothing there".
    Failed,
}

/// `searchAmllDbLyricCandidates`'s per-query decision verbatim: queries are tried in
/// `buildAmllDbSearchQueries` order and the first answer stops the probe; a failure throws
/// (upstream: "请求失败时直接停止，不再发兜底请求" — no fallback request is made).
#[derive(Debug, PartialEq)]
pub enum AmllProbeStep {
    /// Ask the host for the query at this index of buildAmllDbSearchQueries.
    Ask(usize),
    /// The probe is done: these candidates, score-sorted and capped at AMLL_DB_MAX_RESULTS.
    Done(Vec<Value>),
    /// The probe is done with nothing: every query answered empty.
    Exhausted,
    /// A search failed: the probe stops here, the error surfaces upstream-style.
    Aborted,
}

/// The probe state machine: feed it each answer, it says what happens next.
pub struct AmllProbe {
    query_count: usize,
    next: usize,
    target: MatchTarget,
}

impl AmllProbe {
    /// `query_count` is the length of `buildAmllDbSearchQueries(query)` for the typed words.
    pub fn new(query_count: usize, target: MatchTarget) -> Self {
        Self { query_count, next: 0, target }
    }

    pub fn begin(&mut self) -> AmllProbeStep {
        if self.next < self.query_count {
            let at = self.next;
            self.next += 1;
            AmllProbeStep::Ask(at)
        } else {
            AmllProbeStep::Exhausted
        }
    }

    pub fn answer(&mut self, answer: AmllProbeAnswer) -> AmllProbeStep {
        match answer {
            AmllProbeAnswer::Failed => AmllProbeStep::Aborted,
            AmllProbeAnswer::Found(candidates) if !candidates.is_empty() => {
                AmllProbeStep::Done(sort_by_match_score(candidates, &self.target, None, true))
            }
            _ => self.begin(),
        }
    }
}

/// `sortByMatchScore` verbatim: descending match score; `cap` applies the AMLL probe's
/// max-results slice (the window's own ranking is uncapped).
pub fn sort_by_match_score(
    songs: Vec<Value>,
    target: &MatchTarget,
    aliases: Option<&crate::match_score::MatchAliases>,
    cap: bool,
) -> Vec<Value> {
    let mut scored: Vec<(i64, Value)> = songs
        .into_iter()
        .map(|song| {
            let score = match aliases {
                Some(aliases) => {
                    calculate_match_score_details(target, &song, crate::match_score::MatchScorePurpose::Metadata, Some(aliases)).score
                }
                None => calculate_match_score(target, &song),
            };
            (score, song)
        })
        .collect();
    // JS Array.prototype.sort is stable in modern engines; rust's sort_by is stable too.
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<Value> = scored.into_iter().map(|(_, song)| song).collect();
    if cap {
        out.truncate(AMLL_DB_MAX_RESULTS);
    }
    out
}

/// The near-alias filter of `searchLyricMatchResults` verbatim: aliases are asked only for
/// candidates whose title and length match while the artist does not — and only when the
/// source lists artist aliases at all and the target names an artist.
pub fn near_alias_candidates(songs: &[Value], target: &MatchTarget) -> Vec<Value> {
    if target.artist.trim().is_empty() {
        return Vec::new();
    }
    songs
        .iter()
        .filter(|song| {
            let details = calculate_match_score_details(target, song, crate::match_score::MatchScorePurpose::Metadata, None);
            // isNearAliasCandidate: durationMatched === true && titleMatched && !artistMatched.
            details.duration_matched == Some(true) && details.title_matched && !details.artist_matched
        })
        .cloned()
        .collect()
}

/// The chorus-decoration decision of `fetchAmllDbCandidateLyrics` verbatim: only NetEase's
/// ranges were ever asked for (a QQ lyric's chorus comes with QQ's own fetch), and only when
/// the lyric marks no chorus itself.
pub fn amll_chorus_ranges_needed(platform: &str, lyric_has_chorus_markers: bool) -> bool {
    platform == "ncm" && !lyric_has_chorus_markers
}

/// `amllDbPlatformSource`: the lyric source of the online platform AMLL DB keeps a lyric
/// under, by AMLL DB's name for it.
pub fn amll_db_platform_source(platform: &str) -> Option<&'static str> {
    match platform {
        "ncm" => Some("netease"),
        "qq" => Some("qq"),
        _ => None,
    }
}
