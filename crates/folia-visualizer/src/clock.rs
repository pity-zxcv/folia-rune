// Wall clock for audio followers. The dev feature can pin it so two runs match.

use std::time::{Instant, SystemTime};

#[cfg(feature = "dev")]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(feature = "dev")]
use std::sync::OnceLock;

#[cfg(feature = "dev")]
static FORCED: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "dev")]
static MILLIS: AtomicU64 = AtomicU64::new(0);

pub fn wall_ms() -> f64 {
    #[cfg(feature = "dev")]
    if FORCED.load(Ordering::Relaxed) {
        return MILLIS.load(Ordering::Relaxed) as f64;
    }
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// `Some` pins [`wall_ms`]. `None` follows the system clock again.
///
/// Release builds omit this. Tests enable the `dev` feature.
#[cfg(feature = "dev")]
pub fn set_test_clock_ms(ms: Option<u64>) {
    match ms {
        Some(ms) => {
            MILLIS.store(ms, Ordering::Relaxed);
            FORCED.store(true, Ordering::Relaxed);
        }
        None => FORCED.store(false, Ordering::Relaxed),
    }
}

/// Monotonic clock for wall-clock animation state. Production always uses the
/// system monotonic clock. With the dev test clock pinned, the returned instant
/// moves exactly with `set_test_clock_ms` / `advance_test_clock_ms`, so two
/// harnesses can integrate the same virtual frames instead of racing the host.
pub fn now() -> Instant {
    #[cfg(feature = "dev")]
    if FORCED.load(Ordering::Relaxed) {
        static BASE: OnceLock<Instant> = OnceLock::new();
        let base = BASE.get_or_init(Instant::now);
        return *base + std::time::Duration::from_millis(MILLIS.load(Ordering::Relaxed));
    }
    Instant::now()
}

/// Advance the pinned test clock. Has no meaning while the clock is unpinned;
/// tests use it at frame boundaries to make wall-clock animation deterministic.
#[cfg(feature = "dev")]
pub fn advance_test_clock_ms(ms: u64) {
    if FORCED.load(Ordering::Relaxed) {
        MILLIS.fetch_add(ms, Ordering::Relaxed);
    }
}
