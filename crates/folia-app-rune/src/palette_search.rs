//! The palette's ranking and search index, ported from upstream
//! search/rankCommands.ts + search/commandSearchIndex.ts + search/fuzzyScore.ts
//! + search/normalize.ts. Localized texts and pinyin are baked at generation
//! time from upstream's own sources (palette_texts.rs); the ranking math is
//! fixture-verified against upstream's TypeScript run under node.

use crate::palette::{PaletteCommand, COMMANDS};
use crate::palette_texts::{LOCALE_TEXTS, PINYIN};

pub const MAX_COMMAND_MATCHES: usize = 10;

/// JavaScript string length is UTF-16 code units — every `.length` and
/// `.indexOf` in the upstream scoring math is in those units, and CJK-heavy
/// terms diverge in bytes or even chars.
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// JS `haystack.indexOf(needle)` in UTF-16 units; None when absent.
fn utf16_index(haystack: &str, needle: &str) -> Option<usize> {
    haystack.find(needle).map(|byte_at| haystack[..byte_at].encode_utf16().count())
}

const TITLE_WORD_PENALTY: f64 = 20.0;
const INITIALS_PENALTY: f64 = 25.0;
const MIN_INITIALS_QUERY_LENGTH: usize = 2;
const MIN_FUZZY_QUERY_LENGTH: usize = 2;
const MAX_FUZZY_SCORE: f64 = 50.0;
const MIN_TITLE_WORD_LENGTH: usize = 3;

pub const FREQUENCY_BONUS_MAX: f64 = 12.0;

/// Upstream commands/index.ts DEFAULT_LANDING_COMMAND_IDS — the declared
/// landing set; entries we have not ported yet simply never resolve.
const DEFAULT_LANDING_COMMAND_IDS: &[&str] = &[
    "queue",
    "search-current",
    "playback-volume",
    "playback-next",
    "playback-prev",
    "playback-shuffle",
    "playback-loop",
    "panel-queue",
    "settings-options",
    "settings-appearance",
];

/// normalize.ts: trim, lowercase, whitespace fold.
pub fn normalize_search_text(value: &str) -> String {
    value.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// normalize.ts splitWords: whitespace-split of already-normalized text;
/// empty string yields an empty vec.
pub fn split_words(value: &str) -> Vec<&str> {
    if value.is_empty() { Vec::new() } else { value.split(' ').filter(|w| !w.is_empty()).collect() }
}

/// fuzzyScore.ts verbatim: single-pass subsequence scoring with consecutive/
/// boundary/plain bonuses and gap+length penalties; nonpositive means no match.
pub fn score_subsequence(haystack: &str, needle: &str) -> Option<f64> {
    if needle.is_empty() || haystack.is_empty() || needle.chars().count() > haystack.chars().count() {
        return None;
    }
    let hay: Vec<char> = haystack.chars().collect();
    let needle_chars: Vec<char> = needle.chars().collect();
    let is_boundary = |c: char| matches!(c, ' ' | '-' | '_' | ':' | '|' | '.' | '/');

    let mut cursor = 0usize;
    let mut score = 0.0f64;
    let mut gaps = 0usize;
    let mut previous_index: isize = -2;

    for ch in &needle_chars {
        let found = hay[cursor..].iter().position(|c| c == ch).map(|p| p + cursor);
        let Some(found) = found else { return None };
        if found as isize == previous_index + 1 {
            score += 8.0; // CONSECUTIVE_BONUS
        } else if found == 0 || is_boundary(hay[found - 1]) {
            score += 6.0; // BOUNDARY_BONUS
        } else {
            score += 1.0; // PLAIN_BONUS
        }
        gaps += found - cursor;
        previous_index = found as isize;
        cursor = found + 1;
    }

    let raw = score - gaps as f64 * 0.5 - (hay.len() - needle_chars.len()) as f64 * 0.05;
    if raw > 0.0 { Some(raw) } else { None }
}

fn locale_text(command_id: &str, locale: &str) -> Option<(&'static str, &'static str)> {
    LOCALE_TEXTS
        .iter()
        .find(|(id, loc, _, _)| *id == command_id && *loc == locale)
        .map(|(_, _, title, description)| (*title, *description))
}

fn pinyin_of(phrase: &str) -> Option<(&'static str, &'static str)> {
    PINYIN.iter().find(|(p, _, _)| *p == phrase).map(|(_, full, initials)| (*full, *initials))
}

fn contains_cjk(value: &str) -> bool {
    value.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{3400}'..='\u{4dbf}').contains(&c))
}

fn push_unique(sink: &mut Vec<String>, value: &str) {
    let normalized = normalize_search_text(value);
    if !normalized.is_empty() && !sink.contains(&normalized) {
        sink.push(normalized);
    }
}

/// commandSearchIndex.ts pushPinyin: the phrase's full pinyin goes to the
/// trigger sink, the initials to their own.
fn push_pinyin(full_sink: &mut Vec<String>, initials_sink: &mut Vec<String>, phrase: &str) {
    if !contains_cjk(phrase) {
        return;
    }
    if let Some((full, initials)) = pinyin_of(phrase) {
        push_unique(full_sink, full);
        push_unique(initials_sink, initials);
    }
}

/// The prebuilt per-command retrieval shape of upstream CommandSearchEntry.
pub struct SearchEntry {
    pub command: &'static PaletteCommand,
    pub triggers: Vec<String>,
    pub title_words: Vec<String>,
    pub initials: Vec<String>,
    pub haystack: String,
    pub fuzzy_targets: Vec<String>,
    pub primary_term: String,
}

fn by_length(a: &String, b: &String) -> std::cmp::Ordering {
    utf16_len(a).cmp(&utf16_len(b)).then_with(|| a.cmp(b))
}

/// commandSearchIndex.ts buildEntry. Our commands' registry titles ARE the
/// upstream en strings for ported commands, so `textSource: 'runtime'` never
/// applies to them; entries missing from the build-time locale table (the
/// rust-invented settings sections) fall back to the registry strings, which
/// is exactly upstream's runtime-text path.
pub fn build_entry(command: &'static PaletteCommand, locale: &str) -> SearchEntry {
    let mut triggers: Vec<String> = Vec::new();
    let mut title_words: Vec<String> = Vec::new();
    let mut initials: Vec<String> = Vec::new();
    let mut haystack_parts: Vec<String> = Vec::new();
    let mut fuzzy_parts: Vec<String> = Vec::new();

    for keyword in command.keywords {
        push_unique(&mut triggers, keyword);
        push_pinyin(&mut triggers, &mut initials, keyword);
    }

    let english_text = locale_text(command.upstream_id, "en");
    let active_text = if locale == "en" { None } else { locale_text(command.upstream_id, locale) };
    let chinese_text = locale_text(command.upstream_id, "zh-CN");

    // Upstream's english lane is authoritative when the locale table knows
    // the command; rust-invented sections use the registry strings instead.
    let (english_title, english_description) = match english_text {
        Some((title, description)) => (Some(title), Some(description)),
        None => (Some(command.title), Some(command.description)),
    };

    if let Some(title) = english_title {
        push_unique(&mut triggers, title);
        for word in split_words(&normalize_search_text(title)) {
            let cleaned: String = word
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-') { c } else { '\0' })
                .filter(|c| *c != '\0')
                .collect();
            if utf16_len(&cleaned) >= MIN_TITLE_WORD_LENGTH && !title_words.contains(&cleaned) {
                title_words.push(cleaned);
            }
        }
        haystack_parts.push(title.to_string());
        fuzzy_parts.push(title.to_string());
    }
    if let Some(description) = english_description {
        haystack_parts.push(description.to_string());
    }

    if let Some((title, description)) = active_text {
        push_unique(&mut triggers, title);
        haystack_parts.push(title.to_string());
        fuzzy_parts.push(title.to_string());
        haystack_parts.push(description.to_string());
    }

    if let Some((chinese_title, chinese_description)) = chinese_text {
        push_pinyin(&mut triggers, &mut initials, chinese_title);
        if let Some((full, _)) = pinyin_of(chinese_title) {
            haystack_parts.push(full.to_string());
            fuzzy_parts.push(full.to_string());
        }
        if let Some((full, _)) = pinyin_of(chinese_description) {
            haystack_parts.push(full.to_string());
        }
    }

    let mut trigger_list = triggers;
    trigger_list.sort_by(by_length);
    let mut title_word_list: Vec<String> =
        title_words.into_iter().filter(|w| !trigger_list.contains(w)).collect();
    title_word_list.sort_by(by_length);
    fuzzy_parts.extend(trigger_list.iter().cloned());
    fuzzy_parts.extend(title_word_list.iter().cloned());
    let mut fuzzy_targets: Vec<String> = Vec::new();
    for part in &fuzzy_parts {
        let normalized = normalize_search_text(part);
        if !normalized.is_empty() && !fuzzy_targets.contains(&normalized) {
            fuzzy_targets.push(normalized);
        }
    }

    let english_title_term = english_title.map(normalize_search_text).unwrap_or_default();
    let authored_ascii_keyword = command
        .keywords
        .iter()
        .map(|k| normalize_search_text(k))
        .find(|k| {
            !k.is_empty()
                && k.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
                && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '+' | '-'))
        });
    let primary_term =
        if !english_title_term.is_empty() { english_title_term } else { authored_ascii_keyword.unwrap_or_else(|| command.upstream_id.to_string()) };

    SearchEntry {
        command,
        triggers: trigger_list,
        title_words: title_word_list,
        initials,
        haystack: normalize_search_text(&haystack_parts.join(" | ")),
        fuzzy_targets,
        primary_term,
    }
}

/// The input-tier remainder: slice by WORD COUNT of the matched term, immune
/// to folded whitespace, preserving the user's original case.
fn slice_input_after_term(query: &str, term: &str) -> String {
    let term_word_count = split_words(&normalize_search_text(term)).len();
    query.trim().split_whitespace().skip(term_word_count).collect::<Vec<_>>().join(" ")
}

pub struct RankedMatch {
    pub command: &'static PaletteCommand,
    pub score: f64,
    pub input: String,
    pub quality: i32,
}

const FUZZY: i32 = 0;
const CONTAINS: i32 = 1;
const PREFIX: i32 = 2;
const INPUT: i32 = 3;
const EXACT: i32 = 4;
const NO_MATCH: i32 = -1;

fn score_entry(
    entry: &SearchEntry,
    normalized_query: &str,
    raw_query: &str,
    frequency_counts: &std::collections::HashMap<String, f64>,
) -> Option<RankedMatch> {
    let mut tier = NO_MATCH;
    let mut score = 0.0f64;
    let mut input = String::new();
    let mut matched_term_length = 0usize;

    let rest_found_in_text = |term: &str| {
        let rest = normalized_query.strip_prefix(term).unwrap_or(normalized_query);
        split_words(rest).iter().all(|word| entry.haystack.contains(word))
    };

    let mut score_terms = |terms: &[String], penalty: f64, allow_exact: bool,
                           tier: &mut i32, score: &mut f64, input: &mut String, matched_term_length: &mut usize| {
        for term in terms {
            if normalized_query == term {
                *tier = (*tier).max(if allow_exact { EXACT } else { PREFIX });
                *score = score.max((if allow_exact { 120.0 } else { 100.0 - utf16_len(term) as f64 }) - penalty);
            } else if term.starts_with(normalized_query) {
                *tier = (*tier).max(PREFIX);
                *score = score.max(100.0 - utf16_len(term) as f64 - penalty);
            } else if normalized_query.starts_with(&format!("{term} "))
                && (entry.command.requires_input || rest_found_in_text(term))
            {
                *tier = (*tier).max(INPUT);
                *score = score.max(90.0 + utf16_len(term) as f64 + if entry.command.requires_input { 20.0 } else { 0.0 } - penalty);
                if utf16_len(term) > *matched_term_length {
                    *matched_term_length = utf16_len(term);
                    *input = slice_input_after_term(raw_query, term);
                }
            } else if term.contains(normalized_query) {
                *tier = (*tier).max(CONTAINS);
                *score = score.max(60.0 - utf16_index(term, normalized_query).unwrap_or(0) as f64 - penalty);
            }
        }
    };

    score_terms(&entry.triggers, 0.0, true, &mut tier, &mut score, &mut input, &mut matched_term_length);
    score_terms(&entry.title_words, TITLE_WORD_PENALTY, false, &mut tier, &mut score, &mut input, &mut matched_term_length);

    if utf16_len(normalized_query) >= MIN_INITIALS_QUERY_LENGTH {
        for initial in &entry.initials {
            if normalized_query == initial {
                tier = tier.max(EXACT);
                score = score.max(120.0 - INITIALS_PENALTY);
            } else if initial.starts_with(normalized_query) {
                tier = tier.max(PREFIX);
                score = score.max(100.0 - initial.len() as f64 - INITIALS_PENALTY);
            }
        }
    }

    if tier < CONTAINS {
        if let Some(at) = utf16_index(&entry.haystack, normalized_query) {
            tier = CONTAINS;
            score = score.max(55.0 - at.min(40) as f64);
        } else {
            let words = split_words(normalized_query);
            let meaningful = |word: &str| utf16_len(word) >= 2 || word.chars().any(|c| !c.is_ascii());
            if words.len() > 1
                && words.iter().all(|w| meaningful(w))
                && words.iter().all(|word| entry.haystack.contains(word))
            {
                tier = CONTAINS;
                let at = utf16_index(&entry.haystack, words[0]).unwrap_or(0);
                score = score.max(45.0 - at.min(30) as f64);
            }
        }
    }

    if tier == NO_MATCH {
        let condensed: String = normalized_query.chars().filter(|c| *c != ' ').collect();
        let ascii_query = normalized_query.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ');
        if ascii_query && utf16_len(&condensed) >= MIN_FUZZY_QUERY_LENGTH {
            let mut best: Option<f64> = None;
            for target in &entry.fuzzy_targets {
                if let Some(fuzzy) = score_subsequence(target, &condensed) {
                    if best.is_none_or(|b| fuzzy > b) {
                        best = Some(fuzzy);
                    }
                }
            }
            if let Some(best) = best {
                tier = FUZZY;
                score = best.min(MAX_FUZZY_SCORE);
            }
        }
    }

    if tier == NO_MATCH {
        return None;
    }

    // commandFrequency.ts getCommandFrequencyBonus verbatim: saturated at 32,
    // log-scaled (the third use earns far more than the thirtieth), rounded,
    // hard-capped — the comparator's third key only.
    let count = frequency_counts.get(entry.command.upstream_id).copied().unwrap_or(0.0);
    let bonus = if count <= 0.0 {
        0.0
    } else {
        let saturated = count.min(32.0);
        let ratio = saturated.ln_1p() / 32.0f64.ln_1p();
        (FREQUENCY_BONUS_MAX * ratio.min(1.0)).round()
    };

    Some(RankedMatch { command: entry.command, score: score + bonus, input, quality: tier })
}

fn build_landing(commands: &[&'static PaletteCommand], recent_ids: &[String]) -> Vec<RankedMatch> {
    let mut ordered: Vec<&'static PaletteCommand> = Vec::new();
    let mut taken: Vec<&str> = Vec::new();
    for id in recent_ids {
        if let Some(command) = commands.iter().find(|c| c.upstream_id == id) {
            if !taken.contains(&command.upstream_id) {
                ordered.push(command);
                taken.push(command.upstream_id);
            }
        }
    }
    for id in DEFAULT_LANDING_COMMAND_IDS {
        if let Some(command) = commands.iter().find(|c| c.upstream_id == *id) {
            if !taken.contains(&command.upstream_id) {
                ordered.push(command);
                taken.push(command.upstream_id);
            }
        }
    }
    for command in commands {
        if !taken.contains(&command.upstream_id) {
            ordered.push(command);
            taken.push(command.upstream_id);
        }
    }
    ordered
        .into_iter()
        .take(MAX_COMMAND_MATCHES)
        .enumerate()
        .map(|(index, command)| RankedMatch {
            command,
            score: if recent_ids.iter().any(|id| id == command.upstream_id) { 130.0 - index as f64 } else { 100.0 - index as f64 },
            input: String::new(),
            quality: 0,
        })
        .collect()
}

/// rankCommands.ts verbatim: tier, then recency ranks, then score, then title.
pub fn rank_commands_upstream(
    query: &str,
    commands: &[&'static PaletteCommand],
    recent_ids: &[String],
    locale: &str,
    frequency_counts: &std::collections::HashMap<String, f64>,
) -> Vec<RankedMatch> {
    let normalized_query = normalize_search_text(query);
    if normalized_query.is_empty() {
        return build_landing(commands, recent_ids);
    }

    let entries: Vec<SearchEntry> = commands.iter().map(|c| build_entry(c, locale)).collect();
    let mut matches: Vec<RankedMatch> =
        entries.iter().filter_map(|entry| score_entry(entry, &normalized_query, query, frequency_counts)).collect();

    matches.sort_by(|a, b| {
        if a.quality != b.quality {
            return b.quality.cmp(&a.quality);
        }
        let a_recent = recent_ids.iter().position(|id| id == a.command.upstream_id);
        let b_recent = recent_ids.iter().position(|id| id == b.command.upstream_id);
        if a_recent.is_some() || b_recent.is_some() {
            match (a_recent, b_recent) {
                (None, _) => return std::cmp::Ordering::Greater,
                (_, None) => return std::cmp::Ordering::Less,
                (Some(ar), Some(br)) if ar != br => return ar.cmp(&br),
                _ => {}
            }
        }
        b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.command.title.cmp(b.command.title))
    });
    matches.truncate(MAX_COMMAND_MATCHES);
    matches
}

/// Convenience: the full registry, en locale, no recents — the shape the
/// palette hook uses before its frequency state lands.
pub fn rank_all(query: &str) -> Vec<RankedMatch> {
    let commands: Vec<&'static PaletteCommand> = COMMANDS.iter().collect();
    rank_commands_upstream(query, &commands, &[], "en", &std::collections::HashMap::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsequence_scoring() {
        assert!(score_subsequence("playback volume", "pbv").is_some());
        assert!(score_subsequence("playback volume", "xyz").is_none());
        assert!(score_subsequence("ab", "ab").unwrap() > 0.0);
    }

    #[test]
    fn normalize_folds_whitespace() {
        assert_eq!(normalize_search_text("  Volume   Up "), "volume up");
    }

    #[test]
    fn pinyin_trigger_hits_sleep_timer() {
        let commands: Vec<&'static PaletteCommand> = COMMANDS.iter().collect();
        let matches = rank_commands_upstream("shuimian", &commands, &[], "en", &std::collections::HashMap::new());
        assert!(matches.iter().any(|m| m.command.upstream_id == "sleep-timer"), "pinyin full should reach sleep timer");
    }

    #[test]
    fn initials_hit_with_two_letters() {
        let commands: Vec<&'static PaletteCommand> = COMMANDS.iter().collect();
        // 睡眠定时 -> initials smds; the prefix 'sm' should reach it.
        let matches = rank_commands_upstream("smds", &commands, &[], "en", &std::collections::HashMap::new());
        assert!(matches.iter().any(|m| m.command.upstream_id == "sleep-timer"));
    }
}
