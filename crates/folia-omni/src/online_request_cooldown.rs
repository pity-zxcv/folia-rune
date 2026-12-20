use std::collections::HashMap;

use serde_json::Value;

pub const MAX_ONLINE_COOLDOWN_MS: f64 = 600_000.0;
pub const PREFETCH_BACKOFF_MS: f64 = 30_000.0;

#[derive(Clone, Copy, Debug, Default)]
struct CooldownEntry {
    play_until: f64,
    prefetch_until: f64,
}

#[derive(Clone, Debug, Default)]
pub struct OnlineRequestCooldowns {
    entries: HashMap<String, CooldownEntry>,
}

impl OnlineRequestCooldowns {
    pub fn note_failure(&mut self, shown: &Value, from_cooldown: bool, now: f64) {
        let Some(provider_id) = shown.get("providerId").and_then(Value::as_str) else { return };
        let case = shown.get("case").and_then(Value::as_str);
        let http_status = shown.pointer("/facts/httpStatus").and_then(Value::as_f64).unwrap_or(0.0);
        let service_failed = case == Some("unreachable") && http_status >= 500.0;
        if from_cooldown || (case != Some("retry-later") && !service_failed) {
            return;
        }

        let mut entry = self.entries.get(provider_id).copied().unwrap_or_default();
        let wait = shown.pointer("/facts/retryAfterMs").and_then(Value::as_f64);
        if case == Some("retry-later") && wait.is_some_and(|wait| wait.is_finite() && wait > 0.0) {
            entry.play_until = entry.play_until.max(now + wait.unwrap().min(MAX_ONLINE_COOLDOWN_MS));
        } else {
            entry.prefetch_until = entry.prefetch_until.max(now + PREFETCH_BACKOFF_MS);
        }
        self.entries.insert(provider_id.to_owned(), entry);
    }

    pub fn cooldown(&mut self, provider_id: &str, scope: CooldownScope, now: f64) -> Option<f64> {
        let entry = *self.entries.get(provider_id)?;
        if entry.play_until <= now && entry.prefetch_until <= now {
            self.entries.remove(provider_id);
            return None;
        }
        let until = match scope {
            CooldownScope::Play => entry.play_until,
            CooldownScope::Prefetch => entry.play_until.max(entry.prefetch_until),
        };
        (until > now).then_some(until - now)
    }

    pub fn reset(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CooldownScope {
    Play,
    Prefetch,
}
