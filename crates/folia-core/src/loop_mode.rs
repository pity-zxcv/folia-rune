// Loop-mode display/advance rules shared by playback controls and FM mode.

use crate::Repeat;

/// Upstream `shownLoopMode`: list repeat is shown as off in FM mode; the stored preference itself is unchanged.
pub fn shown_loop_mode(loop_mode: Repeat, is_fm_mode: bool) -> Repeat {
    if is_fm_mode && loop_mode == Repeat::All { Repeat::Off } else { loop_mode }
}

/// Upstream `nextLoopMode`: off → all → one → off, with list repeat skipped in FM mode.
pub fn next_loop_mode(loop_mode: Repeat, is_fm_mode: bool) -> Repeat {
    match shown_loop_mode(loop_mode, is_fm_mode) {
        Repeat::Off => {
            if is_fm_mode {
                Repeat::One
            } else {
                Repeat::All
            }
        }
        Repeat::All => Repeat::One,
        Repeat::One => Repeat::Off,
    }
}
