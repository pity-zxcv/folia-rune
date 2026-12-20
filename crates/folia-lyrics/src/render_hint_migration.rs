//! JSON-shaped render-hint migration from upstream `renderHints.ts`/`storageMigration.ts`.

use serde_json::{Value, json};

pub const MICRO_LINE_DURATION_THRESHOLD: f64 = 0.10;
pub const SHORT_LINE_DURATION_THRESHOLD: f64 = 0.18;
pub const MICRO_LINE_RENDER_FLOOR: f64 = 0.067;

fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 { json!(value as i64) } else { json!(value) }
}
fn time(line: &Value, key: &str) -> f64 { line.get(key).and_then(Value::as_f64).unwrap_or(0.0) }
fn clamp(value: f64, min: f64, max: f64) -> f64 { value.max(min).min(max) }
fn transition_timing(raw_duration: f64, transition: &str, reveal: &str) -> (f64, f64, f64) {
    if transition == "none" { return (0.0, 0.0, 0.0); }
    if transition == "fast" {
        return (clamp(raw_duration * 0.45, 0.045, 0.06), clamp(raw_duration * 0.22, 0.03, 0.04), if reveal == "instant" { 0.0 } else { 0.03 });
    }
    let base = raw_duration.max(0.12);
    ((base * 0.34).clamp(0.22, 0.42), (base * 0.18).clamp(0.18, 0.32), if reveal == "instant" { 0.0 } else { 0.06 })
}

pub fn build_line_render_hints_json(line: &Value) -> Value {
    let start = time(line, "startTime");
    let end = time(line, "endTime");
    let raw_duration = (end - start).max(0.0);
    let timing_class = if raw_duration < MICRO_LINE_DURATION_THRESHOLD { "micro" } else if raw_duration < SHORT_LINE_DURATION_THRESHOLD { "short" } else { "normal" };
    let transition = match timing_class { "micro" => "none", "short" => "fast", _ => "normal" };
    let reveal = match timing_class { "micro" => "instant", "short" => "fast", _ => "normal" };
    let render_end = if transition == "none" {
        end.max(start + MICRO_LINE_RENDER_FLOOR)
    } else {
        let (enter, exit, hold) = transition_timing(raw_duration, transition, reveal);
        let last_word_end = line.get("words").and_then(Value::as_array).and_then(|words| words.last()).and_then(|word| word.get("endTime")).and_then(Value::as_f64).unwrap_or(end);
        let pass_start = last_word_end.max(start) + hold;
        let exit_start = if transition == "fast" { (start + enter + 0.01).max(pass_start).max(end - exit) } else { pass_start.max(end - exit) };
        end.max(exit_start + exit)
    };
    json!({
        "rawDuration": number(raw_duration),
        "timingClass": timing_class,
        "renderEndTime": number(render_end),
        "lineTransitionMode": transition,
        "wordRevealMode": reveal,
    })
}

fn same_hints(line: &Value, expected: &Value) -> bool {
    line.get("renderHints") == Some(expected)
}

pub fn migrate_lyric_lines_render_hints(lines: &Value) -> Value {
    let Some(lines) = lines.as_array() else { return json!({"value":lines,"changed":false}) };
    let mut changed = false;
    let next: Vec<Value> = lines.iter().map(|line| {
        let hints = build_line_render_hints_json(line);
        if same_hints(line, &hints) { line.clone() } else {
            changed = true;
            let mut next = line.clone();
            next["renderHints"] = hints;
            next
        }
    }).collect();
    json!({"value": if changed { json!(next) } else { json!(lines) }, "changed": changed})
}

pub fn migrate_lyric_data_render_hints(lyrics: &Value) -> Value {
    if lyrics.is_null() { return json!({"value":null,"changed":false}) }
    let migration = migrate_lyric_lines_render_hints(&lyrics["lines"]);
    if migration["changed"] != Value::Bool(true) { return json!({"value":lyrics,"changed":false}) }
    let mut value = lyrics.clone();
    value["lines"] = migration["value"].clone();
    json!({"value":value,"changed":true})
}

pub fn migrate_matched_lyrics_carrier_render_hints(carrier: &Value) -> Value {
    if carrier.get("matchedLyrics").is_none_or(Value::is_null) { return json!({"value":carrier,"changed":false}) }
    let migration = migrate_lyric_data_render_hints(&carrier["matchedLyrics"]);
    if migration["changed"] != Value::Bool(true) { return json!({"value":carrier,"changed":false}) }
    let mut value = carrier.clone();
    value["matchedLyrics"] = migration["value"].clone();
    json!({"value":value,"changed":true})
}

pub fn migrate_local_songs_render_hints(songs: &Value) -> Value {
    let Some(items) = songs.as_array() else { return json!({"value":songs,"changed":false,"changedSongs":[]}) };
    let mut changed = false;
    let mut changed_songs = Vec::new();
    let next: Vec<Value> = items.iter().map(|song| {
        let migration = migrate_matched_lyrics_carrier_render_hints(song);
        if migration["changed"] == Value::Bool(true) {
            changed = true;
            changed_songs.push(migration["value"].clone());
            migration["value"].clone()
        } else { song.clone() }
    }).collect();
    json!({"value": if changed { json!(next) } else { songs.clone() }, "changed": changed, "changedSongs": changed_songs})
}
