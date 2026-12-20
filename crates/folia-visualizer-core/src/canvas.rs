//! The canvas recording surface — vendored `iced_widget::canvas` minus the
//! `Canvas` widget (host adapters provide widget plumbing).
//!
//! `Program` is the trait styles implement; it produces `Geometry` per frame
//! via [`Frame`] and receives core [`Event`]s — the same shape as iced's
//! `canvas::Program` without the `Renderer`/`Theme` plumbing.

pub use crate::action::Action;
pub use crate::cache::Group;
pub use crate::core::Image;
pub use crate::core::image;
pub use crate::core::event::{Event, Status};
pub use crate::core::mouse;
pub use crate::geometry::{
    self, Arc, Builder, Cache, Fill, Frame, Geometry, LineCap, LineDash, LineJoin, Path, Stroke,
    Style, Text, fill, gradient, path, stroke,
};

use crate::core::Rectangle;
use crate::core::mouse::Cursor;

/// The state and logic of a canvas — equivalent to `iced::widget::canvas::Program`
/// with the `Renderer` generic fixed to the core's own tessellating [`Frame`].
pub trait Program<Message, Theme = ()> {
    /// The internal state mutated by the [`Program`].
    type State: Default + 'static;

    /// Updates the [`State`](Self::State) of the [`Program`].
    ///
    /// Can optionally return an [`Action`] to notify the application of
    /// meaningful interactions, capture the event, or request a redraw.
    fn update(
        &self,
        _state: &mut Self::State,
        _event: &Event,
        _bounds: Rectangle,
        _cursor: Cursor,
    ) -> Option<Action<Message>> {
        None
    }

    /// Draws the state of the [`Program`], producing a bunch of [`Geometry`].
    ///
    /// [`Geometry`] can be easily generated with a [`Frame`] or stored in a
    /// [`Cache`].
    fn draw(
        &self,
        state: &Self::State,
        theme: &Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry>;

    /// Returns the current mouse interaction of the [`Program`].
    ///
    /// The interaction returned will be in effect even if the cursor position
    /// is out of bounds of the program's canvas.
    fn mouse_interaction(
        &self,
        _state: &Self::State,
        _bounds: Rectangle,
        _cursor: Cursor,
    ) -> mouse::Interaction {
        mouse::Interaction::default()
    }
}

impl<Message, Theme, T> Program<Message, Theme> for &T
where
    T: Program<Message, Theme>,
{
    type State = T::State;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        T::update(self, state, event, bounds, cursor)
    }

    fn draw(
        &self,
        state: &Self::State,
        theme: &Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry> {
        T::draw(self, state, theme, bounds, cursor)
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> mouse::Interaction {
        T::mouse_interaction(self, state, bounds, cursor)
    }
}
