//! Opt-in (`alloc-count` feature) counting global allocator for idle-memory
//! forensics: live requested bytes, peak, allocation counts and a log2 size
//! histogram. Zero overhead in normal builds because the module and the
//! `#[global_allocator]` live behind the Cargo feature.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, AtomicU64, AtomicUsize, Ordering};

const BUCKETS: usize = 32;

pub struct Counting;

static LIVE: AtomicIsize = AtomicIsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static FREES: AtomicU64 = AtomicU64::new(0);
static REALLOCS: AtomicU64 = AtomicU64::new(0);
static LIVE_BUCKETS: [AtomicIsize; BUCKETS] = [const { AtomicIsize::new(0) }; BUCKETS];
static ALLOC_BUCKETS: [AtomicU64; BUCKETS] = [const { AtomicU64::new(0) }; BUCKETS];

fn bucket(size: usize) -> usize {
    let bits = usize::BITS - size.max(1).leading_zeros();
    (bits as usize).min(BUCKETS - 1)
}

fn add_live(delta: isize, size: usize, alloc: bool) {
    let new_live = LIVE.fetch_add(delta, Ordering::Relaxed) + delta;
    if delta > 0 {
        update_peak(new_live);
    }
    let b = bucket(size);
    LIVE_BUCKETS[b].fetch_add(delta, Ordering::Relaxed);
    if alloc {
        ALLOC_BUCKETS[b].fetch_add(1, Ordering::Relaxed);
    }
}

fn update_peak(new_live: isize) {
    let mut peak = PEAK.load(Ordering::Relaxed);
    loop {
        let next = peak.max(new_live.max(0) as usize);
        if next == peak {
            break;
        }
        match PEAK.compare_exchange_weak(peak, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(current) => peak = current,
        }
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            add_live(layout.size() as isize, layout.size(), true);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        FREES.fetch_add(1, Ordering::Relaxed);
        add_live(-(layout.size() as isize), layout.size(), false);
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if !new_ptr.is_null() {
            let old = layout.size();
            REALLOCS.fetch_add(1, Ordering::Relaxed);
            let delta = new_size as isize - old as isize;
            let new_live = LIVE.fetch_add(delta, Ordering::Relaxed) + delta;
            if delta > 0 {
                update_peak(new_live);
            }
            // Move the block between size buckets so live_bytes per bucket is a
            // current-size distribution (realloc growth is where Vec/Buffer
            // resizes otherwise drift old buckets upward).
            LIVE_BUCKETS[bucket(old)].fetch_sub(old as isize, Ordering::Relaxed);
            LIVE_BUCKETS[bucket(new_size)].fetch_add(new_size as isize, Ordering::Relaxed);
            ALLOC_BUCKETS[bucket(new_size)].fetch_add(1, Ordering::Relaxed);
        }
        new_ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            add_live(layout.size() as isize, layout.size(), true);
        }
        ptr
    }
}

fn snapshot_body(elapsed_ms: u64) -> String {
    let live = LIVE.load(Ordering::Relaxed);
    let peak = PEAK.load(Ordering::Relaxed);
    let allocs = ALLOCS.load(Ordering::Relaxed);
    let frees = FREES.load(Ordering::Relaxed);
    let reallocs = REALLOCS.load(Ordering::Relaxed);
    let mut buckets = String::new();
    for i in 0..BUCKETS {
        let bytes = LIVE_BUCKETS[i].load(Ordering::Relaxed);
        let count = ALLOC_BUCKETS[i].load(Ordering::Relaxed);
        if bytes != 0 || count != 0 {
            if !buckets.is_empty() {
                buckets.push(',');
            }
            let min = if i == 0 { 1usize } else { 1usize << (i - 1) };
            let max = if i >= usize::BITS as usize { u64::MAX } else { (1u64 << i) - 1 };
            buckets.push_str(&format!("{{\"min\":{min},\"max\":{max},\"live_bytes\":{bytes},\"allocs\":{count}}}"));
        }
    }
    format!(
        "{{\"elapsed_ms\":{elapsed_ms},\"live_bytes\":{live},\"peak_bytes\":{peak},\"allocs\":{allocs},\"frees\":{frees},\"reallocs\":{reallocs},\"buckets\":[{buckets}]}}"
    )
}

/// Spawn the file reporter when `FOLIA_ALLOC_STATS=<path>` is set.
pub fn start_reporter() {
    let Some(path) = std::env::var_os("FOLIA_ALLOC_STATS") else { return };
    let path = std::path::PathBuf::from(path);
    let started = std::time::Instant::now();
    let _ = std::thread::Builder::new().name("folia-alloc-stats".to_owned()).spawn(move || {
        loop {
            let body = snapshot_body(started.elapsed().as_millis() as u64);
            let _ = std::fs::write(&path, body);
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
}
