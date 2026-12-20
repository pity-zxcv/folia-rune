use folia_stage::{
    StageLyricsClock, StageLyricsClockUpdate, StageLyricsSession, StageMediaSession, build_stage_entry_key,
    get_stage_lyrics_session_timeline, get_stage_lyrics_timeline_bounds, latest_stage_lyrics_clock,
    stage_lyrics_clock_time_sec, with_latest_stage_lyrics_clock,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("stage-helpers-fixture.json")).unwrap()
}

fn lyric_data() -> Value {
    json!({"lines":[
        {"startTime":1.5,"endTime":2.5,"renderHints":{"renderEndTime":3.25}},
        {"startTime":2.5,"endTime":4.5}
    ]})
}

fn base_session() -> StageLyricsSession {
    StageLyricsSession {
        title: Some("Song".to_owned()),
        artist: Some("Artist".to_owned()),
        album: Some("Album".to_owned()),
        lyric_source: None,
        duration_ms: Some(6000),
        cover_url: Some("cover".to_owned()),
        clock: None,
        updated_at: 42,
    }
}

fn clock() -> StageLyricsClock {
    StageLyricsClock { position_ms: 1000, paused: false, sampled_at_ms: 5000 }
}

fn close(actual: f64, expected: &Value) {
    assert!((actual - expected.as_f64().unwrap()).abs() < 1e-9, "{actual} != {expected}");
}

#[test]
fn stage_helpers_match_upstream_fixture() {
    let fixture = fixture();
    assert_eq!(get_stage_lyrics_timeline_bounds(None), (0.0, 0.0));
    let bounds = get_stage_lyrics_timeline_bounds(Some(&lyric_data()));
    close(bounds.0, &fixture["bounds"]["startTimeSec"]);
    close(bounds.1, &fixture["bounds"]["endTimeSec"]);

    let mut entry = base_session();
    entry.lyric_source = Some(json!({"type":"local"}));
    assert_eq!(build_stage_entry_key(Some("lyrics"), Some(&entry), None).unwrap(), fixture["entryLyrics"].as_str().unwrap());
    entry.lyric_source = None;
    assert_eq!(build_stage_entry_key(Some("lyrics"), Some(&entry), None).unwrap(), fixture["entryLyricsNoSource"].as_str().unwrap());
    let media = StageMediaSession {
        id: "media-1".to_owned(), title: String::new(), artist: String::new(), album: None, duration_ms: None,
        cover_url: None, cover_art_url: None, audio_url: None, audio_src: "audio-url".to_owned(), audio_mime_type: None,
        cover_mime_type: None, lyrics_text: None, lyrics_format: None, updated_at: 99,
    };
    assert_eq!(build_stage_entry_key(Some("media"), None, Some(&media)).unwrap(), fixture["entryMedia"].as_str().unwrap());
    assert_eq!(build_stage_entry_key(None, None, None), None);

    close(stage_lyrics_clock_time_sec(&clock(), 7500.0), &fixture["clockRunning"]);
    close(stage_lyrics_clock_time_sec(&StageLyricsClock { paused: true, ..clock() }, 7500.0), &fixture["clockPaused"]);

    let mut session = base_session();
    session.clock = Some(clock());
    let newer = StageLyricsClockUpdate {
        session_updated_at: 42,
        clock: StageLyricsClock { position_ms: 2200, paused: true, sampled_at_ms: 7000 },
        duration_ms: Some(8000),
    };
    let older = StageLyricsClockUpdate {
        session_updated_at: 42,
        clock: StageLyricsClock { position_ms: 500, paused: false, sampled_at_ms: 6000 },
        duration_ms: Some(9000),
    };
    let wrong = StageLyricsClockUpdate {
        session_updated_at: 43,
        clock: StageLyricsClock { position_ms: 1, paused: false, sampled_at_ms: 1 },
        duration_ms: Some(2),
    };
    assert_eq!(latest_stage_lyrics_clock(&session, None), Some(clock()));
    assert_eq!(latest_stage_lyrics_clock(&session, Some(&newer)), Some(newer.clock));
    assert_eq!(latest_stage_lyrics_clock(&session, Some(&older)), Some(older.clock));
    assert_eq!(latest_stage_lyrics_clock(&session, Some(&wrong)), Some(clock()));
    let merged = with_latest_stage_lyrics_clock(&session, Some(&newer));
    assert_eq!(merged.clock, Some(newer.clock));
    assert_eq!(merged.duration_ms, Some(8000));

    let with_clock = StageLyricsSession { clock: Some(clock()), ..base_session() };
    let timeline = get_stage_lyrics_session_timeline(&with_clock, Some(&lyric_data()));
    close(timeline.0, &fixture["timelineClock"]["startTimeSec"]);
    close(timeline.1, &fixture["timelineClock"]["endTimeSec"]);
    close(timeline.2, &fixture["timelineClock"]["durationSec"]);
    let timeline = get_stage_lyrics_session_timeline(&base_session(), Some(&lyric_data()));
    close(timeline.0, &fixture["timelineNoClock"]["startTimeSec"]);
    close(timeline.1, &fixture["timelineNoClock"]["endTimeSec"]);
    close(timeline.2, &fixture["timelineNoClock"]["durationSec"]);
    let no_duration = StageLyricsSession { duration_ms: None, ..base_session() };
    let timeline = get_stage_lyrics_session_timeline(&no_duration, Some(&lyric_data()));
    close(timeline.0, &fixture["timelineNoDuration"]["startTimeSec"]);
    close(timeline.1, &fixture["timelineNoDuration"]["endTimeSec"]);
    close(timeline.2, &fixture["timelineNoDuration"]["durationSec"]);
}
