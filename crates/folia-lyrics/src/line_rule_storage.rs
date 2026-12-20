//! Storage, suggestion and identity helpers from upstream `lyricLineRules.ts`.

use serde_json::{Map, Value, json};

use crate::filtering::LYRIC_FILTER_REGEX_EXAMPLE;
use crate::line_rules::fold_width;

pub const LEGACY_LYRIC_RULE_ID: &str = "legacy";
pub const LYRIC_LINE_PRESETS: [(&str, &[&str]); 2] = [
    (
        "copyright",
        &[
            "版权所有",
            "未经许可",
            "未经授权",
            "不得翻唱",
            "禁止翻唱",
            "侵权必究",
            "all rights reserved",
            "copyright",
            "©",
            "℗",
        ],
    ),
    (
        "lyricSource",
        &["歌词贡献者", "翻译贡献者", "歌词来源", "歌词来自", "歌词提供", "歌词制作", "歌词校对", "lrc by"],
    ),
];
const SHAPES: [&str; 6] = ["starts", "contains", "whole", "ends", "preset", "written"];

fn base36(mut value: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value == 0 {
        return "0".to_owned();
    }
    let mut out = Vec::new();
    while value > 0 {
        out.push(DIGITS[(value % 36) as usize] as char);
        value /= 36;
    }
    out.iter().rev().collect()
}

/// `createLyricLineRuleId` with host clock/seed injected. `seed` is pre-incremented exactly upstream.
pub fn create_lyric_line_rule_id_at(timestamp_ms: u64, seed: &mut u64) -> String {
    *seed += 1;
    format!("rule-{}-{}", base36(timestamp_ms), base36(*seed))
}

pub fn get_lyric_line_preset_words(id: &str) -> Option<&'static [&'static str]> {
    LYRIC_LINE_PRESETS.iter().find(|(preset, _)| *preset == id).map(|(_, words)| *words)
}

pub fn lyric_line_as_rule_sees(shape: &str, text: &str) -> String {
    if shape == "written" { text.to_owned() } else { fold_width(text) }
}

pub fn lyric_line_rule_words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split('\n').map(str::trim).filter(|word| !word.is_empty()) {
        if !out.iter().any(|known| known == word) {
            out.push(word.to_owned());
        }
    }
    out
}

pub fn with_lyric_line_rule_word(text: &str, word: &str) -> String {
    lyric_line_rule_words(&format!("{text}\n{word}")).join("\n")
}

pub fn suggest_lyric_line_rules(text: &str) -> Value {
    let line = text.trim();
    if line.is_empty() {
        return json!([]);
    }
    let bytes = line.as_bytes();
    let mut colon_head = None;
    for (index, ch) in line.char_indices() {
        if matches!(ch, ':' | '：') {
            let head = line[..index].trim();
            let utf16_len = head.encode_utf16().count();
            if (1..=16).contains(&utf16_len) && !head.is_empty() {
                colon_head = Some(head.to_owned());
            }
            break;
        }
    }
    let _ = bytes;
    let first_word = line.split_whitespace().next().unwrap_or("");
    let head = if let Some(colon_head) = &colon_head {
        colon_head.clone()
    } else if first_word != line {
        first_word.to_owned()
    } else {
        String::new()
    };
    let mut drafts = Vec::new();
    if !head.is_empty() {
        let mut draft = Map::new();
        draft.insert("shape".to_owned(), json!("starts"));
        draft.insert("text".to_owned(), json!(head));
        if colon_head.is_some() {
            draft.insert("colon".to_owned(), json!(true));
        }
        drafts.push(Value::Object(draft));
    }
    drafts.push(json!({"shape":"whole","text":line}));
    drafts.push(json!({"shape":"contains","text":if head.is_empty() { line.to_owned() } else { head }}));
    json!(drafts)
}

pub fn narrower_lyric_line_rule(rule: &Value) -> Value {
    let words = lyric_line_rule_words(rule.get("text").and_then(Value::as_str).unwrap_or(""));
    let bare = lyric_line_rule_words(
        &words
            .iter()
            .map(|word| {
                if !word.ends_with([':', '：']) {
                    return word.clone();
                }
                let mut end = word.len() - word.chars().last().map(char::len_utf8).unwrap_or(0);
                while end > 0 && word[..end].chars().last().is_some_and(|ch| ch.is_whitespace()) {
                    end -= word[..end].chars().last().map(char::len_utf8).unwrap_or(0);
                }
                word[..end].to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let shape = rule.get("shape").and_then(Value::as_str).unwrap_or("");
    let colon = rule.get("colon") == Some(&Value::Bool(true));
    let narrows = shape == "contains"
        || (shape == "starts" && !colon && words.iter().all(|word| !word.ends_with(':') && !word.ends_with('：')));
    if narrows && !bare.is_empty() {
        json!({"shape":"starts","text":bare.join("\n"),"colon":true})
    } else {
        Value::Null
    }
}

pub fn is_legacy_example_pattern(text: &str) -> bool {
    text.trim() == LYRIC_FILTER_REGEX_EXAMPLE
}

fn rule_object(id: &str, on: bool, shape: &str, text: &str, colon: bool, edges_only: bool) -> Value {
    let mut out = Map::new();
    out.insert("id".to_owned(), json!(id));
    out.insert("on".to_owned(), json!(on));
    out.insert("shape".to_owned(), json!(shape));
    out.insert("text".to_owned(), json!(text));
    if colon {
        out.insert("colon".to_owned(), json!(true));
    }
    if edges_only {
        out.insert("edgesOnly".to_owned(), json!(true));
    }
    Value::Object(out)
}
fn read_rule(value: &Value) -> Option<Value> {
    let object = value.as_object()?;
    let id = object.get("id").and_then(Value::as_str)?;
    let text = object.get("text").and_then(Value::as_str)?;
    let shape = object.get("shape").and_then(Value::as_str)?;
    if !SHAPES.contains(&shape) {
        return None;
    }
    Some(rule_object(
        id,
        object.get("on") != Some(&Value::Bool(false)),
        shape,
        text,
        object.get("colon") == Some(&Value::Bool(true)),
        object.get("edgesOnly") == Some(&Value::Bool(true)),
    ))
}
fn parse_stored_items(raw: Option<&Value>) -> Option<Vec<Value>> {
    let raw = raw?.as_str()?;
    serde_json::from_str::<Value>(raw).ok()?.as_array().cloned()
}

pub fn read_lyric_line_rules(stored: &Value) -> Value {
    if let Some(items) = parse_stored_items(stored.get("rules")) {
        return json!(items.iter().filter_map(read_rule).collect::<Vec<_>>());
    }
    let pattern = stored.get("pattern").and_then(Value::as_str).unwrap_or("").trim();
    if pattern.is_empty() {
        return json!([]);
    }
    let enabled = stored.get("enabled").is_none_or(Value::is_null)
        || stored.get("enabled").and_then(Value::as_str) == Some("true");
    json!([rule_object(LEGACY_LYRIC_RULE_ID, enabled, "written", pattern, false, false)])
}

fn merge_rule_with_saved(saved: Option<&Value>, rule: &Value) -> Value {
    let mut out = saved.and_then(Value::as_object).cloned().unwrap_or_default();
    if let Some(rule_object) = rule.as_object() {
        for (key, value) in rule_object {
            if let Some(old) = out.get_mut(key) {
                *old = value.clone();
            } else {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    if rule.get("colon") == Some(&Value::Bool(true)) {
        if !out.contains_key("colon") {
            out.insert("colon".to_owned(), json!(true));
        } else {
            out["colon"] = json!(true);
        }
    } else {
        out.remove("colon");
    }
    if rule.get("edgesOnly") == Some(&Value::Bool(true)) {
        if !out.contains_key("edgesOnly") {
            out.insert("edgesOnly".to_owned(), json!(true));
        } else {
            out["edgesOnly"] = json!(true);
        }
    } else {
        out.remove("edgesOnly");
    }
    Value::Object(out)
}

pub fn stored_lyric_line_rules(rules: &[Value], stored: Option<&Value>) -> String {
    let items = parse_stored_items(stored).unwrap_or_default();
    let output_rules: Vec<Value> = rules
        .iter()
        .map(|rule| {
            let id = rule.get("id").and_then(Value::as_str).unwrap_or("");
            let saved = items.iter().find(|item| {
                read_rule(item).and_then(|read| read.get("id").and_then(Value::as_str).map(str::to_owned))
                    == Some(id.to_owned())
            });
            merge_rule_with_saved(saved, rule)
        })
        .collect();
    let unreadable: Vec<Value> = items.iter().filter(|item| read_rule(item).is_none()).cloned().collect();
    let mut all = output_rules;
    all.extend(unreadable);
    serde_json::to_string(&Value::Array(all)).unwrap()
}

fn json_string(value: Value) -> String {
    serde_json::to_string(&value).unwrap()
}

pub fn lyric_line_rules_key(rules: &[Value]) -> String {
    let mut entries: Vec<String> = rules
        .iter()
        .map(|rule| {
            let shape = rule.get("shape").and_then(Value::as_str).unwrap_or("");
            let text = if shape == "preset" || shape == "written" {
                json!(rule.get("text").and_then(Value::as_str).unwrap_or("").trim())
            } else {
                let mut words = lyric_line_rule_words(rule.get("text").and_then(Value::as_str).unwrap_or(""));
                words.sort();
                json!(words)
            };
            json_string(json!([
                rule.get("on") == Some(&Value::Bool(true)),
                shape,
                text,
                shape == "starts" && rule.get("colon") == Some(&Value::Bool(true)),
                rule.get("edgesOnly") == Some(&Value::Bool(true)),
            ]))
        })
        .collect();
    entries.sort();
    json_string(json!(entries))
}

pub fn legacy_lyric_filter_setting(rules: &[Value]) -> Value {
    let legacy = rules.iter().find(|rule| {
        rule.get("id").and_then(Value::as_str) == Some(LEGACY_LYRIC_RULE_ID)
            && rule.get("shape").and_then(Value::as_str) == Some("written")
    });
    let pattern = legacy.and_then(|rule| rule.get("text")).and_then(Value::as_str).unwrap_or("").trim();
    if legacy.is_some() && !pattern.is_empty() {
        json!({"pattern":pattern,"enabled":legacy.unwrap().get("on") == Some(&Value::Bool(true))})
    } else {
        Value::Null
    }
}
