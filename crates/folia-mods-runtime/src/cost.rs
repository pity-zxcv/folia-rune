//! Runtime cost instrumentation: the substrate upstream's mod cost lines read.
//! Port of the counting half of `src/mods/runtime/guard.ts` (client call stats,
//! listener cost in distinct seconds), `src/mods/runtime/status.ts` (failure
//! record by place), `src/mods/runtime/clientLoader.ts` (client start states),
//! and `electron/modSystem/guard.cjs` (main-entry call stats). Nothing here
//! measures for its own sake: the runtime's existing call paths feed the
//! counters, and `describe_mod_cost` (folia-mods) renders what is counted.
//!
//! Divergence, documented: upstream's `starting` state can go `late` because
//! activation there is asynchronous against a queue with a 5 s limit. Rune
//! activates synchronously inside the start timeout, so a start is only ever
//! `starting` while it runs and never outlives its wait — the late flag exists
//! in the state shape for the contract but is never set here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

/// Upstream FOLIUM_START_LIMIT_MS: the queue waits this long for import plus activate.
pub const FOLIUM_START_LIMIT_MS: u64 = 5000;
/// Upstream MAX_PLACES_PER_MOD: distinct failure places kept per mod before merging.
pub const MAX_PLACES_PER_MOD: usize = 50;
/// Upstream OTHER_PLACES: every place past the cap merges under this name.
pub const OTHER_PLACES: &str = "other places";

/// What kind of call into the mod one timed execution was, upstream's split between
/// `run`/`timeFoliumMod` (plain), `gateFoliumCallback` (listener), and the main-process
/// gate (main entry).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CallKind {
    /// A host-to-mod call counted in calls/totalMs/longestMs only.
    Plain,
    /// A repeated callback (event listeners, settings/secret notices, timer advancement):
    /// additionally counted in listenerMs and distinct listener seconds.
    Listener,
    /// A call into the mod's main entry, counted in the main stats instead.
    Main,
}

#[derive(Clone, Copy, Default)]
struct ClientCounters {
    calls: u64,
    total_ms: f64,
    longest_ms: f64,
    failures: u64,
    listener_ms: f64,
    listener_seconds: u64,
    /// The wall-clock second the last listener call fell in; distinct seconds are counted.
    listener_second: i64,
}

#[derive(Clone, Copy, Default)]
struct MainCounters {
    calls: u64,
    total_ms: f64,
    longest_ms: f64,
    failures: u64,
}

#[derive(Clone)]
struct LiveIssue {
    where_: String,
    count: u64,
    first_at: u64,
    last_at: u64,
    message: String,
    piece: Option<String>,
}

impl LiveIssue {
    fn to_json(&self) -> Value {
        let mut out = json!({
            "where": self.where_,
            "message": self.message,
            "count": self.count,
            "firstAt": self.first_at,
            "lastAt": self.last_at,
        });
        if let Some(piece) = &self.piece {
            out["piece"] = json!(piece);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
enum StartState {
    Starting { late: bool },
    Started { ms: f64 },
    Failed,
}

impl StartState {
    fn to_json(&self) -> Value {
        match self {
            StartState::Starting { late } => json!({"state":"starting","late":late}),
            StartState::Started { ms } => json!({"state":"started","ms":ms}),
            StartState::Failed => json!({"state":"failed"}),
        }
    }
}

#[derive(Default)]
struct CostState {
    starts: HashMap<String, StartState>,
    client: HashMap<String, ClientCounters>,
    main: HashMap<String, MainCounters>,
    /// Insertion-ordered, like upstream's Map: getFoliumIssues reads in place-insertion order.
    issues: HashMap<String, Vec<LiveIssue>>,
}

/// Cloneable handle to the shared cost record. One per process, reached through the runtime
/// registries so every mod runtime and the host shell read the same counters.
#[derive(Clone, Default)]
pub struct CostBook {
    inner: Arc<Mutex<CostState>>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

impl CostBook {
    /// Upstream `activate`: a start begins; the failure record of the last start is cleared.
    pub fn begin_start(&self, mod_id: &str) {
        let mut state = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        state.starts.insert(mod_id.to_owned(), StartState::Starting { late: false });
        state.issues.remove(mod_id);
    }

    /// The start ended. `ms` is the whole activation span; failed starts record no time,
    /// exactly as upstream stores `{ state: 'failed' }`.
    pub fn finish_start(&self, mod_id: &str, ms: f64, failed: bool) {
        let mut state = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        state.starts.insert(mod_id.to_owned(), if failed { StartState::Failed } else { StartState::Started { ms } });
    }

    /// One timed call into the mod's code. `elapsed_ms` is the synchronous span; `failed` counts
    /// against the mod and — with a message — goes on its failure record under `place`.
    pub fn record_call(&self, mod_id: &str, kind: CallKind, elapsed_ms: f64, failed: bool) {
        let mut state = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        match kind {
            CallKind::Main => {
                let stats = state.main.entry(mod_id.to_owned()).or_default();
                stats.calls += 1;
                stats.total_ms += elapsed_ms;
                if elapsed_ms > stats.longest_ms {
                    stats.longest_ms = elapsed_ms;
                }
                if failed {
                    stats.failures += 1;
                }
            }
            _ => {
                let stats = state.client.entry(mod_id.to_owned()).or_default();
                stats.calls += 1;
                stats.total_ms += elapsed_ms;
                if elapsed_ms > stats.longest_ms {
                    stats.longest_ms = elapsed_ms;
                }
                if failed {
                    stats.failures += 1;
                }
                if kind == CallKind::Listener {
                    // The cost while running: time, and in how many different seconds it ran. No
                    // frame is counted here, because the gate does not know where one ends.
                    stats.listener_ms += elapsed_ms;
                    let second = (now_ms() / 1000) as i64;
                    if second != stats.listener_second {
                        stats.listener_second = second;
                        stats.listener_seconds += 1;
                    }
                }
            }
        }
    }

    /// Upstream `reportFoliumFault`'s record half: one failure under its place, capped at
    /// MAX_PLACES_PER_MOD distinct places with the rest merged into 'other places'.
    pub fn report_issue(&self, mod_id: &str, place: &str, message: &str, piece: Option<&str>) {
        let mut state = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        let now = now_ms();
        let places = state.issues.entry(mod_id.to_owned()).or_default();
        let key = if places.iter().any(|issue| issue.where_ == place) || places.len() < MAX_PLACES_PER_MOD {
            place.to_owned()
        } else {
            OTHER_PLACES.to_owned()
        };
        if let Some(live) = places.iter_mut().find(|issue| issue.where_ == key) {
            live.count += 1;
            live.last_at = now;
            live.message = message.to_owned();
            live.piece = piece.map(str::to_owned);
        } else {
            places.push(LiveIssue {
                where_: key,
                count: 1,
                first_at: now,
                last_at: now,
                message: message.to_owned(),
                piece: piece.map(str::to_owned),
            });
        }
    }

    /// Upstream `clearFoliumIssues`: a new start erases the failure record of the last one.
    pub fn clear_issues(&self, mod_id: &str) {
        self.inner.lock().unwrap_or_else(|error| error.into_inner()).issues.remove(mod_id);
    }

    /// `getFoliumClientStart`: the start state json, absent while the mod never started here.
    pub fn start_json(&self, mod_id: &str) -> Option<Value> {
        self.inner.lock().unwrap_or_else(|error| error.into_inner()).starts.get(mod_id).map(StartState::to_json)
    }

    /// `getFoliumCallStats`: a copy of the client counters; None while the host never called into it.
    pub fn client_stats_json(&self, mod_id: &str) -> Option<Value> {
        self.inner.lock().unwrap_or_else(|error| error.into_inner()).client.get(mod_id).map(|stats| {
            json!({
                "calls": stats.calls,
                "totalMs": stats.total_ms,
                "longestMs": stats.longest_ms,
                "failures": stats.failures,
                "listenerMs": stats.listener_ms,
                "listenerSeconds": stats.listener_seconds,
            })
        })
    }

    /// `getFoliumIssues`: the failure record by place as it is now, in insertion order.
    pub fn issues_json(&self, mod_id: &str) -> Vec<Value> {
        self.inner
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .issues
            .get(mod_id)
            .map(|places| places.iter().map(LiveIssue::to_json).collect())
            .unwrap_or_default()
    }

    /// `getModCallStats()[modId]`: the main-entry counters; None while no main-entry call ran.
    pub fn main_stats_json(&self, mod_id: &str) -> Option<Value> {
        self.inner.lock().unwrap_or_else(|error| error.into_inner()).main.get(mod_id).map(|stats| {
            json!({
                "calls": stats.calls,
                "totalMs": stats.total_ms,
                "longestMs": stats.longest_ms,
                "failures": stats.failures,
            })
        })
    }

    /// The four inputs `describe_mod_cost` reads, in one snapshot: start, client stats, issues, main.
    pub fn cost_inputs(&self, mod_id: &str) -> Value {
        json!({
            "start": self.start_json(mod_id).unwrap_or(Value::Null),
            "stats": self.client_stats_json(mod_id).unwrap_or(Value::Null),
            "issues": self.issues_json(mod_id),
            "main": self.main_stats_json(mod_id).unwrap_or(Value::Null),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_calls_count_calls_time_and_longest() {
        let book = CostBook::default();
        book.record_call("m", CallKind::Plain, 12.0, false);
        book.record_call("m", CallKind::Plain, 30.0, false);
        book.record_call("m", CallKind::Plain, 5.0, false);
        let stats = book.client_stats_json("m").unwrap();
        assert_eq!(stats["calls"], serde_json::json!(3));
        assert_eq!(stats["totalMs"], serde_json::json!(47.0));
        assert_eq!(stats["longestMs"], serde_json::json!(30.0));
        assert_eq!(stats["listenerMs"], serde_json::json!(0.0));
        assert_eq!(stats["listenerSeconds"], serde_json::json!(0));
    }

    #[test]
    fn listener_calls_count_listener_time_and_distinct_seconds() {
        let book = CostBook::default();
        book.record_call("m", CallKind::Listener, 100.0, false);
        book.record_call("m", CallKind::Listener, 140.0, false);
        let stats = book.client_stats_json("m").unwrap();
        assert_eq!(stats["listenerMs"], serde_json::json!(240.0));
        // Both calls fell in the same wall-clock second: one distinct second.
        assert_eq!(stats["listenerSeconds"], serde_json::json!(1));
        assert_eq!(stats["calls"], serde_json::json!(2), "listener calls count as calls too");
    }

    #[test]
    fn main_calls_land_in_the_main_stats_not_the_client_stats() {
        let book = CostBook::default();
        book.record_call("m", CallKind::Main, 55.0, true);
        let main = book.main_stats_json("m").unwrap();
        assert_eq!(main["totalMs"], serde_json::json!(55.0));
        assert_eq!(main["longestMs"], serde_json::json!(55.0));
        assert_eq!(main["failures"], serde_json::json!(1));
        assert!(book.client_stats_json("m").is_none(), "main-entry calls never enter the window stats");
    }

    #[test]
    fn failures_count_and_issues_record_by_place() {
        let book = CostBook::default();
        book.report_issue("m", "clock listener", "boom", Some("listener"));
        book.report_issue("m", "clock listener", "boom again", Some("listener"));
        book.report_issue("m", "client activate", "nope", Some("start"));
        let issues = book.issues_json("m");
        assert_eq!(issues.len(), 2);
        assert_eq!(issues[0]["where"], serde_json::json!("clock listener"));
        assert_eq!(issues[0]["count"], serde_json::json!(2));
        assert_eq!(issues[0]["message"], serde_json::json!("boom again"));
        assert_eq!(issues[1]["where"], serde_json::json!("client activate"));
        assert!(issues[0]["firstAt"].as_u64().unwrap() <= issues[0]["lastAt"].as_u64().unwrap());
    }

    #[test]
    fn places_cap_merges_overflow_into_other_places() {
        let book = CostBook::default();
        for index in 0..MAX_PLACES_PER_MOD {
            book.report_issue("m", &format!("place {index}"), "x", None);
        }
        book.report_issue("m", "one place too many", "x", None);
        book.report_issue("m", "another extra", "x", None);
        let issues = book.issues_json("m");
        assert_eq!(issues.len(), MAX_PLACES_PER_MOD + 1, "cap places plus the merged one");
        let merged = issues.iter().find(|issue| issue["where"] == serde_json::json!(OTHER_PLACES)).unwrap();
        assert_eq!(merged["count"], serde_json::json!(2));
    }

    #[test]
    fn start_states_follow_the_upstream_shape() {
        let book = CostBook::default();
        assert!(book.start_json("m").is_none());
        book.begin_start("m");
        assert_eq!(book.start_json("m").unwrap(), serde_json::json!({"state":"starting","late":false}));
        book.finish_start("m", 812.4, false);
        assert_eq!(book.start_json("m").unwrap(), serde_json::json!({"state":"started","ms":812.4}));
        book.begin_start("m");
        book.finish_start("m", 0.0, true);
        assert_eq!(book.start_json("m").unwrap(), serde_json::json!({"state":"failed"}));
    }

    #[test]
    fn a_new_start_clears_the_failure_record() {
        let book = CostBook::default();
        book.report_issue("m", "clock listener", "boom", None);
        assert_eq!(book.issues_json("m").len(), 1);
        book.begin_start("m");
        assert!(book.issues_json("m").is_empty(), "upstream activate clears the last start's issues");
    }

    #[test]
    fn cost_inputs_feed_describe_mod_cost_directly() {
        let book = CostBook::default();
        book.finish_start("m", 1600.0, false);
        book.record_call("m", CallKind::Listener, 250.0, false);
        book.record_call("m", CallKind::Main, 120.0, false);
        book.report_issue("m", "clock listener", "boom", None);
        let inputs = book.cost_inputs("m");
        let cost = folia_mods::describe_mod_cost(
            inputs.get("start"),
            inputs.get("stats"),
            &inputs["issues"].as_array().cloned().unwrap_or_default(),
            inputs.get("main"),
        );
        assert_eq!(cost["slowStart"], serde_json::json!(true), "1600ms start passes the 1500ms line");
        assert_eq!(cost["slowMain"], serde_json::json!(true), "120ms main call passes the 100ms line");
        assert_eq!(cost["failures"], serde_json::json!(1.0));
        assert_eq!(cost["failurePlaces"], serde_json::json!(1));
        assert!(folia_mods::is_mod_slow(Some(&cost)));
    }
}
