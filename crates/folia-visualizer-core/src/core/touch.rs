//! Vendored `iced_core::touch`.

use crate::core::Point;

/// A touch event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// A finger was pressed.
    FingerPressed {
        /// The finger of the event.
        id: Finger,
        /// The position of the finger.
        position: Point,
    },

    /// A finger moved.
    FingerMoved {
        /// The finger of the event.
        id: Finger,
        /// The position of the finger.
        position: Point,
    },

    /// A finger was lifted.
    FingerLifted {
        /// The finger of the event.
        id: Finger,
        /// The position of the finger.
        position: Point,
    },

    /// A finger was lost.
    FingerLost {
        /// The finger of the event.
        id: Finger,
        /// The position of the finger.
        position: Point,
    },
}

/// A finger on a touch screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Finger(pub u64);
