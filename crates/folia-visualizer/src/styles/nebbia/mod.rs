// Nebbia (雾笺): a rainy night street behind glass, lyrics wiped into the fog.
// Small rain follows the vocal band. Drum hits are not analysed, so the bus keeps its idle sway.

mod aquarium;
mod beats;
mod cache;
mod condensation;
mod drops;
mod gpu;
mod ink;
mod layout;
mod palette;
mod particles;
mod place;
mod scene;
mod snow;
mod strokes;
mod tuning;

#[cfg(feature = "dev")]
pub use gpu::live_slots;
pub use gpu::{Pass, Renderer, frame};

/// One step of `VocalEnergy`: peak jumps to the raw byte, floor creeps, the span is at least 8.
pub fn vocal_energy(floor: f32, peak: f32, raw: f32, dt: f32) -> (f32, f32, f32) {
    let k = 1.0 - (-dt / 3.0).exp();
    let peak = raw.max(peak + (raw - peak) * k * 0.5);
    let floor = raw.min(floor + (raw - floor) * k * 0.3);
    let span = (peak - floor).max(8.0);
    let value = ((raw - floor) / span).clamp(0.0, 1.0).powf(1.2);
    (value, floor, peak)
}

/// Vocal-band follower kept by the street shader. Starts at floor 0, peak 1, like `VocalEnergy`.
#[derive(Clone)]
pub struct RainEnergy {
    floor: Cell<f32>,
    peak: Cell<f32>,
    last_ms: Cell<f64>,
}

impl Default for RainEnergy {
    fn default() -> Self {
        Self { floor: Cell::new(0.0), peak: Cell::new(1.0), last_ms: Cell::new(0.0) }
    }
}

impl RainEnergy {
    fn step(&self, raw: f32) -> f32 {
        let now = wall_ms();
        let previous = self.last_ms.get();
        let dt = if previous > 0.0 { ((now - previous) / 1000.0).clamp(0.0, 0.1) as f32 } else { 1.0 / 60.0 };
        self.last_ms.set(now);
        let (value, floor, peak) = vocal_energy(self.floor.get(), self.peak.get(), raw, dt);
        self.floor.set(floor);
        self.peak.set(peak);
        value
    }
}

fn wall_ms() -> f64 {
    crate::clock::wall_ms()
}
pub use ink::{glyphs_settled, warm};
pub use strokes::{StrokesError, load_file};
pub use tuning::manifest;

use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

use folia_visualizer_core as vcore;
use folia_visualizer_core::canvas::{Frame, Text};
use folia_visualizer_core::core::{Point, Rectangle, Size, Vector, mouse};

use crate::tuning::Values;
use crate::{Scene, color};

/// The street and fog for one frame. The writing is the wiped mask, not a second copy of the letters.
pub struct View<'a, Message> {
    scene: Scene<'a>,
    capture: bool,
    _message: PhantomData<Message>,
}

pub fn view<'a, Message>(scene: Scene<'a>) -> View<'a, Message> {
    let capture = scene.publishes_blur();
    View { scene, capture, _message: PhantomData }
}

impl<Message> View<'_, Message> {
    pub fn capture_blur(mut self, capture: bool) -> Self {
        self.capture = capture;
        self
    }
}

impl<Message> vcore::primitive::Program<Message> for View<'_, Message> {
    type State = ViewState;
    type Primitive = gpu::LivePass;

    fn update(
        &self,
        state: &mut Self::State,
        _event: &folia_visualizer_core::canvas::Event,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<vcore::Action<Message>> {
        (!state.owner.load(std::sync::atomic::Ordering::Acquire)).then(|| {
            vcore::Action::request_redraw_at(std::time::Instant::now() + std::time::Duration::from_millis(16))
        })
    }

    fn draw(&self, state: &Self::State, _cursor: mouse::Cursor, bounds: Rectangle) -> Self::Primitive {
        let energy = state.energy.step(self.scene.audio.vocal);
        let frame = {
            let mut voice = state.voice.borrow_mut();
            let mut motion = state.motion.borrow_mut();
            let mut paint = state.pool.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            gpu::frame_in(
                gpu::FrameIn {
                    render_scale: self.scene.render_quality.normalized().scale,
                    static_mode: self.scene.static_mode,
                    lyrics: self.scene.lyrics,
                    time: self.scene.time,
                    size: bounds.size(),
                    theme: self.scene.theme,
                    font_scale: self.scene.font_scale,
                    tuning: &self.scene.tuning,
                    energy,
                    elapsed: state.elapsed(self.scene.paused || self.scene.static_mode),
                    publish_blur: self.capture,
                    see_through: !self.scene.backdrop && !self.scene.preview,
                    daylight: self.scene.daylight,
                    smart: self.scene.smart_beat,
                    seed: self.scene.seed,
                    voice: &mut voice,
                    motion: &mut motion,
                },
                &mut paint,
            )
        };
        gpu::LivePass { frame, owner: Arc::downgrade(&state.owner), pool: Arc::clone(&state.pool) }
    }
}

/// The live widget owns the GPU resources' lifetime, independently of other windows' redraws.
#[derive(Default)]
pub struct ViewState {
    energy: RainEnergy,
    voice: RefCell<beats::VocalRain>,
    motion: RefCell<beats::Motion>,
    owner: Arc<std::sync::atomic::AtomicBool>,
    pool: Arc<Mutex<place::Paint>>,
    last_environment_wall: Cell<Option<std::time::Instant>>,
}

impl ViewState {
    fn elapsed(&self, paused: bool) -> f32 {
        let now = crate::clock::now();
        let previous = self.last_environment_wall.replace(Some(now));
        if paused {
            0.0
        } else {
            previous.map_or(0.1, |last| now.saturating_duration_since(last).as_secs_f32().min(0.1))
        }
    }
}

/// Shelf thumbnails have no street shader, so they draw the letters. The playing view leaves this clear.
pub fn draw(scene: &Scene<'_>, frame: &mut Frame, size: Size) {
    if !scene.backdrop {
        return;
    }
    let laid = scene::scene(scene.lyrics, size.width, size.height, scene.font_scale, &scene.tuning, scene.seed);
    let refog = f64::from(scene.tuning.number(manifest(), "refog")).max(0.5);
    let glyphs = place::glyphs(&laid, scene.time, size.width, size.height, refog);
    let origin = Point::new(size.width / 2.0, size.height / 2.0);
    for glyph in glyphs {
        frame.with_save(|frame| {
            frame.translate(Vector::new(origin.x + glyph.x, origin.y + glyph.y));
            frame.rotate(glyph.rotation);
            frame.fill_text(Text {
                content: glyph.text,
                position: Point::ORIGIN,
                color: color(scene.theme.primary, glyph.alpha),
                size: glyph.size.into(),
                font: crate::BOLD,
                align_x: folia_visualizer_core::core::text::Alignment::Center,
                align_y: folia_visualizer_core::core::alignment::Vertical::Center,
                shaping: folia_visualizer_core::core::text::Shaping::Advanced,
                ..Text::default()
            });
        });
    }
}

pub fn normalize(table: Option<&toml::map::Map<String, toml::Value>>, values: &mut Values) {
    tuning::normalize(table, values);
}

pub fn analysis_sources(values: &Values) -> folia_core::AnalysisSources {
    let aquarium = values.choice(manifest(), "behind") == "aquarium";
    let glass = values.choice(manifest(), "glass");
    folia_core::AnalysisSources { beats: aquarium, stems: !aquarium || glass.is_empty() || glass == "rain" }
}

/// mulberry32, the original `createVisualizerRng`.
#[derive(Clone, Copy)]
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let state = self.0 as i32;
        let mixed = ((state as u32) ^ ((state as u32) >> 15)) as i32;
        let mut t = mixed.wrapping_mul(1 | state);
        let bits = t as u32;
        t = t.wrapping_add(((bits ^ (bits >> 7)) as i32).wrapping_mul(61 | t)) ^ t;
        f64::from((t as u32) ^ ((t as u32) >> 14)) / 4_294_967_296.0
    }

    fn unit(&mut self) -> f32 {
        self.next() as f32
    }
}

/// Smoothstep of `t` clamped to 0..1.
fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
