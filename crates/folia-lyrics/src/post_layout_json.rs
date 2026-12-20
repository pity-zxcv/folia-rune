//! Exact JSON-facing port of upstream `cjkSemanticLayout.ts`.

use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

use crate::lyric_segmentation::{has_word_segmentation_override_json, segment_lyric_words_json};

static DIRECT_CONTRACTION_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    regex::RegexBuilder::new(r"^['’](s|t|m|d|ll|re|ve|em)\s*$").case_insensitive(true).build().unwrap()
});
static INLINE_CONTRACTION_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    regex::RegexBuilder::new(r"[\p{L}\p{N}]+['’](s|t|m|d|ll|re|ve|em)").case_insensitive(true).build().unwrap()
});
static TRAILING_PUNCTUATION_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^[,.;:!?，。！？、：；）】》」』〉〕］)}\]"'’”’]+$"#).unwrap());
static WHITESPACE_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}
fn strip_whitespace(text: &str) -> String {
    WHITESPACE_REGEX.replace_all(text, "").into_owned()
}
fn truthy(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Bool(true)))
        || matches!(value, Some(Value::Number(n)) if n.as_f64() != Some(0.0))
        || matches!(value, Some(Value::String(s)) if !s.is_empty())
        || matches!(value, Some(Value::Array(_) | Value::Object(_)))
}
fn is_cjk_text(text: &str) -> bool {
    text.chars().any(|ch| matches!(ch, '\u{4e00}'..='\u{9fa5}' | '\u{3040}'..='\u{30ff}' | '\u{ac00}'..='\u{d7af}'))
}

fn words_of(line: &Value) -> Vec<Value> {
    line.get("words").and_then(Value::as_array).cloned().unwrap_or_default()
}
fn unit(text: String, words: Vec<Value>, semantic: bool) -> Value {
    let start = words.first().and_then(|word| word.get("startTime")).cloned().unwrap_or(json!(0));
    let end = words.last().and_then(|word| word.get("endTime")).cloned().unwrap_or(json!(0));
    json!({"text":text,"words":words,"startTime":start,"endTime":end,"isSemantic":semantic})
}

pub fn create_single_word_layout_units_json(words: &[Value]) -> Vec<Value> {
    words
        .iter()
        .map(|word| unit(word.get("text").and_then(Value::as_str).unwrap_or("").to_owned(), vec![word.clone()], false))
        .collect()
}

fn append_words(target: &mut Value, text: &str, words: &[Value]) {
    target["text"] = json!(target["text"].as_str().unwrap().to_owned() + text);
    target["words"].as_array_mut().unwrap().extend(words.iter().cloned());
    if let Some(end) = words.last().and_then(|word| word.get("endTime")).cloned() {
        target["endTime"] = end;
    }
}
fn append_unit(target: &mut Value, source: &Value) {
    append_words(target, source["text"].as_str().unwrap(), source["words"].as_array().unwrap());
    target["isSticky"] = json!(true);
}

fn map_segments_to_words(segments: &[Value], words: &[Value]) -> Option<Vec<Value>> {
    let keyed: Vec<(bool, String)> = segments
        .iter()
        .filter_map(|segment| {
            let key = strip_whitespace(segment.get("segment").and_then(Value::as_str).unwrap_or(""));
            (!key.is_empty()).then(|| (truthy(segment.get("isWordLike")), key))
        })
        .collect();
    let word_keys: Vec<String> =
        words.iter().map(|word| strip_whitespace(word.get("text").and_then(Value::as_str).unwrap_or(""))).collect();
    if keyed.iter().map(|(_, key)| key.as_str()).collect::<String>() != word_keys.concat() {
        return None;
    }

    let mut units: Vec<Value> = Vec::new();
    let mut word_index = 0usize;
    let mut segment_index = 0usize;
    while segment_index < keyed.len() {
        while units.last().is_some() && word_index < words.len() && word_keys[word_index].is_empty() {
            let word = words[word_index].clone();
            let word_text = word.get("text").and_then(Value::as_str).unwrap_or("").to_owned();
            append_words(units.last_mut().unwrap(), &word_text, &[word]);
            word_index += 1;
        }
        let start_word_index = word_index;
        let mut segment_length = 0usize;
        let mut word_length = 0usize;
        let mut is_word_like = false;
        loop {
            let (word_like, key) = &keyed[segment_index];
            segment_length += utf16_len(key);
            is_word_like |= *word_like;
            segment_index += 1;
            while word_index < words.len() && word_length < segment_length {
                word_length += utf16_len(&word_keys[word_index]);
                word_index += 1;
            }
            if segment_length == word_length || segment_index >= keyed.len() {
                break;
            }
        }
        let segment_words = words[start_word_index..word_index].to_vec();
        if segment_words.is_empty() {
            return None;
        }
        let segment_text: String =
            segment_words.iter().map(|word| word.get("text").and_then(Value::as_str).unwrap_or("")).collect();
        if !is_word_like && !units.is_empty() {
            append_words(units.last_mut().unwrap(), &segment_text, &segment_words);
            continue;
        }
        let glyph_word_count = segment_words
            .iter()
            .filter(|word| !strip_whitespace(word.get("text").and_then(Value::as_str).unwrap_or("")).is_empty())
            .count();
        units.push(unit(
            segment_text.clone(),
            segment_words,
            is_word_like && is_cjk_text(&segment_text) && glyph_word_count > 1,
        ));
    }
    while units.last().is_some() && word_index < words.len() && word_keys[word_index].is_empty() {
        let word = words[word_index].clone();
        let word_text = word.get("text").and_then(Value::as_str).unwrap_or("").to_owned();
        append_words(units.last_mut().unwrap(), &word_text, &[word]);
        word_index += 1;
    }
    (word_index == words.len() && !units.is_empty()).then_some(units)
}

pub fn build_cjk_semantic_layout_units_json(line: &Value) -> Vec<Value> {
    let words = words_of(line);
    if words.is_empty() {
        return Vec::new();
    }
    let fallback = create_single_word_layout_units_json(&words);
    let full = line.get("fullText").and_then(Value::as_str).unwrap_or("");
    if !is_cjk_text(full) && !has_word_segmentation_override_json(line) {
        return fallback;
    }
    let segments: Vec<Value> =
        segment_lyric_words_json(line).iter().map(|segment| serde_json::to_value(segment).unwrap()).collect();
    if segments.is_empty() {
        return fallback;
    }
    map_segments_to_words(&segments, &words).unwrap_or(fallback)
}

fn is_contraction_suffix(text: &str) -> bool {
    matches!(text.to_ascii_lowercase().as_str(), "s" | "t" | "m" | "d" | "ll" | "re" | "ve" | "em")
}
fn is_apostrophe_only(unit: &Value) -> bool {
    matches!(unit["text"].as_str().unwrap().trim(), "'" | "’")
}
fn can_attach(text: &str) -> bool {
    text.trim_end().chars().last().is_some_and(char::is_alphanumeric)
}
fn sticky_punctuation(unit: &Value) -> bool {
    TRAILING_PUNCTUATION_REGEX.is_match(unit["text"].as_str().unwrap().trim())
}
fn has_attached_trailing_punctuation(unit: &Value) -> bool {
    let words = unit["words"].as_array().unwrap();
    words.len() > 1
        && words.last().is_some_and(|word| {
            TRAILING_PUNCTUATION_REGEX.is_match(word.get("text").and_then(Value::as_str).unwrap_or("").trim())
        })
}
fn has_inline_contraction(unit: &Value) -> bool {
    unit["words"].as_array().unwrap().len() > 1
        && !truthy(unit.get("isSemantic"))
        && INLINE_CONTRACTION_REGEX.is_match(unit["text"].as_str().unwrap())
}

pub fn apply_sticky_punctuation_layout_units_json(units: &[Value]) -> Vec<Value> {
    let mut merged: Vec<Value> = Vec::new();
    let mut index = 0usize;
    while index < units.len() {
        let current = &units[index];
        if merged.is_empty() {
            merged.push(current.clone());
            index += 1;
            continue;
        }
        let next = units.get(index + 1);
        let previous_index = merged.len() - 1;
        let previous_text = merged[previous_index]["text"].as_str().unwrap().to_owned();
        let current_trim = current["text"].as_str().unwrap().trim();
        if is_apostrophe_only(current)
            && next.is_some_and(|next| is_contraction_suffix(next["text"].as_str().unwrap().trim()))
            && can_attach(&previous_text)
        {
            append_unit(&mut merged[previous_index], current);
            append_unit(&mut merged[previous_index], next.unwrap());
            index += 2;
            continue;
        }
        if (DIRECT_CONTRACTION_REGEX.is_match(current_trim) && can_attach(&previous_text))
            || (is_contraction_suffix(current_trim) && previous_text.trim_end().ends_with(['\'', '’']))
            || (sticky_punctuation(current) && can_attach(&previous_text))
        {
            append_unit(&mut merged[previous_index], current);
        } else {
            merged.push(current.clone());
        }
        index += 1;
    }
    merged
        .into_iter()
        .map(|mut unit| {
            if has_attached_trailing_punctuation(&unit) || has_inline_contraction(&unit) {
                unit["isSticky"] = json!(true);
            }
            unit
        })
        .collect()
}

pub fn build_post_lyric_layout_units_json(line: &Value, semantic: bool, sticky: bool) -> Vec<Value> {
    let raw = if semantic {
        build_cjk_semantic_layout_units_json(line)
    } else {
        create_single_word_layout_units_json(&words_of(line))
    };
    if sticky { apply_sticky_punctuation_layout_units_json(&raw) } else { raw }
}

pub fn build_display_words_from_layout_units_json(units: &[Value]) -> Vec<Value> {
    units
        .iter()
        .flat_map(|unit| {
            if !truthy(unit.get("isSticky")) || truthy(unit.get("isSemantic")) {
                unit["words"].as_array().unwrap().clone()
            } else {
                vec![json!({"text":unit["text"],"startTime":unit["startTime"],"endTime":unit["endTime"]})]
            }
        })
        .collect()
}
