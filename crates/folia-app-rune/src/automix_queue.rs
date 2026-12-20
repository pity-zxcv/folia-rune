//! The automix profile analysis queue — upstream profileService.ts's serial
//! `queue` and `wanted` scope.
//!
//! Upstream truth being ported:
//! - **One at a time.** Decoding a track allocates tens of megabytes, and two
//!   at once is the spike; the queue is strictly serial.
//! - **The scope is checked at the front, not at enqueue time.** A queued
//!   analysis holds the queue behind it, so work for a track the listener
//!   has already moved past is dropped when its turn comes — "dropping is
//!   safe: nothing measured is remembered for a dropped track, so it is
//!   simply measured on a later pass if it comes back into range".
//!
//! Not ported (documented): upstream's bandwidth rule (media-cache/provider
//! byte sourcing, range-refused and not-the-song negative caches) — the
//! port's library is local files, where the bytes are always already there.
//! Upstream's `profilesSettled` ordering against stem separation is also
//! loose here: the two run on independent threads, which can invert the
//! profile-before-stems ordering upstream guarantees.

/// One queued measurement. `key` is the cache key (`audio:{path}:full` or
/// `:head`); `song_key` is the wanted-scope key (the track path string).
pub struct AnalysisJob {
    pub key: String,
    pub song_key: String,
    pub input: folia_core::AudioInput,
    pub head: bool,
}

/// The worker end: blocks on the channel, drops out-of-scope jobs at the
/// front, measures what remains, and fills the shared cache exactly like the
/// old per-pair threads did (negative results cached so a failure is not
/// retried every frame).
pub fn run_worker(
    rx: std::sync::mpsc::Receiver<AnalysisJob>,
    cache: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Option<folia_player::automix::TrackProfile>>>>,
    inflight: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    wanted: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    persist: fn(&std::collections::HashMap<String, Option<folia_player::automix::TrackProfile>>),
) {
    while let Ok(job) = rx.recv() {
        let in_scope = wanted
            .lock()
            .map(|scope| scope.contains(&job.song_key))
            .unwrap_or(true);
        if !in_scope {
            if let Ok(mut set) = inflight.lock() {
                set.remove(&job.key);
            }
            continue;
        }
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let profile = if job.head {
            folia_analysis::track_profile::analyse_head_input(&job.input, cancelled).ok().flatten()
        } else {
            folia_analysis::track_profile::analyse_input(&job.input, cancelled).ok().flatten()
        };
        if let Ok(mut cache) = cache.lock() {
            cache.insert(job.key.clone(), profile);
            persist(&cache);
        }
        if let Ok(mut set) = inflight.lock() {
            set.remove(&job.key);
        }
    }
}
