//! The listener's lyric line rules, ported from upstream
//! `src/utils/lyrics/lyricLineRules.ts` (+ `filtering.ts` for written rules).
//! A line goes when any enabled rule matches its full text. Rules are applied
//! where lyrics are shown, never at parse time; interludes are rebuilt around
//! the survivors afterwards.

use folia_core::{Line, Lyrics};
use serde::{Deserialize, Serialize};

use crate::words;

/// Upstream LYRIC_LINE_PRESETS, verbatim.
pub const PRESETS: &[(&str, &[&str])] = &[
    ("copyright", &["版权所有", "未经许可", "未经授权", "不得翻唱", "禁止翻唱", "侵权必究", "all rights reserved", "copyright", "©", "℗"]),
    ("lyricSource", &["歌词贡献者", "翻译贡献者", "歌词来源", "歌词来自", "歌词提供", "歌词制作", "歌词校对", "lrc by"]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleShape {
    Starts,
    Contains,
    Whole,
    Ends,
    Preset,
    Written,
}

/// Upstream LyricLineRule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LineRule {
    pub id: String,
    pub on: bool,
    pub shape: RuleShape,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colon: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edges_only: Option<bool>,
}

impl Default for LineRule {
    fn default() -> Self {
        Self { id: String::new(), on: false, shape: RuleShape::Contains, text: String::new(), colon: None, edges_only: None }
    }
}

/// Upstream foldWidth: full-width ASCII (ＯＰ：) folded to ASCII one char for
/// one, so match positions are unchanged.
pub fn fold_width(text: &str) -> String {
    text.chars().map(|ch| if ('\u{ff01}'..='\u{ff5e}').contains(&ch) { char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch) } else { ch }).collect()
}

/// A line as a rule tests it: written rules see it raw, the rest width-folded.
fn as_rule_sees(shape: RuleShape, text: &str) -> String {
    if shape == RuleShape::Written { text.to_owned() } else { fold_width(text) }
}

/// Upstream lyricLineRuleWords: one word per line of the rule text, trimmed,
/// blank dropped, deduplicated in first-seen order.
pub fn rule_words(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for word in text.split('\n').map(str::trim).filter(|word| !word.is_empty()) {
        if !seen.iter().any(|existing| existing == word) {
            seen.push(word.to_owned());
        }
    }
    seen
}

fn escape_regex(text: &str) -> String {
    regex::escape(text)
}

fn compile_js_pattern(pattern: &str) -> Option<fancy_regex::Regex> {
    let normalized = pattern.trim();
    if normalized.is_empty() {
        return None;
    }
    fancy_regex::Regex::new(normalized).ok()
}

/// Upstream compileLyricLineRule: null when the rule removes nothing. Word
/// rules match case-insensitively with the line width-folded; written rules
/// compile as the legacy single expression did.
///
/// DOCUMENTED DIVERGENCE: JS regex semantics are approximated with
/// fancy-regex — lookarounds and backreferences work, but JS-specific corner
/// syntax (unicode property escapes with `u` flag semantics, named group
/// edge cases) may compile differently or fail. Word-shaped rules are exact.
pub fn compile_rule(rule: &LineRule) -> Option<fancy_regex::Regex> {
    if rule.shape == RuleShape::Written {
        return compile_js_pattern(&rule.text);
    }
    if rule.shape == RuleShape::Preset {
        let words = PRESETS.iter().find(|(id, _)| *id == rule.text)?.1;
        let body = words.iter().map(|word| escape_regex(&fold_width(word))).collect::<Vec<_>>().join("|");
        return fancy_regex::RegexBuilder::new(&body).case_insensitive(true).build().ok();
    }
    let mut words = rule_words(&fold_width(&rule.text));
    if words.is_empty() {
        return None;
    }
    // Longest first: of two words at one place the longer wins the match.
    words.sort_by_key(|word| std::cmp::Reverse(word.len()));
    let body = format!("(?:{})", words.iter().map(|word| escape_regex(word)).collect::<Vec<_>>().join("|"));
    let pattern = match rule.shape {
        RuleShape::Starts => format!(r"^\s*{body}{}", if rule.colon == Some(true) { r"\s*[:：]" } else { "" }),
        RuleShape::Whole => format!(r"^\s*{body}\s*$"),
        RuleShape::Ends => format!(r"{body}\s*$"),
        _ => body,
    };
    fancy_regex::RegexBuilder::new(&pattern).case_insensitive(true).build().ok()
}

/// Upstream isMidSongLine: after the first quarter and before the last tenth
/// of the song's (interlude-less) lines.
pub fn is_mid_song_line(index: usize, total: usize) -> bool {
    index >= (total as f64 / 4.0).ceil() as usize && index < total.saturating_sub((total as f64 / 10.0).ceil() as usize)
}

/// One enabled rule that compiles, upstream CompiledLyricLineRule.
pub struct CompiledRule {
    pub rule: LineRule,
    pub regex: fancy_regex::Regex,
}

/// Upstream compileLyricLineRules.
pub fn compile_rules(rules: &[LineRule]) -> Vec<CompiledRule> {
    rules.iter().filter(|rule| rule.on).filter_map(|rule| compile_rule(rule).map(|regex| CompiledRule { rule: rule.clone(), regex })).collect()
}

/// Whether one rule removes the line at `index` of `total`.
pub(crate) fn rule_hits(compiled: &CompiledRule, text: &str, index: usize, total: usize) -> bool {
    if compiled.rule.edges_only == Some(true) && is_mid_song_line(index, total) {
        return false;
    }
    compiled.regex.find(&as_rule_sees(compiled.rule.shape, text)).is_ok_and(|found| found.is_some())
}

/// Upstream matchLyricLines: for each line, the first compiled rule that removes it (if any).
pub fn match_lyric_lines(lines: &[Line], compiled: &[CompiledRule]) -> Vec<Option<LineRule>> {
    let total = lines.len();
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            compiled
                .iter()
                .find(|entry| rule_hits(entry, &line.text, index, total))
                .map(|entry| entry.rule.clone())
        })
        .collect()
}

/// Upstream applyLyricLineRules: lines the rules remove drop, interludes
/// rebuild around what is left. Without rules the lyrics come back unchanged.
pub fn apply_line_rules(lyrics: &Lyrics, compiled: &[CompiledRule]) -> Lyrics {
    if compiled.is_empty() {
        return lyrics.clone();
    }
    let lines: Vec<Line> = lyrics.lines.iter().filter(|line| !line.is_interlude()).cloned().collect();
    let total = lines.len();
    let kept: Vec<Line> = lines
        .into_iter()
        .enumerate()
        .filter(|(index, line)| !compiled.iter().any(|entry| rule_hits(entry, &line.text, *index, total)))
        .map(|(_, line)| line)
        .collect();
    Lyrics { lines: words::insert_interludes(kept), title: lyrics.title.clone(), artist: lyrics.artist.clone(), word_timed: lyrics.word_timed }
}

/// Parses the stored rules JSON — an array of upstream-shaped rule objects.
/// Anything malformed yields no rules, never a failure.
pub fn parse_rules_json(json: &str) -> Vec<LineRule> {
    if json.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str(json).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(shape: RuleShape, text: &str) -> LineRule {
        LineRule { id: "r".into(), on: true, shape, text: text.into(), colon: None, edges_only: None }
    }

    #[test]
    fn width_folding_and_word_rules() {
        assert_eq!(fold_width("ＯＰ：abc"), "OP:abc");
        let compiled = compile_rule(&rule(RuleShape::Starts, "op")).unwrap();
        assert!(compiled.find(&as_rule_sees(RuleShape::Starts, "ＯＰ：歌")).unwrap().is_some());
    }

    #[test]
    fn mid_song_math() {
        // total 20: quarter ceil 5, tenth ceil 2 → mid is 5..18
        assert!(!is_mid_song_line(4, 20));
        assert!(is_mid_song_line(5, 20));
        assert!(is_mid_song_line(17, 20));
        assert!(!is_mid_song_line(18, 20));
    }
}
