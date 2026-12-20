use crate::{ANSWER_LIMIT_MS, CHECK_INTERVAL_MS, LikedReadDecision, answered_within};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

pub type MomentFuture<T> = crate::BoxFuture<'static, Result<T, String>>;
pub type MomentAccountLookup = dyn Fn(&str) -> Option<MomentAccount> + Send + Sync;
pub type LikedCountCall = dyn Fn(String, Value) -> Option<MomentFuture<Option<f64>>> + Send + Sync;
pub type ReadLikedWholeCall = dyn Fn(String, Value, bool) -> MomentFuture<bool> + Send + Sync;
pub type MomentNow = dyn Fn() -> f64 + Send + Sync;
pub type MomentLog = dyn Fn(&str, &str) + Send + Sync;

#[derive(Clone, Debug)]
pub struct MomentAccount {
    pub user_id: Value,
    pub liked_held: f64,
}

#[derive(Clone)]
pub struct AccountMomentsDeps {
    pub account: Arc<MomentAccountLookup>,
    pub liked_count: Arc<LikedCountCall>,
    pub read_liked_whole: Arc<ReadLikedWholeCall>,
    pub now: Arc<MomentNow>,
    /// Receives `log` or `warn` and the exact message line.
    pub log: Arc<MomentLog>,
}

#[derive(Clone)]
struct Ahead {
    user_id: String,
    by: f64,
}

#[derive(Clone)]
struct PlatformChecks {
    under_way: bool,
    last_check_at: Option<f64>,
    ahead: Option<Ahead>,
}

pub struct AccountMoments {
    deps: AccountMomentsDeps,
    checks: Mutex<HashMap<String, PlatformChecks>>,
}

fn js_number(number: f64) -> String {
    if number.fract() == 0.0 && number.is_finite() { format!("{number:.0}") } else { number.to_string() }
}

fn user_key(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(boolean) => boolean.to_string(),
        Value::Null => "null".to_owned(),
        other => other.to_string(),
    }
}

fn decide(
    signed_in: bool,
    under_way: bool,
    since_last_check: Option<f64>,
    count: Option<(f64, Option<f64>)>,
) -> LikedReadDecision {
    crate::decide_liked_read(signed_in, under_way, since_last_check, count)
}

impl AccountMoments {
    pub fn new(deps: AccountMomentsDeps) -> Self {
        Self { deps, checks: Mutex::new(HashMap::new()) }
    }

    /// Handles one window-returned/home-entered moment for a provider.
    pub async fn moment(&self, moment: &str, provider_id: &str) {
        let now_value = (self.deps.now)();
        let account = (self.deps.account)(provider_id);
        {
            let mut checks = self.checks.lock();
            let platform = checks.entry(provider_id.to_owned()).or_insert(PlatformChecks {
                under_way: false,
                last_check_at: None,
                ahead: None,
            });
            let since_last_check = platform.last_check_at.map(|last| now_value - last);
            let initial = decide(account.is_some(), platform.under_way, since_last_check, None);
            if account.is_none() || initial != LikedReadDecision::AskForCount {
                return;
            }
            platform.under_way = true;
            platform.last_check_at = Some(now_value);
        }
        let Some(account) = account else { return };
        let user_key_text = user_key(&account.user_id);
        let line = format!("[Like] {provider_id}: {moment}");
        let mut failed = "the count of the liked list could not be asked for";
        let result: Result<(), String> = async {
            let asked = (self.deps.liked_count)(provider_id.to_owned(), account.user_id.clone());
            let adapter_has_count = asked.is_some();
            let read = match asked {
                None => None,
                Some(future) => answered_within(future, ANSWER_LIMIT_MS).await.map_err(|error| error.to_string())?,
            };
            let now_account = (self.deps.account)(provider_id);
            let signed_in = now_account.as_ref().is_some_and(|now| user_key(&now.user_id) == user_key_text);
            let ahead = self
                .checks
                .lock()
                .get(provider_id)
                .and_then(|platform| platform.ahead.clone())
                .filter(|ahead| ahead.user_id == user_key_text)
                .map(|ahead| ahead.by)
                .unwrap_or(0.0);
            let held_plain = now_account.as_ref().map(|now| now.liked_held).unwrap_or(0.0);
            let held = held_plain + ahead;
            let held_said = format!(
                "{} held{}",
                js_number(held_plain),
                if ahead == 0.0 { String::new() } else { format!(" and {} ahead at the last read", js_number(ahead)) }
            );
            let since_last_check = self.checks.lock().get(provider_id).and_then(|platform| platform.last_check_at).map(|last| (self.deps.now)() - last);
            let under_way = self.checks.lock().get(provider_id).is_some_and(|platform| platform.under_way);
            let decision = decide(signed_in, under_way, since_last_check, Some((held, read)));
            if decision != LikedReadDecision::ReadWhole || read.is_none() {
                if !signed_in {
                    (self.deps.log)("log", &format!("{line}: its account left while the count was asked for: the liked songs are not read"));
                } else if !adapter_has_count {
                    (self.deps.log)("log", &format!("{line}: its adapter has no count of the liked list short of reading it: the liked songs are not read"));
                } else if read.is_none() {
                    (self.deps.log)("log", &format!("{line}: the platform gave no count of the liked list: the liked songs are not read"));
                } else {
                    (self.deps.log)("log", &format!("{line}: the liked list counts {}, {}: the liked songs are not read", js_number(read.unwrap()), held_said));
                }
                return Ok(());
            }
            let read = read.unwrap();
            (self.deps.log)("log", &format!("{line}: the liked list counts {}, {}: the liked songs are read whole", js_number(read), held_said));
            failed = "the liked songs could not be read";
            let alike = answered_within(
                (self.deps.read_liked_whole)(provider_id.to_owned(), account.user_id.clone(), read == 0.0),
                ANSWER_LIMIT_MS,
            )
            .await
            .map_err(|error| error.to_string())?;
            let after = (self.deps.account)(provider_id);
            if after.as_ref().is_some_and(|after| user_key(&after.user_id) == user_key_text) && alike {
                let by = read - after.as_ref().map(|after| after.liked_held).unwrap_or(0.0);
                if let Some(platform) = self.checks.lock().get_mut(provider_id) {
                    platform.ahead = Some(Ahead { user_id: user_key_text.clone(), by });
                }
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            (self.deps.log)("warn", &format!("{line}: {failed}, they stay as they were: {error}"));
        }
        if let Some(platform) = self.checks.lock().get_mut(provider_id) {
            platform.under_way = false;
        }
    }
}
