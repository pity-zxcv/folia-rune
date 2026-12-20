//! Pure Now Playing clock/content-key helpers ported from upstream `utils/nowPlayingClock.ts`.

use serde_json::Value;

use crate::{NowPlayingLyricPayload, NowPlayingTrackSnapshot};

pub const NOW_PLAYING_PROGRESS_QUERY_URL: &str = "http://localhost:9863/api/query/progress";
pub const NOW_PLAYING_PROGRESS_POLL_INTERVAL_MS: u64 = 7000;
pub const NOW_PLAYING_PROGRESS_CORRECTION_THRESHOLD_SEC: f64 = 0.2;

pub fn clamp_now_playing_time_sec(time_sec: f64, duration_sec: f64) -> f64 {
    let safe_time = if time_sec.is_nan() { time_sec } else { time_sec.max(0.0) };
    if duration_sec <= 0.0 {
        return safe_time;
    }
    if safe_time.is_nan() || duration_sec.is_nan() { f64::NAN } else { safe_time.min(duration_sec) }
}

/// Applies the upstream half-RTT compensation while playback is moving.
pub fn resolve_now_playing_anchor_time(progress_ms: f64, rtt_ms: f64, paused: bool, duration_sec: f64) -> f64 {
    let safe_progress_ms = progress_ms.max(0.0);
    let safe_rtt_ms = rtt_ms.max(0.0);
    let corrected_ms = if paused { safe_progress_ms } else { safe_progress_ms + safe_rtt_ms / 2.0 };
    clamp_now_playing_time_sec(corrected_ms / 1000.0, duration_sec)
}

pub fn should_apply_now_playing_progress_correction(display_time_sec: f64, candidate_time_sec: f64) -> bool {
    should_apply_now_playing_progress_correction_with_threshold(
        display_time_sec,
        candidate_time_sec,
        NOW_PLAYING_PROGRESS_CORRECTION_THRESHOLD_SEC,
    )
}

pub fn should_apply_now_playing_progress_correction_with_threshold(
    display_time_sec: f64,
    candidate_time_sec: f64,
    threshold_sec: f64,
) -> bool {
    (candidate_time_sec - display_time_sec).abs() > threshold_sec
}

/// JavaScript `Number(value)` conversion for the progress endpoint's loose response value.
pub fn parse_now_playing_progress_response_ms(value: &Value) -> Option<u64> {
    let numeric = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.parse::<f64>().ok()?,
        Value::Null => 0.0,
        Value::Bool(flag) => u8::from(*flag) as f64,
        Value::Array(_) | Value::Object(_) => return None,
    };
    if !numeric.is_finite() {
        return None;
    }
    Some(numeric.floor().max(0.0) as u64)
}

fn js_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn push_field(out: &mut String, first: &mut bool, key: &str, value: String) {
    if !*first {
        out.push(',');
    }
    *first = false;
    out.push_str(&js_string(key));
    out.push(':');
    out.push_str(&value);
}

fn track_key_json(track: Option<&NowPlayingTrackSnapshot>) -> String {
    let Some(track) = track else { return "null".to_owned() };
    let mut out = String::from("{");
    let mut first = true;
    if let Some(id) = &track.id {
        push_field(&mut out, &mut first, "id", js_string(id));
    }
    push_field(&mut out, &mut first, "title", js_string(&track.title));
    push_field(&mut out, &mut first, "artist", js_string(&track.artist));
    push_field(&mut out, &mut first, "album", js_string(&track.album));
    if let Some(cover_url) = &track.cover_url {
        push_field(&mut out, &mut first, "coverUrl", js_string(cover_url));
    }
    if let Some(duration_ms) = track.duration_ms {
        push_field(&mut out, &mut first, "durationMs", duration_ms.to_string());
    }
    out.push('}');
    out
}

fn lyric_key_json(lyric: Option<&NowPlayingLyricPayload>) -> String {
    let Some(lyric) = lyric else { return "null".to_owned() };
    let mut out = String::from("{");
    let mut first = true;
    if let Some(source) = &lyric.source {
        push_field(&mut out, &mut first, "source", js_string(source));
    }
    push_field(&mut out, &mut first, "title", js_string(&lyric.title));
    push_field(&mut out, &mut first, "artist", js_string(&lyric.artist));
    if let Some(duration_ms) = lyric.duration_ms {
        push_field(&mut out, &mut first, "durationMs", duration_ms.to_string());
    }
    push_field(&mut out, &mut first, "hasLyric", lyric.has_lyric.to_string());
    push_field(&mut out, &mut first, "hasTranslatedLyric", lyric.has_translated_lyric.to_string());
    push_field(&mut out, &mut first, "hasKaraokeLyric", lyric.has_karaoke_lyric.to_string());
    if let Some(lrc) = &lyric.lrc {
        push_field(&mut out, &mut first, "lrc", js_string(lrc));
    }
    if let Some(translated) = &lyric.translated_lyric {
        push_field(&mut out, &mut first, "translatedLyric", js_string(translated));
    }
    if let Some(karaoke) = &lyric.karaoke_lyric {
        push_field(&mut out, &mut first, "karaokeLyric", js_string(karaoke));
    }
    out.push('}');
    out
}

/// Upstream's exact JSON.stringify key, including object insertion order and omitted undefined fields.
pub fn build_now_playing_content_load_key(
    track: Option<&NowPlayingTrackSnapshot>,
    lyric: Option<&NowPlayingLyricPayload>,
) -> Option<String> {
    if track.is_none() && lyric.is_none() {
        return None;
    }
    Some(format!("{{\"track\":{},\"lyric\":{}}}", track_key_json(track), lyric_key_json(lyric)))
}
