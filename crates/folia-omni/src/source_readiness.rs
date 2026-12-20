use parking_lot::Mutex;
use std::{collections::HashSet, future::Future, sync::Arc, time::Duration};

pub const SOURCE_REGISTER_WAIT_MS: u64 = 10_000;

type SharedListener = Arc<Mutex<Box<dyn FnMut() + Send>>>;

#[derive(Default)]
struct Inner {
    next_wait_id: u64,
    current_main_wait: Option<(u64, bool)>,
    open_waits: HashSet<u64>,
    open_added_waits: HashSet<u64>,
    added_waits_open: usize,
    next_listener: u64,
    listeners: Vec<(u64, SharedListener)>,
    settled_as_heard: bool,
    version: u64,
}

/// The source-startup readiness state machine. Waits handed in are spawned independently, as upstream promises already are.
pub struct SourceReadiness {
    inner: Arc<Mutex<Inner>>,
    version_tx: tokio::sync::watch::Sender<u64>,
}

impl Default for SourceReadiness {
    fn default() -> Self {
        let inner = Arc::new(Mutex::new(Inner { settled_as_heard: true, ..Default::default() }));
        let version = inner.lock().version;
        let (version_tx, _) = tokio::sync::watch::channel(version);
        Self { inner, version_tx }
    }
}

impl Clone for SourceReadiness {
    fn clone(&self) -> Self {
        Self { inner: self.inner.clone(), version_tx: self.version_tx.clone() }
    }
}

impl SourceReadiness {
    /// Whether every currently relevant startup wait has closed.
    pub fn sources_settled_now(&self) -> bool {
        let inner = self.inner.lock();
        !inner.current_main_wait.is_some_and(|(_, open)| open) && inner.added_waits_open == 0
    }

    fn note_settled_change(&self) {
        let now = self.sources_settled_now();
        let listeners = {
            let mut inner = self.inner.lock();
            if now == inner.settled_as_heard {
                return;
            }
            inner.settled_as_heard = now;
            inner.version += 1;
            let version = inner.version;
            let _ = self.version_tx.send(version);
            inner.listeners.iter().map(|(_, listener)| listener.clone()).collect::<Vec<_>>()
        };
        for listener in listeners {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (listener.lock())()));
            if result.is_err() {
                tracing::warn!("[sourceReadiness] a listener failed");
            }
        }
    }

    /// Calls `listener` when the synchronous settled answer changes; returns a token for `unsubscribe`.
    pub fn subscribe_sources_settled(&self, listener: Box<dyn FnMut() + Send>) -> u64 {
        let mut inner = self.inner.lock();
        inner.next_listener += 1;
        let token = inner.next_listener;
        inner.listeners.push((token, Arc::new(Mutex::new(listener))));
        token
    }

    pub fn unsubscribe_sources_settled(&self, token: u64) {
        self.inner.lock().listeners.retain(|(id, _)| *id != token);
    }

    /// Resolves once the main and added waits current at this call have closed. Waits handed in later are not included.
    pub async fn builtin_sources_settled(&self) {
        let (targets, mut receiver) = {
            let inner = self.inner.lock();
            let mut targets = Vec::new();
            if let Some((id, true)) = inner.current_main_wait {
                targets.push(id);
            }
            targets.extend(inner.open_added_waits.iter().copied());
            (targets, self.version_tx.subscribe())
        };
        loop {
            {
                let inner = self.inner.lock();
                if targets.iter().all(|id| !inner.open_waits.contains(id)) {
                    return;
                }
            }
            if receiver.changed().await.is_err() {
                return;
            }
        }
    }

    /// Replaces the main startup wait. Any output or rejection-equivalent value counts only as completion.
    pub fn set_builtin_sources_settled<F>(&self, future: F)
    where
        F: Future + Send + 'static,
        F::Output: Send,
    {
        let (id, this) = {
            let mut inner = self.inner.lock();
            inner.next_wait_id += 1;
            let id = inner.next_wait_id;
            inner.current_main_wait = Some((id, true));
            inner.open_waits.insert(id);
            (id, self.clone())
        };
        self.note_settled_change();
        tokio::spawn(async move {
            future.await;
            {
                let mut inner = this.inner.lock();
                inner.open_waits.remove(&id);
                if inner.current_main_wait == Some((id, true)) {
                    inner.current_main_wait = Some((id, false));
                }
                inner.version += 1;
                let version = inner.version;
                let _ = this.version_tx.send(version);
            }
            this.note_settled_change();
        });
    }

    /// Adds a startup wait beside the replaceable main wait.
    pub fn add_sources_settled_wait<F>(&self, future: F)
    where
        F: Future + Send + 'static,
        F::Output: Send,
    {
        let (id, this) = {
            let mut inner = self.inner.lock();
            inner.next_wait_id += 1;
            let id = inner.next_wait_id;
            inner.open_waits.insert(id);
            inner.open_added_waits.insert(id);
            inner.added_waits_open += 1;
            (id, self.clone())
        };
        self.note_settled_change();
        tokio::spawn(async move {
            future.await;
            {
                let mut inner = this.inner.lock();
                inner.open_waits.remove(&id);
                inner.open_added_waits.remove(&id);
                inner.added_waits_open = inner.added_waits_open.saturating_sub(1);
                inner.version += 1;
                let version = inner.version;
                let _ = this.version_tx.send(version);
            }
            this.note_settled_change();
        });
    }
}

pub type ReadinessDone = dyn Fn() -> bool + Send + Sync;
pub type ReadinessCallback = dyn Fn() + Send + Sync;
pub type ReadinessUnsubscribe = Box<dyn FnOnce() + Send>;
pub type ReadinessSubscribe = dyn Fn(Arc<ReadinessCallback>) -> ReadinessUnsubscribe + Send + Sync;

/// Waits for one provider registration or for its switched-off state, capped by `ms`; timeout also counts as done.
pub async fn source_registered_with(
    ms: u64,
    done: Arc<ReadinessDone>,
    subscribe_registry: &ReadinessSubscribe,
    subscribe_states: &ReadinessSubscribe,
) {
    if done() {
        return;
    }
    let (tx, mut rx) = tokio::sync::watch::channel(0u64);
    let notify = Arc::new(move || tx.send_modify(|version| *version += 1)) as Arc<ReadinessCallback>;
    let stop_registry = subscribe_registry(notify.clone());
    let stop_states = subscribe_states(notify);
    let timer = tokio::time::sleep(Duration::from_millis(ms));
    tokio::pin!(timer);
    loop {
        tokio::select! {
            biased;
            changed = rx.changed() => {
                if changed.is_err() || done() {
                    break;
                }
            }
            _ = &mut timer => break,
        }
    }
    stop_registry();
    stop_states();
}

pub fn is_source_enabled(registered: bool, state: &str) -> bool {
    registered && state == "enabled"
}

pub fn source_switched_off(state: &str) -> bool {
    state == "disabled"
}

pub fn is_source_matching_only(registered: bool, state: &str) -> bool {
    registered && state == "matching"
}
