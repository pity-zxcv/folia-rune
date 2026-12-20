// Windows display keep-awake state while playback is active. Upstream uses
// powerSaveBlocker's 'prevent-display-sleep' mode exactly — the display stays
// awake, the system itself may still sleep (electron/displaySleepBlocker.cjs),
// so ES_SYSTEM_REQUIRED deliberately does not appear here.

#[cfg(windows)]
#[allow(unsafe_code)]
pub mod imp {
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows::Win32::System::Power::{
        ES_CONTINUOUS, ES_DISPLAY_REQUIRED, SetThreadExecutionState,
    };

    static AWAKE: AtomicBool = AtomicBool::new(false);

    /// Ask Windows to keep the display awake. Calls are cheap, but the
    /// flag avoids touching kernel state on every UI message.
    pub fn set_display_awake(enabled: bool) {
        if AWAKE.swap(enabled, Ordering::Relaxed) == enabled {
            return;
        }
        unsafe {
            let flags = if enabled { ES_CONTINUOUS | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS };
            let _ = SetThreadExecutionState(flags);
        }
    }
}

#[cfg(not(windows))]
pub mod imp {
    pub fn set_display_awake(_enabled: bool) {}
}

pub use imp::*;
