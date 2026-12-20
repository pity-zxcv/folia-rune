//! Legacy lyric-filter expression helpers from upstream `filtering.ts`.

use serde_json::{Map, Value, json};

pub const LYRIC_FILTER_REGEX_EXAMPLE: &str = "^(?=.*[：:（）()])(?=.*(?:词|曲|制作|发行)).*$";

fn normalize_filter_pattern(pattern: Option<&Value>) -> String {
    pattern.and_then(Value::as_str).unwrap_or("").trim().to_owned()
}

fn javascript_regex_error(pattern: &str) -> Option<String> {
    if fancy_regex::Regex::new(pattern).is_ok() {
        return None;
    }
    let reason = if pattern.chars().filter(|ch| *ch == '[').count() > pattern.chars().filter(|ch| *ch == ']').count() {
        "Unterminated character class"
    } else if pattern == "\\" || pattern.ends_with('\\') && !pattern.ends_with("\\\\") {
        "\\ at end of pattern"
    } else if pattern.starts_with('*') || pattern.starts_with('+') || pattern.starts_with('?') {
        "Nothing to repeat"
    } else if pattern.contains("(?<") {
        "Invalid capture group name"
    } else if pattern.chars().filter(|ch| *ch == '(').count() > pattern.chars().filter(|ch| *ch == ')').count() {
        "Unterminated group"
    } else {
        "Invalid regular expression"
    };
    Some(format!("Invalid regular expression: /{pattern}/: {reason}"))
}

pub fn get_lyric_filter_error(pattern: Option<&Value>) -> Option<String> {
    let normalized = normalize_filter_pattern(pattern);
    if normalized.is_empty() {
        return None;
    }
    javascript_regex_error(&normalized)
}

pub fn has_lyric_filter_pattern(pattern: Option<&Value>) -> bool {
    !normalize_filter_pattern(pattern).is_empty()
}

pub fn compile_lyric_filter_pattern(pattern: Option<&Value>) -> Option<fancy_regex::Regex> {
    let normalized = normalize_filter_pattern(pattern);
    if normalized.is_empty() {
        return None;
    }
    fancy_regex::Regex::new(&normalized).ok()
}

/// Upstream `resolveLyricProcessingOptions`: JSON object spread plus includeInterludes default true.
pub fn resolve_lyric_processing_options(options: Option<&Value>) -> Value {
    let mut out = options.and_then(Value::as_object).cloned().unwrap_or_else(Map::new);
    if !out.contains_key("includeInterludes") || out.get("includeInterludes").is_some_and(Value::is_null) {
        out.insert("includeInterludes".to_owned(), json!(true));
    }
    Value::Object(out)
}

fn is_interlude(line: &Value) -> bool {
    line.get("fullText").and_then(Value::as_str) == Some("......")
}

/// Upstream `buildLyricFilterPreview`, with JSON-shaped lyric lines.
pub fn build_lyric_filter_preview(lyrics: Option<&Value>, pattern: Option<&Value>) -> Value {
    let base_lines: Vec<Value> = lyrics
        .and_then(|lyrics| lyrics.get("lines"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|line| !is_interlude(line))
        .cloned()
        .collect();
    let error = get_lyric_filter_error(pattern);
    let regex = if error.is_some() { None } else { compile_lyric_filter_pattern(pattern) };
    let mut rows = Vec::new();
    let mut removed_count = 0usize;
    for (index, line) in base_lines.into_iter().enumerate() {
        let text = line.get("fullText").and_then(Value::as_str).unwrap_or("");
        let removed = regex.as_ref().is_some_and(|regex| regex.is_match(text).unwrap_or(false));
        if removed {
            removed_count += 1;
        }
        rows.push(json!({"line":line,"index":index,"removed":removed}));
    }
    let total_count = rows.len();
    let mut out = Map::new();
    out.insert("lines".to_owned(), json!(rows));
    out.insert("removedCount".to_owned(), json!(removed_count));
    out.insert("totalCount".to_owned(), json!(total_count));
    match error {
        Some(error) => out.insert("error".to_owned(), json!(error)),
        None => out.insert("error".to_owned(), Value::Null),
    };
    Value::Object(out)
}
