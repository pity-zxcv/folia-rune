//! AMLL/Apple TTML parser-result conversion from upstream `ttmlConversion.ts`, JSON-shaped.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::estimated_line_timing::build_timed_words;

fn seconds(value: Option<&Value>) -> f64 {
    (value.and_then(Value::as_f64).unwrap_or(0.0) / 1000.0).max(0.0)
}
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}
fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 { json!(value as i64) } else { json!(value) }
}
fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}
fn insert_if_truthy(out: &mut Map<String, Value>, key: &str, value: Option<&Value>) {
    if truthy(value) {
        out.insert(key.to_owned(), value.cloned().unwrap_or(Value::Null));
    }
}
static NON_WESTERN_TEXT_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\u{4e00}-\u{9fa5}\u{3040}-\u{30ff}\u{ac00}-\u{d7af}]").unwrap());
static WESTERN_JOINABLE_TEXT_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Script=Latin}\p{N}'’`-]").unwrap());
fn is_western_joinable(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty() && !NON_WESTERN_TEXT_REGEX.is_match(trimmed) && WESTERN_JOINABLE_TEXT_REGEX.is_match(trimmed)
}
fn convert_ruby(ruby: &[Value]) -> Vec<Value> {
    ruby.iter()
        .map(|tag| {
            json!({
                "text": tag.get("text").cloned().unwrap_or(Value::Null),
                "startTime": number(seconds(tag.get("startTime"))),
                "endTime": number(seconds(tag.get("endTime"))),
            })
        })
        .collect()
}
fn convert_syllable(syllable: &Value) -> Value {
    let mut out = Map::new();
    out.insert("text".to_owned(), syllable.get("text").cloned().unwrap_or(Value::Null));
    out.insert("startTime".to_owned(), number(seconds(syllable.get("startTime"))));
    out.insert("endTime".to_owned(), number(seconds(syllable.get("endTime"))));
    insert_if_truthy(&mut out, "endsWithSpace", syllable.get("endsWithSpace"));
    insert_if_truthy(&mut out, "obscene", syllable.get("obscene"));
    if syllable.get("emptyBeat").is_some_and(Value::is_number) {
        out.insert("emptyBeat".to_owned(), syllable["emptyBeat"].clone());
    }
    let ruby = array(syllable, "ruby");
    if !ruby.is_empty() {
        out.insert("ruby".to_owned(), json!(convert_ruby(ruby)));
    }
    Value::Object(out)
}
fn estimated_words(fallback_text: &str, start: f64, end: f64) -> Vec<Value> {
    build_timed_words(fallback_text, start, end)
        .into_iter()
        .map(|word| json!({"text":word.text,"startTime":number(word.start),"endTime":number(word.end)}))
        .collect()
}
fn build_words_from_syllables(syllables: &[Value], fallback_text: &str, start_time: f64, end_time: f64) -> Vec<Value> {
    if syllables.is_empty() {
        return if fallback_text.trim().is_empty() {
            Vec::new()
        } else {
            estimated_words(fallback_text, start_time, end_time)
        };
    }
    if syllables.len() == 1 {
        let only = &syllables[0];
        if text(only.get("text").unwrap_or(&Value::Null)).trim() == fallback_text.trim()
            && array(only, "ruby").is_empty()
            && !only.get("emptyBeat").is_some_and(Value::is_number)
            && !truthy(only.get("obscene"))
        {
            let estimated = estimated_words(fallback_text, start_time, end_time);
            if estimated.len() > 1 {
                return estimated;
            }
        }
    }
    let converted: Vec<Value> = syllables.iter().map(convert_syllable).collect();
    let mut words = Vec::new();
    let mut group: Vec<Value> = Vec::new();
    let flush = |group: &mut Vec<Value>, words: &mut Vec<Value>| {
        if group.is_empty() {
            return;
        }
        let text = group.iter().filter_map(|syllable| syllable.get("text").and_then(Value::as_str)).collect::<String>();
        if !text.is_empty() {
            let start = group[0].get("startTime").cloned().unwrap_or(Value::Null);
            let end = group[group.len() - 1].get("endTime").cloned().unwrap_or(Value::Null);
            words.push(json!({"text":text,"startTime":start,"endTime":end,"syllables":group.clone()}));
        }
        group.clear();
    };
    for (index, current) in converted.iter().enumerate() {
        let next = converted.get(index + 1);
        group.push(current.clone());
        let should_merge = next.is_some_and(|next| {
            !truthy(current.get("endsWithSpace"))
                && is_western_joinable(text(current.get("text").unwrap_or(&Value::Null)))
                && is_western_joinable(text(next.get("text").unwrap_or(&Value::Null)))
        });
        if !should_merge {
            flush(&mut group, &mut words);
        }
    }
    words
}
fn convert_alternate_texts(role: &str, entries: &[Value]) -> Vec<Value> {
    entries
        .iter()
        .filter(|entry| text(entry.get("text").unwrap_or(&Value::Null)).trim().len() > 0)
        .map(|entry| {
            let mut out = Map::new();
            out.insert("role".to_owned(), json!(role));
            insert_if_truthy(&mut out, "language", entry.get("language"));
            out.insert("text".to_owned(), entry.get("text").cloned().unwrap_or(Value::Null));
            let words = array(entry, "words");
            if !words.is_empty() {
                out.insert("syllables".to_owned(), json!(words.iter().map(convert_syllable).collect::<Vec<_>>()));
            }
            Value::Object(out)
        })
        .collect()
}
fn first_text(entries: &[Value]) -> Option<Value> {
    entries
        .iter()
        .find(|entry| !text(entry.get("text").unwrap_or(&Value::Null)).trim().is_empty())
        .and_then(|entry| entry.get("text"))
        .cloned()
}
fn convert_background_vocal(vocal: Option<&Value>) -> Option<Value> {
    let vocal = vocal?;
    if text(vocal.get("text").unwrap_or(&Value::Null)).trim().is_empty() {
        return None;
    }
    let start = seconds(vocal.get("startTime"));
    let end = seconds(vocal.get("endTime"));
    let mut alternate = convert_alternate_texts("translation", array(vocal, "translations"));
    alternate.extend(convert_alternate_texts("romanization", array(vocal, "romanizations")));
    let mut out = Map::new();
    out.insert("text".to_owned(), vocal.get("text").cloned().unwrap_or(Value::Null));
    out.insert("startTime".to_owned(), number(start));
    out.insert("endTime".to_owned(), number(end));
    out.insert(
        "words".to_owned(),
        json!(build_words_from_syllables(
            array(vocal, "words"),
            text(vocal.get("text").unwrap_or(&Value::Null)),
            start,
            end
        )),
    );
    if let Some(value) = first_text(array(vocal, "translations")) {
        out.insert("translation".to_owned(), value);
    }
    if let Some(value) = first_text(array(vocal, "romanizations")) {
        out.insert("romanization".to_owned(), value);
    }
    if !alternate.is_empty() {
        out.insert("alternateTexts".to_owned(), json!(alternate));
    }
    Some(Value::Object(out))
}
fn convert_line(line: &Value) -> Value {
    let start = seconds(line.get("startTime"));
    let end = seconds(line.get("endTime"));
    let mut alternate = convert_alternate_texts("translation", array(line, "translations"));
    alternate.extend(convert_alternate_texts("romanization", array(line, "romanizations")));
    let background = convert_background_vocal(line.get("backgroundVocal"));
    let mut out = Map::new();
    out.insert(
        "words".to_owned(),
        json!(build_words_from_syllables(
            array(line, "words"),
            text(line.get("text").unwrap_or(&Value::Null)),
            start,
            end
        )),
    );
    out.insert("startTime".to_owned(), number(start));
    out.insert("endTime".to_owned(), number(end));
    out.insert("fullText".to_owned(), line.get("text").cloned().unwrap_or(Value::Null));
    if let Some(value) = first_text(array(line, "translations")) {
        out.insert("translation".to_owned(), value);
    }
    insert_if_truthy(&mut out, "id", line.get("id"));
    insert_if_truthy(&mut out, "agentId", line.get("agentId"));
    insert_if_truthy(&mut out, "songPart", line.get("songPart"));
    if line.get("songPart").and_then(Value::as_str).is_some_and(|part| part.trim().eq_ignore_ascii_case("chorus")) {
        out.insert("isChorus".to_owned(), json!(true));
        out.insert("chorusOrigin".to_owned(), json!("source"));
    }
    if line.get("blockIndex").is_some_and(Value::is_number) {
        out.insert("blockIndex".to_owned(), line["blockIndex"].clone());
    }
    if let Some(value) = first_text(array(line, "romanizations")) {
        out.insert("romanization".to_owned(), value);
    }
    if !alternate.is_empty() {
        out.insert("alternateTexts".to_owned(), json!(alternate));
    }
    if let Some(background) = background {
        out.insert("backgroundVocal".to_owned(), background.clone());
        out.insert("backgroundVocals".to_owned(), json!([background]));
    }
    Value::Object(out)
}
fn line_to_background_vocal(line: &Value) -> Value {
    let mut out = Map::new();
    for (to, from) in [("text", "fullText"), ("startTime", "startTime"), ("endTime", "endTime"), ("words", "words")] {
        out.insert(to.to_owned(), line.get(from).cloned().unwrap_or(Value::Null));
    }
    insert_if_truthy(&mut out, "agentId", line.get("agentId"));
    insert_if_truthy(&mut out, "translation", line.get("translation"));
    insert_if_truthy(&mut out, "romanization", line.get("romanization"));
    if !array(line, "alternateTexts").is_empty() {
        out.insert("alternateTexts".to_owned(), line["alternateTexts"].clone());
    }
    Value::Object(out)
}
fn same_block(main: &Value, candidate: &Value) -> bool {
    main.get("blockIndex").is_none_or(Value::is_null)
        || candidate.get("blockIndex").is_none_or(Value::is_null)
        || main.get("blockIndex") == candidate.get("blockIndex")
}
fn overlap_harmony(main: &Value, candidate: &Value) -> bool {
    truthy(main.get("agentId"))
        && truthy(candidate.get("agentId"))
        && main.get("agentId") != candidate.get("agentId")
        && candidate.get("startTime").and_then(Value::as_f64).unwrap_or(f64::NAN)
            < main.get("endTime").and_then(Value::as_f64).unwrap_or(f64::NAN)
        && candidate.get("endTime").and_then(Value::as_f64).unwrap_or(f64::NAN)
            > main.get("startTime").and_then(Value::as_f64).unwrap_or(f64::NAN)
        && same_block(main, candidate)
}
fn fold_agent_overlap_harmony(lines: Vec<Value>) -> Vec<Value> {
    let mut main_lines: Vec<Value> = Vec::new();
    for line in lines {
        let main_index = main_lines.iter().rposition(|candidate| overlap_harmony(candidate, &line));
        let Some(main_index) = main_index else {
            main_lines.push(line);
            continue;
        };
        let mut inferred = vec![line_to_background_vocal(&line)];
        if !array(&line, "backgroundVocals").is_empty() {
            inferred.extend(array(&line, "backgroundVocals").iter().cloned());
        } else if let Some(vocal) = line.get("backgroundVocal").filter(|vocal| !vocal.is_null()) {
            inferred.push(vocal.clone());
        }
        let mut vocals = Vec::new();
        if !array(&main_lines[main_index], "backgroundVocals").is_empty() {
            vocals.extend(array(&main_lines[main_index], "backgroundVocals").iter().cloned());
        } else if let Some(vocal) = main_lines[main_index].get("backgroundVocal").filter(|vocal| !vocal.is_null()) {
            vocals.push(vocal.clone());
        }
        vocals.extend(inferred);
        main_lines[main_index]["backgroundVocals"] = json!(vocals);
        main_lines[main_index]["backgroundVocal"] = main_lines[main_index]["backgroundVocals"][0].clone();
    }
    main_lines
}
fn convert_agents(agents: Option<&Value>) -> Option<Value> {
    let agents = agents.and_then(Value::as_object).filter(|agents| !agents.is_empty())?;
    let mut out = Map::new();
    for (id, agent) in agents {
        let mut converted = Map::new();
        let agent_id = agent.get("id").filter(|value| truthy(Some(value))).cloned().unwrap_or_else(|| json!(id));
        converted.insert("id".to_owned(), agent_id);
        insert_if_truthy(&mut converted, "name", agent.get("name"));
        insert_if_truthy(&mut converted, "type", agent.get("type"));
        out.insert(id.clone(), Value::Object(converted));
    }
    Some(Value::Object(out))
}

/// `buildLyricDataFromTTMLResult` with upstream `buildTimedWords` used for line-timed estimation.
pub fn build_lyric_data_from_ttml_result(result: &Value) -> Value {
    let converted_agents = convert_agents(result.get("metadata").and_then(|metadata| metadata.get("agents")));
    let lines = fold_agent_overlap_harmony(array(result, "lines").iter().map(convert_line).collect());
    let mut ttml = Map::new();
    insert_if_truthy(&mut ttml, "timingMode", result.get("metadata").and_then(|metadata| metadata.get("timingMode")));
    if let Some(agents) = converted_agents {
        ttml.insert("agents".to_owned(), agents);
    }
    let mut out = Map::new();
    out.insert("lines".to_owned(), json!(lines));
    out.insert(
        "isWordByWord".to_owned(),
        json!(
            result.get("metadata").and_then(|metadata| metadata.get("timingMode")).and_then(Value::as_str)
                == Some("Word")
        ),
    );
    if !ttml.is_empty() {
        out.insert("ttml".to_owned(), Value::Object(ttml));
    }
    Value::Object(out)
}
