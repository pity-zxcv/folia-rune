//! Deterministic control flow of `services/onlinePlayback.ts` audio-source loading.

use crate::online_failure::{auto_retry_delays_ms, online_failure_of, OnlineThrownError};
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct OnlineAudioCacheCopy {
    pub verdict_clip: bool,
    pub blob_url: String,
    pub replay_gain: Option<Value>,
}

#[derive(Clone, Debug)]
pub enum OnlineAudioProviderAnswer {
    Url { url: String, replay_gain: Option<Value> },
    Null,
    Throw(OnlineThrownError),
}

#[derive(Clone, Debug, Default)]
pub struct OnlineAudioScenario {
    pub source_switched_on: bool,
    pub bypass_media_cache: bool,
    pub distrusted: bool,
    /// Answers of consecutive cache reads, first the wanted level and then any-level fallbacks.
    pub cache_reads: Vec<Option<OnlineAudioCacheCopy>>,
    pub prefetched_url: Option<String>,
    pub prefetched_url_valid: bool,
    pub prefetched_replay_gain: Option<Value>,
    pub song_replay_gain: Option<Value>,
    pub cached_replay_gain: Option<Value>,
    pub cooldowns: Vec<Option<f64>>,
    pub signed_out_before_request: bool,
    pub provider_answers: Vec<OnlineAudioProviderAnswer>,
    /// Answers consumed each time upstream asks `retry.isCurrent()`.
    pub retry_current_checks: Vec<bool>,
    pub retry_enabled: bool,
    pub preview_urls: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct OnlineAudioTrace {
    pub cache_calls: usize,
    pub provider_calls: usize,
    pub update_calls: usize,
    pub delete_calls: usize,
    pub sleeps: Vec<u32>,
    pub retrying: Vec<(String, u32)>,
    pub update_args: Vec<Value>,
    pub result: Value,
}

fn playable_audio_url(raw: &str) -> Option<String> {
    let first = raw.split(',').next().unwrap_or(raw).trim();
    let normalized = if first.starts_with("http:") && first.contains("music.126.net") {
        first.replacen("http:", "https:", 1)
    } else {
        first.to_string()
    };
    let lower = normalized.trim_start().to_ascii_lowercase();
    if normalized.trim().is_empty() || lower.starts_with("javascript:") || lower.starts_with("vbscript:") {
        None
    } else {
        Some(normalized)
    }
}

fn cache_read(
    scenario: &OnlineAudioScenario,
    reads: &mut std::vec::IntoIter<Option<OnlineAudioCacheCopy>>,
    trace: &mut OnlineAudioTrace,
) -> Option<OnlineAudioCacheCopy> {
    if scenario.bypass_media_cache || scenario.distrusted { return None; }
    trace.cache_calls += 1;
    reads.next().flatten()
}

fn whole_copy(copy: Option<OnlineAudioCacheCopy>, trace: &mut OnlineAudioTrace) -> Option<OnlineAudioCacheCopy> {
    let copy = copy?;
    if copy.verdict_clip {
        trace.delete_calls += 1;
        None
    } else {
        Some(copy)
    }
}

fn replay_gain_for_cached(scenario: &OnlineAudioScenario, copy: &OnlineAudioCacheCopy) -> Option<Value> {
    scenario.song_replay_gain.clone()
        .or_else(|| scenario.prefetched_replay_gain.clone())
        .or_else(|| scenario.cached_replay_gain.clone())
        .or_else(|| copy.replay_gain.clone())
}

fn play_copy(
    scenario: &OnlineAudioScenario,
    copy: Option<OnlineAudioCacheCopy>,
    trace: &mut OnlineAudioTrace,
) -> Option<Value> {
    let copy = whole_copy(copy, trace)?;
    let gain = replay_gain_for_cached(scenario, &copy);
    let mut out = json!({"kind":"ok","audioSrc":copy.blob_url,"blobUrl":copy.blob_url,"preview":false});
    out["replayGain"] = gain.unwrap_or(Value::Null);
    Some(out)
}

fn merged_replay_gain(song: Option<&Value>, source: Option<&Value>) -> Option<Value> {
    match source {
        None => song.cloned(),
        Some(source) => {
            let mut merged = song.cloned().unwrap_or_else(|| json!({}));
            if let (Some(target), Some(source)) = (merged.as_object_mut(), source.as_object()) {
                for (key, value) in source { target.insert(key.clone(), value.clone()); }
            }
            Some(merged)
        }
    }
}

fn unavailable_or_fallback(
    scenario: &OnlineAudioScenario,
    reads: &mut std::vec::IntoIter<Option<OnlineAudioCacheCopy>>,
    trace: &mut OnlineAudioTrace,
    failure: Value,
) -> Value {
    let fallback = cache_read(scenario, reads, trace);
    if let Some(played) = play_copy(scenario, fallback, trace) { return played; }
    json!({"kind":"unavailable","failure":failure})
}

fn next_current(scenario: &OnlineAudioScenario, index: &mut usize) -> bool {
    let out = scenario.retry_current_checks.get(*index).copied().unwrap_or(true);
    *index += 1;
    out
}

/// Runs the upstream branching with host effects represented as data. The async sleeps, Blob creation,
/// IndexedDB reads and provider transport themselves stay host boundaries; their ordering and outcomes do not.
pub fn run_online_audio_source_scenario(scenario: OnlineAudioScenario) -> OnlineAudioTrace {
    let mut trace = OnlineAudioTrace::default();
    let provider_id = Some("kugou");
    if !scenario.source_switched_on {
        let failure = online_failure_of("audio", provider_id, false, Some(&json!({"case":"no-audio"})), None);
        trace.result = json!({"kind":"unavailable","failure":failure});
        return trace;
    }

    let mut reads = scenario.cache_reads.clone().into_iter();
    let primary = cache_read(&scenario, &mut reads, &mut trace);
    if let Some(played) = play_copy(&scenario, primary, &mut trace) {
        trace.result = played;
        return trace;
    }

    if let Some(url) = scenario.prefetched_url.clone().filter(|url| url != "CACHED_IN_DB" && scenario.prefetched_url_valid) {
        let gain = scenario.song_replay_gain.clone().or_else(|| scenario.prefetched_replay_gain.clone());
        let preview = scenario.preview_urls.iter().any(|preview| preview == &url);
        let mut out = json!({"kind":"ok","audioSrc":url,"blobUrl":null,"preview":preview});
        out["replayGain"] = gain.unwrap_or(Value::Null);
        trace.result = out;
        return trace;
    }

    let mut current_check = 0usize;
    for attempt in 0.. {
        if let Some(remaining) = scenario.cooldowns.get(attempt).copied().flatten() {
            let failure = online_failure_of("audio", provider_id, false, Some(&json!({"case":"retry-later","retryAfterMs":remaining})), None);
            trace.result = unavailable_or_fallback(&scenario, &mut reads, &mut trace, failure);
            return trace;
        }
        trace.provider_calls += 1;
        let answer = scenario.provider_answers.get(attempt).cloned().unwrap_or(OnlineAudioProviderAnswer::Null);
        let mut thrown: Option<OnlineThrownError> = None;
        let url = match &answer {
            OnlineAudioProviderAnswer::Url { url, .. } => playable_audio_url(url),
            OnlineAudioProviderAnswer::Null => None,
            OnlineAudioProviderAnswer::Throw(error) => { thrown = Some(error.clone()); None }
        };
        if let Some(url) = url {
            let source_gain = match &answer { OnlineAudioProviderAnswer::Url { replay_gain, .. } => replay_gain.clone(), _ => None };
            let gain = merged_replay_gain(scenario.song_replay_gain.as_ref(), source_gain.as_ref());
            trace.update_calls += 1;
            trace.update_args.push(json!([url, "high", gain.clone().unwrap_or(Value::Null)]));
            let preview = scenario.preview_urls.iter().any(|preview| preview == &url);
            let mut out = json!({"kind":"ok","audioSrc":url,"blobUrl":null,"preview":preview});
            out["replayGain"] = gain.unwrap_or(Value::Null);
            trace.result = out;
            return trace;
        }
        let failure = if let Some(error) = thrown.as_ref() {
            online_failure_of("audio", provider_id, scenario.signed_out_before_request, None, Some(error))
        } else {
            online_failure_of("audio", provider_id, scenario.signed_out_before_request, Some(&json!({"case":"no-audio"})), None)
        };
        let case = failure.get("case").and_then(Value::as_str).unwrap_or("unknown").to_string();
        let delays = auto_retry_delays_ms(&case, thrown.as_ref().is_some_and(|error| error.timed_out));
        if scenario.retry_enabled && (attempt as usize) < delays.len() && next_current(&scenario, &mut current_check) {
            let delay = delays[attempt as usize];
            trace.sleeps.push(delay);
            trace.retrying.push((case.clone(), attempt as u32 + 1));
            if !next_current(&scenario, &mut current_check) {
                trace.result = json!({"kind":"unavailable","failure":failure});
                return trace;
            }
            continue;
        }
        trace.result = unavailable_or_fallback(&scenario, &mut reads, &mut trace, failure);
        return trace;
    }
    unreachable!()
}
