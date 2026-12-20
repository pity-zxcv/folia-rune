use folia_omni::{run_online_lyrics_scenario, OnlineLyricsAutoMatchOutcome, OnlineLyricsProcessed, OnlineLyricsScenario};
use serde_json::{json, Value};

fn lyrics(text: &str, word: bool) -> Value {
    json!({"lines":[{"startTime":0,"endTime":1,"fullText":text,"words":[]}],"isWordByWord":word})
}

fn processed(lyrics: Option<Value>, pure: bool) -> OnlineLyricsProcessed {
    OnlineLyricsProcessed { main_lrc: lyrics.as_ref().map(|_| "own words".to_string()), is_pure_music: pure, lyrics, ..Default::default() }
}

fn plain_lyrics(value: &Value) -> Value {
    if value.is_null() { return Value::Null; }
    json!({
        "text": value.get("lines").and_then(Value::as_array).into_iter().flatten().filter_map(|line| line.get("fullText").and_then(Value::as_str)).collect::<Vec<_>>().join("\n"),
        "word": value.get("isWordByWord").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn plain_state(value: &Value) -> Value {
    if value.is_null() { return Value::Null; }
    json!({
        "lyricsSource": value.get("lyricsSource").cloned().unwrap_or(Value::Null),
        "matchedSongId": value.get("matchedSongId").cloned().unwrap_or(Value::Null),
        "hasOnlineOverride": value.get("hasOnlineOverride").cloned().unwrap_or(Value::Null),
        "matchedLyricsSource": value.get("matchedLyricsSource").cloned().unwrap_or(Value::Null),
        "matchedIsPureMusic": value.get("matchedIsPureMusic").cloned().unwrap_or(Value::Null),
        "onlineOverrideLyrics": plain_lyrics(value.get("onlineOverrideLyrics").unwrap_or(&Value::Null)),
    })
}

fn project_events(events: &[Value]) -> Value {
    Value::Array(events.iter().map(|event| {
        let name = event[0].as_str().unwrap();
        match name {
            "state" => json!(["state", plain_state(&event[1])]),
            "lyrics" => json!(["lyrics", plain_lyrics(&event[1])]),
            "pure" => event.clone(),
            _ => json!([name]),
        }
    }).collect())
}

fn row<'a>(fixture: &'a Value, label: &str) -> &'a Value {
    fixture["rows"].as_array().unwrap().iter().find(|row| row["label"] == label).unwrap()
}

fn assert_row(fixture: &Value, label: &str, scenario: OnlineLyricsScenario) {
    let trace = run_online_lyrics_scenario(scenario);
    let expected = row(fixture, label);
    assert_eq!(project_events(&trace.events), expected["events"], "{label} events\nrust: {}\nupstream: {}", project_events(&trace.events), expected["events"]);
    assert_eq!(trace.provider_calls as u64, expected["providerCalls"].as_u64().unwrap(), "{label} provider calls");
    assert_eq!(trace.auto_calls as u64, expected["autoCalls"].as_u64().unwrap(), "{label} auto calls");
    let save_states = trace.save_states.iter().map(|state| plain_state(state)).collect::<Vec<_>>();
    assert_eq!(Value::Array(save_states), expected["saveStates"], "{label} save states");
    let expected_cache = expected["cacheWrites"].as_array().unwrap().iter().filter(|entry| entry.get("text").is_some()).cloned().collect::<Vec<_>>();
    let cache = trace.cache_writes.iter().map(|lyrics| plain_lyrics(lyrics)).collect::<Vec<_>>();
    assert_eq!(Value::Array(cache), Value::Array(expected_cache), "{label} cache writes");
    let expected_metadata = expected["cacheWrites"].as_array().unwrap().iter().filter(|entry| entry.get("unexpected").is_some()).count();
    assert_eq!(trace.metadata_writes, expected_metadata, "{label} metadata writes");
}

#[test]
fn online_lyrics_orchestration_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/online-lyrics-orchestration-fixture.json")).unwrap();
    let own = lyrics("own words", true);

    assert_row(&fixture, "authoritativeCached", OnlineLyricsScenario {
        online_state: Some(json!({"lyricsSource":"imported","hasOnlineOverride":false})),
        cached_lyrics: Some(lyrics("cached words", false)),
        ..Default::default()
    });

    assert_row(&fixture, "prefetchedPureMusic", OnlineLyricsScenario {
        auto_use_best_lyric: false,
        prefetched_raw: Some(OnlineLyricsProcessed { is_pure_music: true, main_lrc: Some(String::new()), ..Default::default() }),
        ..Default::default()
    });

    assert_row(&fixture, "prefetchedNoAutoSetting", OnlineLyricsScenario {
        auto_use_best_lyric: false,
        prefetched_lyrics: Some(lyrics("prefetched words", false)),
        prefetched_raw: Some(OnlineLyricsProcessed { main_lrc: Some("prefetched words".into()), ..Default::default() }),
        ..Default::default()
    });

    assert_row(&fixture, "ownWordTimingKept", OnlineLyricsScenario {
        provider_answer: processed(Some(own.clone()), false),
        settles_own_word_timing: true,
        ..Default::default()
    });

    assert_row(&fixture, "autoMatchOther", OnlineLyricsScenario {
        provider_answer: processed(Some(own.clone()), false),
        auto_match: OnlineLyricsAutoMatchOutcome::Match {
            source: "qq".into(), id: "other".into(), lyrics: lyrics("replacement words", false), provider_platform: Some("qq".into()),
        },
        ..Default::default()
    });

    assert_row(&fixture, "autoMatchPureMusic", OnlineLyricsScenario {
        provider_answer: processed(Some(own.clone()), false),
        auto_match: OnlineLyricsAutoMatchOutcome::PureMusic,
        ..Default::default()
    });

    assert_row(&fixture, "autoMatchThrows", OnlineLyricsScenario {
        provider_answer: processed(Some(own.clone()), false),
        auto_match: OnlineLyricsAutoMatchOutcome::Error,
        ..Default::default()
    });

    assert_row(&fixture, "ownPureMusicNoMatch", OnlineLyricsScenario {
        provider_answer: processed(None, true),
        auto_match: OnlineLyricsAutoMatchOutcome::None,
        ..Default::default()
    });

    assert_row(&fixture, "staleAfterProvider", OnlineLyricsScenario {
        provider_answer: processed(Some(own.clone()), false),
        current_checks: vec![true, true, false],
        ..Default::default()
    });
}
