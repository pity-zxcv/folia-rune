//! Pendolo's iced integration: the clockwork shader widget over a clear lyric canvas.
//! v1 renders the gear scene and centre gradient; the lyric wheel (glyph-atlas lines on the
//! rotating dial), the projection/parallax depth passes, the cover quad and the beat-FX overlay
//! are the documented next steps in `porting/pendolo-breakdown.md`.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::mouse;
use folia_visualizer_core::core::{Rectangle, Size};

use crate::Scene;

use super::{
    beatfx, clockwork_motion, color_runs, geometry, gpu, lyrics, meshes, motion, overlay, parallax, projection,
    scene as clockwork_scene, tuning, wheel,
};

/// Per-widget state: the escapement simulation, the cached tessellation and the liveness token.
pub struct ViewState {
    sim: RefCell<clockwork_motion::ClockworkState>,
    stepped_at: Cell<Option<std::time::Instant>>,
    mesh: RefCell<Option<(u64, Arc<Vec<f32>>, Arc<Vec<meshes::Part>>, u32, Arc<Vec<f32>>, Arc<Vec<meshes::OccluderFace>>,)>>,
    /// The wheel's ratchet spring and the layout/atlas caches behind the lyric rows.
    spring: RefCell<wheel::TickSpring>,
    layouts: RefCell<std::collections::HashMap<String, Arc<lyrics::LineLayout>>>,
    atlas: RefCell<Arc<lyrics::Atlas>>,
    /// Screen-space lyric blocks of the latest composed frame, in draw order.
    hits: RefCell<Vec<wheel::HitBox>>,
    last_valid_line: Cell<i64>,
    observed_line: Cell<bool>,
    /// The drumhead beat effects: stepped once per frame from the beat clock.
    fx: RefCell<beatfx::BeatFxState>,
    fx_heard: Cell<f64>,
    fx_rng: Cell<u64>,
    /// Snare tilt: direction x/y, strength-scaled amount, strike time — decaying oscillation.
    tilt: RefCell<(f32, f32, f32, f64)>,
    /// Kick breath: strength-scaled amount, strike time.
    swell: RefCell<(f32, f64)>,
    /// The drum halo's opacity envelope: jumps to each hit's punch, falls off fast.
    glow: Cell<f32>,
    pub owner: Arc<AtomicBool>,
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            sim: RefCell::new(clockwork_motion::ClockworkState::new()),
            stepped_at: Cell::new(None),
            mesh: RefCell::new(None),
            spring: RefCell::new(wheel::TickSpring::default()),
            layouts: RefCell::new(std::collections::HashMap::new()),
            atlas: RefCell::new(Arc::new(lyrics::Atlas::new())),
            hits: RefCell::new(Vec::new()),
            last_valid_line: Cell::new(0),
            observed_line: Cell::new(false),
            fx: RefCell::new(beatfx::BeatFxState::default()),
            tilt: RefCell::new((0.0, 0.0, 0.0, 0.0)),
            swell: RefCell::new((0.0, 0.0)),
            glow: Cell::new(0.0),
            fx_heard: Cell::new(0.0),
            fx_rng: Cell::new(0x9e3779b97f4a7c15),
            owner: Arc::new(AtomicBool::new(true)),
        }
    }
}

fn mesh_key(scene: &Scene, layout: &clockwork_scene::ClockworkLayout, decor: &str, parallax: bool) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::hash::DefaultHasher::new();
    decor.hash(&mut hash);
    parallax.hash(&mut hash);
    layout.center_x.to_bits().hash(&mut hash);
    layout.center_y.to_bits().hash(&mut hash);
    layout.base_radius.to_bits().hash(&mut hash);
    layout.lyric_ring_radius.to_bits().hash(&mut hash);
    scene.theme.accent.hash(&mut hash);
    scene.theme.primary.hash(&mut hash);
    hash.finish()
}

/// Compose one frame: wheel layout from tuning and viewport, simulation step, GPU inputs.
/// Public for the offscreen harness.
pub fn compose(scene: &Scene, state: &ViewState, size: Size) -> gpu::Frame {
    let manifest = tuning::manifest();
    let width = size.width.max(1.0);
    let height = size.height.max(1.0);
    let mirror = scene.tuning.flag(manifest, "mirrorLayout");
    let wheel_center_x = scene.tuning.number(manifest, "wheelCenterX") as f32;
    let center_x = if mirror { width * (1.0 - wheel_center_x) } else { width * wheel_center_x };
    let center_y = height * scene.tuning.number(manifest, "wheelCenterY") as f32;
    let base_radius = width.min(height) * scene.tuning.number(manifest, "arcRadius") as f32;
    let lyric_ring_radius = base_radius + width.min(height) * 0.06;
    let layout = clockwork_scene::ClockworkLayout { center_x, center_y, base_radius, lyric_ring_radius };

    // ——— the dial projection, upstream VisualizerPendolo.tsx:387-417 ———
    // tiltDeg/tiltAxisDeg rotate the dial plane about the hub; `hubView` instead puts the camera
    // behind and above the hub looking along the pointer. The mirror flips the plane first.
    let tilt_deg = scene.tuning.number(manifest, "tiltDeg") as f32;
    let tilt_axis_deg = scene.tuning.number(manifest, "tiltAxisDeg") as f32;
    let hub_view = scene.tuning.flag(manifest, "hubView");
    let parallax_depth = scene.tuning.number(manifest, "parallaxDepth") as f32;
    let side_sign = if mirror { -1.0 } else { 1.0 };
    let tilt_projection = if hub_view {
        // The camera must clear the tallest layer (the balance icon) or it ends up beneath it.
        let camera_height = base_radius
            * (scene.tuning.number(manifest, "hubViewHeight") as f32)
                .max(parallax::BALANCE_ICON_HEIGHT * parallax_depth + 0.15);
        let camera_back = base_radius * scene.tuning.number(manifest, "hubViewBack") as f32;
        projection::hub_view_projection(
            camera_height,
            camera_back,
            lyric_ring_radius,
            side_sign,
            center_x,
            center_y,
            width,
            height,
        )
    } else {
        projection::tilt_projection(tilt_deg, tilt_axis_deg, width, height)
    };
    let dial = projection::mirror_dial_projection(&tilt_projection, mirror);
    // Layers have height only when the plane is not flat; at 0 both are the plane itself.
    let parallax_scale = if tilt_projection.flat { 0.0 } else { parallax_depth * base_radius };
    let proj_on = !dial.flat;
    let (proj_matrix, proj_lift, proj_inv_focal) = if proj_on {
        (dial.matrix, if parallax_scale > 0.0 { dial.lift } else { [0.0; 3] }, if parallax_scale > 0.0 { dial.inv_focal } else { 0.0 })
    } else {
        ([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], [0.0; 3], 0.0)
    };
    let heights_scale = if proj_on { parallax_scale } else { 0.0 };

    let decor = scene.tuning.choice(manifest, "showGearDecor");
    let key = mesh_key(scene, &layout, decor, proj_on);
    let mut borrowed = state.mesh.borrow_mut();
    let rebuild = match borrowed.as_ref() {
        Some((held, ..)) => *held != key,
        None => true,
    };
    if rebuild {
        // Parallax adds the base lines, side walls and occluder faces of the layered projection.
        let built = meshes::build_scene(&layout, decor, scene.theme.primary, scene.theme.accent, proj_on);
        *borrowed = Some((
            key,
            Arc::new(built.data),
            Arc::new(built.parts),
            built.vertex_count as u32,
            Arc::new(built.face_data),
            Arc::new(built.faces),
        ));
    }
    let (_, data, parts, vertex_count, face_data, faces) = borrowed.as_ref().expect("mesh just built");

    // The escapement runs on wall-clock dt like the original's framer loop; paused freezes it.
    let now = std::time::Instant::now();
    let dt = state
        .stepped_at
        .replace(Some(now))
        .map_or(1.0 / 60.0, |last| now.saturating_duration_since(last).as_secs_f64().min(0.1));
    let intensity = motion::motion_profile(scene.theme.intensity);
    let bass = if scene.paused { 0.0 } else { f64::from(scene.audio.power.clamp(0.0, 1.0)) };
    let step = {
        let mut sim = state.sim.borrow_mut();
        clockwork_motion::step(&mut sim, dt, bass, scene.paused || scene.static_mode, &intensity, None)
    };

    // The drumhead is played by the analysed drum stem itself. The retired beat-list shockwave
    // is not a fallback: without drum hits the effect rests, exactly as in the original.
    let strengths = scene.smart_beat.drumhead_strength;
    let fx_now = scene.time;
    let wave_frame: Option<beatfx::WaveFrame> = None;
    let effect_strength = strengths[0].max(strengths[1]);
    if !scene.paused && effect_strength > 0.0 {
        // Upstream: past where a still-separating track has its hits (a seek
        // ahead) the list does not play — the effect falls back to the beat
        // clock instead of going quiet with the triggers suppressed.
        let hits_live = scene
            .smart_beat
            .drums
            .filter(|hits| hits.until.is_none_or(|until| scene.time < until));
        if let Some(hits) = hits_live {
            let heard = state.fx_heard.get();
            let (frame_hits, new_heard) = beatfx::drum_frame(hits, heard, scene.time);
            state.fx_heard.set(new_heard);
            let mut fx = state.fx.borrow_mut();
            let idle = beatfx::BeatTriggers::default();
            let mut rng_state = state.fx_rng.get();
            let mut rng = move || {
                rng_state ^= rng_state << 13;
                rng_state ^= rng_state >> 7;
                rng_state ^= rng_state << 17;
                state.fx_rng.set(rng_state);
                (rng_state >> 11) as f32 / (1u64 << 53) as f32
            };
            beatfx::step(&mut fx, &idle, fx_now, dt as f32, 0.5, &[], &mut rng);
            let hit = frame_hits.kick.max(frame_hits.snare);
            let mut glow = state.glow.get() * (-dt / f64::from(beatfx::DRUM_GLOW_FALL_SECONDS)).exp() as f32;
            if hit > 0.0 {
                let punch = beatfx::wave_punch(hit, effect_strength);
                glow = glow.max(punch);
                fx.jewel_flare = fx.jewel_flare.max(punch);
                fx.small_jewel_flare = fx.small_jewel_flare.max(punch);
                fx.tick_dial_light = fx.tick_dial_light.max(punch);
                fx.outer_dial_light = fx.outer_dial_light.max(punch);
            }
            state.glow.set(if glow < 0.005 { 0.0 } else { glow });
            // Thresholds read the hit as heard; what it moves scales by the strength (upstream:
            // drumScaled vs drumFrame). A snare striking harder than the kick tilts the head toward
            // a random direction; a kick swells the whole face and a hard one shakes it.
            let snare_strike = frame_hits.snare > frame_hits.kick;
            if snare_strike {
                if frame_hits.snare >= beatfx::DRUM_TILT_SHARE {
                    let angle = rng() * std::f32::consts::TAU;
                    *state.tilt.borrow_mut() = (angle.cos(), angle.sin(), frame_hits.snare * effect_strength, fx_now);
                }
            } else if frame_hits.kick > 0.0 {
                *state.swell.borrow_mut() = (frame_hits.kick * effect_strength, fx_now);
                if frame_hits.kick >= beatfx::DRUM_SHAKE_SHARE {
                    fx.shake = fx.shake.max((frame_hits.kick * effect_strength).min(1.5));
                }
            }
            if frame_hits.hat > 0.0 {
                fx.tick_dial_light = fx.tick_dial_light.max((0.7 * frame_hits.hat * effect_strength).min(1.0));
            }
        } else {
            state.fx_heard.set(scene.time);
            *state.fx.borrow_mut() = beatfx::BeatFxState::default();
            state.glow.set(0.0);
        }
    }

    // The drumhead moves the whole face as ONE transform (upstream: x/y translation and
    // breath scale about the hub on the wrapper around clockwork and lyrics): the shake's
    // random offset, the snare tilt's decaying oscillation, the kick breath's scale.
    let (mut shift_x, mut shift_y) = (0.0f32, 0.0f32);
    let mut breath = 1.0f32;
    {
        let fx = state.fx.borrow();
        if effect_strength > 0.0 && !scene.paused {
            let mut rng_state = state.fx_rng.get();
            let mut next = move || {
                rng_state ^= rng_state << 13;
                rng_state ^= rng_state >> 7;
                rng_state ^= rng_state << 17;
                state.fx_rng.set(rng_state);
                (rng_state >> 11) as f32 / (1u64 << 53) as f32
            };
            let (sx, sy) = beatfx::shake_offset(&fx, &mut next);
            shift_x += sx;
            shift_y += sy;
            let (tilt_x, tilt_y, tilt_amount, tilt_at) = *state.tilt.borrow();
            let since = (fx_now - tilt_at) as f32;
            let lean = tilt_amount
                * (-beatfx::DRUM_TILT_DECAY * since).exp()
                * (std::f32::consts::TAU * beatfx::DRUM_TILT_HZ * since).cos();
            if lean.abs() >= 0.01 {
                shift_x += tilt_x * beatfx::DRUM_TILT_PX * lean;
                shift_y += tilt_y * beatfx::DRUM_TILT_PX * lean;
            }
            let (swell_amount, swell_at) = *state.swell.borrow();
            let grown = (fx_now - swell_at) as f32;
            let swell_now = swell_amount
                * (-grown / beatfx::DRUM_BREATH_SECONDS).exp()
                * (std::f32::consts::TAU * beatfx::DRUM_BREATH_HZ * grown).cos();
            if swell_now.abs() >= 0.01 {
                breath = 1.0 + beatfx::DRUM_BREATH * swell_now;
            }
        }
    }
    let shake_active = shift_x != 0.0 || shift_y != 0.0 || breath != 1.0;

    let gradient = if scene.tuning.flag(manifest, "showCenterGradient") {
        let bg = scene.theme.background;
        Some(gpu::GradientFrame {
            center: [
                center_x + shift_x,
                center_y + shift_y,
            ],
            radius: base_radius * 1.65 * breath,
            resolution: [width, height],
            proj_on: if proj_on { 1.0 } else { 0.0 },
            proj_inv: if proj_on { projection::invert_matrix(&dial.matrix) } else { [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] },
            bg: [bg.r as f32 / 255.0, bg.g as f32 / 255.0, bg.b as f32 / 255.0],
            alpha: 1.0,
        })
    } else {
        None
    };

    // Flat, the drumhead transform is affine and bakes into the vertices on the CPU, exactly
    // as before. Projected, upstream applies it in screen space OUTSIDE the projection — the
    // shader receives shift/breath and applies them post-projection instead.
    let lyric_frame = compose_lyrics(scene, state, width, height, &layout, dt, wave_frame).map(|mut frame| {
        if proj_on {
            frame.proj_on = 1.0;
            // upstream PENDOLO_LYRIC_LAYER_HEIGHT (0.1) at the parallax scale.
            frame.layer_height = 0.1 * parallax_scale;
            frame.hub = [center_x, center_y];
            frame.shift = [shift_x, shift_y];
            frame.breath = breath;
            frame.inv_focal = proj_inv_focal;
            frame.lift = proj_lift;
            frame.proj = proj_matrix;
            frame
        } else {
            apply_face_transform(frame, center_x, center_y, shift_x, shift_y, breath, shake_active)
        }
    });

    // The additive overlay: lit ticks, dial rings, jewel flares and spark trails. It rides
    // INSIDE the shake transform with the rest of the face (upstream: same canvas).
    let overlay_frame = {
        let fx = state.fx.borrow();
        if overlay::has_overlay(&fx) {
            let anchors = clockwork_scene::anchors(&layout);
            let color = beatfx::effect_color(scene.theme.accent);
            let vertices = overlay::build_overlay(
                &overlay::OverlayInput {
                    layout: &layout,
                    anchors: &anchors,
                    escapement_angle: step.phase as f32 * 0.1,
                    color,
                },
                &fx,
            );
            if vertices.is_empty() {
                None
            } else {
                Some(gpu::OverlayFrame {
                    vertex_count: (vertices.len() / overlay::OVERLAY_STRIDE) as u32,
                    vertices,
                    resolution: [width, height],
                    dpr: 1.0,
                    hub: [center_x, center_y],
                    shift: [shift_x, shift_y],
                    breath,
                    proj: proj_matrix,
                    proj_on: if proj_on { 1.0 } else { 0.0 },
                    lift: proj_lift,
                    inv_focal: proj_inv_focal,
                    fx_height: parallax_scale,
                })
            }
        } else {
            None
        }
    };

    // The drumhead halo: additive glow out of the hub, OUTSIDE the shake transform (upstream
    // keeps it in a separate layer so the shake doesn't move what it lights).
    let glow = state.glow.get();
    let halo = if glow > 0.0 {
        let reach = center_x.max(width - center_x).hypot(center_y.max(height - center_y)) * 1.05;
        let scale = beatfx::DRUM_GLOW_SCALE + (1.0 - beatfx::DRUM_GLOW_SCALE) * glow;
        let color = beatfx::effect_color(scene.theme.accent);
        Some(gpu::HaloFrame {
            center: [center_x, center_y],
            radius: reach * scale,
            opacity: glow,
            resolution: [width, height],
            color: [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0],
        })
    } else {
        None
    };

    // The watch-face cover (upstream drawCover): 0.42 opacity at full decor, 0.6 of that
    // otherwise; mirrored flips the texture u back so the art itself is not mirrored.
    let cover = if scene.tuning.flag(manifest, "showCoverOnWatchFace") {
        scene.portrait.as_ref().and_then(|handle| {
            if let folia_visualizer_core::core::image::Handle::Rgba { width: img_w, height: img_h, pixels, .. } = handle {
                let anchors = clockwork_scene::anchors(&layout);
                Some(gpu::CoverFrame {
                    center: [center_x, center_y],
                    radius: anchors.cover_radius,
                    opacity: 0.42 * if decor == "full" { 1.0 } else { 0.6 },
                    flip_u: mirror,
                    resolution: [width, height],
                    proj_on: if proj_on { 1.0 } else { 0.0 },
                    hub: [center_x, center_y],
                    lift: proj_lift,
                    inv_focal: proj_inv_focal,
                    proj: proj_matrix,
                    image_key: pixels.as_ptr() as usize,
                    width: *img_w,
                    height: *img_h,
                    pixels: pixels.clone(),
                })
            } else {
                None
            }
        })
    } else {
        None
    };

    gpu::Frame {
        cover,
        halo,
        overlay: overlay_frame,
        lyrics: lyric_frame,
        gradient,
        mesh: Some(gpu::MeshFrame {
            data: Arc::clone(data),
            parts: Arc::clone(parts),
            vertex_count: *vertex_count,
            motion: meshes::MotionSample {
                escapement_angle: step.phase as f32 * 0.1,
                phase: step.phase as f32,
                bass_oscillation: step.bass_oscillation as f32,
                second_gear_angle: step.second_gear_angle as f32,
                trans_beat_angle: step.trans_beat_angle as f32,
            },
            resolution: [width, height],
            dpr: 1.0,
            hub: [center_x, center_y],
            shift: [shift_x, shift_y],
            breath,
            proj: proj_matrix,
            proj_on: if proj_on { 1.0 } else { 0.0 },
            lift: proj_lift,
            inv_focal: proj_inv_focal,
            heights_scale,
            face_data: Arc::clone(face_data),
            faces: Arc::clone(faces),
            wave_center: [center_x, center_y],
            wave: wave_frame.map_or([0.0, 0.0, 0.0, 0.0], |wave| {
                [wave.radius, wave.band, beatfx::WAVE_PUSH * wave.strength, beatfx::WAVE_LIGHT * wave.strength]
            }),
            wave_color: {
                let accent = scene.theme.accent;
                [accent.r as f32 / 255.0, accent.g as f32 / 255.0, accent.b as f32 / 255.0]
            },
            wave_tint: if wave_frame.is_some() { beatfx::WAVE_TINT } else { 0.0 },
        }),
    }
}

pub fn view<'a, Message>(scene: Scene<'a>) -> View<'a, Message> {
    View { scene, _message: std::marker::PhantomData }
}

pub struct View<'a, Message> {
    scene: Scene<'a>,
    _message: std::marker::PhantomData<Message>,
}

impl<Message: From<crate::LyricEvent>> vcore::primitive::Program<Message> for View<'_, Message> {
    type State = ViewState;
    type Primitive = gpu::Primitive;

    fn update(
        &self,
        state: &mut Self::State,
        event: &folia_visualizer_core::canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<vcore::Action<Message>> {
        if self.scene.preview || self.scene.stage.is_some() {
            return None;
        }
        if !matches!(event, folia_visualizer_core::core::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))) {
            return None;
        }
        let at = cursor.position_in(bounds)?;
        let index = wheel::hit_test(&state.hits.borrow(), at.x, at.y)?;
        let line = self.scene.lyrics.lines.get(index)?;
        Some(vcore::Action::publish(Message::from(crate::LyricEvent::Seek(line.start))).and_capture())
    }

    fn mouse_interaction(&self, state: &Self::State, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if self.scene.preview || self.scene.stage.is_some() {
            return mouse::Interaction::None;
        }
        let hit =
            cursor.position_in(bounds).is_some_and(|at| wheel::hit_test(&state.hits.borrow(), at.x, at.y).is_some());
        if hit { mouse::Interaction::Pointer } else { mouse::Interaction::None }
    }

    fn draw(&self, state: &Self::State, _cursor: mouse::Cursor, bounds: Rectangle) -> Self::Primitive {
        gpu::Primitive { frame: compose(&self.scene, state, bounds.size()), owner: Arc::downgrade(&state.owner) }
    }
}

/// The canvas fallback for shelf thumbnails: the watch face as a simple ring with spokes.
pub fn draw(scene: &Scene, frame: &mut folia_visualizer_core::canvas::Frame, size: Size) {
    use folia_visualizer_core::canvas::{Path, Stroke};
    let accent = crate::color(scene.theme.accent, 0.8);
    let center = folia_visualizer_core::core::Point::new(size.width * 0.3, size.height * 0.5);
    let radius = size.width.min(size.height) * 0.35;
    if !scene.backdrop {
        return;
    }
    let stroke = Stroke::default().with_color(accent).with_width(1.5);
    frame.stroke(&Path::circle(center, radius), stroke);
    frame.stroke(
        &Path::circle(center, radius * 0.6),
        Stroke::default().with_color(crate::color(scene.theme.primary, 0.3)).with_width(1.0),
    );
    for i in 0..6 {
        let angle = i as f32 * std::f32::consts::TAU / 6.0;
        frame.stroke(
            &Path::line(
                folia_visualizer_core::core::Point::new(center.x + radius * 0.2 * angle.cos(), center.y + radius * 0.2 * angle.sin()),
                folia_visualizer_core::core::Point::new(center.x + radius * 0.9 * angle.cos(), center.y + radius * 0.9 * angle.sin()),
            ),
            Stroke::default().with_color(crate::color(scene.theme.primary, 0.25)).with_width(1.0),
        );
    }
}

/// The lyric wheel for one frame: the ratchet spring, the visible rows transformed onto the
/// dial, and the karaoke sweep as masked fill passes. Word colours split the fill into the
/// original's grapheme runs; active chorus rows add their two blurred drop-shadow passes.
fn compose_lyrics(
    scene: &Scene,
    state: &ViewState,
    width: f32,
    height: f32,
    layout: &clockwork_scene::ClockworkLayout,
    dt: f64,
    wave: Option<beatfx::WaveFrame>,
) -> Option<gpu::LyricFrame> {
    let lines = &scene.lyrics.lines;
    if lines.is_empty() {
        return None;
    }
    let manifest = tuning::manifest();
    let time = scene.time.max(0.0);

    // The anchor line: the active one, or the fallback bridge across gaps.
    let current = folia_lyrics::active_line(lines, time).map(|index| index as i64).unwrap_or(-1);
    if current >= 0 {
        state.last_valid_line.set(current);
        state.observed_line.set(true);
    }
    let target = super::timeline::fallback_anchor_index(
        lines,
        current,
        state.last_valid_line.get(),
        state.observed_line.get(),
        time,
    );
    let target = target.clamp(0.0, (lines.len() - 1) as f64);

    // The ratchet spring settles exactly on the target; its displacement rotates the rail.
    let profile = motion::motion_profile(scene.theme.intensity);
    let snappiness = scene.tuning.number(manifest, "tickSnappiness") as f64;
    let (stiffness, damping, mass) =
        wheel::spring_params(snappiness, profile.escapement_spring, profile.escapement_damping);
    let tick = {
        let mut spring = state.spring.borrow_mut();
        spring.step(target, dt, stiffness, damping, mass);
        spring.position
    };
    let mirror = scene.tuning.flag(manifest, "mirrorLayout");
    let side_sign = if mirror { -1.0 } else { 1.0 };
    let arc_rad = scene.tuning.number(manifest, "arcAngleDeg").to_radians() as f64;
    let angle_step_rad = arc_rad / 8.0;
    let rail_deg = wheel::rail_rotation_deg(tick, target, angle_step_rad, side_sign as f64) as f32;

    // Text widths and the measurement font.
    let font_scale = scene.font_scale.max(0.2);
    let font = scene.typography.font(folia_visualizer_core::core::Font::DEFAULT);
    let max_item_x = layout.center_x + layout.base_radius;
    let available = (width * 0.46)
        .min(if mirror { layout.center_x - layout.base_radius - 48.0 } else { width - max_item_x - 48.0 })
        .max(140.0);
    let active_scale = scene.tuning.number(manifest, "activeScale");
    let measure_width = available / active_scale;

    // Block heights at the focal size reserve the largest the lines will take, like the original's
    // pre-measurement; subtitle tracks reserve nothing yet (their rows are a follow-up).
    let focal_px = (28.0 * font_scale).round();
    let measure_key = |index: usize| format!("measure:{index}:{focal_px:.0}:{measure_width:.0}");
    let mut layouts = state.layouts.borrow_mut();
    let sub_font = scene.typography.subtitle_font(folia_visualizer_core::core::Font::DEFAULT);
    let sub_scale = scene.typography.subtitle_scale;
    let sub_mode = scene.typography.subtitle_mode;
    let sub_hidden = scene.typography.hide_subtitle;
    let track_height =
        |line: &folia_core::Line,
         focal: bool,
         width_px: f32,
         layouts: &mut std::collections::HashMap<String, Arc<lyrics::LineLayout>>| {
            let tracks = super::subtitle::subtitle_tracks(line, sub_mode, sub_hidden, focal, sub_scale);
            let mut total = 0.0f32;
            for track in &tracks {
                let key = format!("sub:{}:{width_px:.0}:{:.1}", track.text, track.font_px);
                let entry = layouts
                    .entry(key)
                    .or_insert_with(|| Arc::new(lyrics::layout_line(&track.text, sub_font, track.font_px, width_px)));
                total += entry.height + track.gap_em * track.font_px;
            }
            total
        };
    let heights: Vec<f32> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let key = measure_key(index);
            let entry = layouts
                .entry(key.clone())
                .or_insert_with(|| Arc::new(lyrics::layout_line(&line.text, font, focal_px, measure_width)));
            (entry.height + track_height(line, true, measure_width, &mut layouts)) * active_scale
        })
        .collect();

    let tuning_geometry = tuning::Tuning::resolve(&scene.tuning);
    let items = geometry::wheel_layout(
        lines.len(),
        target,
        0.0,
        width,
        height,
        &tuning_geometry,
        layout.base_radius * 0.06,
        Some(&heights),
    );

    let primary = scene.theme.primary;
    let accent = scene.theme.accent;
    let mix = |t: f32| folia_core::Rgb {
        r: (primary.r as f32 + (accent.r as f32 - primary.r as f32) * t).round() as u8,
        g: (primary.g as f32 + (accent.g as f32 - primary.g as f32) * t).round() as u8,
        b: (primary.b as f32 + (accent.b as f32 - primary.b as f32) * t).round() as u8,
    };
    let mut vertices: Vec<f32> = Vec::new();
    let mut atlas_guard = state.atlas.borrow_mut();
    // Clone-on-write: the 2048² pixels copy only when a new row actually packs.
    let mut atlas: Option<lyrics::Atlas> = None;
    let mut atlas_dirty = false;
    let active_index = if target.fract() == 0.0 { target as i64 } else { -1 };
    let mut hit_boxes = Vec::new();

    // Hub-view stand-up (upstream: standLyrics = hubView): lines rotate up about their
    // anchor edge to face the camera. The tilt is the camera's own depression angle.
    let stand_up = scene.tuning.flag(manifest, "hubView");
    let stand_tilt_deg = if stand_up {
        let parallax_depth = scene.tuning.number(manifest, "parallaxDepth") as f32;
        let camera_height = layout.base_radius
            * (scene.tuning.number(manifest, "hubViewHeight") as f32)
                .max(super::parallax::BALANCE_ICON_HEIGHT * parallax_depth + 0.15);
        let camera_back = layout.base_radius * scene.tuning.number(manifest, "hubViewBack") as f32;
        -((layout.lyric_ring_radius + camera_back) / camera_height).atan().to_degrees()
    } else {
        0.0
    };

    for item in &items {
        let mut opacity = wheel::line_opacity(item, rail_deg as f64, mirror) as f32;
        if stand_up {
            // 轮心视角下突出焦点句：离它越近的句子越淡 (upstream PENDOLO_STAND_SIDE_LINE_ALPHA:
            // floor 0.18, full at distance 4, closest-neighbour clamp at 1 for interludes).
            let focal = item.active && item.index as i64 == active_index;
            if !focal {
                let distance = item.distance_from_active.max(1.0);
                opacity *= (0.18 + (1.0 - 0.18) * (distance - 1.0) / 3.0).min(1.0);
            }
            // Lines near the camera plane would blow up under perspective: fade 65-75deg out.
            let unmirrored = if mirror { -rail_deg } else { rail_deg };
            let edge = ((75.0 - (item.angle_deg + unmirrored).abs()) / (75.0 - 65.0)).clamp(0.0, 1.0);
            opacity *= edge;
        }
        if opacity <= 0.01 {
            continue;
        }
        // The shockwave lens on this line: push outward from the hub and light it.
        let mut push = (0.0f32, 0.0f32);
        if let Some(wave) = wave {
            // PendoloRotatingLine measures the lens in rail space: the rail's own rotation
            // must not be applied to the lyric anchor. Only an off-hub wave origin is rotated
            // back into rail space by the inverse wheel rotation.
            let rail_rad = rail_deg.to_radians() as f32;
            let (sin, cos) = (-rail_rad).sin_cos();
            let (origin_x, origin_y) = if wave.x != 0.0 || wave.y != 0.0 {
                (wave.x * cos - wave.y * sin, wave.x * sin + wave.y * cos)
            } else {
                (0.0, 0.0)
            };
            let ax = item.x as f32 - layout.center_x - origin_x;
            let ay = item.y as f32 - layout.center_y - origin_y;
            let (px, py, light) = beatfx::line_wave(ax, ay, wave.radius, wave.band, wave.strength);
            push = (px, py);
            opacity = beatfx::lit_opacity(opacity, light);
        }
        let focal = item.active && item.index as i64 == active_index;
        let font_px = ((if focal { 28.0 } else { 22.0 }) * font_scale).round();
        let max_width = (available / item.scale).max(60.0);
        let key = format!("draw:{}:{}:{font_px:.0}:{max_width:.0}", scene.seed, item.index);
        let line = &lines[item.index];
        let entry = layouts
            .entry(key.clone())
            .or_insert_with(|| Arc::new(lyrics::layout_line(&line.text, font, font_px, max_width)))
            .clone();

        // Subtitle rows stack under the lyric inside the same block; their heights share the
        // centreing, so resolve them before the transform.
        let tracks = super::subtitle::subtitle_tracks(line, sub_mode, sub_hidden, focal, sub_scale);
        let mut track_layouts: Vec<(super::subtitle::SubtitleTrackSpec, Arc<lyrics::LineLayout>, f32)> = Vec::new();
        let mut track_y = entry.height;
        let mut block_height = entry.height;
        for track in tracks {
            let gap = track.gap_em * track.font_px;
            track_y += gap;
            let key = format!("sub:{}:{max_width:.0}:{:.1}", track.text, track.font_px);
            let layout_entry = layouts
                .entry(key)
                .or_insert_with(|| Arc::new(lyrics::layout_line(&track.text, sub_font, track.font_px, max_width)))
                .clone();
            block_height = track_y + layout_entry.height;
            track_layouts.push((track, layout_entry, track_y));
            track_y = block_height;
        }

        let hit_width_pre = track_layouts.iter().fold(entry.width, |width, (_, layout, _)| width.max(layout.width));
        let vertex_start = vertices.len();
        let mut transform = if stand_up {
            // Stand-up emission is the centred+scaled line-local frame only; the 3D chain
            // (rotateX, rotate, anchor, rail) applies per vertex afterwards because it
            // carries vertices off the dial plane, which an affine cannot express.
            let s = item.scale;
            let w = hit_width_pre.max(1.0);
            let h = block_height.max(1.0);
            wheel::Affine {
                a: s,
                b: 0.0,
                c: 0.0,
                d: s,
                e: if mirror { w - w / 2.0 * s } else { -w / 2.0 * s },
                f: h / 2.0 * (1.0 - s),
            }
        } else {
            wheel::line_transform(
                item,
                rail_deg,
                side_sign,
                layout.center_x,
                layout.center_y,
                if mirror { entry.width } else { 0.0 },
                block_height,
            )
        };
        if !stand_up {
            transform.e += push.0;
            transform.f += push.1;
        }
        let hit_width = hit_width_pre;
        hit_boxes.push(wheel::HitBox {
            index: item.index,
            transform,
            width: hit_width.max(1.0),
            height: block_height.max(1.0),
        });
        let timings = lyrics::line_timings(line);
        let playback_active = focal && current >= 0 && item.index as i64 == current;
        let chorus = motion::chorus_presentation(line.is_chorus, playback_active, &profile);
        let fill_rgb = mix(chorus.accent_mix as f32);
        let word_ranges =
            if focal { folia_core::word_color_ranges(&line.text, &scene.theme.word_colors) } else { Vec::new() };
        let palette = color_runs::palette(fill_rgb, &word_ranges);
        let grapheme_colors = color_runs::grapheme_color_indices(&line.text, &word_ranges, &palette);

        for (row_index, row) in entry.rows.iter().enumerate() {
            let row_text = &line.text[row.start..row.end.min(line.text.len())];
            let row_key = format!("{key}:{row_index}");
            if focal {
                emit_row_pass(
                    &mut vertices,
                    &atlas_guard,
                    &mut atlas,
                    &mut atlas_dirty,
                    &transform,
                    row.y,
                    0.0,
                    row_text,
                    font,
                    font_px,
                    &row_key,
                    primary,
                    0.52 * opacity,
                    None,
                    RowRaster::Crisp,
                );
                if lyrics::fill_visible(row, &timings, line.end, time) {
                    let fill_css = lyrics::fill_width(row, &timings, line.end, time);
                    if chorus.active && chorus.glow > 0.0 {
                        let multiplier = chorus.glow as f32;
                        let padding = (font_px * 0.7 * multiplier + 10.0).ceil();
                        for (radius, rgb, alpha) in [
                            ((font_px * 0.3 * multiplier).round(), fill_rgb, 0.72),
                            ((font_px * 0.62 * multiplier).round(), accent, 0.28),
                        ] {
                            if radius <= 0.0 {
                                continue;
                            }
                            let glow_key = format!("{row_key}:glow:{radius:.0}:{padding:.0}");
                            emit_row_pass(
                                &mut vertices,
                                &atlas_guard,
                                &mut atlas,
                                &mut atlas_dirty,
                                &transform,
                                row.y,
                                0.0,
                                row_text,
                                font,
                                font_px,
                                &glow_key,
                                rgb,
                                alpha * opacity,
                                Some(fill_css),
                                RowRaster::Glow { padding, sigma: radius },
                            );
                        }
                    }
                    let runs = color_runs::build_color_runs(row_text, row.grapheme_start, |index| {
                        grapheme_colors.get(index).copied().unwrap_or(0)
                    });
                    for run in runs {
                        let local = run.start.saturating_sub(row.grapheme_start);
                        let x = row.offsets.get(local).copied().unwrap_or(0.0);
                        let run_key = format!("{row_key}:run:{local}:{}", run.len);
                        emit_row_pass(
                            &mut vertices,
                            &atlas_guard,
                            &mut atlas,
                            &mut atlas_dirty,
                            &transform,
                            row.y,
                            x,
                            &run.text,
                            font,
                            font_px,
                            &run_key,
                            palette.get(run.color_index).copied().unwrap_or(fill_rgb),
                            opacity,
                            Some(fill_css),
                            RowRaster::Crisp,
                        );
                    }
                }
            } else {
                emit_row_pass(
                    &mut vertices,
                    &atlas_guard,
                    &mut atlas,
                    &mut atlas_dirty,
                    &transform,
                    row.y,
                    0.0,
                    row_text,
                    font,
                    font_px,
                    &row_key,
                    primary,
                    0.75 * opacity,
                    None,
                    RowRaster::Crisp,
                );
            }
        }

        // Subtitle rows: secondary colour, focal rows full, idle rows dimmed to 0.6 like the original.
        let secondary = scene.theme.secondary;
        for (track, layout_entry, track_top) in &track_layouts {
            let dim = if focal { 1.0 } else { 0.6 };
            let alpha = track.opacity_factor * dim * opacity;
            if alpha <= 0.005 {
                continue;
            }
            for (row_index, row) in layout_entry.rows.iter().enumerate() {
                let row_text = &track.text[row.start..row.end.min(track.text.len())];
                let row_key = format!("sub:{}:{row_index}:{:.1}:{max_width:.0}", track.text, track.font_px);
                emit_row_pass(
                    &mut vertices,
                    &atlas_guard,
                    &mut atlas,
                    &mut atlas_dirty,
                    &transform,
                    track_top + row.y,
                    0.0,
                    row_text,
                    sub_font,
                    track.font_px,
                    &row_key,
                    secondary,
                    alpha,
                    None,
                    RowRaster::Crisp,
                );
            }
        }
        if stand_up {
            // The stand-up chain per vertex (upstream PendoloRotatingLine + the nesting in
            // VisualizerPendolo): rotateX about the anchor edge first, then the in-plane
            // rotation that undoes the rail and faces the camera, then the anchor position
            // in rail space with the lens push, then the rail's own rotation about the hub.
            // z is positive toward the viewer and becomes the vertex's projection height.
            let theta = stand_tilt_deg.to_radians();
            let phi = (side_sign * 90.0 - rail_deg).to_radians();
            let (sin_t, cos_t) = theta.sin_cos();
            let (sin_p, cos_p) = phi.sin_cos();
            let rail_rad = rail_deg.to_radians();
            let (sin_r, cos_r) = rail_rad.sin_cos();
            let ax = item.x as f32 + push.0;
            let ay = item.y as f32 + push.1;
            for vertex in vertices[vertex_start..].chunks_exact_mut(12) {
                let lx = vertex[0];
                let ly = vertex[1];
                let y1 = ly * cos_t;
                let z = ly * sin_t;
                let x2 = lx * cos_p - y1 * sin_p;
                let y2 = lx * sin_p + y1 * cos_p;
                let x3 = ax + x2 - layout.center_x;
                let y3 = ay + y2 - layout.center_y;
                vertex[0] = layout.center_x + x3 * cos_r - y3 * sin_r;
                vertex[1] = layout.center_y + x3 * sin_r + y3 * cos_r;
                vertex[11] = z;
            }
        }
    }
    drop(layouts);
    if !scene.preview && scene.stage.is_none() {
        crate::hits::publish_pendolo(&hit_boxes);
    }
    *state.hits.borrow_mut() = hit_boxes;

    if vertices.is_empty() {
        return None;
    }
    if atlas_dirty {
        if let Some(working) = atlas {
            *atlas_guard = Arc::new(working);
        }
    }
    let vertex_count = (vertices.len() / 12) as u32;
    Some(gpu::LyricFrame {
        vertices,
        vertex_count,
        atlas: Arc::clone(&atlas_guard),
        resolution: [width, height],
        proj_on: 0.0,
        layer_height: 0.0,
        hub: [0.0; 2],
        shift: [0.0; 2],
        breath: 1.0,
        inv_focal: 0.0,
        lift: [0.0; 3],
        proj: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
    })
}

/// The drumhead's whole-face transform applied to the emitted lyric quads: positions scale
/// about the hub by the kick breath, then translate by the shake/tilt offset (upstream: one CSS
/// transform on the wrapper, so glyph quads zoom exactly like the mesh does).
fn apply_face_transform(
    mut frame: gpu::LyricFrame,
    hub_x: f32,
    hub_y: f32,
    shift_x: f32,
    shift_y: f32,
    breath: f32,
    active: bool,
) -> gpu::LyricFrame {
    if !active {
        return frame;
    }
    for vertex in frame.vertices.chunks_exact_mut(12) {
        vertex[0] = hub_x + (vertex[0] - hub_x) * breath + shift_x;
        vertex[1] = hub_y + (vertex[1] - hub_y) * breath + shift_y;
    }
    frame
}

#[derive(Clone, Copy)]
enum RowRaster {
    Crisp,
    Glow { padding: f32, sigma: f32 },
}

/// Emit one row pass: rasterize-and-pack on first use, then the affine-transformed quad with
/// the fill mask in texels (`fill_css` in row text px; None draws the whole row unmasked).
#[allow(clippy::too_many_arguments)]
fn emit_row_pass(
    vertices: &mut Vec<f32>,
    published: &Arc<lyrics::Atlas>,
    working: &mut Option<lyrics::Atlas>,
    dirty: &mut bool,
    transform: &wheel::Affine,
    row_y: f32,
    x_offset: f32,
    row_text: &str,
    font: folia_visualizer_core::core::Font,
    font_px: f32,
    row_key: &str,
    rgb: folia_core::Rgb,
    alpha: f32,
    fill_css: Option<f32>,
    raster: RowRaster,
) {
    if row_text.trim().is_empty() {
        return;
    }
    let slot = match published.slot(row_key) {
        Some(slot) => Some(slot),
        None => {
            let working = working.get_or_insert_with(|| (**published).clone());
            let (w, h, data, ox, oy) = match raster {
                RowRaster::Crisp => lyrics::rasterize_row(row_text, font, font_px),
                RowRaster::Glow { padding, sigma } => {
                    lyrics::rasterize_row_glow(row_text, font, font_px, padding, sigma)
                }
            };
            if w == 0 {
                None
            } else {
                let packed = working.pack(row_key, w, h, &data, ox, oy);
                if packed.is_some() {
                    *dirty = true;
                }
                packed
            }
        }
    };
    let Some(slot) = slot else { return };

    let inv_atlas = 1.0 / lyrics::ATLAS_SIZE as f32;
    let bw = slot.width as f32 / lyrics::RASTER_SCALE;
    let bh = slot.height as f32 / lyrics::RASTER_SCALE;
    let x0 = x_offset + slot.origin_x;
    let y0 = row_y + slot.origin_y;
    let x1 = x0 + bw;
    let y1 = y0 + bh;
    let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
    let screen: Vec<(f32, f32)> = corners.iter().map(|&(x, y)| transform.apply(x, y)).collect();
    let u0 = slot.x as f32 * inv_atlas;
    let v0 = slot.y as f32 * inv_atlas;
    let u1 = (slot.x + slot.width) as f32 * inv_atlas;
    let v1 = (slot.y + slot.height) as f32 * inv_atlas;
    let uvs = [(u0, v0), (u1, v0), (u0, v1), (u1, v1)];
    let locals = [0.0f32, slot.width as f32, 0.0, slot.width as f32];
    let soft_texels = (font_px * 0.42).clamp(8.0, 16.0) * lyrics::RASTER_SCALE;
    let fill_texels = fill_css.map_or(1e9, |css| (css - x_offset - slot.origin_x) * lyrics::RASTER_SCALE);
    let r = rgb.r as f32 / 255.0;
    let g = rgb.g as f32 / 255.0;
    let b = rgb.b as f32 / 255.0;
    // Quad vertex order: tl tr bl / tr br bl.
    for &vertex in &[0usize, 1, 2, 1, 3, 2] {
        let (sx, sy) = screen[vertex];
        let (u, v) = uvs[vertex];
        vertices.extend_from_slice(&[sx, sy, u, v, r, g, b, alpha, locals[vertex], fill_texels, soft_texels, 0.0]);
    }
}
