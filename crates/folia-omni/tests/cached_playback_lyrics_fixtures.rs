use folia_omni::{
    CachedPlaybackLyrics, CachedPlaybackLyricsDeps, EnsureLyricDataRenderHints, GetCachedPlaybackLyrics,
    GetOnlineLyrics, LoadOnlineLyricsState, REFRESH_WAIT_MS, SavePlaybackLyricsCache,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

#[derive(Default)]
struct State {
    events: Vec<String>,
    cached: Option<Value>,
    online_state: Option<Value>,
    lyrics_response: Option<Value>,
    lyrics_error: bool,
    deferred_mode: bool,
    deferred_receiver: Option<oneshot::Receiver<Result<Value, Value>>>,
    deferred_sender: Option<oneshot::Sender<Result<Value, Value>>>,
}

impl State {
    fn reset(&mut self) {
        *self = Self::default();
    }
}

fn make_reader(state: Arc<Mutex<State>>, wait_ms: u64) -> CachedPlaybackLyrics {
    let get_cached: Arc<GetCachedPlaybackLyrics> = {
        let state = state.clone();
        Arc::new(move |_song| {
            let state = state.clone();
            Box::pin(async move {
                let mut state = state.lock().unwrap();
                state.events.push("cache:get".into());
                state.cached.clone()
            })
        })
    };
    let load_state: Arc<LoadOnlineLyricsState> = {
        let state = state.clone();
        Arc::new(move |_song| {
            let state = state.clone();
            Box::pin(async move {
                let mut state = state.lock().unwrap();
                state.events.push("state:load".into());
                state.online_state.clone()
            })
        })
    };
    let get_lyrics: Arc<GetOnlineLyrics> = {
        let state = state.clone();
        Arc::new(move |_song| {
            let state = state.clone();
            Box::pin(async move {
                let (response, error, receiver) = {
                    let mut state = state.lock().unwrap();
                    state.events.push("omni:getLyrics".into());
                    let receiver = if state.deferred_mode {
                        let (tx, rx) = oneshot::channel();
                        state.deferred_sender = Some(tx);
                        state.deferred_mode = false;
                        Some(rx)
                    } else {
                        state.deferred_receiver.take()
                    };
                    (state.lyrics_response.clone(), state.lyrics_error, receiver)
                };
                if let Some(receiver) = receiver {
                    return receiver.await.unwrap_or_else(|_| Err(json!("dropped")));
                }
                if error { Err(json!("offline")) } else { Ok(response.unwrap_or(Value::Null)) }
            })
        })
    };
    let ensure: Arc<EnsureLyricDataRenderHints> = {
        let state = state.clone();
        Arc::new(move |value| {
            state
                .lock()
                .unwrap()
                .events
                .push(format!("hints:ensure:{}", if value.is_null() { "null" } else { "object" }));
            if value.is_null() {
                None
            } else {
                let mut value = value;
                value["ensured"] = json!(true);
                Some(value)
            }
        })
    };
    let save: Arc<SavePlaybackLyricsCache> = {
        let state = state.clone();
        Arc::new(move |key, _value| {
            let state = state.clone();
            Box::pin(async move {
                state.lock().unwrap().events.push(format!("cache:save:{key}"));
            })
        })
    };
    CachedPlaybackLyrics::new(CachedPlaybackLyricsDeps {
        get_cached,
        load_state,
        get_lyrics,
        ensure_render_hints: ensure,
        save_to_cache: save,
        refresh_wait_ms: wait_ms,
    })
}

fn song() -> Value {
    json!({
        "id":"HASH","name":"Song","artists":[],"album":{"id":1,"name":"Album"},"durationMs":1000,
        "sourceRef":{"kind":"online","providerId":"kugou","mediaId":"HASH"}
    })
}

fn stale() -> Value {
    json!({"lines":[{"fullText":"old","isChorus":true}]})
}

fn fresh() -> Value {
    json!({"lines":[{"fullText":"fresh","isChorus":true,"chorusOrigin":"source"}]})
}

fn events(state: &Arc<Mutex<State>>) -> Value {
    json!(state.lock().unwrap().events)
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(5)).await;
}

fn snapshot(value: Option<Value>, state: &Arc<Mutex<State>>) -> Value {
    json!({"value": value, "events": events(state)})
}

#[tokio::test]
async fn cached_playback_lyrics_match_upstream_fixture() {
    assert_eq!(REFRESH_WAIT_MS, 4000);
    let fixture: Value = serde_json::from_str(include_str!("fixtures/cached-playback-lyrics-fixture.json")).unwrap();
    let state = Arc::new(Mutex::new(State::default()));
    let reader = make_reader(state.clone(), 30);
    let song = song();
    let mut output = json!({});

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    output["missing"] = snapshot(reader.read_cached_playback_lyrics(&song, true).await, &state);

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    state.lock().unwrap().cached = Some(fresh());
    output["current"] = snapshot(reader.read_cached_playback_lyrics(&song, true).await, &state);

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    state.lock().unwrap().cached = Some(stale());
    output["refreshFalse"] = snapshot(reader.read_cached_playback_lyrics(&song, false).await, &state);

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    state.lock().unwrap().cached = Some(stale());
    state.lock().unwrap().online_state = Some(json!({"hasOnlineOverride":true}));
    output["onlineOverride"] = snapshot(reader.read_cached_playback_lyrics(&song, true).await, &state);

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    state.lock().unwrap().cached = Some(stale());
    state.lock().unwrap().online_state = Some(json!({"lyricsSource":"imported","importedLyrics":fresh()}));
    output["imported"] = snapshot(reader.read_cached_playback_lyrics(&song, true).await, &state);

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    state.lock().unwrap().cached = Some(stale());
    state.lock().unwrap().lyrics_response = Some(json!({"lyrics":fresh(),"isPureMusic":false}));
    output["success"] = snapshot(reader.read_cached_playback_lyrics(&song, true).await, &state);

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    state.lock().unwrap().cached = Some(stale());
    state.lock().unwrap().lyrics_error = true;
    let first_failure = reader.read_cached_playback_lyrics(&song, true).await;
    state.lock().unwrap().events.push("--repeat".into());
    let second_failure = reader.read_cached_playback_lyrics(&song, true).await;
    output["failureRepeat"] = json!({"first":first_failure,"second":second_failure,"events":events(&state)});

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    state.lock().unwrap().cached = Some(stale());
    state.lock().unwrap().lyrics_response = Some(json!({"lyrics":null,"isPureMusic":false}));
    output["emptyNull"] = snapshot(reader.read_cached_playback_lyrics(&song, true).await, &state);

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    state.lock().unwrap().cached = Some(stale());
    state.lock().unwrap().lyrics_response = Some(json!({"lyrics":{"lines":[]},"isPureMusic":false}));
    output["emptyLines"] = snapshot(reader.read_cached_playback_lyrics(&song, true).await, &state);

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    state.lock().unwrap().cached = Some(stale());
    state.lock().unwrap().deferred_mode = true;
    let pair = async {
        tokio::join!(reader.read_cached_playback_lyrics(&song, true), reader.read_cached_playback_lyrics(&song, true))
    };
    tokio::pin!(pair);
    if tokio::time::timeout(Duration::from_millis(5), &mut pair).await.is_ok() {
        panic!("concurrent reads finished before deferred lyrics");
    }
    let sender = state.lock().unwrap().deferred_sender.take().unwrap();
    sender.send(Ok(json!({"lyrics":fresh(),"isPureMusic":false}))).unwrap();
    let (first, second) = pair.await;
    output["concurrent"] = json!({"first":first,"second":second,"events":events(&state)});

    reader.reset_refreshes();
    state.lock().unwrap().reset();
    state.lock().unwrap().cached = Some(stale());
    state.lock().unwrap().deferred_mode = true;
    let slow_read = reader.read_cached_playback_lyrics(&song, true);
    tokio::pin!(slow_read);
    let timed_out = tokio::time::timeout(Duration::from_millis(100), &mut slow_read).await.unwrap();
    state.lock().unwrap().events.push("--late-resolve".into());
    let sender = state.lock().unwrap().deferred_sender.take().unwrap();
    sender.send(Ok(json!({"lyrics":fresh(),"isPureMusic":false}))).unwrap();
    settle().await;
    output["slowContinues"] = json!({"timedOut":timed_out,"events":events(&state)});

    assert_eq!(output, fixture);
}
