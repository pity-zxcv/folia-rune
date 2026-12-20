use std::fmt::{Debug, Display, Formatter};
use std::future::Future;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Debug, Default)]
pub struct OnlineRequestAbortSignal {
    aborted: Arc<AtomicBool>,
}

impl OnlineRequestAbortSignal {
    pub fn aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst)
    }

    fn abort(&self) {
        self.aborted.store(true, Ordering::SeqCst);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OnlineRequestTimeout {
    pub limit_ms: u64,
}

fn seconds_text(limit_ms: u64) -> String {
    if limit_ms % 1000 == 0 { format!("{}", limit_ms / 1000) } else { format!("{}", limit_ms as f64 / 1000.0) }
}

impl OnlineRequestTimeout {
    pub const NAME: &'static str = "OnlineRequestTimeout";

    pub fn message(&self) -> String {
        format!("The request was not answered in {} s", seconds_text(self.limit_ms))
    }
}

impl Display for OnlineRequestTimeout {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for OnlineRequestTimeout {}

#[derive(Debug)]
pub enum OnlineRequestLimitError<E> {
    Timeout(OnlineRequestTimeout),
    Inner(E),
}

impl<E: Display> Display for OnlineRequestLimitError<E> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout(error) => Display::fmt(error, formatter),
            Self::Inner(error) => Display::fmt(error, formatter),
        }
    }
}

impl<E: Debug + Display> std::error::Error for OnlineRequestLimitError<E> {}

pub async fn with_online_request_limit<T, E, F, Fut>(run: F, limit_ms: u64) -> Result<T, OnlineRequestLimitError<E>>
where
    F: FnOnce(OnlineRequestAbortSignal) -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let signal = OnlineRequestAbortSignal::default();
    let inner_signal = signal.clone();
    let mut inner = Box::pin(run(inner_signal));
    tokio::select! {
        biased;
        result = &mut inner => result.map_err(OnlineRequestLimitError::Inner),
        _ = tokio::time::sleep(std::time::Duration::from_millis(limit_ms)) => {
            signal.abort();
            Err(OnlineRequestLimitError::Timeout(OnlineRequestTimeout { limit_ms }))
        }
    }
}
