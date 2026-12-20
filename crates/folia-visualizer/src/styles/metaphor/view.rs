//! The iced shader widget integration: per-frame composition mirroring the original runtime's
//! `render()` (minus the GL calls), the view state holding the compiled program and cue sets,
//! and the canvas fallback for shelf thumbnails.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::mouse;
use folia_visualizer_core::core::{Rectangle, Size};

use crate::Scene;

use super::{beats, camera, gpu, palette, program, runtime, shapes, tuning};

/// The original's WOBBLE: the displacement field's base amplitude, scaled by the flow tuning.
const WOBBLE: f32 = 0.05;
/// Halftone dot pitch in CSS pixels at tuning 1.
const DOT_SIZE: f32 = 7.0;

/// Everything the shader widget needs that outlives one frame: the compiled program and the
/// cue sets, keyed so any input change rebuilds them.
pub struct ViewState {
    runtime: RefCell<Option<(u64, runtime::Runtime)>>,
    audio: Cell<f32>,
    audio_at: Cell<Option<std::time::Instant>>,
    pub owner: Arc<AtomicBool>,
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            runtime: RefCell::new(None),
            audio: Cell::new(0.0),
            audio_at: Cell::new(None),
            owner: Arc::new(AtomicBool::new(true)),
        }
    }
}

/// Inputs that rebuild the program or the cue sets when they change. Coarse on purpose:
/// rebuilding is cheap next to a user changing a setting, and correctness beats granularity here.
fn runtime_key(scene: &Scene, aspect: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::hash::DefaultHasher::new();
    let manifest = tuning::manifest();
    scene.seed.hash(&mut hash);
    scene.lyrics.lines.len().hash(&mut hash);
    for line in scene.lyrics.lines.iter().take(2) {
        line.text.hash(&mut hash);
    }
    for key in ["cutPace", "negative", "transitions", "blobs", "keywordColors", "flip"] {
        scene.tuning.number(manifest, key).to_bits().hash(&mut hash);
        scene.tuning.flag(manifest, key).hash(&mut hash);
    }
    scene.theme.hash(&mut hash);
    ((aspect * 4.0).round() as u32).hash(&mut hash);
    hash.finish()
}

fn intensity(theme: &folia_core::Theme) -> u8 {
    match theme.intensity {
        folia_core::AnimationIntensity::Calm => 0,
        folia_core::AnimationIntensity::Chaotic => 2,
        _ => 1,
    }
}

/// Compose one frame: the mirror of the original runtime's `render()` minus the GL calls.
/// Public for the offscreen GPU harness.
pub fn compose(scene: &Scene, state: &ViewState, size: Size) -> gpu::Pass {
    let manifest = tuning::manifest();
    let width = size.width.max(1.0);
    let height = size.height.max(1.0);
    let aspect = width / height;
    let key = runtime_key(scene, aspect);
    let mut borrowed = state.runtime.borrow_mut();
    let rebuild = match borrowed.as_ref() {
        Some((held, _)) => *held != key,
        None => true,
    };
    if rebuild {
        let runtime = runtime::Runtime::new(
            &scene.lyrics.lines,
            scene.seed,
            &scene.title,
            scene.theme,
            &scene.tuning,
            intensity(scene.theme),
        );
        *borrowed = Some((key, runtime));
    }
    let (_, runtime) = borrowed.as_mut().expect("runtime just built");

    let still = scene.static_mode;
    let time = if scene.time.is_finite() { scene.time.max(0.0) } else { 0.0 };
    let cue_index = program::find_cue(&runtime.program, time);
    let cue = runtime.program.cues[cue_index].clone();
    let set = runtime.ensure_set(cue_index, &scene.lyrics.lines, scene.theme, &scene.tuning, aspect as f64);

    let cue_time = program::cue_time(&cue, time);
    let shot = program::find_shot(&cue, cue_time);
    let flood = if still { 0.0 } else { camera::transition_flood(&runtime.program, cue_index, time) };
    let motion = scene.tuning.number(manifest, "cameraMotion") as f64;
    let pose = if still {
        camera::resolve_still_pose(&set.layout, aspect as f64)
    } else {
        camera::resolve_pose(&camera::PoseInput {
            shot,
            layout: &set.layout,
            time: cue_time,
            aspect: aspect as f64,
            motion,
        })
    };
    let view_proj = runtime::view_proj(&pose, aspect);

    // Audio: attack fast, release slow, paused means silence — the original's smoothing.
    let level = if scene.paused { 0.0 } else { scene.audio.power.clamp(0.0, 1.0) };
    let now = std::time::Instant::now();
    let dt = state
        .audio_at
        .replace(Some(now))
        .map_or(0.016, |last| now.saturating_duration_since(last).as_secs_f32().min(0.1));
    let audio = {
        let current = state.audio.get();
        let tau = if level > current { 0.3 } else { 0.9 };
        let next = current + (level - current) * (1.0 - (-dt / tau).exp());
        state.audio.set(next);
        if still { 0.0 } else { next }
    };

    let fluid_time = if still { cue.start } else { time };
    let quantized = (fluid_time * 8.0).floor() / 8.0;
    let flow = scene.tuning.number(manifest, "flow");
    let wobble = WOBBLE * flow;
    let since = if still { f64::INFINITY } else { time - cue.start };

    // The shape instances, in the original's order: the plan, the sung glyphs' particle pairs,
    // then the collisions — beat-snapped when the annihilation effect plays — and the beat rings.
    let mut instances = vec![0.0f32; shapes::SHAPE_CAPACITY * shapes::SHAPE_STRIDE];
    let limit = shapes::SHAPE_CAPACITY - shapes::DYNAMIC_RESERVE;
    let mut count =
        shapes::write_shapes(&set.shapes, fluid_time, audio as f64, flow as f64, &mut instances, since, limit);
    if !still {
        count = shapes::write_pairs(&set.layout.glyphs, time, &mut instances, count);
        let strength = scene.smart_beat.annihilation_strength;
        let events = if strength > 0.0 { scene.smart_beat.beats } else { None };
        let snapped;
        // Looping cues fold cue time back and cannot line up with the song-time beat map;
        // the original deliberately leaves their collisions unsnapped while still ringing them.
        let collisions = match events {
            Some(events) if !events.is_empty() && cue.loop_seconds <= 0.0 => {
                snapped = beats::snap_collisions(&set.collisions, events, cue.start);
                snapped.as_slice()
            }
            _ => set.collisions.as_slice(),
        };
        count = shapes::write_collisions(collisions, cue_time, &mut instances, count);
        if let Some(events) = events.filter(|events| !events.is_empty()) {
            // No track-dynamics scale in the port yet: the gain reads the accents alone.
            count = beats::write_beat_rings(
                collisions,
                events,
                time,
                cue_time - time,
                strength,
                1.0,
                &mut instances,
                count,
            );
        }
    }

    let palette = &runtime.palette;
    let rgb = |color: [f32; 3]| [color[0], color[1], color[2], 1.0];
    let invert = !still && shot.invert;
    let render_scale = scene.render_quality.normalized().scale;
    gpu::Pass {
        glyph_indices: (set.indices.len()) as u32,
        instance_count: count as u32,
        instances,
        glyph: gpu::GlyphUniforms {
            view_proj,
            timing: [
                time as f32,
                camera::reveal(&cue, time) as f32,
                camera::melt(&cue, time) as f32,
                if still { 0.0 } else { 1.0 },
            ],
            shake: [quantized as f32, wobble, 0.0, 0.0],
        },
        shape: gpu::ShapeUniforms {
            view_proj,
            timing: [quantized as f32, wobble, 0.0, 0.0],
            accent: rgb(palette.accent),
        },
        develop: gpu::DevelopUniforms {
            resolution: [
                (width * render_scale).round().max(1.0),
                (height * render_scale).round().max(1.0),
                render_scale.max(0.01),
                fluid_time as f32,
            ],
            controls: [
                flow * if still { 0.5 } else { 1.0 + audio * 0.6 },
                scene.tuning.number(manifest, "grain"),
                DOT_SIZE * scene.tuning.number(manifest, "halftone"),
                if still { 30.0f32.to_radians() } else { shot.screen_angle as f32 },
            ],
            mode: [
                flood as f32,
                if invert { 1.0 } else { 0.0 },
                if still { 0.37 } else { shot.seed as f32 },
                if scene.transparent { 1.0 } else { 0.0 },
            ],
            paper: rgb(palette.paper),
            ink: rgb(palette.ink),
            accent: rgb(palette.accent),
            tone: rgb(palette.tone),
        },
        set,
    }
}

pub fn view<'a, Message>(scene: Scene<'a>) -> View<'a, Message> {
    View { scene, _message: std::marker::PhantomData }
}

pub struct View<'a, Message> {
    scene: Scene<'a>,
    _message: std::marker::PhantomData<Message>,
}

impl<Message> vcore::primitive::Program<Message> for View<'_, Message> {
    type State = ViewState;
    type Primitive = gpu::LivePass;

    fn draw(&self, state: &Self::State, _cursor: mouse::Cursor, bounds: Rectangle) -> Self::Primitive {
        gpu::LivePass { frame: compose(&self.scene, state, bounds.size()), owner: Arc::downgrade(&state.owner) }
    }
}

/// The settings-store normalization hook, mirroring the original's `normalizeMetaphorTuning`.
pub fn normalize(_table: Option<&toml::map::Map<String, toml::Value>>, _values: &mut crate::tuning::Values) {}

/// The canvas fallback for shelf thumbnails: a quiet paper rectangle with the song's first
/// words in ink, standing in for the shader picture.
pub fn draw(scene: &Scene, frame: &mut folia_visualizer_core::canvas::Frame, size: Size) {
    use folia_visualizer_core::canvas::Text;
    let palette = palette::resolve_palette(scene.theme, false);
    let color = |rgb: [f32; 3]| folia_visualizer_core::core::Color::from_rgb(rgb[0], rgb[1], rgb[2]);
    if !scene.backdrop {
        return;
    }
    frame.fill_rectangle(folia_visualizer_core::core::Point::ORIGIN, size, color(palette.paper));
    if let Some(line) = scene.lyrics.lines.first() {
        frame.fill_text(Text {
            content: line.text.clone(),
            position: folia_visualizer_core::core::Point::new(size.width / 2.0, size.height / 2.0),
            color: color(palette.ink),
            size: (size.height * 0.12).max(10.0).into(),
            font: crate::BOLD,
            align_x: folia_visualizer_core::core::text::Alignment::Center,
            align_y: folia_visualizer_core::core::alignment::Vertical::Center,
            shaping: folia_visualizer_core::core::text::Shaping::Advanced,
            ..Text::default()
        });
    }
}
