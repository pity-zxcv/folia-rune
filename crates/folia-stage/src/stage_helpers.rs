//! Renderer-side Stage entry helpers ported from upstream `appStageHelpers.ts`.

use serde_json::Value;

use crate::{StageLyricsClock, StageLyricsClockUpdate, StageLyricsSession, StageMediaSession};

fn finite(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|value| value.is_finite())
}

pub fn get_stage_lyrics_timeline_bounds(lyric_data: Option<&Value>) -> (f64, f64) {
    let Some(lines) = lyric_data.and_then(|data| data.get("lines")).and_then(Value::as_array).filter(|lines| !lines.is_empty()) else {
        return (0.0, 0.0);
    };
    let first_start = finite(lines.first().and_then(|line| line.get("startTime"))).unwrap_or(0.0).max(0.0);
    let end = lines.iter().fold(first_start, |max_end, line| {
        let line_end = finite(line.pointer("/renderHints/renderEndTime")).or_else(|| finite(line.get("endTime")));
        line_end.map(|line_end| max_end.max(line_end)).unwrap_or(max_end)
    });
    (first_start, first_start.max(end))
}

pub fn build_stage_entry_key(
    entry_kind: Option<&str>,
    lyrics_session: Option<&StageLyricsSession>,
    media_session: Option<&StageMediaSession>,
) -> Option<String> {
    if entry_kind == Some("lyrics") {
        if let Some(session) = lyrics_session {
            return Some(format!(
                "lyrics::{}::{}::{}",
                session.updated_at,
                session.lyric_source.as_ref().and_then(|source| source.get("type")).and_then(Value::as_str).unwrap_or("none"),
                session.title.as_deref().unwrap_or("")
            ));
        }
    }
    if entry_kind == Some("media") {
        if let Some(session) = media_session {
            return Some(format!("media::{}::{}::{}", session.id, session.audio_src, session.updated_at));
        }
    }
    None
}

/// Where an external player's clock is now, in seconds. Uses f64 because JS times are not integral.
pub fn stage_lyrics_clock_time_sec(clock: &StageLyricsClock, now_ms: f64) -> f64 {
    (clock.position_ms as f64 + if clock.paused { 0.0 } else { (now_ms - clock.sampled_at_ms as f64).max(0.0) }).max(0.0) / 1000.0
}

pub fn latest_stage_lyrics_clock(session: &StageLyricsSession, update: Option<&StageLyricsClockUpdate>) -> Option<StageLyricsClock> {
    let sent = update.filter(|update| update.session_updated_at == session.updated_at).map(|update| update.clock);
    match (session.clock, sent) {
        (_, None) => session.clock,
        (None, Some(sent)) => Some(sent),
        (Some(current), Some(sent)) => Some(if sent.sampled_at_ms >= current.sampled_at_ms { sent } else { current }),
    }
}

pub fn with_latest_stage_lyrics_clock(session: &StageLyricsSession, update: Option<&StageLyricsClockUpdate>) -> StageLyricsSession {
    let clock = latest_stage_lyrics_clock(session, update);
    let sent_for_it = update.is_some_and(|update| update.session_updated_at == session.updated_at);
    let duration_ms = if sent_for_it { update.and_then(|update| update.duration_ms).or(session.duration_ms) } else { session.duration_ms };
    if clock == session.clock && duration_ms == session.duration_ms {
        return session.clone();
    }
    let mut next = session.clone();
    next.clock = clock;
    next.duration_ms = duration_ms;
    next
}

pub fn get_stage_lyrics_session_timeline(session: &StageLyricsSession, lyric_data: Option<&Value>) -> (f64, f64, f64) {
    let (start, end) = get_stage_lyrics_timeline_bounds(lyric_data);
    let duration_sec = session.duration_ms.filter(|duration| *duration > 0).map(|duration| duration as f64 / 1000.0).unwrap_or(0.0);
    if session.clock.is_some() {
        return (0.0, duration_sec, duration_sec);
    }
    let end = end.max(duration_sec);
    (start, end, end)
}
