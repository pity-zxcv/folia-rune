//! The shared `--flag @facet:value text` dialect of upstream syntax/parse.ts,
//! fixture-verified against the upstream TypeScript run under node
//! (tests/fixtures/syntax_expected.json). The queue command is the first
//! consumer; the parser knows nothing about queues.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCommandQuery {
    /// Resolved flag name after alias lookup.
    pub flag: Option<String>,
    /// Raw flag text when it does not resolve.
    pub flag_draft: Option<String>,
    pub facet_kind: Option<String>,
    pub facet_value: String,
    /// Raw facet text typed so far — empty string for a bare `@`.
    pub facet_draft: Option<String>,
    pub is_bare_facet: bool,
    /// Free text with flag and facet tokens stripped, escapes unwrapped.
    pub text: String,
    /// Everything after the flag token, before facet extraction.
    pub filter_input: String,
}

pub struct SyntaxSpec {
    /// (name, aliases)
    pub flags: &'static [(&'static str, &'static [&'static str])],
    pub facets: &'static [&'static str],
}

fn normalize_spaces(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn lookup_flag(spec: &SyntaxSpec, raw: &str) -> Option<&'static str> {
    spec.flags.iter().find(|(name, aliases)| {
        name.eq_ignore_ascii_case(raw) || aliases.iter().any(|a| a.eq_ignore_ascii_case(raw))
    }).map(|(name, _)| *name)
}

/// JS `input.match(/^\s*--([a-z-]*)(?:\s+|$)/i)` — the token chars are
/// ascii-alpha-and-dash, possibly empty, and must be followed by whitespace
/// or end. Returns (raw_token, consumed_len) of the whole match.
fn leading_flag_token(input: &str) -> Option<(String, usize)> {
    let trimmed_len = input.len() - input.trim_start().len();
    let rest = &input[trimmed_len..];
    let after_dashes = rest.strip_prefix("--")?;
    let token_len = after_dashes
        .chars()
        .take_while(|c| c.is_ascii_alphabetic() || *c == '-')
        .map(char::len_utf8)
        .sum::<usize>();
    let token = &after_dashes[..token_len];
    let after = &after_dashes[token_len..];
    if after.is_empty() {
        // `(?:\s+|$)` — end qualifies, the whole input is consumed.
        return Some((token.to_lowercase(), input.len()));
    }
    if after.chars().next().is_some_and(char::is_whitespace) {
        // consume the trailing whitespace run too: JS match includes it.
        let ws_len = after.len() - after.trim_start().len();
        return Some((token.to_lowercase(), trimmed_len + 2 + token_len + ws_len));
    }
    None
}

/// JS `input.match(/(?:^|\s)--([a-z-]*)\s*$/i)` — returns (raw_token,
/// match_start_index) where the index includes the leading whitespace.
fn trailing_flag_token(input: &str) -> Option<(String, usize)> {
    let trimmed_end_len = input.trim_end().len();
    let head = &input[..trimmed_end_len];
    // find the last `--` such that everything after it is token chars
    let dashes = head.rfind("--")?;
    let token = &head[dashes + 2..];
    if !token.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
        return None;
    }
    // `(?:^|\s)` — the dashes are at the start or right after whitespace.
    if dashes == 0 {
        return Some((token.to_lowercase(), 0));
    }
    let before = head[..dashes].chars().last()?;
    if before.is_whitespace() {
        // match.index is the whitespace position.
        Some((token.to_lowercase(), dashes - before.len_utf8()))
    } else {
        None
    }
}

/// upstream stripFlagToken: leading first, then trailing.
fn strip_flag_token<'a>(spec: &SyntaxSpec, input: &'a str) -> (Option<&'static str>, Option<String>, &'a str) {
    if let Some((raw, consumed)) = leading_flag_token(input) {
        let canonical = lookup_flag(spec, &raw);
        let draft = if canonical.is_some() { None } else { Some(raw) };
        return (canonical, draft, &input[consumed..]);
    }
    if let Some((raw, index)) = trailing_flag_token(input) {
        let canonical = lookup_flag(spec, &raw);
        let draft = if canonical.is_some() { None } else { Some(raw) };
        return (canonical, draft, &input[..index]);
    }
    (None, None, input)
}

/// upstream parseQuotedValue: JSON.parse semantics for double-quoted values —
/// the small subset the dialect produces: escaped quotes/backslashes and
/// plain content. Unquoted or unparseable input degrades upstream's way.
fn parse_quoted_value(raw: &str) -> String {
    if !raw.starts_with('"') {
        return raw.to_string();
    }
    if let Ok(value) = serde_json::from_str::<String>(raw) {
        return value;
    }
    raw[1..].replace("\\\"", "\"").replace("\\\\", "\\")
}

/// The explicit-facet match of upstream: `(^|\s)@(names):(quoted|bare)` with
/// case-insensitive names. Returns (kind_lowercase, raw_value, splice_start,
/// splice_end) positions in `filter`.
fn explicit_facet(spec: &SyntaxSpec, filter: &str) -> Option<(String, String, usize, usize)> {
    let bytes = filter.as_bytes();
    let mut at = 0usize;
    while at < bytes.len() {
        // find next '@' at start or after whitespace
        let rel = filter[at..].find('@')?;
        let pos = at + rel;
        let valid_position = pos == 0 || bytes[..pos].iter().last().is_some_and(|b| ((*b as char).is_whitespace()));
        if !valid_position {
            at = pos + 1;
            continue;
        }
        // try each facet name case-insensitively, longest first to mirror
        // regex alternation ordering semantics for prefix-overlapping names.
        let mut names: Vec<&str> = spec.facets.to_vec();
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        let after_at = &filter[pos + 1..];
        for name in names {
            if after_at.len() >= name.len() && after_at[..name.len()].eq_ignore_ascii_case(name) {
                let rest = &after_at[name.len()..];
                if let Some(value_part) = rest.strip_prefix(':') {
                    // value: quoted `"(?:\\.|[^"\\])*"` or bare `[^\s]*`
                    let (raw_value, value_len) = if value_part.starts_with('"') {
                        let mut i = 1usize;
                        let vb = value_part.as_bytes();
                        while i < vb.len() {
                            if vb[i] == b'\\' {
                                i += 2;
                            } else if vb[i] == b'"' {
                                i += 1;
                                break;
                            } else {
                                i += 1;
                            }
                        }
                        // if unterminated the regex simply fails to match the
                        // quoted alternative and falls to the bare one, which
                        // stops at whitespace — replicate by checking closure.
                        let closed = i <= vb.len() && vb[..i].ends_with(b"\"") && i >= 2;
                        if closed {
                            (&value_part[..i], i)
                        } else {
                            // bare alternative: up to first whitespace
                            let len = value_part.find(char::is_whitespace).unwrap_or(value_part.len());
                            (&value_part[..len], len)
                        }
                    } else {
                        let len = value_part.find(char::is_whitespace).unwrap_or(value_part.len());
                        (&value_part[..len], len)
                    };
                    let splice_start = pos;
                    let splice_end = pos + 1 + name.len() + 1 + value_len;
                    return Some((name.to_lowercase(), raw_value.to_string(), splice_start, splice_end));
                }
            }
        }
        at = pos + 1;
    }
    None
}

/// The shorthand facet `(^|\s)@([^\s]*)` — anything after an at-sign.
fn shorthand_facet(filter: &str) -> Option<(String, usize, usize)> {
    let bytes = filter.as_bytes();
    let mut at = 0usize;
    while at < bytes.len() {
        let rel = filter[at..].find('@')?;
        let pos = at + rel;
        let valid_position = pos == 0 || bytes[..pos].iter().last().is_some_and(|b| ((*b as char).is_whitespace()));
        if valid_position {
            let rest = &filter[pos + 1..];
            let draft_len = rest.find(char::is_whitespace).unwrap_or(rest.len());
            return Some((rest[..draft_len].to_string(), pos, pos + 1 + draft_len));
        }
        at = pos + 1;
    }
    None
}

pub fn parse_command_query(spec: &SyntaxSpec, input: &str) -> ParsedCommandQuery {
    let (flag, flag_draft, rest) = strip_flag_token(spec, input);
    let filter_input = normalize_spaces(rest);

    let mut facet_kind = None;
    let mut facet_value = String::new();
    let mut facet_draft = None;
    let mut is_bare_facet = false;
    let mut text = filter_input.clone();

    if let Some((kind, raw_value, splice_start, splice_end)) = explicit_facet(spec, &filter_input) {
        facet_kind = Some(kind);
        let value = parse_quoted_value(&raw_value);
        facet_value = value.clone();
        facet_draft = Some(value);
        // upstream splices around the token preserving a single joining space.
        text = format!("{} {}", &filter_input[..splice_start], &filter_input[splice_end..]);
    } else if let Some((draft, splice_start, splice_end)) = shorthand_facet(&filter_input) {
        is_bare_facet = draft.is_empty();
        facet_draft = Some(draft);
        text = format!("{} {}", &filter_input[..splice_start], &filter_input[splice_end..]);
    }

    // normalizeSpaces then unwrap the \@ and \- escapes.
    let normalized = normalize_spaces(&text);
    let mut unescaped = String::with_capacity(normalized.len());
    let mut chars = normalized.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek().is_some_and(|n| *n == '@' || *n == '-') {
            unescaped.push(chars.next().unwrap());
        } else {
            unescaped.push(c);
        }
    }

    ParsedCommandQuery {
        flag: flag.map(str::to_string),
        flag_draft,
        facet_kind,
        facet_value,
        facet_draft,
        is_bare_facet,
        text: unescaped,
        filter_input,
    }
}

/// The queue spec of upstream queueQuery.ts verbatim.
pub const QUEUE_SYNTAX_SPEC: SyntaxSpec = SyntaxSpec {
    flags: &[
        ("remove", &["rm", "delete"]),
        ("next", &[]),
        ("end", &[]),
    ],
    facets: &["artist", "album"],
};


// ---------------------------------------------------------------------------
// Completion generation — upstream syntax/format.ts + syntax/suggest.ts.


/// `formatFacetValue` — JSON-quoted when the value has spaces or quotes.
fn format_facet_value(value: &str) -> String {
    if value.contains(|c: char| c.is_whitespace()) || value.contains('"') {
        serde_json::to_string(value).unwrap_or_else(|_| value.to_string())
    } else {
        value.to_string()
    }
}

/// `formatCommandQuery` — round-trips a parsed query back into text.
pub fn format_command_query(
    flag: Option<&str>,
    facet_kind: Option<&str>,
    facet_value: &str,
    text: &str,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(flag) = flag.filter(|flag| !flag.is_empty()) {
        parts.push(format!("--{flag}"));
    }
    if let Some(kind) = facet_kind.filter(|kind| !kind.is_empty()) {
        if !facet_value.is_empty() {
            parts.push(format!("@{kind}:{}", format_facet_value(facet_value)));
        }
    }
    let text = normalize_spaces(text);
    if !text.is_empty() {
        parts.push(text);
    }
    parts.join(" ")
}

/// An unresolved facet draft is not a facet yet, so a flag completion keeps
/// it as free text — upstream `textWithPendingFacet`.
fn text_with_pending_facet(parsed: &ParsedCommandQuery) -> String {
    if parsed.facet_draft.is_some() && parsed.facet_kind.is_none() {
        let draft = if parsed.is_bare_facet {
            "@".to_string()
        } else {
            format!("@{}", parsed.facet_draft.as_deref().unwrap_or(""))
        };
        format!("{draft} {}", parsed.text)
    } else {
        parsed.text.clone()
    }
}

pub struct SyntaxSuggestion {
    pub id: String,
    pub is_flag: bool,
    pub replacement: String,
    pub flag: Option<String>,
    pub facet_kind: Option<String>,
    pub label: Option<String>,
    pub count: Option<usize>,
    pub is_preferred: bool,
}

/// One completable facet value, already grouped by the command.
pub struct SyntaxFacetCandidate {
    pub kind: String,
    pub label: String,
    /// Higher wins when both candidates are equally close to the draft.
    pub weight: usize,
    /// Surfaced first, e.g. the currently playing song's own artist.
    pub is_preferred: bool,
}

fn normalize_draft(value: &str) -> String {
    value.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `buildFlagSuggestions` — flag completions straight from the spec.
pub fn build_flag_suggestions(spec: &SyntaxSpec, parsed: &ParsedCommandQuery) -> Vec<SyntaxSuggestion> {
    let Some(draft_raw) = parsed.flag_draft.as_ref() else { return Vec::new() };
    let draft = normalize_draft(draft_raw);
    spec.flags
        .iter()
        .filter(|(name, aliases)| {
            name.starts_with(draft.as_str())
                || aliases.iter().any(|alias| alias.starts_with(draft.as_str()))
        })
        .map(|(name, _aliases)| SyntaxSuggestion {
            id: format!("flag:{name}"),
            is_flag: true,
            replacement: format_command_query(
                Some(name),
                parsed.facet_kind.as_deref(),
                &parsed.facet_value,
                &text_with_pending_facet(parsed),
            ),
            flag: Some(name.to_string()),
            facet_kind: None,
            label: None,
            count: None,
            is_preferred: false,
        })
        .collect()
}

/// `buildFacetSuggestions` — ranked facet completions over caller candidates.
pub fn build_facet_suggestions(
    parsed: &ParsedCommandQuery,
    candidates: &[SyntaxFacetCandidate],
    limit: usize,
) -> Vec<SyntaxSuggestion> {
    let Some(draft_raw) = parsed.facet_draft.as_ref() else { return Vec::new() };
    let draft = normalize_draft(draft_raw);
    let scoped: Vec<&SyntaxFacetCandidate> = candidates
        .iter()
        .filter(|candidate| parsed.facet_kind.as_ref().is_none_or(|kind| *kind == candidate.kind))
        .collect();
    // Nothing left to complete once the draft already names an exact candidate.
    if parsed.facet_kind.is_some()
        && !parsed.facet_value.is_empty()
        && scoped.iter().any(|candidate| normalize_draft(&candidate.label) == draft)
    {
        return Vec::new();
    }
    let mut filtered: Vec<&SyntaxFacetCandidate> = scoped
        .iter()
        .copied()
        .filter(|candidate| {
            if parsed.is_bare_facet {
                candidate.is_preferred
            } else {
                normalize_draft(&candidate.label).contains(&draft)
            }
        })
        .collect();
    filtered.sort_by(|left, right| {
        if left.is_preferred != right.is_preferred {
            return right.is_preferred.cmp(&left.is_preferred);
        }
        let left_prefix = normalize_draft(&left.label).starts_with(&draft);
        let right_prefix = normalize_draft(&right.label).starts_with(&draft);
        if left_prefix != right_prefix {
            return right_prefix.cmp(&left_prefix);
        }
        right.weight.cmp(&left.weight).then_with(|| left.label.cmp(&right.label))
    });
    filtered
        .into_iter()
        .take(limit)
        .map(|candidate| SyntaxSuggestion {
            id: format!("facet:{}:{}", candidate.kind, normalize_draft(&candidate.label)),
            is_flag: false,
            replacement: format_command_query(
                parsed.flag.as_deref(),
                Some(&candidate.kind),
                &candidate.label,
                &parsed.text,
            ),
            flag: None,
            facet_kind: Some(candidate.kind.clone()),
            label: Some(candidate.label.clone()),
            count: Some(candidate.weight),
            is_preferred: candidate.is_preferred,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_matches_upstream() {
        let raw = include_str!("../tests/fixtures/syntax_expected.json");
        let json: serde_json::Value = serde_json::from_str(raw).unwrap();
        let mut failures = 0;
        for case in json.as_array().unwrap() {
            let input = case["input"].as_str().unwrap();
            let expected = &case["result"];
            let actual = parse_command_query(&QUEUE_SYNTAX_SPEC, input);
            let e = |key: &str| -> Option<String> {
                expected[key].as_str().map(str::to_string)
            };
            let checks = [
                (actual.flag.as_deref().map(str::to_string), e("flag"), "flag"),
                (actual.flag_draft.clone(), e("flagDraft"), "flagDraft"),
                (actual.facet_kind.clone(), e("facetKind"), "facetKind"),
                (Some(actual.facet_value.clone()), e("facetValue"), "facetValue"),
                (actual.facet_draft.clone(), e("facetDraft"), "facetDraft"),
                (Some(actual.is_bare_facet.to_string()), Some(expected["isBareFacet"].as_bool().unwrap().to_string()), "isBareFacet"),
                (Some(actual.text.clone()), e("text"), "text"),
                (Some(actual.filter_input.clone()), e("filterInput"), "filterInput"),
            ];
            for (got, want, field) in checks {
                if got != want {
                    failures += 1;
                    eprintln!("input {input:?} field {field}: upstream {want:?} rust {got:?}");
                }
            }
        }
        assert_eq!(failures, 0);
    }
}
