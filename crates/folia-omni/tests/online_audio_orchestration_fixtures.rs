use folia_omni::{run_online_audio_source_scenario, OnlineAudioCacheCopy, OnlineAudioProviderAnswer, OnlineAudioScenario, OnlineThrownError};
use serde_json::{json, Value};

fn copy(blob_url: &str) -> Option<OnlineAudioCacheCopy> {
    Some(OnlineAudioCacheCopy { verdict_clip: false, blob_url: blob_url.into(), replay_gain: None })
}

fn clip(blob_url: &str) -> Option<OnlineAudioCacheCopy> {
    Some(OnlineAudioCacheCopy { verdict_clip: true, blob_url: blob_url.into(), replay_gain: None })
}

fn network_error() -> OnlineAudioProviderAnswer {
    OnlineAudioProviderAnswer::Throw(OnlineThrownError {
        provider_error: true,
        provider_id: Some("kugou".into()),
        code: Some(json!("network")),
        http_status: None,
        retry_after_ms: None,
        timed_out: false,
        noted_detail: None,
    })
}

fn base() -> OnlineAudioScenario {
    OnlineAudioScenario { source_switched_on: true, cache_reads: vec![None], ..Default::default() }
}

fn row<'a>(fixture: &'a Value, label: &str) -> &'a Value {
    fixture["rows"].as_array().unwrap().iter().find(|row| row["label"] == label).unwrap()
}

fn canonical(value: &Value) -> Value {
    match value {
        Value::Array(rows) => Value::Array(rows.iter().map(canonical).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(key, value)| (key.clone(), canonical(value))).collect()),
        Value::Number(number) => number.as_f64().and_then(|number| if number.fract() == 0.0 { Some(serde_json::Number::from(number as i64)) } else { serde_json::Number::from_f64(number) }).map_or_else(|| value.clone(), Value::Number),
        _ => value.clone(),
    }
}

fn assert_row(fixture: &Value, label: &str, scenario: OnlineAudioScenario) {
    let trace = run_online_audio_source_scenario(scenario);
    let expected = row(fixture, label);
    assert_eq!(canonical(&trace.result), canonical(&expected["result"]), "{label} result\nrust: {}\nupstream: {}", trace.result, expected["result"]);
    assert_eq!(trace.cache_calls as u64, expected["cacheCalls"].as_u64().unwrap(), "{label} cache calls");
    assert_eq!(trace.provider_calls as u64, expected["providerCalls"].as_u64().unwrap(), "{label} provider calls");
    assert_eq!(trace.update_calls as u64, expected["updateCalls"].as_u64().unwrap(), "{label} update calls");
    assert_eq!(trace.delete_calls as u64, expected["deleteCalls"].as_u64().unwrap(), "{label} delete calls");
}

#[test]
fn online_audio_orchestration_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/online-audio-orchestration-fixture.json")).unwrap();

    assert_row(&fixture, "sourceOff", OnlineAudioScenario::default());
    assert_row(&fixture, "cacheHit", OnlineAudioScenario { cache_reads: vec![copy("blob:test")], ..base() });

    assert_row(&fixture, "clipDeletedThenProvider", OnlineAudioScenario {
        cache_reads: vec![clip("blob:test")],
        provider_answers: vec![OnlineAudioProviderAnswer::Url { url: "https://audio.test/new.mp3".into(), replay_gain: None }],
        ..base()
    });

    assert_row(&fixture, "bypassCache", OnlineAudioScenario {
        bypass_media_cache: true,
        provider_answers: vec![OnlineAudioProviderAnswer::Url { url: "https://audio.test/bypass.mp3".into(), replay_gain: None }],
        ..base()
    });

    assert_row(&fixture, "prefetchHit", OnlineAudioScenario {
        prefetched_url: Some("https://audio.test/prefetch.mp3".into()),
        prefetched_url_valid: true,
        prefetched_replay_gain: Some(json!({"trackGain":-2})),
        ..base()
    });

    let provider_ok = OnlineAudioScenario {
        provider_answers: vec![OnlineAudioProviderAnswer::Url { url: "https://audio.test/ok.mp3".into(), replay_gain: Some(json!({"trackGain":-8})) }],
        ..base()
    };
    assert_row(&fixture, "providerOk", provider_ok);

    assert_row(&fixture, "failureFallbackOtherLevel", OnlineAudioScenario {
        cache_reads: vec![None, copy("blob:test")],
        provider_answers: vec![network_error()],
        ..base()
    });

    let retry_ok = OnlineAudioScenario {
        provider_answers: vec![network_error(), OnlineAudioProviderAnswer::Url { url: "https://audio.test/retry.mp3".into(), replay_gain: None }],
        retry_enabled: true,
        retry_current_checks: vec![true, true],
        ..base()
    };
    assert_row(&fixture, "retryThenOk", retry_ok.clone());
    let trace = run_online_audio_source_scenario(retry_ok);
    assert_eq!(trace.sleeps, vec![1000]);
    assert_eq!(trace.retrying, vec![("unreachable".to_string(), 1)]);

    let exhausted = OnlineAudioScenario {
        cache_reads: vec![None, None],
        provider_answers: vec![network_error(), network_error(), network_error()],
        retry_enabled: true,
        retry_current_checks: vec![true, true, true, true],
        ..base()
    };
    assert_row(&fixture, "retryExhausted", exhausted.clone());
    assert_eq!(run_online_audio_source_scenario(exhausted).sleeps, vec![1000, 3000]);

    assert_row(&fixture, "staleAfterSleep", OnlineAudioScenario {
        provider_answers: vec![network_error()],
        retry_enabled: true,
        retry_current_checks: vec![true, false],
        ..base()
    });

    assert_row(&fixture, "staleBeforeRetry", OnlineAudioScenario {
        cache_reads: vec![None, None],
        provider_answers: vec![network_error()],
        retry_enabled: true,
        retry_current_checks: vec![false],
        ..base()
    });

    assert_row(&fixture, "cooldownSecond", OnlineAudioScenario {
        cache_reads: vec![None, None],
        cooldowns: vec![Some(25_000.0)],
        ..base()
    });
}
