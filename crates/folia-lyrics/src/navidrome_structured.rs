//! OpenSubsonic/Navidrome structured-lyric conversion from upstream
//! `navidromeStructuredLyrics.ts`, using JSON-shaped songLyrics v2 input.

use serde_json::{Map, Value, json};

use crate::estimated_line_timing::{build_timed_words, estimate_lrc_line_end_time};
use crate::format_detection::detect_timed_lyric_format;
use crate::render_hint_migration::migrate_lyric_lines_render_hints;
use crate::timeline_splitter::{has_cjk_script, is_romanization_candidate};

fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 { json!(value as i64) } else { json!(value) }
}
fn finite_time(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|value| value.is_finite()).map(|value| value / 1000.0)
}
fn offset_seconds(lyrics: &Value) -> f64 {
    finite_time(lyrics.get("offset")).unwrap_or(0.0)
}
fn adjusted_time(value: Option<&Value>, lyrics: &Value) -> Option<f64> {
    finite_time(value).map(|time| time + offset_seconds(lyrics))
}
fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}
fn nonempty_lines(lyrics: &Value) -> bool {
    array(lyrics, "line")
        .iter()
        .any(|line| line.get("value").and_then(Value::as_str).is_some_and(|text| !text.trim().is_empty()))
}
fn has_cue_timing(lyrics: &Value) -> bool {
    array(lyrics, "cueLine")
        .iter()
        .any(|cue_line| array(cue_line, "cue").iter().any(|cue| finite_time(cue.get("start")).is_some()))
}
fn has_enhanced_line_timing(lyrics: &Value) -> bool {
    array(lyrics, "line")
        .iter()
        .any(|line| detect_timed_lyric_format(line.get("value").and_then(Value::as_str)) == "enhanced-lrc")
}

pub fn has_enhanced_navidrome_structured_lyrics(lyrics: Option<&Value>) -> bool {
    lyrics.is_some_and(|lyrics| has_cue_timing(lyrics) || has_enhanced_line_timing(lyrics))
}

pub fn is_navidrome_structured_lyric_collection(value: &Value) -> bool {
    value.as_array().is_some_and(|items| items.iter().all(|item| item.get("line").is_some_and(Value::is_array)))
}

fn pick_main_cue_lines(lyrics: &Value) -> Vec<Value> {
    let main_agents: Vec<&str> = array(lyrics, "agents")
        .iter()
        .filter(|agent| agent.get("role").and_then(Value::as_str) == Some("main"))
        .filter_map(|agent| agent.get("id").and_then(Value::as_str))
        .collect();
    let mut by_index: Vec<(i64, Value)> = Vec::new();
    for cue_line in array(lyrics, "cueLine") {
        let index = cue_line.get("index").and_then(Value::as_i64).unwrap_or(0);
        let existing_position = by_index.iter().position(|(existing_index, _)| *existing_index == index);
        let replace = if let Some(position) = existing_position {
            let existing_agent = by_index[position].1.get("agentId").and_then(Value::as_str).unwrap_or("");
            let agent = cue_line.get("agentId").and_then(Value::as_str);
            agent.is_some_and(|agent| main_agents.contains(&agent)) && !main_agents.contains(&existing_agent)
        } else {
            false
        };
        if let Some(position) = existing_position {
            if replace {
                by_index[position].1 = cue_line.clone();
            }
        } else {
            by_index.push((index, cue_line.clone()));
        }
    }
    by_index.sort_by(|(left_index, left), (right_index, right)| {
        left_index.cmp(right_index).then(
            left.get("start")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                .total_cmp(&right.get("start").and_then(Value::as_f64).unwrap_or(0.0)),
        )
    });
    by_index.into_iter().map(|(_, cue_line)| cue_line).collect()
}

pub fn select_preferred_navidrome_structured_lyric(items: Option<&Value>, kind: &str) -> Value {
    let Some(items) = items.and_then(Value::as_array) else { return Value::Null };
    let candidates: Vec<&Value> = items
        .iter()
        .filter(|item| item.get("kind").and_then(Value::as_str) == Some(kind) && nonempty_lines(item))
        .collect();
    if kind == "main" {
        let fallback: Vec<&Value> = items.iter().filter(|item| nonempty_lines(item)).collect();
        return candidates
            .iter()
            .copied()
            .find(|item| has_cue_timing(item))
            .or_else(|| candidates.iter().copied().find(|item| has_enhanced_line_timing(item)))
            .or_else(|| {
                candidates.iter().copied().find(|item| item.get("synced").and_then(Value::as_bool) == Some(true))
            })
            .or_else(|| candidates.first().copied())
            .or_else(|| items.iter().find(|item| nonempty_lines(item) && has_cue_timing(item)))
            .or_else(|| fallback.iter().copied().find(|item| has_enhanced_line_timing(item)))
            .or_else(|| fallback.iter().copied().find(|item| item.get("synced").and_then(Value::as_bool) == Some(true)))
            .or_else(|| fallback.first().copied())
            .cloned()
            .unwrap_or(Value::Null);
    }
    candidates
        .iter()
        .copied()
        .find(|item| item.get("synced").and_then(Value::as_bool) == Some(true))
        .or_else(|| candidates.first().copied())
        .cloned()
        .unwrap_or(Value::Null)
}

fn timed_entries(lyrics: Option<&Value>) -> Vec<(f64, String)> {
    let Some(lyrics) = lyrics.filter(|lyrics| !lyrics.is_null()) else { return Vec::new() };
    let mut entries: Vec<(f64, String)> = array(lyrics, "line")
        .iter()
        .filter_map(|line| {
            let start = adjusted_time(line.get("start"), lyrics)?;
            let text = line.get("value").and_then(Value::as_str).unwrap_or("").trim();
            (!text.is_empty()).then(|| (start, text.to_owned()))
        })
        .collect();
    entries.sort_by(|left, right| left.0.total_cmp(&right.0));
    entries
}

fn word_json(text: &str, start: f64, end: f64) -> Value {
    json!({"text":text,"startTime":number(start),"endTime":number(end)})
}
fn timed_word_jsons(text: &str, start: f64, end: f64) -> Vec<Value> {
    build_timed_words(text, start, end).into_iter().map(|word| word_json(&word.text, word.start, word.end)).collect()
}
fn interlude(start: f64, end: f64) -> Value {
    let duration = end - start;
    let step = duration / 6.0;
    let words: Vec<Value> = (0..6)
        .map(|index| {
            let index = index as f64;
            word_json(".", start + index * step, start + (index + 1.0) * step)
        })
        .collect();
    json!({"startTime":number(start),"endTime":number(end),"fullText":"......","words":words})
}
fn attach_interludes(lines: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(first) = lines.first() {
        if first.get("startTime").and_then(Value::as_f64).unwrap_or(0.0) > 3.0 {
            out.push(interlude(0.5, first.get("startTime").and_then(Value::as_f64).unwrap_or(0.0) - 0.5));
        }
    }
    for (index, line) in lines.iter().enumerate() {
        out.push(line.clone());
        if let Some(next) = lines.get(index + 1) {
            let end = line.get("endTime").and_then(Value::as_f64).unwrap_or(0.0);
            let next_start = next.get("startTime").and_then(Value::as_f64).unwrap_or(0.0);
            if next_start - end > 3.0 {
                out.push(interlude(end + 0.05, next_start - 0.05));
            }
        }
    }
    out
}
fn finalize_lines(lines: Vec<Value>, include_interludes: bool) -> Vec<Value> {
    let lines = if include_interludes { attach_interludes(&lines) } else { lines };
    let migration = migrate_lyric_lines_render_hints(&json!(lines));
    migration["value"].as_array().cloned().unwrap_or_default()
}
fn parse_line_lyrics(lyrics: &Value, include_interludes: bool) -> Value {
    if lyrics.get("synced").and_then(Value::as_bool) != Some(true) || has_enhanced_line_timing(lyrics) {
        return Value::Null;
    }
    let timed = timed_entries(Some(lyrics));
    if timed.is_empty() || timed.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Value::Null;
    }
    let lines: Vec<Value> = timed
        .iter()
        .enumerate()
        .map(|(index, (start, text))| {
            let end =
                estimate_lrc_line_end_time(text, *start, timed.get(index + 1).map(|entry| entry.0)).max(*start + 0.001);
            json!({
                "words": timed_word_jsons(text, *start, end),
                "startTime": number(*start),
                "endTime": number(end),
                "fullText": text,
            })
        })
        .collect();
    lyric_data(finalize_lines(lines, include_interludes), lyrics)
}

fn lyric_data(lines: Vec<Value>, lyrics: &Value) -> Value {
    let mut out = Map::new();
    out.insert("lines".to_owned(), json!(lines));
    if let Some(title) = lyrics.get("displayTitle") {
        out.insert("title".to_owned(), title.clone());
    }
    if let Some(artist) = lyrics.get("displayArtist") {
        out.insert("artist".to_owned(), artist.clone());
    }
    Value::Object(out)
}

fn find_inline_alternates(lyrics: &Value, cue_line: &Value) -> (Option<String>, Option<String>) {
    let index = cue_line.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
    let lines = array(lyrics, "line");
    let Some(main_line) = lines.get(index) else { return (None, None) };
    let main_start = main_line.get("start").and_then(Value::as_f64);
    let cue_text = cue_line.get("value").and_then(Value::as_str).unwrap_or("").trim();
    let mut alternates = Vec::new();
    let mut at = index + 1;
    while at < lines.len()
        && lines[at].get("start").and_then(Value::as_f64) == main_start
        && !array(lyrics, "cueLine")
            .iter()
            .any(|candidate| candidate.get("index").and_then(Value::as_u64) == Some(at as u64))
    {
        let value = lines[at].get("value").and_then(Value::as_str).unwrap_or("").trim();
        if !value.is_empty() && value != cue_text {
            alternates.push(value.to_owned());
        }
        at += 1;
    }
    if alternates.is_empty() {
        return (None, None);
    }
    if alternates.len() == 1 {
        return (Some(alternates[0].clone()), None);
    }
    let romanization_candidates: Vec<String> =
        if has_cjk_script(main_line.get("value").and_then(Value::as_str).unwrap_or("")) {
            alternates.iter().filter(|candidate| is_romanization_candidate(candidate)).cloned().collect()
        } else {
            Vec::new()
        };
    let romanization = (romanization_candidates.len() == 1).then(|| romanization_candidates[0].clone());
    let translation = alternates.iter().find(|candidate| Some(*candidate) != romanization.as_ref()).cloned();
    (translation, romanization)
}

pub fn parse_navidrome_structured_lyrics(lyrics: &Value, include_interludes: bool) -> Value {
    let cue_lines: Vec<Value> = pick_main_cue_lines(lyrics)
        .into_iter()
        .filter(|cue_line| array(cue_line, "cue").iter().any(|cue| finite_time(cue.get("start")).is_some()))
        .collect();
    if cue_lines.is_empty() {
        return parse_line_lyrics(lyrics, include_interludes);
    }
    let lines: Vec<Value> = cue_lines
        .iter()
        .enumerate()
        .map(|(line_index, cue_line)| {
            let cues = array(cue_line, "cue");
            let start = adjusted_time(cue_line.get("start"), lyrics)
                .or_else(|| adjusted_time(cues.first().and_then(|cue| cue.get("start")), lyrics))
                .unwrap_or(0.0);
            let next_line_start =
                cue_lines.get(line_index + 1).and_then(|next| adjusted_time(next.get("start"), lyrics));
            let explicit_end = adjusted_time(cue_line.get("end"), lyrics);
            let fallback_end = explicit_end.or(next_line_start).unwrap_or(start + 5.0);
            let words: Vec<Value> = cues
                .iter()
                .enumerate()
                .filter_map(|(word_index, cue)| {
                    let word_start = adjusted_time(cue.get("start"), lyrics)?;
                    let next_word_start =
                        cues.get(word_index + 1).and_then(|next| adjusted_time(next.get("start"), lyrics));
                    let end = (adjusted_time(cue.get("end"), lyrics).or(next_word_start).unwrap_or(fallback_end))
                        .max(word_start + 0.001);
                    Some(word_json(cue.get("value").and_then(Value::as_str).unwrap_or(""), word_start, end))
                })
                .collect();
            let last_word_end = words.last().and_then(|word| word.get("endTime")).and_then(Value::as_f64);
            let end = explicit_end.or(last_word_end).unwrap_or(fallback_end).max(start + 0.001);
            let (translation, romanization) = find_inline_alternates(lyrics, cue_line);
            let joined = words.iter().filter_map(|word| word.get("text").and_then(Value::as_str)).collect::<String>();
            let cue_value = cue_line.get("value").and_then(Value::as_str).unwrap_or("");
            let mut line = Map::new();
            line.insert("words".to_owned(), json!(words));
            line.insert("startTime".to_owned(), number(start));
            line.insert("endTime".to_owned(), number(end));
            line.insert("fullText".to_owned(), json!(if cue_value.is_empty() { joined } else { cue_value.to_owned() }));
            if let Some(translation) = translation {
                line.insert("translation".to_owned(), json!(translation));
            }
            if let Some(romanization) = romanization {
                line.insert("romanization".to_owned(), json!(romanization));
            }
            Value::Object(line)
        })
        .collect();
    lyric_data(finalize_lines(lines, include_interludes), lyrics)
}

fn lower_bound(entries: &[(f64, String)], time: f64) -> usize {
    entries.partition_point(|entry| entry.0 < time)
}
fn find_translations(starts: &[f64], entries: &[(f64, String)]) -> Vec<Option<String>> {
    let mut translations = vec![None; starts.len()];
    if starts.is_empty() || entries.is_empty() {
        return translations;
    }
    let mut candidates = Vec::new();
    for (line, start) in starts.iter().enumerate() {
        let first = lower_bound(entries, start - 1.0);
        for entry_index in first..entries.len() {
            if entries[entry_index].0 >= start + 1.0 {
                break;
            }
            let diff = (entries[entry_index].0 - start).abs();
            if diff < 1.0 {
                candidates.push((diff, line, entry_index));
            }
        }
    }
    candidates.sort_by(|left, right| left.0.total_cmp(&right.0).then(left.1.cmp(&right.1)).then(left.2.cmp(&right.2)));
    let mut entries_taken = vec![false; entries.len()];
    for (_, line, entry) in candidates {
        if translations[line].is_none() && !entries_taken[entry] {
            entries_taken[entry] = true;
            translations[line] = Some(entries[entry].1.clone());
        }
    }
    translations
}

pub fn parse_navidrome_structured_lyrics_collection(lyrics_list: &Value, include_interludes: bool) -> Value {
    let main = select_preferred_navidrome_structured_lyric(Some(lyrics_list), "main");
    if main.is_null() {
        return Value::Null;
    }
    let parsed = parse_navidrome_structured_lyrics(&main, include_interludes);
    if parsed.is_null() {
        return Value::Null;
    }
    let starts: Vec<f64> = parsed["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|line| line.get("startTime").and_then(Value::as_f64))
        .collect();
    let translation_track = select_preferred_navidrome_structured_lyric(Some(lyrics_list), "translation");
    let pronunciation_track = select_preferred_navidrome_structured_lyric(Some(lyrics_list), "pronunciation");
    let translations = find_translations(&starts, &timed_entries(Some(&translation_track)));
    let romanizations = find_translations(&starts, &timed_entries(Some(&pronunciation_track)));
    let mut out = parsed.clone();
    let lines: Vec<Value> = parsed["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, line)| {
            let mut next = line.clone();
            if let Some(text) = translations.get(index).and_then(|text| text.clone()) {
                next["translation"] = json!(text);
            }
            if let Some(text) = romanizations.get(index).and_then(|text| text.clone()) {
                next["romanization"] = json!(text);
            }
            next
        })
        .collect();
    out["lines"] = json!(lines);
    out
}
