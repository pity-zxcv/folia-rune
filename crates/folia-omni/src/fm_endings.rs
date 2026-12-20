//! Personal FM external-ending counter (`components/app/playback/personalFmEndings.ts`).

use std::sync::atomic::{AtomicU64, Ordering};

static ENDINGS: AtomicU64 = AtomicU64::new(0);

/// Count one ending and invoke the host's station-selection reset in the same ordering as upstream.
pub fn note_personal_fm_ended_with(reset_station_selections: impl FnOnce()) {
    ENDINGS.fetch_add(1, Ordering::SeqCst);
    reset_station_selections();
}

pub fn personal_fm_endings_so_far() -> u64 {
    ENDINGS.load(Ordering::SeqCst)
}
