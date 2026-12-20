//! The sleep timer, ported from upstream sleepTimerQuery.ts + useSleepTimer.ts.
//! The query parser is fixture-verified against the upstream TypeScript run
//! under node (tests/fixtures/sleeptimer_expected.json); the runtime expiry
//! is upstream's fallback action — pause playback. The quit-app path upstream
//! takes on Electron is a documented deferral: process shutdown belongs to
//! the windowing layer, and pausing is what upstream itself falls back to
//! when quitting fails.

pub const SLEEP_TIMER_MAX_TOTAL_MINUTES: u32 = 999 * 60 + 59;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SleepTimerQuery {
    Enable { total_minutes: u32 },
    Disable,
    Error { code: &'static str },
}

fn normalize_spaces(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The flag strip of upstream parseCommandQuery specialized to the timer's
/// spec (flags on/off with aliases enable/disable, no facets): a leading or
/// trailing `--token` is the flag; anything unrecognized is the draft.
/// Returns (flag, flag_draft, remaining_text).
fn strip_flag(input: &str) -> (Option<&'static str>, Option<String>, String) {
    let aliases = [("on", "on"), ("enable", "on"), ("off", "off"), ("disable", "off")];
    let lookup = |raw: &str| aliases.iter().find(|(name, _)| *name == raw).map(|(_, canonical)| *canonical);

    // Leading: ^\s*--([a-z-]*)(?:\s+|$)
    let trimmed_start = input.trim_start();
    if let Some(rest) = trimmed_start.strip_prefix("--") {
        let token_len = rest.chars().take_while(|c| c.is_ascii_alphabetic() || *c == '-').count();
        let token: String = rest.chars().take(token_len).collect::<String>().to_lowercase();
        let after = &rest[token_len..];
        if after.is_empty() || after.starts_with(char::is_whitespace) {
            let canonical = lookup(&token);
            let draft = if canonical.is_some() { None } else { Some(token) };
            return (canonical, draft, after.trim_start().to_string());
        }
    }
    // Trailing: (^|\s)--([a-z-]*)\s*$
    let trimmed_end = input.trim_end();
    if let Some(pos) = trimmed_end.rfind("--") {
        let before = &trimmed_end[..pos];
        if pos == 0 || before.ends_with(char::is_whitespace) {
            let token: String = trimmed_end[pos + 2..]
                .chars()
                .take_while(|c| c.is_ascii_alphabetic() || *c == '-')
                .collect::<String>()
                .to_lowercase();
            // The whole tail must be the token (the regex anchors at end).
            if token.len() == trimmed_end[pos + 2..].len() {
                let canonical = lookup(&token);
                let draft = if canonical.is_some() { None } else { Some(token) };
                return (canonical, draft, before.trim_end().to_string());
            }
        }
    }
    (None, None, input.to_string())
}

/// parseSleepTimerQuery verbatim: strict positional minutes, one-shot flags.
/// The flag-suggestion distinction (incomplete vs unknown option) collapses
/// here — both reject identically at execute time, and the palette surface
/// that would tell them apart is not ported yet.
pub fn parse_sleep_timer_query(input: &str, configured_total_minutes: u32) -> SleepTimerQuery {
    let (flag, flag_draft, rest) = strip_flag(input);
    if let Some(draft) = flag_draft {
        // Upstream distinguishes a half-typed flag (the palette is offering
        // its completions) from an unknown one — the draft that still
        // prefix-matches a name or alias is 'incomplete-option'.
        let names = ["on", "off", "enable", "disable"];
        let incomplete = !draft.is_empty() && names.iter().any(|name| name.starts_with(draft.as_str()));
        return SleepTimerQuery::Error { code: if incomplete { "incomplete-option" } else { "unknown-option" } };
    }
    let text = normalize_spaces(&rest);

    // A second option token left in the free text conflicts or is unknown.
    let unexpected = text.split_whitespace().find_map(|word| word.strip_prefix("--").map(str::to_lowercase));
    if let Some(option) = unexpected {
        let conflict = (flag == Some("on") && (option == "off" || option == "disable"))
            || (flag == Some("off") && (option == "on" || option == "enable"));
        return SleepTimerQuery::Error { code: if conflict { "conflicting-options" } else { "unknown-option" } };
    }

    let tokens: Vec<&str> = if text.is_empty() { Vec::new() } else { text.split(' ').collect() };
    if flag == Some("off") {
        return if tokens.is_empty() { SleepTimerQuery::Disable } else { SleepTimerQuery::Error { code: "unexpected-minutes" } };
    }
    if tokens.is_empty() {
        return if configured_total_minutes > 0 {
            SleepTimerQuery::Enable { total_minutes: configured_total_minutes }
        } else {
            SleepTimerQuery::Error { code: "duration-required" }
        };
    }
    let positive_integer = !tokens[0].is_empty()
        && tokens[0].chars().all(|c| c.is_ascii_digit())
        && !tokens[0].starts_with('0');
    if tokens.len() != 1 || !positive_integer {
        return SleepTimerQuery::Error { code: "invalid-minutes" };
    }
    let total: u32 = match tokens[0].parse() {
        Ok(value) => value,
        Err(_) => return SleepTimerQuery::Error { code: "minutes-out-of-range" },
    };
    if total > SLEEP_TIMER_MAX_TOTAL_MINUTES {
        return SleepTimerQuery::Error { code: "minutes-out-of-range" };
    }
    SleepTimerQuery::Enable { total_minutes: total }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_matches_upstream() {
        let raw = include_str!("../tests/fixtures/sleeptimer_expected.json");
        let json: serde_json::Value = serde_json::from_str(raw).unwrap();
        for case in json.as_array().unwrap() {
            let input = case["input"].as_str().unwrap();
            let configured = case["configured"].as_u64().unwrap() as u32;
            let expected = &case["result"];
            let actual = parse_sleep_timer_query(input, configured);
            let matches = match (expected, &actual) {
                (serde_json::Value::Object(obj), SleepTimerQuery::Enable { total_minutes }) => {
                    obj.get("ok").and_then(|v| v.as_bool()) == Some(true)
                        && obj.get("action").and_then(|v| v.as_str()) == Some("enable")
                        && obj.get("totalMinutes").and_then(|v| v.as_u64()) == Some(u64::from(*total_minutes))
                }
                (serde_json::Value::Object(obj), SleepTimerQuery::Disable) => {
                    obj.get("ok").and_then(|v| v.as_bool()) == Some(true)
                        && obj.get("action").and_then(|v| v.as_str()) == Some("disable")
                }
                (serde_json::Value::Object(obj), SleepTimerQuery::Error { code }) => {
                    obj.get("ok").and_then(|v| v.as_bool()) == Some(false)
                        && obj.get("code").and_then(|v| v.as_str()) == Some(*code)
                }
                _ => false,
            };
            assert!(matches, "input {input:?} configured {configured}: upstream {expected} vs rust {actual:?}");
        }
    }
}
