use folia_core::get_playback_source_ref;
use serde_json::{Value, json};
use std::{collections::HashSet, future::Future, pin::Pin, sync::Arc, time::Duration};

pub const SONG_COUNTERPARTS_PER_CALL: usize = 200;
pub const SONG_COUNTERPARTS_CALL_TIMEOUT_MS: u64 = 10_000;
pub const SONG_COUNTERPARTS_TOTAL_TIMEOUT_MS: u64 = 60_000;

pub type CounterpartsFuture = Pin<Box<dyn Future<Output = Result<Value, Value>> + Send>>;
pub type CounterpartsCall = dyn Fn(Vec<Value>) -> CounterpartsFuture + Send + Sync;
pub type CounterpartSourcesCall = dyn Fn() -> Result<Vec<String>, Value> + Send + Sync;
pub type AvailabilityCall = dyn Fn() -> Value + Send + Sync;

pub struct SongCounterpartsProvider {
    pub counterpart_sources: Arc<CounterpartSourcesCall>,
    pub get_counterparts: Option<Arc<CounterpartsCall>>,
    pub get_availability: Option<Arc<AvailabilityCall>>,
}

impl SongCounterpartsProvider {
    pub fn new(sources: Vec<String>) -> Self {
        Self {
            counterpart_sources: Arc::new(move || Ok(sources.clone())),
            get_counterparts: None,
            get_availability: None,
        }
    }
}

pub type ProviderLookup = dyn Fn(&str) -> Option<Arc<SongCounterpartsProvider>> + Send + Sync;
pub type SwitchedOnLookup = dyn Fn(&str) -> bool + Send + Sync;
pub type NowCall = dyn Fn() -> f64 + Send + Sync;
pub type SourceIdsCall = dyn Fn() -> Vec<String> + Send + Sync;

pub struct SongCounterpartsDeps {
    pub get_provider: Arc<ProviderLookup>,
    pub is_switched_on: Arc<SwitchedOnLookup>,
    pub now: Arc<NowCall>,
    pub per_call: usize,
    pub call_timeout_ms: u64,
    pub total_timeout_ms: u64,
}

impl SongCounterpartsDeps {
    pub fn new(get_provider: Arc<ProviderLookup>, is_switched_on: Arc<SwitchedOnLookup>, now: Arc<NowCall>) -> Self {
        Self {
            get_provider,
            is_switched_on,
            now,
            per_call: SONG_COUNTERPARTS_PER_CALL,
            call_timeout_ms: SONG_COUNTERPARTS_CALL_TIMEOUT_MS,
            total_timeout_ms: SONG_COUNTERPARTS_TOTAL_TIMEOUT_MS,
        }
    }
}

fn text(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or("").to_owned()
}

fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(boolean)) => *boolean,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn finite_positive_duration(value: Option<&Value>) -> Option<Value> {
    let number = value?.as_f64()?;
    (number.is_finite() && number > 0.0).then(|| value.unwrap().clone())
}

/** The public query one online song exposes to another source; local, Navidrome, stage, cloud and non-song items return null. */
pub fn to_foreign_song_query(song: &Value) -> Value {
    let reference = get_playback_source_ref(song);
    if reference.get("kind").and_then(Value::as_str) != Some("online")
        || !js_truthy(reference.get("mediaId"))
        || js_truthy(reference.get("variant"))
        || js_truthy(song.get("itemKind"))
    {
        return Value::Null;
    }
    let id = reference.get("mediaId").cloned().unwrap_or(Value::Null);
    let public_id = match song.get("id") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(boolean)) => boolean.to_string(),
        Some(Value::Null) | None => "undefined".to_owned(),
        Some(other) => other.to_string(),
    };
    let album_value = song.get("album").filter(|album| !album.is_null());
    let album = text(album_value.and_then(|album| album.get("name")));
    let cover_url = text(album_value.and_then(|album| album.get("coverUrl")));
    let artists = song
        .get("artists")
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                .filter(|name| !name.is_empty())
                .map(Value::from)
                .collect::<Vec<Value>>()
        })
        .unwrap_or_default();
    let mut query = json!({
        "sourceId": reference.get("providerId").cloned().unwrap_or(Value::Null),
        "id": id,
    });
    if !public_id.is_empty() && Some(public_id.as_str()) != id.as_str() {
        query["publicId"] = json!(public_id);
    }
    query["title"] = json!(text(song.get("name")));
    query["artists"] = json!(artists);
    if !album.is_empty() {
        query["album"] = json!(album);
    }
    if let Some(duration) = finite_positive_duration(song.get("durationMs")) {
        query["durationMs"] = json!(duration);
    }
    if !cover_url.is_empty() {
        query["coverUrl"] = json!(cover_url);
    }
    query
}

fn declared_sources(provider: &SongCounterpartsProvider) -> Vec<String> {
    (provider.counterpart_sources)().unwrap_or_default()
}

fn unavailable_object(sources: Vec<String>, unavailable: Option<&str>) -> Value {
    let mut answer = json!({"sources":sources});
    if let Some(unavailable) = unavailable {
        answer["unavailable"] = json!(unavailable);
    }
    answer
}

/// Which foreign sources a target can answer for now, or why it cannot answer at all.
pub fn get_song_counterpart_sources(
    target_source_id: &str,
    get_provider: &ProviderLookup,
    is_switched_on: &SwitchedOnLookup,
) -> Value {
    let Some(provider) = get_provider(target_source_id) else {
        return unavailable_object(Vec::new(), Some("not-registered"));
    };
    if !is_switched_on(target_source_id) {
        return unavailable_object(Vec::new(), Some("switched-off"));
    }
    if provider.get_counterparts.is_none() {
        return unavailable_object(Vec::new(), Some("unsupported"));
    }
    let sources: Vec<String> =
        declared_sources(&provider).into_iter().filter(|source| source != target_source_id).collect();
    if provider.get_availability.as_ref().is_some_and(|availability| !js_truthy(availability().get("configured"))) {
        return unavailable_object(Vec::new(), Some("not-configured"));
    }
    if sources.is_empty() {
        return unavailable_object(Vec::new(), Some("unsupported"));
    }
    unavailable_object(sources, None)
}

pub fn list_song_counterpart_targets(
    origin_source_id: &str,
    get_provider: &ProviderLookup,
    is_switched_on: &SwitchedOnLookup,
    list_source_ids: &SourceIdsCall,
) -> Vec<Value> {
    let mut targets = Vec::new();
    for source_id in list_source_ids() {
        if source_id == origin_source_id || !is_switched_on(&source_id) {
            continue;
        }
        let Some(provider) = get_provider(&source_id) else { continue };
        if provider.get_counterparts.is_none()
            || !declared_sources(&provider).iter().any(|source| source == origin_source_id)
        {
            continue;
        }
        let state = get_song_counterpart_sources(&source_id, get_provider, is_switched_on);
        let mut target = json!({"sourceId":source_id});
        if let Some(unavailable) = state.get("unavailable").and_then(Value::as_str) {
            target["unavailable"] = json!(unavailable);
        }
        targets.push(target);
    }
    targets
}

enum CounterpartsCallError {
    Timeout,
    Other(Value),
}

async fn with_timeout<F>(work: F, ms: f64) -> Result<Value, CounterpartsCallError>
where
    F: Future<Output = Result<Value, Value>> + Send + 'static,
{
    let mut task = tokio::spawn(work);
    tokio::task::yield_now().await;
    tokio::select! {
        biased;
        result = &mut task => result.unwrap_or_else(|error| Err(json!(error.to_string()))).map_err(CounterpartsCallError::Other),
        _ = tokio::time::sleep(Duration::from_secs_f64((ms / 1000.0).max(0.0))) => Err(CounterpartsCallError::Timeout),
    }
}

/// Asks one target source for counterpart songs. The answer array aligns one-to-one with `songs`.
pub async fn resolve_song_counterparts(target_source_id: &str, songs: &[Value], deps: &SongCounterpartsDeps) -> Value {
    let mut answers = vec![Value::Null; songs.len()];
    let state = get_song_counterpart_sources(target_source_id, &*deps.get_provider, &*deps.is_switched_on);
    if let Some(unavailable) = state.get("unavailable").and_then(Value::as_str) {
        return json!({"songs":answers,"unavailable":unavailable,"asked":0,"failed":0});
    }
    let Some(provider) = (deps.get_provider)(target_source_id) else {
        return json!({"songs":answers,"unavailable":"unsupported","asked":0,"failed":0});
    };
    let Some(get_counterparts) = provider.get_counterparts.clone() else {
        return json!({"songs":answers,"unavailable":"unsupported","asked":0,"failed":0});
    };

    let allowed: HashSet<&str> = state
        .get("sources")
        .and_then(Value::as_array)
        .map(|sources| sources.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut pending = Vec::new();
    for (index, song) in songs.iter().enumerate() {
        let query = to_foreign_song_query(song);
        if !query.is_null()
            && query.get("sourceId").and_then(Value::as_str).is_some_and(|source| allowed.contains(source))
        {
            pending.push((index, query));
        }
    }

    let per_call = deps.per_call.max(1);
    let deadline = (deps.now)() + deps.total_timeout_ms as f64;
    let mut failed = 0usize;
    let mut start = 0usize;
    while start < pending.len() {
        let batch: Vec<(usize, Value)> = pending.iter().skip(start).take(per_call).cloned().collect();
        let remaining = deadline - (deps.now)();
        if remaining <= 0.0 {
            failed += pending.len() - start;
            break;
        }
        let timeout = (deps.call_timeout_ms as f64).min(remaining).max(0.0);
        let queries: Vec<Value> = batch.iter().map(|(_, query)| query.clone()).collect();
        match with_timeout(get_counterparts(queries), timeout).await {
            Ok(found) => {
                for (offset, (index, _)) in batch.iter().enumerate() {
                    let song = found.as_array().and_then(|found| found.get(offset)).filter(|song| !song.is_null());
                    let Some(song) = song else { continue };
                    let reference = get_playback_source_ref(song);
                    if reference.get("kind").and_then(Value::as_str) == Some("online")
                        && reference.get("providerId").and_then(Value::as_str) == Some(target_source_id)
                        && js_truthy(reference.get("mediaId"))
                    {
                        answers[*index] = song.clone();
                    }
                }
            }
            Err(CounterpartsCallError::Timeout) => {
                failed += pending.len() - start;
                break;
            }
            Err(CounterpartsCallError::Other(_)) => {
                failed += batch.len();
            }
        }
        start += per_call;
    }
    json!({"songs":answers,"asked":pending.len(),"failed":failed})
}
