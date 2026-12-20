// Diorama's iced integration: one stateful DioramaScene per widget, fed each frame with
// the playback clock, live audio bands and the theme's contrast-adapted colours. The scene
// composition is pure evaluation over absolute playback time wherever the original made it
// so — the corridor seeks repaint identical frames; only the camera's smooth-damp follow
// and the transition flight carry wall-clock state, matching the original's design.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::Rectangle;
use folia_visualizer_core::core::mouse;

use crate::Scene;

use super::camera_path::resolve_motion_params;
use super::colors::{contrast_colors, hex_to_linear};
use super::gpu;
use super::scene::{DioramaScene, SceneInput};

/// Per-widget state: the assembled scene plus the wall clock the transition flight reads.
pub struct ViewState {
    scene: RefCell<DioramaScene>,
    clock: RefCell<Instant>,
    /// Frame delta — smoothed so a stuttery frame doesn't lurch the camera.
    last_elapsed: RefCell<f64>,
    pub owner: Arc<AtomicBool>,
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            scene: RefCell::new(DioramaScene::new()),
            clock: RefCell::new(Instant::now()),
            last_elapsed: RefCell::new(0.0),
            owner: Arc::new(AtomicBool::new(true)),
        }
    }
}

pub fn view<'a, Message>(scene: Scene<'a>) -> View<'a, Message> {
    View { scene, _message: std::marker::PhantomData }
}

pub struct View<'a, Message> {
    scene: Scene<'a>,
    _message: std::marker::PhantomData<Message>,
}

fn hex(color: folia_core::Rgb) -> u32 {
    ((color.r as u32) << 16) | ((color.g as u32) << 8) | color.b as u32
}

impl<Message> vcore::primitive::Program<Message> for View<'_, Message> {
    type State = ViewState;
    type Primitive = gpu::Primitive;

    fn draw(&self, state: &Self::State, _cursor: mouse::Cursor, bounds: Rectangle) -> Self::Primitive {
        let scene = &self.scene;
        let aspect = if bounds.height > 0.0 { (bounds.width / bounds.height) as f64 } else { 16.0 / 9.0 };

        // Theme → linear-space contrast-adapted palette, exactly the pipeline the original's
        // materials run: the text/particles must read against the fog tone in WCAG terms.
        let background = hex_to_linear(hex(scene.theme.background));
        let raw_primary = hex_to_linear(hex(scene.theme.primary));
        let raw_accent = hex_to_linear(hex(scene.theme.accent));
        let particle_colors =
            contrast_colors(raw_primary, raw_accent, hex_to_linear(hex(scene.theme.secondary)), background);
        // Fog/background: the theme background in linear space, the tunnel's haze colour.
        let clear = [background[0] * 0.12, background[1] * 0.12, background[2] * 0.16 + 0.012, 1.0];

        // Wall clock + frame delta — the camera's smooth-damp and the transition flight are
        // real-time gestures; everything else reads the playback clock.
        let elapsed = state.clock.borrow().elapsed().as_secs_f64();
        let mut last = state.last_elapsed.borrow_mut();
        let delta = if *last == 0.0 { 1.0 / 60.0 } else { (elapsed - *last).clamp(0.0, 0.1) };
        *last = elapsed;
        drop(last);

        let tuning = super::tuning::read(&scene.tuning);
        let motion = resolve_motion_params(
            tuning.motion_amount as f64,
            tuning.camera_speed as f64,
            tuning.audio_reactivity as f64,
            scene.theme.intensity,
        );
        let audio = scene.audio;
        let bands = (
            (f64::from(audio.bass) / 255.0).clamp(0.0, 1.0),
            ((f64::from(audio.low_mid) * 0.5 + f64::from(audio.mid) * 0.5) / 255.0).clamp(0.0, 1.0),
            (f64::from(audio.treble) / 255.0).clamp(0.0, 1.0),
        );
        let input = SceneInput {
            lines: &scene.lyrics.lines,
            seed: scene.seed,
            time: scene.time,
            elapsed,
            delta: if scene.paused { 0.0 } else { delta },
            bands,
            audio_power: (f64::from(audio.power) / 255.0).clamp(0.0, 1.0),
            beat_events: scene.smart_beat.beats,
            beat_heard: (!scene.paused).then_some(scene.smart_beat.heard),
            beat_wall_ms: crate::clock::wall_ms(),
            beat_strength: f64::from(scene.smart_beat.diorama_strength),
            show_particles: tuning.show_particles,
            mote_circumference: tuning.mote_circumference,
            mote_radial: tuning.mote_radial,
            geometry_visibility: super::geometry::GeometryVisibility {
                enabled: tuning.geometry_enabled,
                clouds_mode: tuning.geometry_clouds,
                strands: tuning.geometry_strands,
                blobs: tuning.geometry_blobs,
                ribbons: tuning.geometry_ribbons,
                rings: tuning.geometry_rings,
            },
            particle_density: tuning.particle_density,
            particle_scale: tuning.particle_scale as f64,
            motion,
            primary: particle_colors.0,
            accent: particle_colors.1,
            secondary: particle_colors.2,
            clear,
            text_primary: raw_primary,
            text_accent: raw_accent,
            background,
            word_colors: &scene.theme.word_colors,
            keyword_coloring: tuning.keyword_coloring_enabled,
            aspect,
            glow_intensity: if tuning.glow_enabled { tuning.glow_intensity } else { 0.0 },
            soul_intensity: if tuning.soul_enabled { tuning.soul_intensity } else { 0.0 },
            soul_active_enabled: tuning.soul_enabled && tuning.soul_active_enabled,
            gradient_intensity: if tuning.gradient_enabled { tuning.gradient_intensity } else { 0.0 },
            lyrics_font_scale: scene.font_scale,
            particle_glow_enabled: tuning.particle_glow_enabled,
            particle_glow_intensity: tuning.particle_glow_intensity,
            paused: scene.paused,
        };
        let mut diorama = state.scene.borrow_mut();
        let composed = diorama.update(&input);
        // Prune behind the camera occasionally — every few hundred frames is plenty.
        if (elapsed * 60.0) as u64 % 240 == 0 {
            diorama.prune();
        }
        match composed {
            Some(composed) => gpu::Primitive { frame: composed.frame, owner: Arc::downgrade(&state.owner) },
            None => gpu::Primitive { frame: empty_frame(clear, aspect), owner: Arc::downgrade(&state.owner) },
        }
    }
}

/// Before the first lyric commit there is no corridor — render the fog tone alone.
fn empty_frame(clear: [f32; 4], aspect: f64) -> gpu::Frame {
    use super::math3d::Mat4;
    use super::particle_model::ParticleGeometry;
    gpu::Frame {
        geometry: Arc::new(ParticleGeometry::empty()),
        generation: 0,
        view: Mat4::identity(),
        proj: Mat4::perspective(55.0, aspect, 0.1, 200.0),
        camera_pos: [0.0, 0.0, 0.0],
        time: 0.0,
        corridor: 1.0,
        amplitude: 0.0,
        max_swell: 0.0,
        wave_number_max: 1.0,
        detail: 0.0,
        offset_gain: 0.0,
        formation: 1.0,
        scatter: 0.0,
        pulse: 1.0,
        spectral_centroid: 0.5,
        size_base: 0.0,
        size_gain: 0.0,
        particle_glow_intensity: 0.0,
        particle_glow_enabled: false,
        mote_time: 0.0,
        mote_size: 0.03,
        mote_alpha: 0.0,
        primary: [0.0; 3],
        accent: [0.0; 3],
        secondary: [0.0; 3],
        ripple_sources: [0.0; super::particle_model::RIPPLE_COUNT * 4],
        ripple_shapes: [0.0; super::particle_model::RIPPLE_COUNT * 4],
        clear,
        fog: [12.0, 30.0],
        text_quads: Vec::new(),
    }
}

/// Canvas-only fallback for previews without a GPU context: the tunnel's converging rings
/// with the fog glow at its heart — the style's signature in two strokes.
pub fn draw_fallback(scene: &Scene, frame: &mut folia_visualizer_core::canvas::Frame, size: folia_visualizer_core::core::Size) {
    use folia_visualizer_core::canvas::{Path, Stroke};
    if !scene.backdrop {
        return;
    }
    let fog = folia_visualizer_core::core::Color::from_rgb8(0x08, 0x08, 0x18);
    let accent = crate::color(scene.theme.accent, 0.8);
    let ink = crate::color(scene.theme.primary, 0.55);
    frame.fill_rectangle(folia_visualizer_core::core::Point::ORIGIN, size, fog);
    let centre = folia_visualizer_core::core::Point::new(size.width * 0.5, size.height * 0.46);
    // Rings as arcs of dots — the particle tunnel in miniature.
    for ring in 1..=4u32 {
        let rx = size.width * 0.1 * ring as f32;
        let ry = size.height * 0.07 * ring as f32;
        let dots = 10 + ring * 4;
        for k in 0..dots {
            let angle = std::f32::consts::TAU * k as f32 / dots as f32;
            let x = centre.x + rx * angle.cos();
            let y = centre.y + ry * angle.sin();
            let dot = Path::circle(folia_visualizer_core::core::Point::new(x, y), 1.1 + 0.5 * (4 - ring) as f32 * 0.3);
            frame.fill(&dot, if ring % 2 == 0 { accent } else { ink });
        }
    }
    // The lyric line — a bright slab at the tunnel's heart.
    let slab = Path::rectangle(
        folia_visualizer_core::core::Point::new(centre.x - size.width * 0.1, centre.y - size.height * 0.014),
        folia_visualizer_core::core::Size::new(size.width * 0.2, size.height * 0.028),
    );
    frame.fill(&slab, crate::color(scene.theme.primary, 0.9));
    let glow = Path::rectangle(
        folia_visualizer_core::core::Point::new(centre.x - size.width * 0.11, centre.y - size.height * 0.02),
        folia_visualizer_core::core::Size::new(size.width * 0.22, size.height * 0.04),
    );
    frame.stroke(&glow, Stroke::default().with_color(accent).with_width(1.0));
}
