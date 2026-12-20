use folia_core::get_playback_source_ref;
use parking_lot::Mutex;
use serde_json::Value;
use std::sync::Arc;

pub const MIN_REPORT_GAP_MS: f64 = 5_000.0;
pub const MAX_REPORTS_PER_HOUR: usize = 60;
pub const REPORT_TIMEOUT_MS: u64 = 15_000;
const HOUR_MS: f64 = 3_600_000.0;

#[derive(Default)]
struct Inner {
    recent_report_times: Vec<f64>,
    in_flight: bool,
}

#[derive(Clone, Default)]
pub struct PlaybackReportGate {
    inner: Arc<Mutex<Inner>>,
}

impl PlaybackReportGate {
    pub fn reset(&self) {
        let mut inner = self.inner.lock();
        inner.recent_report_times.clear();
        inner.in_flight = false;
    }

    pub fn len(&self) -> usize {
        self.inner.lock().recent_report_times.len()
    }

    pub async fn send_playback_report<F, Fut, E>(&self, now_ms: f64, run: F) -> bool
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<(), E>>,
    {
        {
            let mut inner = self.inner.lock();
            if inner.in_flight {
                return false;
            }
            inner.recent_report_times.retain(|time| now_ms - *time < HOUR_MS);
            if inner.recent_report_times.last().is_some_and(|last| now_ms - *last < MIN_REPORT_GAP_MS) {
                return false;
            }
            if inner.recent_report_times.len() >= MAX_REPORTS_PER_HOUR {
                return false;
            }
            inner.recent_report_times.push(now_ms);
            inner.in_flight = true;
        }
        let mut inner_future = Box::pin(run());
        let result = tokio::select! {
            biased;
            result = &mut inner_future => result.is_ok(),
            _ = tokio::time::sleep(std::time::Duration::from_millis(REPORT_TIMEOUT_MS)) => false,
        };
        self.inner.lock().in_flight = false;
        result
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// Registered providers that are configured and declare playback reports, in summary order.
pub fn playback_report_provider_ids(summaries: &[Value], capabilities: impl Fn(&str) -> Value) -> Vec<String> {
    summaries
        .iter()
        .filter(|provider| truthy(provider.pointer("/availability/configured")))
        .filter_map(|provider| provider.get("providerId").and_then(Value::as_str))
        .filter(|provider_id| truthy(capabilities(provider_id).get("playbackReports")))
        .map(str::to_owned)
        .collect()
}

pub fn is_playback_report_offered(provider_ids: &[String]) -> bool {
    !provider_ids.is_empty()
}

fn playback_report_ready_in(accounts: &Value, song: Option<&Value>, provider_ids: &[String]) -> bool {
    let source = song.map(get_playback_source_ref);
    provider_ids.iter().any(|provider_id| {
        let provider_matches = source.as_ref().is_none_or(|source| {
            source.get("kind").and_then(Value::as_str) == Some("online")
                && source.get("providerId").and_then(Value::as_str) == Some(provider_id.as_str())
        });
        provider_matches
            && accounts.get(provider_id).and_then(|account| account.get("status")).and_then(Value::as_str)
                == Some("authenticated")
    })
}

pub fn is_playback_report_ready(accounts: &Value, song: Option<&Value>, provider_ids: &[String]) -> bool {
    playback_report_ready_in(accounts, song, provider_ids)
}

/// The first signed-in reporting provider, else the first reporting provider.
pub fn playback_report_setting_provider_id(accounts: &Value, provider_ids: &[String]) -> Option<String> {
    provider_ids
        .iter()
        .find(|provider_id| {
            accounts.get(provider_id.as_str()).and_then(|account| account.get("status")).and_then(Value::as_str)
                == Some("authenticated")
        })
        .or_else(|| provider_ids.first())
        .cloned()
}
