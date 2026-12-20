//! Port of the pure kernels of upstream `components/app/dialogs/`:
//! the lyric-match dialog kind chain of `buildAppDialogsModel.ts`, the sign-out
//! confirm description of `useProviderSignOut.ts`, and StatusToast's ring path
//! geometry + per-toast clock math. Assembly and store wiring are host integration.

/// The lyric-match dialog's kind selection verbatim: the playing song's kind says how
/// the one window is filled. Inputs are the facts the chain reads, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricMatchKind {
    /// A local song that is still in the library (one missing from it shows no window).
    Local,
    Navidrome,
    /// Any song that is neither local, navidrome nor stage.
    Online,
    /// No window: a stage song, or a local song no longer in the library.
    None,
}

pub fn lyric_match_kind(is_open: bool, has_current_song: bool, is_local: bool, local_in_library: bool, is_navidrome: bool, is_stage: bool) -> LyricMatchKind {
    if !is_open || !has_current_song {
        return LyricMatchKind::None;
    }
    if is_local {
        return if local_in_library { LyricMatchKind::Local } else { LyricMatchKind::None };
    }
    if is_navidrome {
        return LyricMatchKind::Navidrome;
    }
    if !is_stage {
        LyricMatchKind::Online
    } else {
        LyricMatchKind::None
    }
}

/// `askProviderSignOut`'s description assembly: the account's nickname, then the
/// removes-songs line where the player holds songs of this platform — joined with \n,
/// or no description when both are missing.
pub fn sign_out_confirm_description(nickname: Option<&str>, removes_songs: bool, removes_line: &str) -> Option<String> {
    let parts: Vec<&str> = [nickname, removes_songs.then_some(removes_line)].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// `ringPath` verbatim: a rounded square's outline in a `size`-unit box, run clockwise
/// from the top centre. Inputs are integers upstream; formatted as JS prints them.
pub fn ring_path(size: f64, radius: f64, inset: f64) -> String {
    let n = |v: f64| {
        if v == v.trunc() { format!("{}", v as i64) } else { format!("{v}") }
    };
    let r = radius - inset;
    let (a, b, m) = (inset, size - inset, size / 2.0);
    format!(
        "M{} {}H{}A{} {} 0 0 1 {} {}V{}A{} {} 0 0 1 {} {}H{}A{} {} 0 0 1 {} {}V{}A{} {} 0 0 1 {} {}Z",
        n(m), n(a), n(b - r), n(r), n(r), n(b), n(a + r), n(b - r), n(r), n(r), n(b - r), n(b),
        n(a + r), n(r), n(r), n(a), n(b - r), n(a + r), n(r), n(r), n(a + r), n(a),
    )
}

/// StatusToast geometry constants.
pub const TILE_RADIUS: f64 = 11.0;
pub const RING_GAP: f64 = 4.0;
pub const TILE_SIZE: f64 = 40.0;
pub fn ring_box() -> f64 { TILE_SIZE + RING_GAP * 2.0 }
/// `RING_PATH`: the tile's outline grown by the gap, concentric with the tile's corners.
pub fn status_toast_ring_path() -> String {
    ring_path(ring_box(), TILE_RADIUS + RING_GAP, 1.0)
}

/// `useToastTime`'s clock as a pure machine: one toast's display time on its own clock.
/// Resting pauses it and resumes with the time that was left. The host owns the actual
/// timer; this machine says how much is left and whether it is running.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToastClock {
    left_ms: f64,
    started_at: Option<f64>,
}

impl ToastClock {
    /// A clock for a toast with `ms` of display time. Persistent toasts have no clock —
                /// the host simply never starts one.
    pub fn new(ms: f64) -> Self {
        ToastClock { left_ms: ms, started_at: None }
    }

    /// Begin or resume counting; a running clock is not restarted, a spent one stays spent.
    pub fn resume(&mut self, now: f64) {
        if self.started_at.is_some() || self.left_ms <= 0.0 {
            return;
        }
        self.started_at = Some(now);
    }

    /// Pause, banking the elapsed time. Pausing a paused clock does nothing.
    pub fn pause(&mut self, now: f64) {
        if let Some(started) = self.started_at.take() {
            self.left_ms -= now - started;
        }
    }

    pub fn is_running(&self) -> bool { self.started_at.is_some() }

    /// How long the dismiss timer should be set for from `now` — None when the clock
    /// is paused or spent.
    pub fn remaining(&self, now: f64) -> Option<f64> {
        self.started_at.map(|started| (self.left_ms - (now - started)).max(0.0))
    }
}
