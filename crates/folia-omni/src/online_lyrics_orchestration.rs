//! Deterministic control flow of `services/onlinePlayback.ts` online-lyrics loading.

use crate::online_lyrics_state::{mark_online_lyrics_pure_music, resolve_online_lyrics};
use folia_lyrics::is_pure_music_lyric_text;
use serde_json::{json, Value};

#[derive(Clone, Debug, Default)]
pub struct OnlineLyricsProcessed {
    pub main_lrc: Option<String>,
    pub yrc_lrc: Option<String>,
    pub trans_lrc: Option<String>,
    pub is_pure_music: bool,
    pub lyrics: Option<Value>,
}

#[derive(Clone, Debug)]
pub enum OnlineLyricsAutoMatchOutcome {
    None,
    PureMusic,
    Match { source: String, id: String, lyrics: Value, provider_platform: Option<String> },
    Error,
}

#[derive(Clone, Debug)]
pub struct OnlineLyricsScenario {
    /// `none`, `own` or `match`, as upstream `itemTraits(song).lyrics`.
    pub item_lyrics: String,
    pub online_state: Option<Value>,
    pub auto_use_best_lyric: bool,
    pub cached_lyrics: Option<Value>,
    pub prefetched_lyrics: Option<Value>,
    pub prefetched_raw: Option<OnlineLyricsProcessed>,
    pub provider_answer: OnlineLyricsProcessed,
    /// Result of upstream `settlesOnOwnWordTiming` for the candidate being considered.
    pub settles_own_word_timing: bool,
    pub own_provider_id: String,
    pub auto_match: OnlineLyricsAutoMatchOutcome,
    /// Answers consumed at each upstream `isCurrent()` checkpoint.
    pub current_checks: Vec<bool>,
}

impl Default for OnlineLyricsScenario {
    fn default() -> Self {
        Self {
            item_lyrics: "match".into(),
            online_state: None,
            auto_use_best_lyric: true,
            cached_lyrics: None,
            prefetched_lyrics: None,
            prefetched_raw: None,
            provider_answer: OnlineLyricsProcessed::default(),
            settles_own_word_timing: false,
            own_provider_id: "kugou".into(),
            auto_match: OnlineLyricsAutoMatchOutcome::None,
            current_checks: vec![true; 16],
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct OnlineLyricsTrace {
    pub events: Vec<Value>,
    pub provider_calls: usize,
    pub auto_calls: usize,
    pub save_states: Vec<Value>,
    /// Lyric cache writes only; metadata writes are recorded separately because upstream uses the same primitive.
    pub cache_writes: Vec<Value>,
    pub metadata_writes: usize,
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

fn next_current(scenario: &OnlineLyricsScenario, index: &mut usize) -> bool {
    let out = scenario.current_checks.get(*index).copied().unwrap_or(true);
    *index += 1;
    out
}

fn lyric_text(lyrics: &Value) -> String {
    lyrics.get("lines").and_then(Value::as_array).into_iter().flatten()
        .filter_map(|line| line.get("fullText").and_then(Value::as_str))
        .collect::<Vec<_>>().join("\n")
}

fn push_state(trace: &mut OnlineLyricsTrace, state: Option<&Value>) {
    trace.events.push(json!(["state", state.cloned().unwrap_or(Value::Null)]));
}
fn push_lyrics(trace: &mut OnlineLyricsTrace, lyrics: Option<&Value>) {
    trace.events.push(json!(["lyrics", lyrics.cloned().unwrap_or(Value::Null)]));
}
fn write_lyrics_cache(trace: &mut OnlineLyricsTrace, lyrics: &Value) {
    trace.cache_writes.push(lyrics.clone());
    // `saveLyricCacheSongMetadata` is a second write through the same host primitive upstream.
    trace.metadata_writes += 1;
}

fn state_pure_verdict(state: Option<&Value>) -> Option<bool> {
    let state = state?;
    if state.get("lyricsSource").and_then(Value::as_str) != Some("online") { return None; }
    state.get("matchedIsPureMusic").and_then(Value::as_bool)
}

/// Runs the upstream callback/control-flow ordering with host reads and automatch represented as data.
pub fn run_online_lyrics_scenario(scenario: OnlineLyricsScenario) -> OnlineLyricsTrace {
    let mut trace = OnlineLyricsTrace::default();
    let mut checkpoint = 0usize;

    if scenario.item_lyrics == "none" {
        push_state(&mut trace, None);
        push_lyrics(&mut trace, None);
        trace.events.push(json!(["done"]));
        return trace;
    }
    let may_match_others = scenario.item_lyrics == "match";
    let state = scenario.online_state.clone();
    if !next_current(&scenario, &mut checkpoint) { return trace; }
    push_state(&mut trace, state.as_ref());

    if !next_current(&scenario, &mut checkpoint) { return trace; }
    let preferred_cached = resolve_online_lyrics(state.as_ref(), scenario.cached_lyrics.as_ref());
    let has_cached = !preferred_cached.is_null();
    let authoritative = state.as_ref().and_then(|state| state.get("lyricsSource")).and_then(Value::as_str) == Some("imported")
        || state.as_ref().and_then(|state| state.get("hasOnlineOverride")).is_some_and(|value|truthy(Some(value)));
    if has_cached && (authoritative || !scenario.auto_use_best_lyric) {
        let text = lyric_text(&preferred_cached);
        let pure = state_pure_verdict(state.as_ref()).unwrap_or_else(|| is_pure_music_lyric_text(&text));
        trace.events.push(json!(["pure", pure]));
        push_lyrics(&mut trace, Some(&preferred_cached));
        trace.events.push(json!(["done"]));
        return trace;
    }

    let prefetched_raw = scenario.prefetched_raw.clone().unwrap_or_default();
    if prefetched_raw.is_pure_music && scenario.prefetched_lyrics.is_none() && (authoritative || !scenario.auto_use_best_lyric) {
        trace.events.push(json!(["pure", true]));
        push_lyrics(&mut trace, None);
        trace.events.push(json!(["done"]));
        return trace;
    }

    if let Some(prefetched) = scenario.prefetched_lyrics.clone() {
        let preferred = resolve_online_lyrics(state.as_ref(), Some(&prefetched));
        let effective = if preferred.is_null() { prefetched.clone() } else { preferred };
        let should_auto = may_match_others && scenario.auto_use_best_lyric
            && !state.as_ref().and_then(|state| state.get("hasOnlineOverride")).is_some_and(|value|truthy(Some(value)))
            && !scenario.settles_own_word_timing;
        if !should_auto {
            let text = lyric_text(&effective);
            let pure = state_pure_verdict(state.as_ref()).unwrap_or_else(|| {
                prefetched_raw.is_pure_music || is_pure_music_lyric_text(&text)
                    || prefetched_raw.main_lrc.as_deref().is_some_and(is_pure_music_lyric_text)
            });
            trace.events.push(json!(["pure", pure]));
            push_lyrics(&mut trace, Some(&effective));
            write_lyrics_cache(&mut trace, &prefetched);
            trace.events.push(json!(["done"]));
            return trace;
        }
    }

    let processed = if scenario.prefetched_lyrics.is_some() {
        let mut processed = prefetched_raw.clone();
        processed.lyrics = scenario.prefetched_lyrics.clone();
        processed
    } else {
        trace.provider_calls += 1;
        scenario.provider_answer.clone()
    };
    let parsed = processed.lyrics.clone();

    if !next_current(&scenario, &mut checkpoint) { return trace; }

    let mut resolved = resolve_online_lyrics(state.as_ref(), parsed.as_ref());
    if resolved.is_null() && parsed.is_none() { resolved = Value::Null; }
    let mut final_state = state.clone();
    let should_auto = may_match_others && scenario.auto_use_best_lyric
        && !state.as_ref().and_then(|state| state.get("hasOnlineOverride")).is_some_and(|value|truthy(Some(value)))
        && !scenario.settles_own_word_timing;

    if should_auto {
        if !resolved.is_null() { push_lyrics(&mut trace, Some(&resolved)); }
        trace.events.push(json!(["done"]));
        trace.events.push(json!(["autoStart"]));
        trace.auto_calls += 1;
        match scenario.auto_match.clone() {
            OnlineLyricsAutoMatchOutcome::Match { source, id, lyrics, provider_platform } if source != scenario.own_provider_id => {
                let override_state = json!({
                    "lyricsSource":"online",
                    "matchedSongId":id,
                    "hasOnlineOverride":true,
                    "onlineOverrideLyrics":lyrics,
                    "matchedLyricsSource":source,
                    "matchedLyricsProviderPlatform":provider_platform.map(Value::String).unwrap_or(Value::Null),
                });
                trace.save_states.push(override_state.clone());
                resolved = override_state.get("onlineOverrideLyrics").cloned().unwrap_or(Value::Null);
                final_state = Some(override_state.clone());
                push_state(&mut trace, Some(&override_state));
            }
            OnlineLyricsAutoMatchOutcome::PureMusic => {
                let pure_state = mark_online_lyrics_pure_music(state.as_ref());
                trace.save_states.push(pure_state.clone());
                resolved = Value::Null;
                final_state = Some(pure_state.clone());
                push_state(&mut trace, Some(&pure_state));
            }
            OnlineLyricsAutoMatchOutcome::Error => {
                if next_current(&scenario, &mut checkpoint) { trace.events.push(json!(["autoError"])); }
            }
            _ => {}
        }
    }

    if !next_current(&scenario, &mut checkpoint) { return trace; }

    let resolved_text = if resolved.is_null() { String::new() } else { lyric_text(&resolved) };
    let pure = state_pure_verdict(final_state.as_ref()).unwrap_or_else(|| {
        if !resolved.is_null() { is_pure_music_lyric_text(&resolved_text) } else { processed.is_pure_music }
    });
    trace.events.push(json!(["pure", pure]));

    if resolved.is_null() {
        push_lyrics(&mut trace, None);
        trace.events.push(json!(["done"]));
        return trace;
    }
    push_lyrics(&mut trace, Some(&resolved));
    write_lyrics_cache(&mut trace, &resolved);
    trace.events.push(json!(["done"]));
    trace
}
