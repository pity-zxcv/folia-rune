use parking_lot::Mutex;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const CAPACITY: usize = 4096;
const REPORT_EVERY: Duration = Duration::from_secs(5);
const SCOPES: usize = 7;

#[derive(Clone, Copy)]
pub enum Scope {
    FrameInterval,
    PresentCpu,
    UpdateVisual,
    UpdateUi,
    UpdateOther,
    View,
    VisualizerGeometry,
}

impl Scope {
    fn index(self) -> usize {
        match self {
            Scope::FrameInterval => 0,
            Scope::PresentCpu => 1,
            Scope::UpdateVisual => 2,
            Scope::UpdateUi => 3,
            Scope::UpdateOther => 4,
            Scope::View => 5,
            Scope::VisualizerGeometry => 6,
        }
    }
}

static ENABLED: LazyLock<bool> = LazyLock::new(|| {
    let enabled =
        std::env::var("FOLIA_PERF_LOG").is_ok_and(|value| matches!(value.as_str(), "1" | "true" | "yes" | "on"));
    if enabled {
        spawn_activity_report();
    }
    enabled
});

// Totals since launch. The frame report below stays silent under five frames per window, so these are logged
// on their own clock as well: an idle or occluded window must be seen presenting nothing, not merely not reported.
static PRESENTS: AtomicU64 = AtomicU64::new(0);
static UPDATES: AtomicU64 = AtomicU64::new(0);
static VIEWS: AtomicU64 = AtomicU64::new(0);
static SUPPRESSED_PAINTS: AtomicU64 = AtomicU64::new(0);

/// A paint request the occlusion gate validated without drawing.
pub fn paint_suppressed() {
    if enabled() {
        SUPPRESSED_PAINTS.fetch_add(1, Ordering::Relaxed);
    }
}

fn spawn_activity_report() {
    let spawned = std::thread::Builder::new().name("folia-perf-activity".into()).spawn(|| {
        let mut last = [0u64; 4];
        loop {
            std::thread::sleep(REPORT_EVERY);
            let now = [&PRESENTS, &UPDATES, &VIEWS, &SUPPRESSED_PAINTS].map(|counter| counter.load(Ordering::Relaxed));
            let delta: Vec<u64> = now.iter().zip(last).map(|(now, last)| now - last).collect();
            last = now;
            tracing::info!(
                target: "folia_perf",
                presents = delta[0],
                updates = delta[1],
                views = delta[2],
                suppressed_paints = delta[3],
                seconds = REPORT_EVERY.as_secs(),
                "activity"
            );
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "perf activity report unavailable");
    }
}
static PERF: LazyLock<Mutex<Perf>> = LazyLock::new(|| Mutex::new(Perf::new()));

pub fn enabled() -> bool {
    *ENABLED
}

pub struct Timer {
    scope: Scope,
    started: Option<Instant>,
}

impl Timer {
    pub fn new(scope: Scope) -> Self {
        Self { scope, started: enabled().then(Instant::now) }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        if let Some(started) = self.started {
            match self.scope {
                Scope::UpdateVisual | Scope::UpdateUi | Scope::UpdateOther => {
                    UPDATES.fetch_add(1, Ordering::Relaxed);
                }
                Scope::View => {
                    VIEWS.fetch_add(1, Ordering::Relaxed);
                }
                _ => {}
            }
            let now = Instant::now();
            record_at(self.scope, (now - started).as_secs_f32() * 1000.0, now);
        }
    }
}

pub fn present(cpu_ms: f32) {
    if !enabled() {
        return;
    }
    PRESENTS.fetch_add(1, Ordering::Relaxed);
    let now = Instant::now();
    let mut perf = PERF.lock();
    if let Some(last) = perf.last_present {
        perf.record_at(Scope::FrameInterval, (now - last).as_secs_f32() * 1000.0, now);
    }
    perf.last_present = Some(now);
    perf.record_at(Scope::PresentCpu, cpu_ms, now);
    perf.report(now);
}

fn record_at(scope: Scope, ms: f32, now: Instant) {
    if !enabled() {
        return;
    }
    let mut perf = PERF.lock();
    perf.record_at(scope, ms, now);
    perf.report(now);
}

#[derive(Clone, Copy)]
struct Sample {
    at: Instant,
    ms: f32,
}

struct Metric {
    samples: Vec<Option<Sample>>,
    next: usize,
}

impl Metric {
    fn new() -> Self {
        Self { samples: vec![None; CAPACITY], next: 0 }
    }

    fn record(&mut self, sample: Sample) {
        self.samples[self.next] = Some(sample);
        self.next = (self.next + 1) % CAPACITY;
    }

    fn stats_since(&self, cutoff: Instant) -> Stats {
        let mut values: Vec<f32> =
            self.samples.iter().flatten().filter(|sample| sample.at >= cutoff).map(|sample| sample.ms).collect();
        values.sort_by(f32::total_cmp);
        Stats::new(values)
    }
}

struct Perf {
    metrics: [Metric; SCOPES],
    last_present: Option<Instant>,
    last_report: Instant,
}

impl Perf {
    fn new() -> Self {
        Self { metrics: std::array::from_fn(|_| Metric::new()), last_present: None, last_report: Instant::now() }
    }

    fn record_at(&mut self, scope: Scope, ms: f32, now: Instant) {
        if ms.is_finite() {
            self.metrics[scope.index()].record(Sample { at: now, ms });
        }
    }

    fn report(&mut self, now: Instant) {
        let elapsed = now - self.last_report;
        if elapsed < REPORT_EVERY {
            return;
        }
        self.last_report = now;
        let cutoff = now - REPORT_EVERY;
        let seconds = elapsed.as_secs_f32().max(0.001);
        let frame = self.metrics[Scope::FrameInterval.index()].stats_since(cutoff);
        if frame.count < 5 {
            return;
        }
        let present = self.metrics[Scope::PresentCpu.index()].stats_since(cutoff);
        let update_visual = self.metrics[Scope::UpdateVisual.index()].stats_since(cutoff);
        let update_ui = self.metrics[Scope::UpdateUi.index()].stats_since(cutoff);
        let update_other = self.metrics[Scope::UpdateOther.index()].stats_since(cutoff);
        let view = self.metrics[Scope::View.index()].stats_since(cutoff);
        let visualizer = self.metrics[Scope::VisualizerGeometry.index()].stats_since(cutoff);
        tracing::info!(
            target: "folia_perf",
            frames = frame.count,
            fps = frame.count as f32 / seconds,
            frame_mean_ms = frame.mean,
            frame_p50_ms = frame.p50,
            frame_p95_ms = frame.p95,
            frame_p99_ms = frame.p99,
            frame_max_ms = frame.max,
            present_p50_ms = present.p50,
            present_p95_ms = present.p95,
            present_p99_ms = present.p99,
            update_visual_count = update_visual.count,
            update_visual_p50_ms = update_visual.p50,
            update_visual_p95_ms = update_visual.p95,
            update_visual_p99_ms = update_visual.p99,
            update_ui_count = update_ui.count,
            update_ui_p95_ms = update_ui.p95,
            update_other_count = update_other.count,
            update_other_p95_ms = update_other.p95,
            view_count = view.count,
            view_p50_ms = view.p50,
            view_p95_ms = view.p95,
            view_p99_ms = view.p99,
            visualizer_count = visualizer.count,
            visualizer_p50_ms = visualizer.p50,
            visualizer_p95_ms = visualizer.p95,
            visualizer_p99_ms = visualizer.p99,
            "frame performance"
        );
    }
}

struct Stats {
    count: usize,
    mean: f32,
    p50: f32,
    p95: f32,
    p99: f32,
    max: f32,
}

impl Stats {
    fn new(values: Vec<f32>) -> Self {
        if values.is_empty() {
            return Self { count: 0, mean: f32::NAN, p50: f32::NAN, p95: f32::NAN, p99: f32::NAN, max: f32::NAN };
        }
        let count = values.len();
        let sum: f32 = values.iter().sum();
        Self {
            count,
            mean: sum / count as f32,
            p50: percentile(&values, 0.50),
            p95: percentile(&values, 0.95),
            p99: percentile(&values, 0.99),
            max: values[count - 1],
        }
    }
}

fn percentile(sorted: &[f32], fraction: f32) -> f32 {
    if sorted.is_empty() {
        return f32::NAN;
    }
    let index = ((sorted.len() - 1) as f32 * fraction).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}
