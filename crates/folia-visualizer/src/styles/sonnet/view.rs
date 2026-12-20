// Sonnet's iced integration: the deterministic program compiled once per song, scenes built
// per paragraph, each frame posed and emitted as glyph sprites plus backdrop strokes.
// v1 renders text and the backdrop; motion graphics, guides, frame decor and the post-process
// chain follow — see porting/pi-styles-breakdown.md.
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::mouse;
use folia_visualizer_core::core::{Rectangle, Size};

use folia_render::glyphs::{Batch, Mark, Sprite};
use folia_render_text::glyphs::shape;

use crate::Scene;

use super::frame::{self, ShotTracking};
use super::gpu;
use super::program;
use super::scene::{self, Scene as DataScene, SceneGlyph};
use super::typography::Measurer;

/// Per-widget caches: the compiled program, built scenes, the measurement cache and shaping.
pub struct ViewState {
    program: RefCell<Option<Arc<super::types::Program>>>,
    program_key: RefCell<String>,
    scenes: RefCell<HashMap<String, Arc<DataScene>>>,
    measurer: RefCell<Measurer>,
    shaped: RefCell<HashMap<String, Arc<folia_render::glyphs::Shaped>>>,
    tracking: RefCell<HashMap<(String, usize), Arc<ShotTracking>>>,
    batch: Batch,
    glow_batch: Batch,
    poster_batch: Batch,
    /// The beat-FX line flash's smoothed treble level — attack-fast release-slow, held in the
    /// widget state exactly like the original reader's closure variable.
    smoothed_treble: std::cell::Cell<f32>,
    /// Per-shot smoothed icon breathing level, keyed by scene allocation + shot index because
    /// the original closure belongs to each built shot container.
    smoothed_icon_audio: RefCell<HashMap<(usize, usize), f64>>,
    /// The persistent smart-beat wall clock; seek semantics live here, not in a timeline scan.
    beat_clock: RefCell<crate::beat_clock::BeatClock>,
    pub owner: Arc<AtomicBool>,
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            program: RefCell::new(None),
            program_key: RefCell::new(String::new()),
            scenes: RefCell::new(HashMap::new()),
            measurer: RefCell::new(Measurer::new()),
            shaped: RefCell::new(HashMap::new()),
            tracking: RefCell::new(HashMap::new()),
            batch: Batch::default(),
            glow_batch: Batch::default(),
            poster_batch: Batch::default(),
            smoothed_treble: std::cell::Cell::new(0.0),
            smoothed_icon_audio: RefCell::new(HashMap::new()),
            beat_clock: RefCell::new(crate::beat_clock::BeatClock::default()),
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

impl<Message> vcore::primitive::Program<Message> for View<'_, Message> {
    type State = ViewState;
    type Primitive = gpu::Primitive;

    fn draw(&self, state: &Self::State, _cursor: mouse::Cursor, bounds: Rectangle) -> Self::Primitive {
        gpu::Primitive { frame: compose(&self.scene, state, bounds.size()), owner: Arc::downgrade(&state.owner) }
    }
}

fn theme_rgb(color: folia_core::Rgb) -> [f32; 3] {
    [color.r as f32 / 255.0, color.g as f32 / 255.0, color.b as f32 / 255.0]
}

/// Shape one grapheme once per (text, size, weight); shaping is the expensive part and the
/// cache is hit every frame after the first.
fn shaped_glyph(state: &ViewState, text: &str, size: f32, weight: u16) -> Arc<folia_render::glyphs::Shaped> {
    let key = format!("{text}|{size:.1}|{weight}");
    if let Some(hit) = state.shaped.borrow().get(&key) {
        return hit.clone();
    }
    let iced_weight = match weight {
        0..=150 => folia_visualizer_core::core::font::Weight::Thin,
        151..=250 => folia_visualizer_core::core::font::Weight::ExtraLight,
        251..=350 => folia_visualizer_core::core::font::Weight::Light,
        351..=450 => folia_visualizer_core::core::font::Weight::Normal,
        451..=550 => folia_visualizer_core::core::font::Weight::Medium,
        551..=650 => folia_visualizer_core::core::font::Weight::Semibold,
        651..=750 => folia_visualizer_core::core::font::Weight::Bold,
        751..=850 => folia_visualizer_core::core::font::Weight::ExtraBold,
        _ => folia_visualizer_core::core::font::Weight::Black,
    };
    let font = folia_visualizer_core::core::Font { weight: iced_weight, ..folia_visualizer_core::core::Font::DEFAULT };
    let shaped = Arc::new(shape(text, size, font));
    state.shaped.borrow_mut().insert(key, shaped.clone());
    shaped
}

/// The staggered growth progress of the shot's motion graphics: linear over the draw
/// duration (never shorter than a second, finishing by the last word onset but never before
/// 95% of the shot), exactly as the original resolves targetFinishTime in updateTime.
fn growth_progress(shot: &scene::SceneShot, time: f64) -> f64 {
    let duration = shot.end_time - shot.start_time;
    let target_finish = shot.last_cue_time.max(shot.start_time + duration * 0.95).min(shot.end_time);
    let draw_duration = (target_finish - shot.start_time).max(1.0);
    ((time - shot.start_time) / draw_duration).clamp(0.0, 1.0)
}

/// Emits one growth-animated mesh into the frame buffer: each command reveals on its own
/// golden-ratio stagger window — strokes by vertex prefix (the tessellation runs along the
/// path, so a triangle-aligned prefix is the partial draw the original cuts exact), fills by
/// alpha ramp over the first half of their window. `transform` poses shot-local into NDC.
#[allow(clippy::too_many_arguments)]
fn emit_growth_mesh(
    mesh: &mut Vec<f32>,
    _vertices: &[f32],
    commands: &[super::mgart::CmdMeta],
    progress: f64,
    width: f64,
    height: f64,
    transform: impl Fn(f32, f32) -> (f32, f32),
    layer_alpha: f32,
) {
    for command in commands {
        let local_raw = ((progress - f64::from(command.delay)) / f64::from(command.span).max(0.0001)).clamp(0.0, 1.0);
        if local_raw <= 0.0 {
            continue;
        }
        // Cubic ease-out inside the window, the original's localProgress.
        let eased = 1.0 - (1.0 - local_raw).powi(3);
        // Fills ramp alpha over the first half of the window; strokes keep theirs.
        let alpha_scale = if command.is_stroke { 1.0 } else { 1.0 - (1.0 - (local_raw * 2.0).min(1.0)).powi(3) };
        let clipped = super::mgart::tessellate_growth_command(command, eased as f32);
        for vertex in clipped.chunks_exact(6) {
            let (ndc_x, ndc_y) = transform(vertex[0], vertex[1]);
            mesh.push(ndc_x);
            mesh.push(ndc_y);
            mesh.push(vertex[2]);
            mesh.push(vertex[3]);
            mesh.push(vertex[4]);
            mesh.push(vertex[5] * alpha_scale as f32 * layer_alpha);
        }
    }
}

/// Poses vertices of the live particle decor layer into the mesh: damped camera-scale depth,
/// independent swim rotation, reduced translation parallax, then the shot container transform.
#[allow(clippy::too_many_arguments)]
fn emit_decor_vertices(
    mesh: &mut Vec<f32>,
    vertices: &[f32],
    width: f64,
    height: f64,
    pose: &frame::CameraPose,
    particle_scale: f64,
    swim: f64,
    parallax_x: f64,
    parallax_y: f64,
    layer_alpha: f32,
) {
    let (coss, sins) = (swim.cos(), swim.sin());
    let (cosr, sinr) = (pose.rotation.cos(), pose.rotation.sin());
    for vertex in vertices.chunks_exact(6) {
        let vx = f64::from(vertex[0]) * particle_scale;
        let vy = f64::from(vertex[1]) * particle_scale;
        let sx = vx * coss - vy * sins + parallax_x;
        let sy = vx * sins + vy * coss + parallax_y;
        let local_x = (sx - pose.pivot_x) * pose.scale;
        let local_y = (sy - pose.pivot_y) * pose.scale;
        let x = pose.x + local_x * cosr - local_y * sinr;
        let y = pose.y + local_x * sinr + local_y * cosr;
        mesh.push((x / width * 2.0 - 1.0) as f32);
        mesh.push((1.0 - y / height * 2.0) as f32);
        mesh.push(vertex[2]);
        mesh.push(vertex[3]);
        mesh.push(vertex[4]);
        mesh.push(vertex[5] * layer_alpha);
    }
}

/// resolveSonnetPostProcessProfile's chain amounts: the master opt-in switch gates every pass,
/// grain and contrast scale down by their profile factors, the rest ride their sliders raw.
fn post_amounts(scene: &Scene, manifest: crate::tuning::Manifest, scene_seed: u32) -> gpu::Post {
    if scene.static_mode
        || scene.tuning.flag(manifest, "showOnlyText")
        || !scene.tuning.flag(manifest, "postProcessEnabled")
    {
        return gpu::Post::default();
    }
    gpu::Post {
        lens_distortion: scene.tuning.number(manifest, "postProcessLensDistortion"),
        lens_dispersion: scene.tuning.number(manifest, "postProcessLensDispersion"),
        grain: scene.tuning.number(manifest, "postProcessGrain") * 0.35,
        contrast: scene.tuning.number(manifest, "postProcessContrast") * 0.5,
        rgb_shift: scene.tuning.number(manifest, "postProcessRgbShift"),
        halftone: scene.tuning.number(manifest, "postProcessHalftone"),
        vignette: scene.tuning.number(manifest, "postProcessVignette"),
        grain_seed: (scene_seed % 10000) as f32 / 10000.0,
    }
}

/// Compose one frame: active paragraph and shot, camera pose, glyph sprites, backdrop strokes.
/// Public for the offscreen harness.
pub fn compose(scene: &Scene, state: &ViewState, size: Size) -> gpu::Frame {
    let width = size.width.max(1.0) as f64;
    let height = size.height.max(1.0) as f64;
    let time = scene.time.max(0.0);
    // The deterministic program: compiled once per song (seed + lyrics identity).
    let key = format!("{}:{}", scene.seed, scene.lyrics.lines.len());
    if *state.program_key.borrow() != key {
        *state.program.borrow_mut() = Some(Arc::new(program::compile(&scene.lyrics.lines, scene.seed)));
        *state.program_key.borrow_mut() = key;
        state.scenes.borrow_mut().clear();
        state.tracking.borrow_mut().clear();
    }
    let program = state.program.borrow().clone().expect("just compiled");
    // sonnetSceneFrame.ts: in the inter-shot gaps the last-started paragraph stays active;
    // only a time before the first paragraph or after the final end falls back by direction.
    let paragraph_index = program::paragraph_index_at(&program, time);
    let Some((paragraph_index, paragraph)) =
        program.paragraphs.get(paragraph_index).map(|paragraph| (paragraph_index, paragraph))
    else {
        return gpu::Frame {
            glyphs: state.batch.clone(),
            glow: state.glow_batch.clone(),
            glow_blur: 0.0,
            mesh: Vec::new(),
            clear: {
                let c = theme_rgb(scene.theme.background);
                [c[0], c[1], c[2], 1.0]
            },
            transparent: scene.transparent,
            resolution: [size.width, size.height],
            texture_resolution: scene.tuning.number(super::tuning::manifest(), "textureResolution"),
            composite: gpu::Composite::default(),
            post: gpu::Post::default(),
            poster_mesh: Vec::new(),
            poster_glyphs: state.poster_batch.clone(),
        };
    };
    let manifest = super::tuning::manifest();
    let scene_seed = crate::seed_hash::hash_seed(&format!("{}:{}", scene.seed, paragraph.id));
    // The original credits begin at the compiled final paragraph end, which can extend beyond
    // the raw final lyric line end through the paragraph layout hold.
    let final_end = program.paragraphs.last().map_or(0.0, |final_paragraph| final_paragraph.end_time);
    let paragraph_id = paragraph.id.clone();
    let scene_key = format!(
        "{}|{:?}|{:?}|{:?}",
        paragraph_id, scene.theme.font_style, scene.theme.font_weight, scene.theme.font_family
    );
    let data_scene = {
        let cached = state.scenes.borrow().get(&scene_key).cloned();
        cached.unwrap_or_else(|| {
            let mut measurer = state.measurer.borrow_mut();
            let built = Arc::new(scene::build_scene(
                &mut measurer,
                paragraph,
                scene.seed,
                width,
                height,
                scene.theme,
                scene.theme.font_weight,
                f64::from(scene.font_scale),
                f64::from(scene.tuning.number(manifest, "mgDensity")),
                scene.theme.intensity,
            ));
            state.scenes.borrow_mut().insert(scene_key.clone(), built.clone());
            built
        })
    };
    // Fill the sprite batches.
    let mut sprites = state.batch.lock();
    sprites.clear();
    let mut glow = state.glow_batch.lock();
    glow.clear();
    let wall_ms = crate::clock::wall_ms();
    let heard = (!scene.paused).then_some(scene.smart_beat.heard);
    let clock_frame = state.beat_clock.borrow_mut().step(scene.seed, scene.smart_beat.beats, heard, wall_ms);
    let fx = beat_fx(scene, &clock_frame);
    let mesh = emit_frame(scene, state, &scene_key, &data_scene, time, width, height, &mut sprites, &mut glow, fx);
    // The credits poster rides above the defocused scene, drawn in the post-composite pass —
    // its own mesh and batch, never touched by the lyric blur/fade.
    let mut poster_mesh = Vec::new();
    {
        let mut poster_sprites = state.poster_batch.lock();
        poster_sprites.clear();
        let credits = super::credits::resolve_credits_frame(time, final_end);
        if credits.active && !scene.tuning.flag(manifest, "showOnlyText") {
            emit_credits_poster(scene, state, &mut poster_mesh, &mut poster_sprites, width, height, &credits);
        }
        drop(poster_sprites);
    }
    drop(glow);
    drop(sprites);
    let bg = theme_rgb(scene.theme.background);
    // The transition this frame is posed with: shot-boundary transitions win over the
    // paragraph's own enter/exit, exactly like the original's scene frame decision.
    let transitions_enabled = scene.tuning.flag(manifest, "enableTransitions") && !scene.static_mode;
    let shot_index = frame::active_shot_index(&data_scene, time);
    let transition = super::transitions::scene_transition_frame(
        scene.seed,
        &program.paragraphs,
        paragraph_index,
        &paragraph.shots,
        shot_index,
        time,
        transitions_enabled,
    );
    let motion_scale = super::motion::animation_scale(scene.theme.intensity) as f32;
    let transition_glitch = transition.glitch as f32 * motion_scale;
    let transition_seed = transition.glitch_seed as f32;
    let (glitch, glitch_seed) = match fx {
        Some(fx) if fx.tear as f32 > transition_glitch => (fx.tear as f32, fx.tear_seed as f32),
        _ => (transition_glitch, transition_seed),
    };
    let post = post_amounts(scene, manifest, scene_seed);
    gpu::Frame {
        poster_mesh,
        poster_glyphs: state.poster_batch.clone(),
        post,
        glyphs: state.batch.clone(),
        glow: state.glow_batch.clone(),
        mesh,
        clear: [bg[0], bg[1], bg[2], 1.0],
        transparent: scene.transparent,
        resolution: [size.width, size.height],
        texture_resolution: scene.tuning.number(manifest, "textureResolution"),
        glow_blur: {
            let shot_index = frame::active_shot_index(&data_scene, time);
            let dominant = data_scene
                .shots
                .get(shot_index)
                .map(|shot| {
                    shot.segments
                        .iter()
                        .filter(|segment| super::roles::is_emphasis(segment.role))
                        .map(|segment| segment.font_size)
                        .fold(0.0f64, f64::max)
                })
                .unwrap_or(0.0);
            (12.0f64).max(dominant * 0.18) as f32
        },
        composite: {
            // sonnetCredits: after the final lyric the scene defocuses — alpha out, blur in —
            // while the poster rises. Multiplies whatever the transition poses.
            let credits = super::credits::resolve_credits_frame(time, final_end);
            let credits_enabled = !scene.tuning.flag(manifest, "showOnlyText");
            gpu::Composite {
                alpha: transition.alpha as f32 * if credits_enabled { credits.lyric_alpha as f32 } else { 1.0 },
                blur: transition.blur as f32 * motion_scale
                    + if credits_enabled { credits.lyric_blur as f32 } else { 0.0 },
                glitch,
                glitch_seed,
                scale: transition.scale as f32,
                x: transition.x as f32,
                y: transition.y as f32,
            }
        },
    }
}

/// buildSonnetCreditsPoster: the fixed print layout — geometry blocks into the mesh, the
/// artist/title/album lines as sprites, all in viewport space under the poster transform
/// (pivot at the viewport centre, slight scale-up and rise). Greedy word wrap; letterspacing
/// is approximated by per-glyph index spreading, documented in the breakdown.
#[allow(clippy::too_many_arguments)]
fn emit_credits_poster(
    scene: &Scene,
    state: &ViewState,
    mesh: &mut Vec<f32>,
    sprites: &mut Vec<Sprite>,
    width: f64,
    height: f64,
    credits: &super::credits::CreditsFrame,
) {
    // The scene fields win, but empty player metadata falls back to the lyrics file's own —
    // the original credits read the song metadata, and lyric files carry it too.
    let title = if scene.title.trim().is_empty() {
        scene.lyrics.title.as_deref().unwrap_or("").trim()
    } else {
        scene.title.trim()
    };
    let artist = if scene.artist.trim().is_empty() {
        scene.lyrics.artist.as_deref().unwrap_or("").trim()
    } else {
        scene.artist.trim()
    };
    let album = if scene.album.trim().is_empty() { "" } else { scene.album.trim() };
    if !super::credits::has_metadata(title, artist, album) || credits.poster_alpha <= 0.0 {
        return;
    }
    let geo = super::credits::poster_geometry(width, height, f64::from(scene.font_scale));
    let alpha = credits.poster_alpha as f32;
    let cx = width / 2.0;
    let cy = height / 2.0;
    let scale = credits.poster_scale;
    let rise = credits.poster_offset_y * height;
    // Viewport point -> poster-transformed NDC.
    let transform = move |x: f64, y: f64| {
        let px = cx + (x - cx) * scale;
        let py = cy + (y - cy) * scale + rise;
        ((px / width * 2.0 - 1.0) as f32, (1.0 - py / height * 2.0) as f32)
    };
    let accent = theme_rgb(scene.theme.accent);
    let primary = theme_rgb(scene.theme.primary);
    let secondary = theme_rgb(scene.theme.secondary);
    // Geometry blocks: accent bar, vertical hairline, secondary block, bottom rule.
    let mut graphics = super::mgart::Graphics::new();
    let (bx, by, bw, bh) = geo.accent_bar;
    graphics.rect_fill(bx as f32, by as f32, bw as f32, bh as f32, accent, 0.95);
    let (hx, hy, hw, hh) = geo.hairline;
    graphics.rect_fill(hx as f32, hy as f32, hw as f32, hh as f32, primary, 0.22);
    let (sx, sy, sw, sh) = geo.side_block;
    graphics.rect_fill(sx as f32, sy as f32, sw as f32, sh as f32, secondary, 0.32);
    let (rx0, rx1, ry) = geo.bottom_rule;
    graphics.line(rx0 as f32, ry as f32, rx1 as f32, ry as f32, primary, 1.0, 0.36);
    for vertex in graphics.vertices.chunks_exact(6) {
        let (nx, ny) = transform(f64::from(vertex[0]), f64::from(vertex[1]));
        mesh.push(nx);
        mesh.push(ny);
        mesh.push(vertex[2]);
        mesh.push(vertex[3]);
        mesh.push(vertex[4]);
        mesh.push(vertex[5] * alpha);
    }
    // Text lines. Word wrap is greedy over shaped word widths; letterspacing spreads glyphs
    // by cluster index — close to the original at these small sizes.
    let emit_line = |sprites: &mut Vec<Sprite>,
                     text: &str,
                     x: f64,
                     y: f64,
                     size: f64,
                     weight: u16,
                     color: [f32; 3],
                     letterspacing: f64,
                     wrap_width: f64,
                     line_height: f64| {
        if text.is_empty() {
            return;
        }
        let space_width = {
            let shaped = shaped_glyph(state, " ", size as f32, weight);
            f64::from(shaped.width)
        };
        // Greedy wrap into lines.
        let mut lines: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut current_width = 0.0f64;
        for word in text.split_whitespace() {
            let word_width = f64::from(shaped_glyph(state, word, size as f32, weight).width)
                + letterspacing * word.chars().count() as f64;
            let needed = if current.is_empty() { word_width } else { current_width + space_width + word_width };
            if !current.is_empty() && needed > wrap_width {
                lines.push(std::mem::take(&mut current));
                current_width = 0.0;
            }
            if !current.is_empty() {
                current.push(' ');
                current_width += space_width;
            }
            current.push_str(word);
            current_width += word_width;
        }
        if !current.is_empty() {
            lines.push(current);
        }
        for (line_index, line) in lines.iter().enumerate() {
            let shaped = shaped_glyph(state, line, size as f32, weight);
            let line_x = x;
            let line_y = y + line_index as f64 * line_height;
            // Anchor carries the line origin through the poster transform; pen carries the
            // in-line glyph position so the axes matrix scales it like the original's
            // container scaling. Translation (the rise) lives in the anchor only.
            let (nx, ny) = transform(line_x, line_y);
            let anchor_x = (f64::from(nx) + 1.0) / 2.0 * width;
            let anchor_y = (1.0 - f64::from(ny)) / 2.0 * height;
            for shaped_glyph in shaped.glyphs.iter() {
                // Cluster-order letterspacing approximation.
                let spread = letterspacing * shaped_glyph.cluster as f64;
                sprites.push(Sprite {
                    mark: Mark::Glyph { glyph: *shaped_glyph, size: size as f32, outline: 0.0, max_scale: 2.0 },
                    anchor: [anchor_x as f32, anchor_y as f32],
                    pen: [shaped_glyph.x + spread as f32, shaped.baseline + shaped_glyph.y],
                    axes: [scale as f32, 0.0, 0.0, scale as f32],
                    color: [color[0], color[1], color[2], alpha],
                });
            }
        }
    };
    if !artist.is_empty() {
        emit_line(
            sprites,
            &artist.to_uppercase(),
            geo.left + 20.0,
            geo.artist_y,
            geo.detail_size,
            500,
            accent,
            (2.0f64).max(geo.detail_size * 0.18),
            geo.content_width * 0.72,
            geo.detail_size * 1.3,
        );
    }
    if !title.is_empty() {
        emit_line(
            sprites,
            title,
            geo.left + 16.0,
            geo.title_y,
            geo.title_size,
            700,
            primary,
            -(0.5f64).max(geo.title_size * 0.018),
            geo.content_width * 0.88,
            geo.title_size * 0.92,
        );
    }
    if !album.is_empty() {
        emit_line(
            sprites,
            &format!("— {album}"),
            geo.left + 18.0,
            geo.album_y,
            geo.detail_size * 0.92,
            500,
            secondary,
            (1.0f64).max(geo.detail_size * 0.1),
            geo.content_width * 0.72,
            geo.detail_size * 1.2,
        );
    }
}

/// The beat FX frame for this stepped wall-clock state, or None while the track carries no beats —
/// the original keeps its original code path until the analysis lands, and so do we. Pause does not
/// disable the reader: the envelopes decay on the wall clock, while the treble target is silenced.
fn beat_fx(scene: &Scene, clock: &crate::beat_clock::Frame) -> Option<super::beatfx::BeatFxFrame> {
    if scene.static_mode {
        return None;
    }
    let wall_time =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    super::beatfx::beat_fx_clock_frame(clock, wall_time, scene.smart_beat.lens_tear_strength, true)
}

/// The frame's sprite emission: backdrop strokes into the mesh, glyphs into the batch.
/// Returns the mesh vertices.
fn emit_frame(
    scene: &Scene,
    state: &ViewState,
    scene_key: &str,
    data: &DataScene,
    time: f64,
    width: f64,
    height: f64,
    sprites: &mut Vec<Sprite>,
    glow: &mut Vec<Sprite>,
    fx: Option<super::beatfx::BeatFxFrame>,
) -> Vec<f32> {
    let mut mesh = Vec::new();
    let manifest = super::tuning::manifest();
    let show_only_text = scene.tuning.flag(manifest, "showOnlyText");
    let show_decorations = scene.tuning.flag(manifest, "showGiantDecorativeText");
    // Backdrop strokes as thin quads in NDC (the mesh shader takes pre-scaled positions).
    // In the original the transparent-background switch affects only the opaque fill, not the
    // background MG strokes; showOnlyText is the switch that strips them.
    let ndc = |x: f64, y: f64| [(x / width * 2.0 - 1.0) as f32, (1.0 - y / height * 2.0) as f32];
    if scene.tuning.flag(manifest, "showBackgroundMg") && !show_only_text {
        let secondary = theme_rgb(scene.theme.secondary);
        let accent = theme_rgb(scene.theme.accent);
        for stroke in &data.backdrop {
            let color = if stroke.accent { accent } else { secondary };
            let (x0, y0) = (stroke.x, stroke.y - stroke.width / 2.0);
            let (x1, y1) = ((stroke.x + stroke.length).min(width), stroke.y + stroke.width / 2.0);
            let rgba = [color[0], color[1], color[2], stroke.alpha as f32];
            let a = ndc(x0, y0);
            let b = ndc(x1, y0);
            let c = ndc(x1, y1);
            let d = ndc(x0, y1);
            for (p, q, r) in [(a, b, c), (a, c, d)] {
                for vertex in [p, q, r] {
                    mesh.push(vertex[0]);
                    mesh.push(vertex[1]);
                    mesh.extend_from_slice(&rgba);
                }
            }
        }
    }
    // Active shot and its camera pose.
    let shot_index = frame::active_shot_index(data, time);
    let Some(shot) = data.shots.get(shot_index) else { return mesh };
    let tracking = {
        let mut cache = state.tracking.borrow_mut();
        // Upstream keys this cache by the ShotView object. The shot index alone
        // collides across paragraphs (every paragraph has a shot 0), reusing
        // segment indexes against a differently shaped shot and panicking.
        cache.entry((scene_key.to_owned(), shot_index)).or_insert_with(|| Arc::new(frame::resolve_tracking(shot))).clone()
    };
    let animation_scale = super::motion::animation_scale(scene.theme.intensity);
    // Tuning multiplies the shared intensity scales: cameraIntensity drives camera zoom/rotation/
    // shake alone, typographyMotion scales every per-glyph motion amount independently.
    let camera_intensity = f64::from(scene.tuning.number(manifest, "cameraIntensity"));
    let mut pose = frame::camera_pose(shot, &tracking, time, width, height, 0.0, camera_intensity, animation_scale);
    if let Some(fx) = fx {
        pose.scale *= fx.zoom;
        pose.rotation += fx.rotation;
    }
    let motion_scale = animation_scale * f64::from(scene.tuning.number(manifest, "typographyMotion"));
    // The motion graphics ride the same container transform as the type, vertex by vertex —
    // tessellated geometry is cheap to repose and the original poses the whole layer as one.
    let growth = growth_progress(shot, time);
    // Beat FX line flash: the treble band lifts the MG line layers from their 0.78 rest alpha
    // toward full — smoothed attack-fast release-slow in the widget state, exactly like the
    // original reader's closure. Inactive frames restore full alpha, like restoreSonnetBeatFxLayers.
    let line_alpha = if fx.is_some() {
        let raw = f64::from(scene.audio.treble);
        let normalized = if raw > 1.0 { raw / 255.0 } else { raw }.clamp(0.0, 1.0);
        let target = if scene.paused { 0.0 } else { ((normalized - 0.04) / 0.35).clamp(0.0, 1.0) as f32 };
        let smoothed = state.smoothed_treble.get();
        let rate = if target > smoothed { 0.25 } else { 0.08 };
        let next = smoothed + (target - smoothed) * rate;
        state.smoothed_treble.set(next);
        0.78 + 0.22 * next
    } else {
        state.smoothed_treble.set(0.0);
        1.0
    };
    if scene.tuning.flag(manifest, "showBackgroundMg") && !show_only_text && !shot.mg_mesh.is_empty() {
        let (cosr0, sinr0) = (pose.rotation.cos(), pose.rotation.sin());
        emit_growth_mesh(
            &mut mesh,
            &shot.mg_mesh,
            &shot.mg_commands,
            growth,
            width,
            height,
            |vx, vy| {
                let local_x = (f64::from(vx) - pose.pivot_x) * pose.scale;
                let local_y = (f64::from(vy) - pose.pivot_y) * pose.scale;
                let x = pose.x + local_x * cosr0 - local_y * sinr0;
                let y = pose.y + local_x * sinr0 + local_y * cosr0;
                ((x / width * 2.0 - 1.0) as f32, (1.0 - y / height * 2.0) as f32)
            },
            line_alpha,
        );
    }
    // The floating-particle decor is its own live layer in the original: an extra 0.4x
    // camera-translation parallax (a slight time-difference against the type), a slow swim
    // rotation over the shot's lifetime, and a damped 0.3x response to the camera zoom for
    // depth. pose.x - base_x reconstructs exactly the camera translation the original scales.
    if scene.tuning.flag(manifest, "showBackgroundDecor")
        && !show_only_text
        && (!shot.decor_mesh.is_empty() || !shot.icon_particles.is_empty())
    {
        let zoom = shot.camera_zoom.max(0.0001);
        let pscale = 1.0 + (pose.scale / zoom - 1.0) * 0.3;
        let swim = (time - shot.start_time) * 0.05;
        let parallax_x = (pose.x - shot.base_x) * 0.4;
        let parallax_y = (pose.y - shot.base_y) * 0.4;
        // The beat line flash affects the geo/background/fixed print layers, not the particle
        // layer (applySonnetBeatFxLayers never touches mgParticleLayer), so decor alpha stays 1.
        emit_decor_vertices(
            &mut mesh,
            &shot.decor_mesh,
            width,
            height,
            &pose,
            pscale,
            swim,
            parallax_x,
            parallax_y,
            1.0,
        );
        if !shot.icon_particles.is_empty() {
            // Smart-beat mode replaces band breathing with lyric-onset pops rather than stacking
            // them. The smoothed band level is per shot container, like the original closure.
            let onset_pop = scene.smart_beat.beats.is_some_and(|beats| !beats.is_empty());
            let onset_k = if onset_pop { super::beatfx::icon_onset_pop(time, &shot.cues) } else { 0.0 };
            let onset_scale = if onset_pop { super::beatfx::icon_pop_scale(onset_k) } else { 1.0 };
            let key = (data as *const DataScene as usize, shot_index);
            let smoothed_audio = {
                let mut levels = state.smoothed_icon_audio.borrow_mut();
                let current = levels.get(&key).copied().unwrap_or(0.0);
                if onset_pop {
                    current
                } else {
                    let target =
                        super::mgicons::icon_audio_target(scene.audio.bass, scene.audio.vocal, scene.audio.power);
                    let next = super::mgicons::smooth_icon_audio(current, target);
                    levels.insert(key, next);
                    next
                }
            };
            let mut icon_mesh = Vec::new();
            for particle in &shot.icon_particles {
                let (alpha, scale) = super::mgicons::icon_frame(
                    particle,
                    time,
                    shot.start_time,
                    shot.end_time,
                    onset_pop,
                    onset_k,
                    onset_scale,
                    smoothed_audio,
                );
                super::mgicons::append_icon(&mut icon_mesh, particle, scale, alpha);
            }
            emit_decor_vertices(&mut mesh, &icon_mesh, width, height, &pose, pscale, swim, parallax_x, parallax_y, 1.0);
        }
    }
    // The fixed-geometry print blocks counter-rotate against the live camera rotation: the
    // original sets fixedGeoLayer.rotation = -container.rotation, so each vertex is rotated
    // by -theta first and the container transform then adds +theta back — the print reads
    // upright and stable while the camera tilts around it.
    if scene.tuning.flag(manifest, "showFixedGeo") && !show_only_text && !shot.fixed_mesh.is_empty() {
        let (cosr1, sinr1) = (pose.rotation.cos(), pose.rotation.sin());
        let (cosn, sinn) = ((-pose.rotation).cos(), (-pose.rotation).sin());
        emit_growth_mesh(
            &mut mesh,
            &shot.fixed_mesh,
            &shot.fixed_commands,
            growth,
            width,
            height,
            |vx, vy| {
                let rx = f64::from(vx) * cosn - f64::from(vy) * sinn;
                let ry = f64::from(vx) * sinn + f64::from(vy) * cosn;
                let local_x = (rx - pose.pivot_x) * pose.scale;
                let local_y = (ry - pose.pivot_y) * pose.scale;
                let x = pose.x + local_x * cosr1 - local_y * sinr1;
                let y = pose.y + local_x * sinr1 + local_y * cosr1;
                ((x / width * 2.0 - 1.0) as f32, (1.0 - y / height * 2.0) as f32)
            },
            line_alpha,
        );
    }
    // sonnetFrameDecor: the open frames re-tessellate every frame — the traced tips move
    // with the growth progress. The mesh count is tiny (a few dozen strokes), so the
    // per-frame tessellation matches the original's redraw exactly. Visibility shares the
    // fixed-geo switch and yields to text-only mode, like the original's frameVisible.
    if scene.tuning.flag(manifest, "showFixedGeo") && !show_only_text {
        let primary = theme_rgb(scene.theme.primary);
        let dimmed = [primary[0] * 0.55, primary[1] * 0.55, primary[2] * 0.55];
        let (cosr4, sinr4) = (pose.rotation.cos(), pose.rotation.sin());
        for segment in &shot.segments {
            let Some(decor) = &segment.frame_decor else { continue };
            let progress =
                super::motion::clamp01((time - decor.start_time) / (decor.end_time - decor.start_time).max(0.001));
            if progress <= 0.0 {
                continue;
            }
            let mut graphics = super::mgart::Graphics::new();
            super::mgframedecor::draw_frame_decor(&mut graphics, decor, progress, dimmed);
            let (cosseg, sinseg) = (decor.rotation.cos(), decor.rotation.sin());
            for vertex in graphics.vertices.chunks_exact(6) {
                // Segment-local vertex -> rotated about the frame anchor -> camera pose -> NDC.
                let vx = f64::from(vertex[0]);
                let vy = f64::from(vertex[1]);
                let rx = vx * cosseg - vy * sinseg + decor.x;
                let ry = vx * sinseg + vy * cosseg + decor.y;
                let local_x = (rx - pose.pivot_x) * pose.scale;
                let local_y = (ry - pose.pivot_y) * pose.scale;
                let x = pose.x + local_x * cosr4 - local_y * sinr4;
                let y = pose.y + local_x * sinr4 + local_y * cosr4;
                mesh.push((x / width * 2.0 - 1.0) as f32);
                mesh.push((1.0 - y / height * 2.0) as f32);
                mesh.push(vertex[2]);
                mesh.push(vertex[3]);
                mesh.push(vertex[4]);
                mesh.push(vertex[5]);
            }
        }
    }
    // sonnetGuides: the lead-in comet, silk threads and shape burst, playing in the short cue
    // window before each segment's text arrives. The container sits at the raw placement with
    // no rotation in the original; alpha is the constant maxAlpha, fades live inside the draw.
    if scene.tuning.flag(manifest, "showGuide") && !show_only_text {
        let (cosr6, sinr6) = (pose.rotation.cos(), pose.rotation.sin());
        for segment in &shot.segments {
            // The original builds the guide object for every segment but only inserts it into
            // the guide layer for non-decoration segments.
            if segment.is_decoration {
                continue;
            }
            let Some(guide) = &segment.guide else { continue };
            if time < guide.start_time || time > guide.end_time {
                continue;
            }
            let progress =
                super::motion::clamp01((time - guide.start_time) / (guide.end_time - guide.start_time).max(0.001));
            let color = if super::roles::is_emphasis(segment.role) {
                theme_rgb(scene.theme.accent)
            } else {
                theme_rgb(scene.theme.secondary)
            };
            let mut graphics = super::mgart::Graphics::new();
            super::mgguides::draw_guide(&mut graphics, guide, progress, color);
            let alpha_scale = guide.max_alpha as f32;
            for vertex in graphics.vertices.chunks_exact(6) {
                let rx = f64::from(vertex[0]) + guide.x;
                let ry = f64::from(vertex[1]) + guide.y;
                let local_x = (rx - pose.pivot_x) * pose.scale;
                let local_y = (ry - pose.pivot_y) * pose.scale;
                let x = pose.x + local_x * cosr6 - local_y * sinr6;
                let y = pose.y + local_x * sinr6 + local_y * cosr6;
                mesh.push((x / width * 2.0 - 1.0) as f32);
                mesh.push((1.0 - y / height * 2.0) as f32);
                mesh.push(vertex[2]);
                mesh.push(vertex[3]);
                mesh.push(vertex[4]);
                mesh.push(vertex[5] * alpha_scale);
            }
        }
    }
    // sonnetStaffView: the '♪' segment's living staff — five lines, bar structure, the La
    // Folia phrase looping under its playback cursor. Re-tessellated per frame like the
    // original's noteGraphics redraw, posed with the segment rotation and the camera.
    {
        let primary = theme_rgb(scene.theme.primary);
        let accent = theme_rgb(scene.theme.accent);
        let (cosr5, sinr5) = (pose.rotation.cos(), pose.rotation.sin());
        for segment in &shot.segments {
            let Some(spec) = &segment.staff else { continue };
            let mut graphics = super::mgart::Graphics::new();
            super::mgstaff::draw_staff(&mut graphics, spec, time, primary, accent);
            let (cosseg, sinseg) = (spec.rotation.cos(), spec.rotation.sin());
            for vertex in graphics.vertices.chunks_exact(6) {
                let vx = f64::from(vertex[0]);
                let vy = f64::from(vertex[1]);
                let rx = vx * cosseg - vy * sinseg + spec.x;
                let ry = vx * sinseg + vy * cosseg + spec.y;
                let local_x = (rx - pose.pivot_x) * pose.scale;
                let local_y = (ry - pose.pivot_y) * pose.scale;
                let x = pose.x + local_x * cosr5 - local_y * sinr5;
                let y = pose.y + local_x * sinr5 + local_y * cosr5;
                mesh.push((x / width * 2.0 - 1.0) as f32);
                mesh.push((1.0 - y / height * 2.0) as f32);
                mesh.push(vertex[2]);
                mesh.push(vertex[3]);
                mesh.push(vertex[4]);
                mesh.push(vertex[5]);
            }
        }
    }
    // The text fixed geometry rides the same container transform as the type (it is pinned
    // to its text block, baked in shot-local space), alpha-fading in with the first glyph's
    // timing exactly like the original's glyph-like background object.
    // Effective visibility mirrors the original's two independent switches: the shape is only
    // created when fixed geo is on, and its frame alpha is zero when background decor is off.
    if scene.tuning.flag(manifest, "showFixedGeo")
        && scene.tuning.flag(manifest, "showBackgroundDecor")
        && !show_only_text
    {
        let (cosr3, sinr3) = (pose.rotation.cos(), pose.rotation.sin());
        let text_parallax_x = pose.x - shot.base_x;
        let text_parallax_y = pose.y - shot.base_y;
        for segment in &shot.segments {
            let Some(geo) = &segment.text_geo else { continue };
            let progress = super::motion::segment_progress(geo.start_time, geo.settle_time, time);
            if time < geo.start_time || progress <= 0.0 {
                continue;
            }
            // The original inserts the shape as a background pseudo-glyph: normal glyph alpha
            // and entry offset, negative z-depth parallax, and depth scaling about the segment.
            let alpha_scale = (0.16 + progress * 0.84) as f32;
            let offset = (1.0 - progress) * motion_scale;
            let depth_scale = (0.86 + progress * 0.14) * (1.0 + geo.z_depth * 0.45);
            let shift_x = geo.enter_x * offset + text_parallax_x * geo.z_depth * 2.5;
            let shift_y = geo.enter_y * offset + text_parallax_y * geo.z_depth * 2.5;
            for vertex in geo.vertices.chunks_exact(6) {
                let vx = geo.x + (f64::from(vertex[0]) - geo.x) * depth_scale + shift_x;
                let vy = geo.y + (f64::from(vertex[1]) - geo.y) * depth_scale + shift_y;
                let local_x = (vx - pose.pivot_x) * pose.scale;
                let local_y = (vy - pose.pivot_y) * pose.scale;
                let x = pose.x + local_x * cosr3 - local_y * sinr3;
                let y = pose.y + local_x * sinr3 + local_y * cosr3;
                mesh.push((x / width * 2.0 - 1.0) as f32);
                mesh.push((1.0 - y / height * 2.0) as f32);
                mesh.push(vertex[2]);
                mesh.push(vertex[3]);
                mesh.push(vertex[4]);
                mesh.push(vertex[5] * alpha_scale);
            }
        }
    }
    // Container transform pieces. The original measures glyph parallax against the container's
    // live camera translation; since pose.x/y already carry that translation, use their delta
    // from the shot's base position (Folium's parallaxScale defaults to 1 in this shell).
    let (cosr, sinr) = (pose.rotation.cos(), pose.rotation.sin());
    let parallax_x = pose.x - shot.base_x;
    let parallax_y = pose.y - shot.base_y;
    for segment in &shot.segments {
        // The staff segment's glyphs are the staff itself in the original — no '♪' text sprite.
        if segment.staff.is_some() {
            continue;
        }
        let emphasis = super::roles::is_emphasis(segment.role);
        for glyph in &segment.glyphs {
            emit_glyph(
                scene,
                state,
                segment,
                glyph,
                shot.kind,
                time,
                motion_scale,
                &pose,
                cosr,
                sinr,
                parallax_x,
                parallax_y,
                emphasis,
                show_decorations,
                show_only_text,
                sprites,
                glow,
                fx.map(|frame| frame.flare).unwrap_or(0.0),
            );
        }
    }
    emit_frame_overlay(scene, state, &mut mesh, sprites, width, height);
    mesh
}

/// sonnetFrameOverlay.ts: the picture-frame marks above the scene — asymmetric top-left and
/// bottom-right corner clusters, a floating cross, a diamond and the typographic star (here a
/// four-point polygon, the mesh pipeline has no text). Screen space, no camera transform.
fn emit_frame_overlay(
    scene: &Scene,
    state: &ViewState,
    mesh: &mut Vec<f32>,
    sprites: &mut Vec<Sprite>,
    width: f64,
    height: f64,
) {
    let manifest = super::tuning::manifest();
    if scene.tuning.flag(manifest, "showOnlyText") || scene.tuning.choice(manifest, "outerFrameMode") == "none" {
        return;
    }
    // sonnetSceneBuilder's decorative theme metadata, full mode only: the vertical theme name
    // along the left edge and the description block at the top right.
    if scene.tuning.choice(manifest, "outerFrameMode") == "full" {
        let primary = theme_rgb(scene.theme.primary);
        let secondary = theme_rgb(scene.theme.secondary);
        let emit_meta = |sprites: &mut Vec<Sprite>,
                         text: &str,
                         size: f32,
                         weight: u16,
                         color: [f32; 3],
                         alpha: f32,
                         anchor: [f32; 2],
                         axes: [f32; 4],
                         letterspacing: f32| {
            let shaped = shaped_glyph(state, text, size, weight);
            for sg in shaped.glyphs.iter() {
                let spread = letterspacing * sg.cluster as f32;
                sprites.push(Sprite {
                    mark: Mark::Glyph { glyph: *sg, size, outline: 0.0, max_scale: 2.0 },
                    anchor,
                    pen: [sg.x + spread, shaped.baseline + sg.y],
                    axes,
                    color: [color[0], color[1], color[2], alpha],
                });
            }
        };
        let theme_name = scene.theme.name.trim();
        if !theme_name.is_empty() {
            // Rotated -90° about the anchor at the lower left: reads bottom-to-top.
            emit_meta(
                sprites,
                &format!("[ THEME ] {}", theme_name.to_uppercase()),
                14.0,
                700,
                primary,
                0.2,
                [20.0, (height - 20.0) as f32],
                [0.0, 1.0, -1.0, 0.0],
                4.0,
            );
        }
        let description = scene.theme.description.as_deref().unwrap_or("").trim();
        if !description.is_empty() {
            // Top-right anchored: the pen x runs right-to-left by subtracting the line width.
            let shaped = shaped_glyph(state, description, 12.0, 400);
            let width_px = shaped.width;
            for sg in shaped.glyphs.iter() {
                sprites.push(Sprite {
                    mark: Mark::Glyph { glyph: *sg, size: 12.0, outline: 0.0, max_scale: 2.0 },
                    anchor: [(width - 20.0) as f32, 20.0],
                    pen: [sg.x - width_px, shaped.baseline + sg.y],
                    axes: [1.0, 0.0, 0.0, 1.0],
                    color: [secondary[0], secondary[1], secondary[2], 0.3],
                });
            }
        }
    }
    let primary = theme_rgb(scene.theme.primary);
    let pad_x = (30.0f64).max(width * 0.05);
    let pad_y = (30.0f64).max(height * 0.05);
    let mut graphics = super::mgart::Graphics::new();
    // Top-left cluster: the thick bar and its dropping hairline.
    graphics.rect_fill(pad_x as f32, pad_y as f32, 30.0, 4.0, primary, 0.8);
    graphics.line(pad_x as f32, (pad_y + 16.0) as f32, pad_x as f32, (pad_y + 120.0) as f32, primary, 1.0, 0.5);
    // Bottom-right cluster: thick vertical bar, horizontal and rising hairlines.
    graphics.rect_fill((width - pad_x - 4.0) as f32, (height - pad_y - 16.0) as f32, 4.0, 16.0, primary, 0.8);
    graphics.line(
        (width - pad_x - 160.0) as f32,
        (height - pad_y) as f32,
        (width - pad_x - 20.0) as f32,
        (height - pad_y) as f32,
        primary,
        1.0,
        0.5,
    );
    graphics.line(
        (width - pad_x) as f32,
        (height - pad_y - 180.0) as f32,
        (width - pad_x) as f32,
        (height - pad_y - 30.0) as f32,
        primary,
        1.0,
        0.5,
    );
    // Top-right cross.
    let (cx, cy, size) = ((width - pad_x) as f32, (pad_y + 20.0) as f32, 6.0f32);
    graphics.line(cx - size, cy, cx + size, cy, primary, 1.0, 0.8);
    graphics.line(cx, cy - size, cx, cy + size, primary, 1.0, 0.8);
    // Bottom-left diamond.
    let dx = pad_x as f32;
    let dy = (height - pad_y) as f32;
    graphics.fill_polygon(&[(dx, dy - 4.0), (dx + 4.0, dy), (dx, dy + 4.0), (dx - 4.0, dy)], primary, 0.7);
    // The ✦ as a four-point star polygon at the bottom-right line end.
    let sx = (width - pad_x - 10.0) as f32;
    let sy = (height - pad_y) as f32;
    let mut star = Vec::with_capacity(8);
    for point in 0..8 {
        let angle = point as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
        let radius = if point % 2 == 0 { 7.0 } else { 2.2 };
        star.push((sx + angle.cos() * radius, sy + angle.sin() * radius));
    }
    graphics.fill_polygon(&star, primary, 0.6);
    // Screen space: straight pixel-to-NDC, no camera pose.
    for vertex in graphics.vertices.chunks_exact(6) {
        mesh.push((f64::from(vertex[0]) / width * 2.0 - 1.0) as f32);
        mesh.push((1.0 - f64::from(vertex[1]) / height * 2.0) as f32);
        mesh.extend_from_slice(&vertex[2..6]);
    }
}

/// One glyph's sprites: the body fill (or decoration outline), the chromatic aberration pair
/// and the semi-hero ghosts, all posed into screen space through the camera transform.
#[allow(clippy::too_many_arguments)]
fn emit_glyph(
    scene: &Scene,
    state: &ViewState,
    segment: &scene::SceneSegment,
    glyph: &SceneGlyph,
    shot_kind: super::types::ShotKind,
    time: f64,
    motion_scale: f64,
    pose: &frame::CameraPose,
    cosr: f64,
    sinr: f64,
    parallax_x: f64,
    parallax_y: f64,
    _emphasis: bool,
    show_decorations: bool,
    show_only_text: bool,
    sprites: &mut Vec<Sprite>,
    glow: &mut Vec<Sprite>,
    flare: f64,
) {
    let posed = frame::glyph_pose(
        glyph,
        segment.role,
        shot_kind,
        time,
        motion_scale,
        parallax_x,
        parallax_y,
        1.0,
        show_decorations,
    );
    if !posed.visible || posed.alpha <= 0.0 {
        return;
    }
    // Through the container: scale, rotate, translate.
    let local_x = (posed.x - pose.pivot_x) * pose.scale;
    let local_y = (posed.y - pose.pivot_y) * pose.scale;
    let screen_x = pose.x + local_x * cosr - local_y * sinr;
    let screen_y = pose.y + local_x * sinr + local_y * cosr;
    let total_scale = pose.scale * posed.scale;
    let total_rotation = pose.rotation + posed.rotation;
    let (cosg, sing) = (total_rotation.cos(), total_rotation.sin());
    let s = total_scale as f32;
    let axes = [s * cosg as f32, s * sing as f32, -s * sing as f32, s * cosg as f32];
    let shaped = shaped_glyph(state, &glyph.text, segment.font_size as f32, segment.weight);
    let alpha = posed.alpha as f32;
    let outline = if segment.is_decoration {
        (segment.font_size * 0.006).clamp(1.0, 8.0) as f32 / segment.font_size as f32
    } else {
        0.0
    };
    let ink = if segment.is_decoration { segment.glow_color } else { segment.body_color };
    let max_scale = 2.0f32;
    for shaped_glyph in shaped.glyphs.iter() {
        let pen = [shaped_glyph.x - shaped.width / 2.0, shaped.baseline + shaped_glyph.y];
        // Chromatic aberration: cyan and red copies underneath, separating as the glyph enters.
        if glyph.ca_offset.is_some() && !show_only_text {
            if posed.ca_offset > 0.1 {
                let ca = posed.ca_offset as f32;
                for (tint, dx, dy) in [([0.0f32, 1.0, 1.0], -ca, ca * 0.5), ([1.0f32, 0.0, 0.27], ca, -ca * 0.5)] {
                    sprites.push(Sprite {
                        mark: Mark::Glyph { glyph: *shaped_glyph, size: segment.font_size as f32, outline, max_scale },
                        anchor: [(screen_x + f64::from(dx)) as f32, (screen_y + f64::from(dy)) as f32],
                        pen,
                        axes,
                        color: [tint[0], tint[1], tint[2], alpha * glyph.ca_alpha as f32 * 0.6],
                    });
                }
            }
        }
        sprites.push(Sprite {
            mark: Mark::Glyph { glyph: *shaped_glyph, size: segment.font_size as f32, outline, max_scale },
            anchor: [screen_x as f32, screen_y as f32],
            pen,
            axes,
            color: [ink[0], ink[1], ink[2], alpha],
        });
        // The drop shadow: the glyph's coverage copied into the glow layer in its glow color.
        if !segment.is_decoration && segment.glow_strength > 0.0 && !scene.static_mode && !show_only_text {
            glow.push(Sprite {
                mark: Mark::Glyph { glyph: *shaped_glyph, size: segment.font_size as f32, outline: 0.0, max_scale },
                anchor: [screen_x as f32, screen_y as f32],
                pen,
                axes,
                // Beat FX glow flare: the downbeat envelope lifts the halo toward full alpha —
                // the original's min(1, base + (1-base) * flare), applied per sprite here since
                // the port carries no separate halo layer alpha (documented approximation).
                color: [segment.glow_color[0], segment.glow_color[1], segment.glow_color[2], {
                    let base = alpha * 0.8 * segment.glow_strength as f32;
                    (base + (1.0 - base) * flare as f32).min(1.0)
                }],
            });
        }
        // Semi-hero ghosts: outline echoes spreading along the normal.
        if !glyph.ghosts.is_empty() && posed.ghost_envelope > 0.0 {
            for ghost in &glyph.ghosts {
                let spread_x = ghost.dir_x * posed.ghost_spread;
                let spread_y = ghost.dir_y * posed.ghost_spread;
                // Ghost positions are in shot space — run them through the container too.
                let glocal_x = (posed.x + spread_x - pose.pivot_x) * pose.scale;
                let glocal_y = (posed.y + spread_y - pose.pivot_y) * pose.scale;
                let gx = pose.x + glocal_x * cosr - glocal_y * sinr;
                let gy = pose.y + glocal_x * sinr + glocal_y * cosr;
                sprites.push(Sprite {
                    mark: Mark::Glyph {
                        glyph: *shaped_glyph,
                        size: segment.font_size as f32,
                        outline: (segment.font_size * 0.006).clamp(1.0, 8.0) as f32 / segment.font_size as f32,
                        max_scale,
                    },
                    anchor: [gx as f32, gy as f32],
                    pen,
                    axes,
                    color: [
                        segment.glow_color[0],
                        segment.glow_color[1],
                        segment.glow_color[2],
                        (posed.ghost_envelope * ghost.alpha_base) as f32,
                    ],
                });
            }
        }
    }
}

/// The canvas fallback for shelf thumbnails: a few kinetic-type bars like the director's frames.
pub fn draw_fallback(scene: &Scene, frame: &mut folia_visualizer_core::canvas::Frame, size: Size) {
    use folia_visualizer_core::canvas::{Path, Stroke};
    if !scene.backdrop {
        return;
    }
    let ink = crate::color(scene.theme.primary, 0.85);
    let accent = crate::color(scene.theme.accent, 0.5);
    let cy = size.height * 0.5;
    // One large slash block and small rows — the editorial-column silhouette.
    frame.fill_rectangle(
        folia_visualizer_core::core::Point::new(size.width * 0.28, cy - size.height * 0.22),
        Size::new(size.width * 0.1, size.height * 0.44),
        accent,
    );
    for (index, width) in [0.42f32, 0.3, 0.36].iter().enumerate() {
        let y = cy - size.height * 0.12 + index as f32 * size.height * 0.1;
        frame.stroke(
            &Path::line(folia_visualizer_core::core::Point::new(size.width * 0.45, y), folia_visualizer_core::core::Point::new(size.width * (0.45 + width * 0.5), y)),
            Stroke::default().with_color(ink).with_width(size.height * 0.035),
        );
    }
}
