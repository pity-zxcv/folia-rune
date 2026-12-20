// Lumiere (绘光): a dark stage, volumetric shafts and a small window of lyrics lit by those shafts.

pub mod art;
mod audio;
mod beams;
pub mod bloom;
pub mod catalog;
mod composite;
mod credits;
mod decor;
mod field;
mod gpu;
mod more;
mod palette;
pub mod profiles;
mod program;
mod text;
mod transitions;
mod tuning;

use std::cell::RefCell;
use std::marker::PhantomData;
use std::sync::Arc;

use folia_lyrics::active_line;
use folia_render::glyphs::Batch;
use folia_visualizer_core as vcore;
use folia_visualizer_core::canvas::{self, Frame, Geometry, Path, Stroke, Text};
use folia_visualizer_core::core::{Color, Point, Radians, Rectangle, Size, Vector, mouse};

use crate::Scene;

#[cfg(feature = "dev")]
pub use gpu::{front_slots, stage_slots, stage_textures};
pub use program::{Program, Shot, Span};
pub use tuning::{Quality, Tuning, manifest};

use field::View;

/// Shader-widget state. The owner keeps this scene's GPU slot alive across other windows' presents.
#[derive(Default)]
pub struct LiveState {
    pub cache: RefCell<Cache>,
    owner: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Default)]
pub struct Cache {
    seed: u32,
    program: program::Program,
    frame: FrameCache,
    units: [UnitCache; 2],
    transitions: Vec<transitions::Transition>,
    audio: audio::Sampler,
    duration: Option<f64>,
    credits: credits::Poster,
}

#[derive(Default)]
struct FrameCache {
    decor: decor::Store,
    text: text::Text,
    glyphs: Batch,
}

#[derive(Default)]
struct UnitCache {
    index: Option<usize>,
    program: program::Program,
    frame: FrameCache,
}

/// The graphics and text groups for one frame. Only the foreground bokeh and the frame are drawn above it.
pub struct Field<'a, Message> {
    scene: Scene<'a>,
    capture: bool,
    _message: PhantomData<Message>,
}

pub fn field_view<'a, Message>(scene: Scene<'a>) -> Field<'a, Message> {
    let capture = scene.publishes_blur();
    Field { scene, capture, _message: PhantomData }
}

impl<Message> Field<'_, Message> {
    pub fn capture_blur(mut self, capture: bool) -> Self {
        self.capture = capture;
        self
    }
}

/// The dark-field sprite under the lights: theme background × 0.06 at the resolved alpha.
pub struct Veil {
    pub color: Color,
}

impl<Message> canvas::Program<Message> for Veil {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        _theme: &(),
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new( bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), self.color);
        vec![frame.into_geometry()]
    }
}

pub fn veil_color(theme: &folia_core::Theme, amount: f32) -> Color {
    let field = palette::dark_field(theme, amount);
    Color::from_rgba(field.rgb[0], field.rgb[1], field.rgb[2], field.alpha)
}

impl<Message> vcore::primitive::Program<Message> for Field<'_, Message> {
    type State = LiveState;
    type Primitive = gpu::ScenePass;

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
        let mut cache = state.cache.borrow_mut();
        if !state.owner.load(std::sync::atomic::Ordering::Acquire) {
            cache.frame.decor.invalidate();
            for unit in &mut cache.units {
                unit.frame.decor.invalidate();
            }
        }
        let size = bounds.size();
        let tuning = Tuning::read(&self.scene.tuning);
        cache.sync(self.scene.lyrics, self.scene.seed, tuning.seamless, self.scene.duration);
        let heard = cache.audio.sample(audio::wall_ms(), self.scene.audio);
        let frames = transitions::frames(&cache.program, &cache.transitions, self.scene.time, !self.scene.static_mode);
        let slot = Arc::as_ptr(&state.owner) as u64;
        let owner = Arc::downgrade(&state.owner);
        let Cache { seed, program, frame, units, credits, .. } = &mut *cache;
        let layers = frames.map(|layer| {
            layer.map(|layer| {
                let (unit_program, frame) = if program.seamless {
                    (&*program, &mut *frame)
                } else {
                    let unit = &mut units[layer.index % 2];
                    if unit.index != Some(layer.index) {
                        *unit = UnitCache {
                            index: Some(layer.index),
                            program: program.unit(layer.index),
                            ..UnitCache::default()
                        };
                    }
                    (&unit.program, &mut unit.frame)
                };
                let mut view = field::prepare(unit_program, self.scene.time, size, self.scene.theme, tuning, heard);
                for beam in &mut view.beams {
                    beam.intensity *= layer.light;
                }
                view.glare[3] *= layer.light;
                view.enter *= layer.light;
                view.exit = layer.light;
                let mut pass = stage_pass(frame, unit_program, *seed, &self.scene, &mut view, tuning, heard);
                pass.slot = slot | (layer.index % 2) as u64;
                pass.owner = owner.clone();
                let front = gpu::FrontPass {
                    bytes: pass.bytes,
                    decor: pass.decor,
                    particles: frame.decor.front(unit_program, &view, self.scene.time, tuning),
                    slot: pass.slot,
                    owner: owner.clone(),
                };
                let mut frame = layer;
                if let Some(end) = program.lyric_end_time {
                    let credits_frame = credits::frame(self.scene.time, end);
                    if credits_frame.active && credits::has_metadata(&self.scene) {
                        frame.alpha *= credits_frame.lyric_alpha;
                        frame.blur = frame.blur.max(credits_frame.lyric_blur);
                    }
                }
                gpu::Layer { pass, front, frame }
            })
        });
        let credits_pass =
            credits::stage(credits, &self.scene, size, tuning, program.lyric_end_time).map(|mut pass| {
                pass.slot = slot | 4;
                pass.owner = owner.clone();
                pass
            });
        let color = veil_color(self.scene.theme, tuning.dark_field);
        gpu::ScenePass {
            layers,
            credits: credits_pass,
            slot,
            owner,
            publish_blur: self.capture,
            veil: [color.r, color.g, color.b, color.a],
            seamless: program.seamless,
        }
    }
}

/// Foreground bokeh, drawn above the lyrics.
pub struct Front<'a, Message> {
    scene: Scene<'a>,
    _message: PhantomData<Message>,
}

pub fn front_view<'a, Message>(scene: Scene<'a>) -> Front<'a, Message> {
    Front { scene, _message: PhantomData }
}

impl<Message> vcore::primitive::Program<Message> for Front<'_, Message> {
    type State = LiveState;
    type Primitive = gpu::FrontPass;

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
        let mut cache = state.cache.borrow_mut();
        if !state.owner.load(std::sync::atomic::Ordering::Acquire) {
            cache.frame.decor.invalidate();
        }
        let size = bounds.size();
        let tuning = Tuning::read(&self.scene.tuning);
        cache.sync(self.scene.lyrics, self.scene.seed, tuning.seamless, self.scene.duration);
        let heard = cache.audio.sample(audio::wall_ms(), self.scene.audio);
        let view = field::prepare(&cache.program, self.scene.time, size, self.scene.theme, tuning, heard);
        let particles = {
            let Cache { frame, program, .. } = &mut *cache;
            frame.decor.front(program, &view, self.scene.time, tuning)
        };
        gpu::FrontPass {
            bytes: field::pack(&view),
            decor: decor::uniform(&cache.program, self.scene.time, tuning, mote_lift(heard, tuning), 1.0),
            particles,
            slot: Arc::as_ptr(&state.owner) as u64,
            owner: Arc::downgrade(&state.owner),
        }
    }
}

/// The coverage images the sprite pipeline is built with (light marks of the lyric window).
pub fn sprite_images() -> Vec<folia_render::glyphs::Image> {
    text::images()
}

fn mote_lift(heard: audio::Heard, tuning: Tuning) -> f32 {
    1.0 + 0.5 * heard.treble.min(1.0) * tuning.audio_response
}

fn light<'a>(view: &'a View, tuning: Tuning, intensity: f32) -> text::Light<'a> {
    text::Light {
        beams: &view.beams[..view.count as usize],
        light: view.palette.light,
        lit: view.palette.lit,
        unlit: view.palette.unlit,
        unlit_alpha: tuning.unlit_opacity,
        intensity: intensity * view.exit,
        exit: view.exit,
        hide_trails: tuning.hide_trails,
        camera: &view.camera,
        height: view.height,
    }
}

fn stage_pass(
    cache: &mut FrameCache,
    program: &Program,
    seed: u32,
    scene: &Scene<'_>,
    view: &mut View,
    tuning: Tuning,
    heard: audio::Heard,
) -> gpu::Pass {
    let FrameCache { decor, text, glyphs } = cache;
    decor.ensure(seed, scene.lyrics, program);
    // Cross bursts do not only draw the small crosses: the original also rings the whole light field.
    // Apply that lift before text sync so beam illumination, fog and glare all read the boosted field.
    let boost = decor.light_boost(scene.time);
    if boost > 0.0 {
        for beam in &mut view.beams {
            beam.intensity *= 1.0 + boost;
        }
        view.fog_scale *= 1.0 + boost * 0.5;
    }
    // The original's glare scale is intensity * lightIntensity * (1 + boost * 1.5 + ignite) —
    // the burst boost and the opening ignition flash share one additive lift.
    let glare_lift = boost * 1.5 + view.ignite;
    if glare_lift > 0.0 {
        view.glare[3] *= 1.0 + glare_lift;
    }
    text.sync(program, scene, seed, view, tuning);
    let light = light(view, tuning, text.window_intensity(scene.time));
    let echo = {
        let mut sprites = glyphs.lock();
        sprites.clear();
        text.paint_echo(scene.lyrics, scene.time, &light, &mut sprites);
        let echo = sprites.len() as u32;
        text.paint_window(scene.lyrics, scene.time, &light, &mut sprites);
        echo
    };
    let bursts = decor.active(scene.time);
    let (lines, particles) = decor.rebuild(program, view, scene.time, tuning, &scene.theme.lyrics_icons);
    let mut decor_bytes = decor::uniform(program, scene.time, tuning, mote_lift(heard, tuning), view.exit);
    for (slot, burst) in bursts.iter().enumerate() {
        let Some(burst) = burst else { continue };
        let Some([x, y, font_px]) = text.glyph_anchor(scene.lyrics, burst.line, burst.grapheme, scene.time) else {
            continue;
        };
        let age = scene.time as f32 - burst.time;
        let at = [x, y + font_px * burst.dy, font_px * burst.size];
        let tint = text.keyword(burst.line, burst.grapheme).map_or(burst.tint, |keyword| {
            let light = self::text::keyword_light(view.palette.light, keyword, 0.7);
            std::array::from_fn(|i| burst.tint[i] + (light[i] - burst.tint[i]) * 0.8)
        });
        decor::stamp(&mut decor_bytes, slot, at, age, tint, view.palette.light);
    }
    gpu::Pass {
        bytes: field::pack(view),
        decor: decor_bytes,
        lines,
        particles,
        split: decor.split(),
        kind: profiles::PROFILES[view.profile].kind,
        bloom: tuning.bloom,
        text_bloom: tuning.text_bloom,
        glyphs: glyphs.clone(),
        echo,
        text_only: tuning.text_only,
        base: view.base,
        veil: {
            let color = veil_color(scene.theme, tuning.dark_field);
            [color.r, color.g, color.b, color.a]
        },
        graphics_scale: tuning.graphics_scale(),
        slot: 0,
        owner: std::sync::Weak::new(),
        publish_blur: false,
    }
}

/// Draws the corner frame, the top layer (the original `overlayLayer` sits above the scenes and front bokeh).
/// A canvas with its own backdrop is a style picture with no shader under it, so it also sets the window in canvas text.
pub fn draw(scene: &Scene<'_>, cache: &mut Cache, frame: &mut Frame, size: Size) {
    let tuning = Tuning::read(&scene.tuning);
    let framed = tuning.overlay_frame && !tuning.text_only;
    if !framed && !scene.backdrop {
        return;
    }
    cache.sync(scene.lyrics, scene.seed, tuning.seamless, scene.duration);
    let heard = cache.audio.sample(audio::wall_ms(), scene.audio);
    let view = field::prepare(&cache.program, scene.time, size, scene.theme, tuning, heard);
    if scene.backdrop && active_line(&scene.lyrics.lines, scene.time).is_some() {
        let Cache { program, seed, frame: cached_frame, .. } = cache;
        let text = &mut cached_frame.text;
        text.sync(program, scene, *seed, &view, tuning);
        let light = light(&view, tuning, text.window_intensity(scene.time));
        frame.with_save(|frame| {
            apply_camera(frame, &view.camera);
            text.each_glyph(scene.lyrics, scene.time, &light, |grapheme, at, rotation, font_px, color| {
                frame.with_save(|frame| {
                    frame.translate(Vector::new(at[0], at[1]));
                    frame.rotate(Radians(rotation));
                    frame.fill_text(Text {
                        content: grapheme.to_owned(),
                        position: Point::ORIGIN,
                        color: Color::from_rgba(color[0], color[1], color[2], color[3]),
                        size: font_px.into(),
                        font: scene.typography.font(text::LYRIC_FONT),
                        align_x: folia_visualizer_core::core::text::Alignment::Center,
                        align_y: folia_visualizer_core::core::alignment::Vertical::Center,
                        ..Text::default()
                    });
                });
            });
        });
    }
    if framed {
        paint_overlay(frame, size, view.palette.light);
    }
}

impl Cache {
    fn sync(&mut self, lyrics: &folia_core::Lyrics, seed: &str, seamless: bool, duration: Option<f64>) {
        let lyric = program::song_seed(lyrics);
        let lyric_changed = self.seed != lyric;
        self.seed = lyric;
        let seamless_changed = self.program.seamless != (seamless && self.program.spans.len() >= 2);
        if lyric_changed
            || seamless_changed
            || self.duration != duration
            || self.program.shots.is_empty()
            || self.program.seed != seed
        {
            self.program = program::Program::compile(lyrics, seed, seamless, duration);
            self.duration = duration;
            self.frame.decor.invalidate();
            self.transitions = transitions::compile(&self.program);
            self.units = std::array::from_fn(|_| UnitCache::default());
        }
    }
}

fn paint_overlay(frame: &mut Frame, size: Size, light: [f32; 3]) {
    let color = Color::from_rgba(light[0], light[1], light[2], 0.5);
    let unit = size.width.min(size.height);
    let (pad_x, pad_y) = text::frame_insets(size.width, size.height);
    let arm = unit * 0.045;
    let stroke = Stroke::default().with_width((unit / 600.0).max(1.2)).with_color(color);
    let corners = [
        (pad_x, pad_y, 1.0, 1.0),
        (size.width - pad_x, pad_y, -1.0, 1.0),
        (size.width - pad_x, size.height - pad_y, -1.0, -1.0),
        (pad_x, size.height - pad_y, 1.0, -1.0),
    ];
    for (x, y, sx, sy) in corners {
        let path = Path::new(|builder| {
            builder.move_to(Point::new(x, y + sy * arm));
            builder.line_to(Point::new(x, y));
            builder.line_to(Point::new(x + sx * arm, y));
        });
        frame.stroke(&path, stroke);
    }

    // Registration crosses at the side midpoints and the two dashed focus runs along the top edge.
    let mark = unit * 0.012;
    let mark_stroke = Stroke::default().with_width((unit / 600.0).max(1.2)).with_color(Color { a: 0.4, ..color });
    for x in [pad_x, size.width - pad_x] {
        let y = size.height / 2.0;
        frame.stroke(&Path::circle(Point::new(x, y), mark * 0.6), mark_stroke);
        for (from, to) in
            [(Point::new(x - mark, y), Point::new(x + mark, y)), (Point::new(x, y - mark), Point::new(x, y + mark))]
        {
            frame.stroke(&Path::line(from, to), mark_stroke);
        }
    }
    let dash_stroke = Stroke::default().with_width((unit / 600.0).max(1.2)).with_color(Color { a: 0.275, ..color });
    for side in [-1.0_f32, 1.0] {
        for k in 0..4 {
            let x = size.width / 2.0 + side * (unit * 0.1 + k as f32 * unit * 0.018);
            frame.stroke(&Path::line(Point::new(x, pad_y), Point::new(x + side * unit * 0.009, pad_y)), dash_stroke);
        }
    }
}

fn apply_camera(frame: &mut Frame, camera: &field::Camera) {
    frame.translate(Vector::new(camera.x, camera.y));
    frame.rotate(Radians(camera.rotation));
    frame.scale(camera.scale);
    frame.translate(Vector::new(-camera.pivot_x, -camera.pivot_y));
}
