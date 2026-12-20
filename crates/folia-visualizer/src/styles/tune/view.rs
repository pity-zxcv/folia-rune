// Shader-widget integration and the plain-text fallback for hosts without the GPU pass.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::mouse;
use folia_visualizer_core::core::{Rectangle, Size};

use crate::Scene;

use super::runtime::{Runtime, palette};

pub struct ViewState {
    runtime: RefCell<Option<Runtime>>,
    pub owner: Arc<AtomicBool>,
}

impl Drop for ViewState {
    fn drop(&mut self) {
        super::shown_scene::withdraw(Arc::as_ptr(&self.owner) as usize);
    }
}

impl Default for ViewState {
    fn default() -> Self {
        Self { runtime: RefCell::new(None), owner: Arc::new(AtomicBool::new(true)) }
    }
}

pub struct View<'a, Message> {
    scene: Scene<'a>,
    _message: std::marker::PhantomData<Message>,
}

pub fn view<'a, Message>(scene: Scene<'a>) -> View<'a, Message> {
    View { scene, _message: std::marker::PhantomData }
}

impl<Message> vcore::primitive::Program<Message> for View<'_, Message> {
    type State = ViewState;
    type Primitive = super::gpu::LivePass;

    fn update(
        &self,
        _state: &mut Self::State,
        _event: &vcore::canvas::Event,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<vcore::Action<Message>> {
        Some(vcore::Action::request_redraw_at(std::time::Instant::now() + std::time::Duration::from_millis(16)))
    }

    fn draw(&self, state: &Self::State, _cursor: mouse::Cursor, bounds: Rectangle) -> Self::Primitive {
        let frame = {
            let mut runtime = state.runtime.borrow_mut();
            let runtime = runtime.get_or_insert_with(|| Runtime::new(&self.scene, bounds.size()));
            runtime.frame(&self.scene, bounds.size())
        };
        if let Some(runtime) = state.runtime.borrow().as_ref() {
            super::shown_scene::report(Arc::as_ptr(&state.owner) as usize, runtime.shown_scene(), self.scene.preview);
        }
        super::gpu::LivePass { frame, owner: Arc::downgrade(&state.owner) }
    }
}

/** The upstream no-WebGL fallback: paper, ink, and the active line as plain text. */
pub fn draw_fallback(scene: &Scene<'_>, frame: &mut vcore::canvas::Frame, size: Size) {
    use vcore::canvas::Text;
    use vcore::core::text::Alignment;
    use vcore::core::{Color, Point};

    if !scene.backdrop {
        return;
    }
    let colors = palette(scene.theme);
    let color = |rgb: [f64; 3]| Color::from_rgb(rgb[0] as f32, rgb[1] as f32, rgb[2] as f32);
    frame.fill_rectangle(Point::ORIGIN, size, color(colors.paper));
    let Some(line) = folia_lyrics::active_line(&scene.lyrics.lines, scene.time)
        .and_then(|index| scene.lyrics.lines.get(index))
        .or_else(|| scene.lyrics.lines.first())
    else {
        return;
    };
    frame.fill_text(Text {
        content: line.text.clone(),
        position: Point::new(size.width / 2.0, size.height / 2.0),
        color: color(colors.ink),
        size: (size.width.min(size.height) * 0.09 * scene.font_scale).clamp(16.0, 72.0).into(),
        font: crate::BOLD,
        align_x: Alignment::Center,
        align_y: vcore::core::alignment::Vertical::Center,
        shaping: vcore::core::text::Shaping::Advanced,
        ..Text::default()
    });
}
