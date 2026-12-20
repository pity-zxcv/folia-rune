//! PlayerCap event reduction and lyric mapping from upstream `playerCapSession.ts`/`playerCapMapping.ts`.

use folia_lyrics::migrate_lyric_lines_render_hints;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

const LAST_LINE_FALLBACK_SEC: f64 = 5.0;
const INTERLUDE_GAP_SEC: f64 = 3.0;

fn number(value: Option<&Value>) -> f64 {
    value.and_then(Value::as_f64).filter(|value| value.is_finite()).unwrap_or(0.0)
}

fn text(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn insert_text_if(map: &mut Map<String, Value>, key: &str, value: &str) {
    if !value.is_empty() {
        map.insert(key.to_owned(), json!(value));
    }
}

/// Cover base64 → a directly usable image source, including upstream's defensive bare-base64 fallback.
pub fn to_cover_src(cover_base64: &str, cover_url: &str) -> String {
    let base64 = cover_base64.trim();
    if !base64.is_empty() {
        if base64.starts_with("data:") || base64.starts_with("http") {
            return base64.to_owned();
        }
        return format!("data:image/jpeg;base64,{base64}");
    }
    cover_url.to_owned()
}

/// `song_info_update` → track snapshot. Name/singer are authoritative; title is never parsed.
pub fn map_song_info_to_track(data: &Value) -> Value {
    let name = text(data.get("name"));
    let title = text(data.get("title"));
    json!({
        "name": if name.is_empty() { title.clone() } else { name },
        "artist": text(data.get("singer")),
        "coverUrl": to_cover_src(&text(data.get("cover_base64")), &text(data.get("cover"))),
        "title": if title.is_empty() { text(data.get("name")) } else { title },
    })
}

/// `status_update.status` → playback state. Unknown states fail safe to idle.
pub fn map_status_to_playback_state(status: &str) -> &'static str {
    match status {
        "playing" => "playing",
        "paused" => "paused",
        _ => "idle",
    }
}

fn detailed_words(line: &Value) -> Option<&Vec<Value>> {
    line.get("text_detailed")
        .and_then(|detailed| detailed.get("words"))
        .and_then(Value::as_array)
        .filter(|words| !words.is_empty())
}

fn line_content_end(line: &Value, basis: &str, start: f64) -> f64 {
    detailed_words(line).map_or(start, |words| {
        words.iter().fold(start, |end, word| end.max(number(word.get(basis)) + number(word.get("duration"))))
    })
}

fn build_line(line: &Value, basis: &str, start_time: f64, next_start: Option<f64>) -> Value {
    let words_detail = detailed_words(line);
    let raw_end = if let Some(words) = words_detail {
        words.iter().fold(start_time, |end, word| end.max(number(word.get(basis)) + number(word.get("duration"))))
    } else if let Some(next_start) = next_start {
        let gap = next_start - start_time;
        let reading_cap = text(line.get("text")).len() as f64 * 0.5 + 2.0;
        if gap > reading_cap && gap > 5.0 { start_time + reading_cap } else { next_start }
    } else {
        start_time + LAST_LINE_FALLBACK_SEC
    };
    let mut end_time = match next_start {
        None => raw_end,
        Some(next_start) if raw_end >= next_start || next_start - raw_end <= INTERLUDE_GAP_SEC => next_start,
        Some(_) => raw_end,
    };
    if end_time < start_time {
        end_time = start_time;
    }
    let line_text = text(line.get("text"));
    let words: Vec<Value> = if let Some(words) = words_detail {
        words
            .iter()
            .map(|word| {
                json!({
                    "text": text(word.get("text")),
                    "startTime": number(word.get(basis)),
                    "endTime": number(word.get(basis)) + number(word.get("duration")),
                })
            })
            .collect()
    } else {
        vec![json!({"text":line_text,"startTime":start_time,"endTime":end_time})]
    };
    let mut out = Map::new();
    out.insert("words".to_owned(), json!(words));
    out.insert("startTime".to_owned(), json!(start_time));
    out.insert("endTime".to_owned(), json!(end_time));
    out.insert("fullText".to_owned(), json!(line_text));
    let translation = text(line.get("sub_text"));
    insert_text_if(&mut out, "translation", if translation.trim().is_empty() { "" } else { translation.as_str() });
    Value::Object(out)
}

/// Raw PlayerCap line construction before interludes/render hints.
pub fn build_lyric_lines(data: &Value, basis: &str) -> Vec<Value> {
    let usable: Vec<&Value> = data
        .get("lyrics")
        .and_then(Value::as_array)
        .map(|lines| lines.iter().filter(|line| number(line.get("index")) >= 0.0).collect())
        .unwrap_or_default();
    let mut starts = Vec::new();
    let mut previous_content_end = f64::NEG_INFINITY;
    for line in &usable {
        let start = number(line.get(basis)).max(previous_content_end);
        starts.push(start);
        previous_content_end = line_content_end(line, basis, start);
    }
    usable
        .iter()
        .enumerate()
        .map(|(index, line)| build_line(line, basis, starts[index], starts.get(index + 1).copied()))
        .collect()
}

fn interlude(start: f64, end: f64) -> Value {
    let duration = end - start;
    let step = duration / 6.0;
    let words: Vec<Value> = (0..6)
        .map(|index| {
            let index = index as f64;
            json!({"text":".","startTime":start + index * step,"endTime":start + (index + 1.0) * step})
        })
        .collect();
    json!({"startTime":start,"endTime":end,"fullText":"......","words":words})
}

fn attach_interludes(lines: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(first) = lines.first() {
        let first_start = number(first.get("startTime"));
        if first_start > 3.0 {
            out.push(interlude(0.5, first_start - 0.5));
        }
    }
    for (index, line) in lines.iter().enumerate() {
        out.push(line.clone());
        if let Some(next) = lines.get(index + 1) {
            let end = number(line.get("endTime"));
            let next_start = number(next.get("startTime"));
            if next_start - end > 3.0 {
                out.push(interlude(end + 0.05, next_start - 0.05));
            }
        }
    }
    out
}

fn finalize_lines(lines: Vec<Value>) -> Vec<Value> {
    let lines = attach_interludes(&lines);
    let migration = migrate_lyric_lines_render_hints(&json!(lines));
    migration.get("value").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// `all_lyrics` → Folia lyric data. Instrumental/empty input is null, not an empty line list.
pub fn map_all_lyrics_to_lyric_data(data: &Value, basis: &str) -> Value {
    if number(data.get("count")) == 0.0 || data.get("lyrics").and_then(Value::as_array).is_none_or(|lines| lines.is_empty()) {
        return Value::Null;
    }
    let lines = build_lyric_lines(data, basis);
    if lines.is_empty() {
        return Value::Null;
    }
    let is_word_by_word = data
        .get("lyrics")
        .and_then(Value::as_array)
        .is_some_and(|lines| lines.iter().any(|line| detailed_words(line).is_some()));
    let mut out = Map::new();
    out.insert("lines".to_owned(), json!(finalize_lines(lines)));
    let title = text(data.get("title"));
    insert_text_if(&mut out, "title", if title.trim().is_empty() { "" } else { title.as_str() });
    out.insert("isWordByWord".to_owned(), json!(is_word_by_word));
    Value::Object(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerCapClock {
    pub position_sec: f64,
    pub duration_sec: f64,
    pub anchored_at_ms: f64,
    pub playing: bool,
}

/// Current real playback position extrapolated from the anchor and clamped to duration when known.
pub fn current_position(clock: &PlayerCapClock, now_ms: f64) -> f64 {
    let elapsed = if clock.playing { ((now_ms - clock.anchored_at_ms) / 1000.0).max(0.0) } else { 0.0 };
    let position = clock.position_sec + elapsed;
    if clock.duration_sec > 0.0 { position.clamp(0.0, clock.duration_sec) } else { position.max(0.0) }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerCapSessionState {
    pub active_player: Option<String>,
    pub connection_status: String,
    pub player_state: String,
    pub track: Value,
    pub lyrics: Value,
    pub clock: PlayerCapClock,
}

impl Default for PlayerCapSessionState {
    fn default() -> Self {
        initial_player_cap_session()
    }
}

pub fn initial_player_cap_session() -> PlayerCapSessionState {
    PlayerCapSessionState {
        active_player: None,
        connection_status: "idle".to_owned(),
        player_state: "idle".to_owned(),
        track: Value::Null,
        lyrics: Value::Null,
        clock: PlayerCapClock { position_sec: 0.0, duration_sec: 0.0, anchored_at_ms: 0.0, playing: false },
    }
}

fn clear_content(state: &PlayerCapSessionState) -> PlayerCapSessionState {
    let mut next = state.clone();
    next.track = Value::Null;
    next.lyrics = Value::Null;
    next.player_state = "idle".to_owned();
    next.clock.position_sec = 0.0;
    next.clock.playing = false;
    next
}

#[derive(Debug, Clone, Copy)]
pub struct PlayerCapReduceOptions<'a> {
    pub time_basis: &'a str,
    pub now_ms: f64,
    pub sticky: bool,
}

/// One live PlayerCap frame → the next session state, including upstream sticky-clear semantics.
pub fn reduce_playercap_event(
    state: &PlayerCapSessionState,
    event: &crate::PlayerCapEvent,
    options: PlayerCapReduceOptions<'_>,
) -> PlayerCapSessionState {
    let mut next = state.clone();
    match event.kind.as_str() {
        "player_clear" => {
            if options.sticky {
                return next;
            }
            next = clear_content(state);
            next.active_player = None;
        }
        "player_switch" => {
            let to = text(event.data.get("to"));
            if to.is_empty() {
                if options.sticky {
                    return next;
                }
                next = clear_content(state);
                next.active_player = None;
            } else {
                next = clear_content(state);
                next.active_player = Some(to);
            }
        }
        "status_update" => {
            let player_state = map_status_to_playback_state(&text(event.data.get("status")));
            next.player_state = player_state.to_owned();
            next.clock.position_sec = current_position(&state.clock, options.now_ms);
            next.clock.anchored_at_ms = options.now_ms;
            next.clock.playing = player_state == "playing";
        }
        "song_info_update" => {
            next.track = map_song_info_to_track(&event.data);
        }
        "all_lyrics" => {
            next.lyrics = map_all_lyrics_to_lyric_data(&event.data, options.time_basis);
            next.clock = PlayerCapClock {
                position_sec: number(event.data.get("position")),
                duration_sec: {
                    let duration = number(event.data.get("duration"));
                    if duration != 0.0 { duration } else { state.clock.duration_sec }
                },
                anchored_at_ms: options.now_ms,
                playing: state.player_state == "playing",
            };
        }
        "lyric_update" => {
            next.clock.position_sec = number(event.data.get("position"));
            next.clock.anchored_at_ms = options.now_ms;
        }
        "playback_pause" => {
            next.player_state = "paused".to_owned();
            let position = event.data.get("position").and_then(Value::as_f64).filter(|value| value.is_finite());
            next.clock.position_sec = position.unwrap_or_else(|| current_position(&state.clock, options.now_ms));
            next.clock.anchored_at_ms = options.now_ms;
            next.clock.playing = false;
        }
        "playback_resume" => {
            next.player_state = "playing".to_owned();
            let position = event.data.get("position").and_then(Value::as_f64).filter(|value| value.is_finite());
            next.clock.position_sec = position.unwrap_or_else(|| current_position(&state.clock, options.now_ms));
            next.clock.anchored_at_ms = options.now_ms;
            next.clock.playing = true;
        }
        "lyric_idle" => {
            if options.sticky {
                return next;
            }
            next.lyrics = Value::Null;
        }
        _ => {}
    }
    next
}
