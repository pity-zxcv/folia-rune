use std::fmt::{Debug, Display, Formatter};
use std::future::Future;

pub const CHECK_INTERVAL_MS: f64 = 5_000.0;
pub const ANSWER_LIMIT_MS: u64 = 20_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LikedReadDecision {
    ReadWhole,
    AskForCount,
    DoNothing,
}

impl LikedReadDecision {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadWhole => "read whole",
            Self::AskForCount => "ask for the count",
            Self::DoNothing => "do nothing",
        }
    }
}

pub fn decide_liked_read(
    signed_in: bool,
    under_way: bool,
    since_last_check: Option<f64>,
    count: Option<(f64, Option<f64>)>,
) -> LikedReadDecision {
    if !signed_in {
        return LikedReadDecision::DoNothing;
    }
    let Some((held, read)) = count else {
        if under_way || since_last_check.is_some_and(|since| since < CHECK_INTERVAL_MS) {
            return LikedReadDecision::DoNothing;
        }
        return LikedReadDecision::AskForCount;
    };
    let Some(read) = read else { return LikedReadDecision::DoNothing };
    if read == held { LikedReadDecision::DoNothing } else { LikedReadDecision::ReadWhole }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnswerTimeout {
    pub limit_ms: u64,
}

impl AnswerTimeout {
    pub fn message(&self) -> String {
        let seconds = if self.limit_ms % 1000 == 0 {
            format!("{}", self.limit_ms / 1000)
        } else {
            format!("{}", self.limit_ms as f64 / 1000.0)
        };
        format!("no answer in {seconds} s")
    }
}

impl Display for AnswerTimeout {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for AnswerTimeout {}

#[derive(Debug)]
pub enum AnsweredWithinError<E> {
    Timeout(AnswerTimeout),
    Inner(E),
}

impl<E: Display> Display for AnsweredWithinError<E> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout(error) => Display::fmt(error, formatter),
            Self::Inner(error) => Display::fmt(error, formatter),
        }
    }
}

impl<E: Debug + Display> std::error::Error for AnsweredWithinError<E> {}

pub async fn answered_within<T, E, Fut>(request: Fut, ms: u64) -> Result<T, AnsweredWithinError<E>>
where
    Fut: Future<Output = Result<T, E>>,
{
    let mut request = Box::pin(request);
    tokio::select! {
        biased;
        result = &mut request => result.map_err(AnsweredWithinError::Inner),
        _ = tokio::time::sleep(std::time::Duration::from_millis(ms)) => {
            Err(AnsweredWithinError::Timeout(AnswerTimeout { limit_ms: ms }))
        }
    }
}
