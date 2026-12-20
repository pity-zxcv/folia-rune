//! Vendored `iced_core::window` — the event variants canvas styles observe.

use crate::core::{Size, time::Instant};

/// A window-related event.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A window was moved.
    Moved {
        /// The new logical x location of the window.
        x: i32,
        /// The new logical y location of the window.
        y: i32,
    },

    /// A window was resized.
    Resized(Size),

    /// A redraw was requested.
    RedrawRequested(Instant),

    /// The window was requested to close.
    CloseRequested,

    /// The window was focused.
    Focused,

    /// The window was unfocused.
    Unfocused,

    /// The window was minimized or maximized.
    Minimized(bool),
}

/// A window's redraw request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedrawRequest {
    /// Redraw the window at the next frame.
    NextFrame,

    /// Redraw the window at the given time.
    At(Instant),

    /// Wait for user or system action.
    Wait,
}
