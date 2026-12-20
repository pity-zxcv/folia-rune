// Tempera's iced integration: the compiled program and built scenes cached per song, each
// frame evaluated into artwork meshes plus glyph sprites for the difference-composite
// renderer. The compose is pure evaluation over absolute playback time — seeks repaint the
// identical frame.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use folia_visualizer_core as vcore;
use folia_visualizer_core::core::mouse;
use folia_visualizer_core::core::{Rectangle, Size};

use folia_render::glyphs::{Batch, Mark, Sprite};
use folia_render_text::glyphs::shape;

use crate::Scene;

use super::blocks::update_time;
use super::difference::difference_uniforms;
use super::gpu;
use super::layer_images::{LayerImage, layer_images_from_toml, placement, shot_image};
use super::palette::{ColorMode, Palette, resolve_palette};
use super::scene::{self, ParagraphScene, SceneOptions};
use super::shotframe::{ShotFrameInput, glyph_pose, shot_exit, shot_handoff, shot_pose};
use super::textview::GlyphLayer;
use super::types::Program;

/// Per-widget caches: the compiled program, built scenes, shaping and the sprite batches.
pub struct ViewState {
    program: RefCell<Option<Arc<Program>>>,
    scenes: RefCell<Vec<Arc<ParagraphScene>>>,
    palette: RefCell<Option<Palette>>,
    poster: RefCell<Option<Arc<super::credits::CreditsPoster>>>,
    program_key: RefCell<String>,
    shaped: RefCell<HashMap<String, Arc<folia_render::glyphs::Shaped>>>,
    layer_images: RefCell<HashMap<String, Option<Arc<gpu::LayerImagePixels>>>>,
    font: Cell<folia_visualizer_core::core::Font>,
    paragraph_mesh_batches: Vec<gpu::MeshBatch>,
    paragraph_artwork_batches: Vec<Batch>,
    paragraph_text_batches: Vec<Batch>,
    paragraph_over_batches: Vec<Batch>,
    poster_batch: Batch,
    depth_mix: RefCell<Option<(f64, std::time::Instant)>>,
    pub owner: Arc<AtomicBool>,
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            program: RefCell::new(None),
            scenes: RefCell::new(Vec::new()),
            palette: RefCell::new(None),
            poster: RefCell::new(None),
            program_key: RefCell::new(String::new()),
            shaped: RefCell::new(HashMap::new()),
            layer_images: RefCell::new(HashMap::new()),
            font: Cell::new(folia_visualizer_core::core::Font::DEFAULT),
            paragraph_mesh_batches: (0..gpu::MAX_VISIBLE_PARAGRAPHS).map(|_| gpu::MeshBatch::default()).collect(),
            paragraph_artwork_batches: (0..gpu::MAX_VISIBLE_PARAGRAPHS).map(|_| Batch::default()).collect(),
            paragraph_text_batches: (0..gpu::MAX_VISIBLE_PARAGRAPHS).map(|_| Batch::default()).collect(),
            paragraph_over_batches: (0..gpu::MAX_VISIBLE_PARAGRAPHS).map(|_| Batch::default()).collect(),
            poster_batch: Batch::default(),
            depth_mix: RefCell::new(None),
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

fn rgb(color: folia_core::Rgb) -> [f32; 3] {
    [color.r as f32 / 255.0, color.g as f32 / 255.0, color.b as f32 / 255.0]
}

/// Cover-art colours for gradient mode, extracted with the same median-cut helper the other
/// styles use. Non-RGBA image handles simply fall back to the theme hues.
fn portrait_cover_colors(scene: &Scene) -> Vec<folia_core::Rgb> {
    let Some(portrait) = scene.portrait.as_ref() else { return Vec::new() };
    let folia_visualizer_core::core::image::Handle::Rgba { width, height, pixels, .. } = portrait else { return Vec::new() };
    crate::cover_palette(pixels.as_ref(), *width, *height, 4)
}

fn push_rect(mesh: &mut Vec<f32>, x: f32, y: f32, width: f32, height: f32, color: [f32; 4]) {
    let corners = [(x, y), (x + width, y), (x + width, y + height), (x, y + height)];
    for index in [0usize, 1, 2, 0, 2, 3] {
        let (px, py) = corners[index];
        mesh.extend_from_slice(&[px, py, color[0], color[1], color[2], color[3]]);
    }
}

/// The paper's faint dot lattice, built once per frame behind the shot artwork. The original
/// keeps it static inside the paragraph scene while compositions move above it.
fn paper_lattice(mesh: &mut Vec<f32>, width: f64, height: f64, tone: folia_core::Rgb) {
    let spacing = (26.0f64).max(((width * height) / 6000.0).sqrt());
    let color = [f32::from(tone.r) / 255.0, f32::from(tone.g) / 255.0, f32::from(tone.b) / 255.0, 0.05];
    let mut y = 0.0;
    while y <= height {
        let mut x = 0.0;
        while x <= width {
            push_rect(mesh, x as f32, y as f32, 1.6, 1.6, color);
            x += spacing;
        }
        y += spacing;
    }
}

fn layer_pixels(state: &ViewState, path: &str) -> Option<Arc<gpu::LayerImagePixels>> {
    if let Some(hit) = state.layer_images.borrow().get(path) {
        return hit.clone();
    }
    let decoded = image::open(path).ok().map(|image| {
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        Arc::new(gpu::LayerImagePixels {
            key: crate::seed_hash::hash_seed(path) as u64 ^ ((rgba.len() as u64) << 32),
            width,
            height,
            rgba: Arc::new(rgba.into_raw()),
        })
    });
    state.layer_images.borrow_mut().insert(path.to_owned(), decoded.clone());
    decoded
}

fn layer_frame(
    state: &ViewState,
    image: &LayerImage,
    seed: u32,
    time: f64,
    shot: &super::types::Shot,
    container: &ContainerTransform,
    width: f64,
    height: f64,
    front: bool,
) -> Option<gpu::LayerImageFrame> {
    let pixels = layer_pixels(state, &image.path)?;
    if pixels.width == 0 || pixels.height == 0 {
        return None;
    }
    let placed = placement(image, seed);
    let uniform = height * placed.scale / f64::from(pixels.height);
    let image_w = f64::from(pixels.width) * uniform;
    let image_h = f64::from(pixels.height) * uniform;
    let duration = (shot.end_time - shot.start_time).max(0.2);
    let pace_duration = (shot.lyric_end_time - shot.start_time).max(0.2);
    let progress = ((time - shot.start_time) / duration).clamp(0.0, 1.0);
    let creep_scale = 0.6 + crate::seed_hash::hash01(seed, 8, 283) * 0.8;
    let creep = super::motion::ease_in_out(progress) * width.max(height) * 0.09 * 0.35 * creep_scale;
    let enter = super::motion::ease_enter((time - shot.start_time - pace_duration * 0.1) / (pace_duration * 0.5));
    if enter <= 0.001 {
        return None;
    }
    let center_x = placed.x * width + shot.flow_angle.cos() * creep;
    let center_y = placed.y * height + shot.flow_angle.sin() * creep;
    let (sin, cos) = placed.rotation.sin_cos();
    let mut corners = [[0.0f32; 2]; 4];
    for (index, (lx, ly)) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].into_iter().enumerate() {
        let px = lx * image_w;
        let py = ly * image_h;
        let x = center_x + px * cos - py * sin;
        let y = center_y + px * sin + py * cos;
        let (x, y) = container.apply(x, y);
        corners[index] = [x as f32, y as f32];
    }
    Some(gpu::LayerImageFrame {
        pixels,
        corners,
        alpha: (placed.opacity * enter * container.alpha).clamp(0.0, 1.0) as f32,
        front,
        flip: placed.flip,
    })
}

fn metadata(scene: &Scene) -> (String, String, String) {
    let title =
        if scene.title.trim().is_empty() { scene.lyrics.title.as_deref().unwrap_or("") } else { scene.title.as_str() };
    let artist = if scene.artist.trim().is_empty() {
        scene.lyrics.artist.as_deref().unwrap_or("")
    } else {
        scene.artist.as_str()
    };
    (title.trim().to_string(), artist.trim().to_string(), scene.album.trim().to_string())
}

fn metadata_present(scene: &Scene) -> bool {
    let (title, artist, album) = metadata(scene);
    super::credits::has_metadata(&title, &artist, &album)
}

/// Shape one grapheme once per (text, size); shaping is the expensive part and the cache is
/// hit every frame after the first.
fn shaped_glyph(state: &ViewState, text: &str, size: f32) -> Arc<folia_render::glyphs::Shaped> {
    let font = state.font.get();
    let key = format!("{text}|{size:.1}|{font:?}");
    if let Some(hit) = state.shaped.borrow().get(&key) {
        return hit.clone();
    }
    let shaped = Arc::new(shape(text, size, font));
    state.shaped.borrow_mut().insert(key, shaped.clone());
    shaped
}

/// One glyph sprite centred on its anchor: pixi's `anchor.set(0.5)` means the position is the
/// middle of the text, so the pen shifts back half the shaped width.
fn emit_glyph(
    sprites: &mut Vec<Sprite>,
    state: &ViewState,
    text: &str,
    font_size: f64,
    x: f64,
    y: f64,
    rotation: f64,
    scale_x: f64,
    scale_y: f64,
    color: [f32; 3],
    alpha: f64,
) {
    emit_glyph_blurred(sprites, state, text, font_size, x, y, rotation, scale_x, scale_y, color, alpha, 0.0)
}

#[allow(clippy::too_many_arguments)]
fn emit_glyph_blurred(
    sprites: &mut Vec<Sprite>,
    state: &ViewState,
    text: &str,
    font_size: f64,
    x: f64,
    y: f64,
    rotation: f64,
    scale_x: f64,
    scale_y: f64,
    color: [f32; 3],
    alpha: f64,
    blur_sigma: f64,
) {
    if alpha <= 0.004 || text.is_empty() {
        return;
    }
    let shaped = shaped_glyph(state, text, font_size as f32);
    let (sin, cos) = rotation.sin_cos();
    let axes = [(cos * scale_x) as f32, (sin * scale_x) as f32, (-sin * scale_y) as f32, (cos * scale_y) as f32];
    for sg in &shaped.glyphs {
        let mark = if blur_sigma > 0.05 {
            Mark::BlurredGlyph {
                glyph: *sg,
                size: font_size as f32,
                sigma: blur_sigma as f32,
                outline: 0.0,
                max_scale: 2.0,
            }
        } else {
            Mark::Glyph { glyph: *sg, size: font_size as f32, outline: 0.0, max_scale: 2.0 }
        };
        sprites.push(Sprite {
            mark,
            anchor: [x as f32, y as f32],
            pen: [sg.x - shaped.width / 2.0, shaped.baseline + sg.y],
            axes,
            color: [color[0], color[1], color[2], alpha as f32],
        });
    }
}

/// The pixi container transform, ported: pivot at the viewport centre, position offset by the
/// camera, rotation and scale about the pivot.
struct ContainerTransform {
    pivot: (f64, f64),
    camera_x: f64,
    camera_y: f64,
    sin: f64,
    cos: f64,
    scale: f64,
    alpha: f64,
}

impl ContainerTransform {
    fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let dx = (x - self.pivot.0) * self.scale;
        let dy = (y - self.pivot.1) * self.scale;
        (
            self.pivot.0 + self.camera_x + dx * self.cos - dy * self.sin,
            self.pivot.1 + self.camera_y + dx * self.sin + dy * self.cos,
        )
    }
}

/// Greedy poster wrapping. Latin text wraps at spaces when possible; CJK and unspaced text
/// wrap by measured characters, matching pixi's wordWrap closely enough for credits.
fn wrap_poster_text(state: &ViewState, text: &str, size: f64, wrap_width: f64) -> Vec<String> {
    if shaped_glyph(state, text, size as f32).width as f64 <= wrap_width {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    if text.split_whitespace().count() > 1 {
        for word in text.split_whitespace() {
            let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
            if !current.is_empty() && shaped_glyph(state, &candidate, size as f32).width as f64 > wrap_width {
                lines.push(std::mem::take(&mut current));
                current.push_str(word);
            } else {
                current = candidate;
            }
        }
    } else {
        for ch in text.chars() {
            let candidate = format!("{current}{ch}");
            if !current.is_empty() && shaped_glyph(state, &candidate, size as f32).width as f64 > wrap_width {
                lines.push(std::mem::take(&mut current));
            }
            current.push(ch);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Pose the credits poster: per-node entrance from outside, asymptotic creep, then the shared
/// centre-pivoted poster transform. Text is emitted into the over batch above the flat print.
#[allow(clippy::too_many_arguments)]
fn emit_credits_poster(
    state: &ViewState,
    poster: &super::credits::CreditsPoster,
    credits: &super::credits::CreditsFrame,
    elapsed: f64,
    width: f64,
    height: f64,
    overlay_mesh: &mut Vec<f32>,
    sprites: &mut Vec<Sprite>,
) {
    if credits.poster_alpha <= 0.004 {
        return;
    }
    let creep = super::credits::credits_creep(elapsed);
    let rise = credits.poster_offset_y * height;
    let cx = width / 2.0;
    let cy = height / 2.0;
    for item in &poster.items {
        let enter = super::motion::ease_enter((elapsed - item.delay) / 1.1);
        if enter <= 0.004 {
            continue;
        }
        let alpha = item.base_alpha * enter * credits.poster_alpha;
        if alpha <= 0.004 {
            continue;
        }
        let item_scale = 1.0 + item.grow * creep;
        let item_x = item.base_x + item.enter_dx * (1.0 - enter) + item.drift_x * creep;
        let item_y = item.base_y + item.enter_dy * (1.0 - enter) + item.drift_y * creep;
        let mut vertices = item.mesh.vertices.clone();
        for vertex in vertices.chunks_exact_mut(6) {
            let lx = f64::from(vertex[0]) * item_scale;
            let ly = f64::from(vertex[1]) * item_scale;
            let px = cx + (item_x + lx) * credits.poster_scale;
            let py = cy + (item_y + ly) * credits.poster_scale + rise;
            vertex[0] = px as f32;
            vertex[1] = py as f32;
            vertex[5] *= alpha as f32;
        }
        overlay_mesh.extend(vertices);
    }

    let text = &poster.text;
    let enter = super::motion::ease_enter((elapsed - text.delay) / 1.1);
    if enter <= 0.004 {
        return;
    }
    let ink = rgb(text.ink);
    let layer_y = text.enter_dy * (1.0 - enter);
    let poster_point =
        |x: f64, y: f64| (cx + x * credits.poster_scale, cy + (y + layer_y) * credits.poster_scale + rise);
    let title_lines = wrap_poster_text(state, &text.title, text.title_size, text.wrap_width);
    let line_height = text.title_size * 1.08;
    let first_y = text.title_y - line_height * (title_lines.len().saturating_sub(1) as f64) / 2.0;
    for (index, line) in title_lines.iter().enumerate() {
        let (x, y) = poster_point(0.0, first_y + index as f64 * line_height);
        emit_glyph(
            sprites,
            state,
            line,
            text.title_size,
            x,
            y,
            0.0,
            credits.poster_scale,
            credits.poster_scale,
            ink,
            enter * credits.poster_alpha,
        );
    }
    if !text.subtitle.is_empty() {
        let (x, y) = poster_point(0.0, text.subtitle_y);
        emit_glyph(
            sprites,
            state,
            &text.subtitle,
            text.subtitle_size,
            x,
            y,
            0.0,
            credits.poster_scale,
            credits.poster_scale,
            ink,
            enter * credits.poster_alpha * 0.75,
        );
    }
}

/// Compose one frame: the visible shots of the active paragraph, artwork meshes with block
/// and container transforms baked per vertex, glyphs as sprites in their layers.
pub fn compose(scene: &Scene, state: &ViewState, size: Size) -> gpu::Frame {
    let font = scene.typography.font(folia_visualizer_core::core::Font::DEFAULT);
    state.font.set(font);
    let width = size.width.max(1.0) as f64;
    let height = size.height.max(1.0) as f64;
    let time = scene.time.max(0.0);
    let manifest = super::tuning::manifest();

    // Tuning, resolved through the manifest so stored values clamp exactly like the original.
    let camera_intensity = scene.tuning.number(manifest, "cameraIntensity") as f64;
    let glyph_motion_amount = scene.tuning.number(manifest, "glyphMotion") as f64;
    let whole_line = scene.tuning.flag(manifest, "wholeLineLyrics");
    let settle_stretch = scene.tuning.number(manifest, "glyphSettleStretch") as f64;
    let depth_of_field = scene.tuning.number(manifest, "depthOfField") as f64;
    let depth_pan = scene.tuning.number(manifest, "depthPan") as f64;
    let glyph_depth = scene.tuning.number(manifest, "glyphDepth") as f64;
    let color_mode = match scene.tuning.choice(manifest, "colorMode") {
        "mono" => ColorMode::Mono,
        "gradient" => ColorMode::Gradient,
        _ => ColorMode::Duo,
    };
    let inversion = scene.tuning.flag(manifest, "textInversion");
    let texture_resolution = scene.tuning.number(manifest, "textureResolution");
    let render_resolution =
        super::resolution::render_resolution(width, height, f64::from(texture_resolution), scene.render_quality);
    let show_decor = scene.tuning.flag(manifest, "showDecor");
    let show_blocks = scene.tuning.flag(manifest, "showBlocks");
    let cover_colors = portrait_cover_colors(scene);

    // The deterministic program plus fully-built scenes: recompiled only when the song, the
    // viewport or a build-time tuning input changes.
    // Original requiresTemperaSceneRebuild: every tuning input baked into scenes at build
    // time must key the cache, or a settings change silently keeps the stale scene. Camera
    // and glyph motion are read fresh every frame, so they stay out. The theme keys it too:
    // the palette is baked.
    let key = format!(
        "{}:{}:{}x{}:{}:{}:{}:{}:{}:{}:{}:{}",
        scene.seed,
        scene.lyrics.lines.len(),
        width as u32,
        height as u32,
        whole_line,
        color_mode as u8,
        scene.font_scale,
        settle_stretch,
        show_decor,
        show_blocks,
        scene.theme.name,
        scene.typography.fingerprint(),
    );
    let (poster_title, poster_artist, poster_album) = metadata(scene);
    let key = format!(
        "{key}:{texture_resolution}:{}:{cover_colors:?}:{poster_title}|{poster_artist}|{poster_album}",
        scene.render_quality.normalized().scale
    );
    if *state.program_key.borrow() != key {
        let palette = resolve_palette(scene.theme, color_mode, &cover_colors);
        let options = SceneOptions {
            width,
            height,
            lyrics_font_scale: scene.font_scale as f64,
            font,
            show_decor,
            settle_stretch,
            word_colors: &scene.theme.word_colors,
            gradient: palette.gradient.as_ref().map(|colors| super::compositions::GradientInfo {
                colors: colors.iter().map(|&stop| super::compositions::rgba(stop, 1.0)).collect(),
                angle: 0.0,
            }),
            static_mode: scene.static_mode,
        };
        let (program, scenes) = scene::build_scene(&scene.lyrics.lines, scene.seed, whole_line, &palette, &options);
        *state.program.borrow_mut() = Some(Arc::new(program));
        *state.scenes.borrow_mut() = scenes.into_iter().map(Arc::new).collect();
        *state.poster.borrow_mut() = super::credits::build_poster(
            &palette,
            &poster_title,
            &poster_artist,
            &poster_album,
            width,
            height,
            scene.font_scale as f64,
            show_decor,
        )
        .map(Arc::new);
        *state.palette.borrow_mut() = Some(palette);
        *state.program_key.borrow_mut() = key;
    }
    let palette =
        state.palette.borrow().clone().unwrap_or_else(|| resolve_palette(scene.theme, color_mode, &cover_colors));
    let scenes = state.scenes.borrow().clone();

    state.poster_batch.lock().clear();
    for lane in 0..gpu::MAX_VISIBLE_PARAGRAPHS {
        state.paragraph_mesh_batches[lane].lock().clear();
        state.paragraph_artwork_batches[lane].lock().clear();
        state.paragraph_text_batches[lane].lock().clear();
        state.paragraph_over_batches[lane].lock().clear();
    }

    let animation = match scene.theme.intensity {
        folia_core::AnimationIntensity::Calm => "calm",
        folia_core::AnimationIntensity::Chaotic => "chaotic",
        _ => "normal",
    };
    // 墨染奥行's SmartBeat switch is binary, then crosses 0/1 linearly over 0.6 wall-clock
    // seconds. The ink alpha itself still uses the continuous effect strength below.
    let ink_strength =
        if scene.static_mode { 0.0 } else { f64::from(scene.smart_beat.tempera_ink_strength).clamp(0.0, 2.0) };
    let depth_target = if ink_strength > 0.0 { 1.0 } else { 0.0 };
    let depth_mix = {
        let mut eased = state.depth_mix.borrow_mut();
        let now = std::time::Instant::now();
        let (current, at) = eased.unwrap_or((depth_target, now));
        let step = (now.duration_since(at).as_secs_f64().min(0.1)) / 0.6;
        let next = if depth_target > current { (current + step).min(1.0) } else { (current - step).max(0.0) };
        *eased = Some((next, now));
        next
    };

    let paper = rgb(palette.paper);

    // Visible paragraphs: the active one plus, while its outgoing transition runs, the
    // incoming one pre-rolled through the same window — the swap happens mid-move, exactly
    // like the original runtime's overlap.
    let transitions_enabled = scene.tuning.flag(manifest, "enableTransitions") && !scene.static_mode;
    // The credits tail: once the final paragraph's lyric end passes, the whole scene dims
    // under the rising poster. Without poster metadata the lyric never fades away.
    let final_end = scenes.last().map_or(f64::INFINITY, |scene| scene.paragraph.end_time);
    let has_credits = metadata_present(scene);
    let credits =
        if has_credits { super::credits::credits_frame(time, final_end) } else { super::credits::IDLE_CREDITS_FRAME };
    // Last paragraph whose start has passed (`findTemperaParagraphIndexAtTime`), not the first
    // whose end is still ahead: boundaries often sit inside lyric-free gaps.
    let active_index = scenes.iter().rposition(|scene| time >= scene.paragraph.start_time).unwrap_or(0);
    let mut visible: Vec<(usize, bool)> = Vec::new();
    if !scenes.is_empty() {
        visible.push((active_index, false));
        if transitions_enabled {
            if let Some(outgoing) = scenes.get(active_index).and_then(|scene| scene.paragraph.transition_out) {
                // block-wipe covers the swap itself: its enter phase is the uncover after the
                // boundary, so it is the one transition never pre-rolled through the outgoing window.
                if time >= outgoing.start_time
                    && outgoing.kind != super::types::TransitionKind::BlockWipe
                    && active_index + 1 < scenes.len()
                {
                    visible.push((active_index + 1, true));
                }
            }
        }
    }
    let program = state.program.borrow().clone().expect("compiled above");
    let visible_for_overlay = visible.clone();
    let layer_pool = layer_images_from_toml(scene.tuning.opaque("layerImages"));
    let layer_frequency = f64::from(scene.tuning.number(manifest, "layerImageFrequency"));
    let layer_front = scene.tuning.choice(manifest, "layerImageDepth") == "front";
    let mut transition_blur = 0.0f64;
    let mut paragraph_frames = Vec::new();
    for (lane, (scene_index, is_incoming)) in visible.into_iter().enumerate().take(gpu::MAX_VISIBLE_PARAGRAPHS) {
        let Some(paragraph_scene) = scenes.get(scene_index) else { continue };
        // The paragraph-level transition pose modulates every shot of the scene as one piece;
        // wipe and blur need GPU passes and are documented as later work.
        let transition = super::transitions::scene_transition_frame(
            &program,
            scene_index,
            time,
            is_incoming,
            scenes.get(active_index).and_then(|scene| scene.paragraph.transition_out),
            transitions_enabled,
        );
        transition_blur = transition_blur.max(transition.blur);
        if transition.alpha <= 0.004 {
            continue;
        }
        let mesh_batch = state.paragraph_mesh_batches[lane].clone();
        let artwork_batch = state.paragraph_artwork_batches[lane].clone();
        let text_batch = state.paragraph_text_batches[lane].clone();
        let over_batch = state.paragraph_over_batches[lane].clone();
        let mut mesh = mesh_batch.lock();
        let transition_x = transition.x * width;
        let transition_y = transition.y * height;
        if show_blocks {
            // Paper wash and screentone live inside each paragraph container in the original;
            // they are translucent so overlapping paragraph backdrops composite in order.
            let base_start = mesh.len();
            push_rect(&mut mesh, 0.0, 0.0, width as f32, height as f32, [paper[0], paper[1], paper[2], 0.35]);
            paper_lattice(&mut mesh, width, height, palette.tone4);
            let scene_container = ContainerTransform {
                pivot: (width / 2.0, height / 2.0),
                camera_x: transition_x,
                camera_y: transition_y,
                sin: transition.rotation.sin(),
                cos: transition.rotation.cos(),
                scale: transition.scale,
                alpha: 1.0,
            };
            for vertex in mesh[base_start..].chunks_exact_mut(6) {
                let (x, y) = scene_container.apply(f64::from(vertex[0]), f64::from(vertex[1]));
                vertex[0] = x as f32;
                vertex[1] = y as f32;
            }
        }
        let mut layer_images = Vec::new();
        {
            let mut previous_layer_id: Option<&str> = None;
            let mut layer_choices = Vec::with_capacity(paragraph_scene.shots.len());
            for shot_scene in &paragraph_scene.shots {
                let chosen = shot_image(&layer_pool, layer_frequency, shot_scene.shot_seed, previous_layer_id);
                layer_choices
                    .push(chosen.and_then(|image| layer_pool.iter().position(|candidate| candidate.id == image.id)));
                previous_layer_id = chosen.map(|image| image.id.as_str());
            }
            let active_shot_index = paragraph_scene
                .shots
                .iter()
                .enumerate()
                .rev()
                .find_map(|(index, shot)| (time >= shot.shot.start_time).then_some(index))
                .unwrap_or(0);
            for (shot_index, shot_scene) in paragraph_scene.shots.iter().enumerate() {
                let shot = &shot_scene.shot;
                let handoff = shot_handoff(shot);
                let active = shot_index == active_shot_index;
                let handing_off = shot_index < active_shot_index && shot_exit(shot, time) < 1.0;
                if (!active && !handing_off) || time < shot.start_time || time > shot.end_time + handoff {
                    continue;
                }
                let input = ShotFrameInput {
                    shot,
                    id_hash: shot_scene.id_hash,
                    reveal_done_time: shot_scene.reveal_done_time,
                    time,
                    width,
                    height,
                    camera_intensity,
                    glyph_motion: glyph_motion_amount,
                    animation_intensity: animation,
                    depth_mix,
                    depth_pan,
                    depth_of_field,
                    glyph_depth,
                    echo_count: if scene.tuning.flag(manifest, "showDecor") && !scene.static_mode { 2 } else { 0 },
                };
                let pose = shot_pose(&input);
                if pose.alpha <= 0.004 {
                    continue;
                }
                let rotation = pose.rotation + transition.rotation;
                let container = ContainerTransform {
                    pivot: (width / 2.0, height / 2.0),
                    camera_x: pose.camera_x * transition.scale + transition_x,
                    camera_y: pose.camera_y * transition.scale + transition_y,
                    sin: rotation.sin(),
                    cos: rotation.cos(),
                    scale: pose.scale * transition.scale,
                    alpha: pose.alpha * credits.lyric_alpha,
                };

                if let Some(image_index) = layer_choices.get(shot_index).copied().flatten()
                    && let Some(image) = layer_pool.get(image_index)
                {
                    if let Some(frame) = layer_frame(
                        state,
                        image,
                        shot_scene.shot_seed,
                        time,
                        shot,
                        &container,
                        width,
                        height,
                        layer_front,
                    ) {
                        layer_images.push(frame);
                    }
                }

                // Composition blocks: block pose in shot space first — pivot-centred scale and
                // drift rotation, then the flow-creep translate — then the container transform,
                // then NDC. Alpha folds block, container and the vertex's own.
                if show_blocks {
                    let poses =
                        update_time(&shot_scene.blocks, time, shot.start_time, shot.end_time, shot.lyric_end_time);
                    for (block, block_pose) in shot_scene.blocks.items.iter().zip(poses.iter()) {
                        if !block_pose.visible || block_pose.alpha <= 0.004 {
                            continue;
                        }
                        let (bsin, bcos) = block_pose.rotation.sin_cos();
                        let alpha = block_pose.alpha * container.alpha;
                        for vertex in block.mesh.vertices.chunks_exact(6) {
                            let lx = vertex[0] as f64 - block.pivot.0;
                            let ly = vertex[1] as f64 - block.pivot.1;
                            let sx = lx * block_pose.scale_x;
                            let sy = ly * block_pose.scale_y;
                            let bx = block.pivot.0 + sx * bcos - sy * bsin + block_pose.translate_x;
                            let by = block.pivot.1 + sx * bsin + sy * bcos + block_pose.translate_y;
                            let (wx, wy) = container.apply(bx, by);
                            // Logical pixels — prepare() converts every mesh to NDC on upload.
                            mesh.push(wx as f32);
                            mesh.push(wy as f32);
                            mesh.push(vertex[2]);
                            mesh.push(vertex[3]);
                            mesh.push(vertex[4]);
                            mesh.push(vertex[5] * alpha as f32);
                        }
                    }
                }

                // Text layers. The container transform maps shot-space positions to the screen;
                // rotations compose, scales multiply.
                {
                    let mut text_sprites = text_batch.lock();
                    let mut over_sprites = over_batch.lock();
                    let tone4 = rgb(palette.tone4);
                    let ink = rgb(palette.ink);
                    for glyph in &shot_scene.glyphs {
                        let pose_frame = glyph_pose(glyph, pose.camera_x, pose.camera_y, &input);
                        if !pose_frame.visible {
                            continue;
                        }
                        let (gx, gy) = container.apply(pose_frame.x, pose_frame.y);
                        let rotation = pose_frame.rotation + pose.rotation;
                        let scale_x = pose_frame.scale_x * pose.scale;
                        let scale_y = pose_frame.scale_y * pose.scale;
                        let alpha = pose_frame.alpha * container.alpha;
                        let fill = rgb(glyph.fill);
                        let keyword = glyph.layer == GlyphLayer::Keyword;
                        // The ghost lives *inside* the inverted layer, tinted by the filter with
                        // the glyph — an off-register second printing plate, never a drop shadow.
                        if !keyword && scene.tuning.flag(manifest, "showDecor") {
                            let (sx, sy) =
                                container.apply(pose_frame.x + glyph.shadow_dx, pose_frame.y + glyph.shadow_dy);
                            emit_glyph(
                                &mut text_sprites,
                                state,
                                &glyph.char,
                                glyph.font_size,
                                sx,
                                sy,
                                rotation,
                                scale_x,
                                scale_y,
                                ink,
                                pose_frame.shadow_alpha * container.alpha,
                            );
                        }
                        if keyword {
                            emit_glyph(
                                &mut over_sprites,
                                state,
                                &glyph.char,
                                glyph.font_size,
                                gx,
                                gy,
                                rotation,
                                scale_x,
                                scale_y,
                                fill,
                                alpha,
                            );
                        } else {
                            emit_glyph(
                                &mut text_sprites,
                                state,
                                &glyph.char,
                                glyph.font_size,
                                gx,
                                gy,
                                rotation,
                                scale_x,
                                scale_y,
                                fill,
                                alpha,
                            );
                        }
                        // Motion echoes: dimmed copies trailing back along the entrance vector,
                        // rendered unfiltered above the inverted layer.
                        for echo in pose_frame.echoes.iter().take(pose_frame.echo_count) {
                            let (ex, ey) =
                                container.apply(echo.0 + pose.parallax_x * 0.6, echo.1 + pose.parallax_y * 0.6);
                            let echo_fill = if keyword { fill } else { tone4 };
                            emit_glyph(
                                &mut over_sprites,
                                state,
                                &glyph.char,
                                glyph.font_size,
                                ex,
                                ey,
                                rotation,
                                scale_x,
                                scale_y,
                                echo_fill,
                                echo.2 * container.alpha,
                            );
                        }
                    }

                    // Stray margin glyphs ride the text layer: the inversion colours them with
                    // the lyric, so they read as part of the same printing.
                    for fragment in &shot_scene.fragments {
                        let (fx, fy) = container.apply(fragment.x, fragment.y);
                        emit_glyph(
                            &mut text_sprites,
                            state,
                            &fragment.char,
                            fragment.font_size,
                            fx,
                            fy,
                            fragment.rotation + pose.rotation,
                            pose.scale,
                            pose.scale,
                            ink,
                            fragment.alpha * container.alpha,
                        );
                    }
                }

                // The watermark sits in the artwork the inversion reads: the lyric flips colour
                // where it crosses those strokes.
                if let Some(watermark) = &shot_scene.watermark {
                    // Back layer parallax: camera * (0.55 - 1). Echoes use the front factor
                    // camera * (1.6 - 1); lyrics and fragments stay unshifted for inversion.
                    let (wx, wy) =
                        container.apply(watermark.x + pose.parallax_x * -0.45, watermark.y + pose.parallax_y * -0.45);
                    let tone4 = rgb(palette.tone4);
                    let mut artwork_sprites = artwork_batch.lock();
                    let back_blur = if scene.static_mode {
                        0.0
                    } else {
                        1.6 * (width / 1280.0) * f64::from(scene.tuning.number(manifest, "depthOfField")) * depth_mix
                    };
                    emit_glyph_blurred(
                        &mut artwork_sprites,
                        state,
                        &watermark.text,
                        watermark.font_size,
                        wx,
                        wy,
                        watermark.rotation + pose.rotation,
                        pose.scale,
                        pose.scale,
                        tone4,
                        watermark.alpha * container.alpha,
                        back_blur,
                    );
                }
            }
        }
        drop(mesh);
        paragraph_frames.push((
            scene_index,
            gpu::ParagraphFrame {
                artwork_mesh: mesh_batch,
                artwork_glyphs: artwork_batch,
                text_glyphs: text_batch,
                over_glyphs: over_batch,
                layer_images,
                alpha: transition.alpha as f32,
                transition_blur: transition.blur as f32,
                post: super::postchain::Post::default(),
            },
        ));
    }

    // The difference filter uniforms for this frame: gradient mode sweeps the text ramp as a
    // tint; without it the inversion trades plain ink and paper.
    let tint: Option<Vec<folia_core::Rgb>> = palette.text_gradient.clone();
    let uniforms =
        difference_uniforms(palette.ink, palette.paper, 0.5, tint.as_deref(), (width as f32, height as f32), {
            let physical = super::resolution::physical_size(width, height, render_resolution);
            (physical[0] as f32, physical[1] as f32)
        });

    // End-credits print poster: independent meshes/text above the faded scene. Mesh and glyph
    // emission happens before the overlay so registration marks stay topmost.
    let mut poster_mesh = Vec::new();
    if credits.active {
        if let Some(poster) = state.poster.borrow().clone() {
            let mut over_sprites = state.poster_batch.lock();
            emit_credits_poster(
                state,
                &poster,
                &credits,
                time - final_end,
                width,
                height,
                &mut poster_mesh,
                &mut over_sprites,
            );
        }
    }

    // The frame layer above the scene: corner registration marks and, while a paragraph
    // transition sweep runs, the wipe block. Both are screen-space with no camera — exactly
    // where the original hangs its stage-top overlay container.
    let mut overlay_mesh = Vec::new();
    if scene.tuning.flag(manifest, "showCornerMarks") {
        overlay_mesh.extend(super::overlay::corner_marks(width as f32, height as f32, scene.theme.primary));
    }
    if transitions_enabled {
        for (scene_index, is_incoming) in visible_for_overlay {
            let transition = super::transitions::scene_transition_frame(
                &program,
                scene_index,
                time,
                is_incoming,
                scenes.get(active_index).and_then(|scene| scene.paragraph.transition_out),
                transitions_enabled,
            );
            if (0.001..1.999).contains(&transition.wipe) {
                overlay_mesh.extend(super::overlay::wipe_block(
                    transition.wipe,
                    transition.wipe_angle,
                    width as f32,
                    height as f32,
                    palette.tone3,
                ));
            }
        }
    }

    let post_enabled = scene.tuning.flag(manifest, "postProcessEnabled") && !scene.static_mode;
    // Compression is a property of every scene-container filter in the original, including a
    // transition blur attached while the rest of the post chain is switched off.
    let texture_scale = if scene.tuning.flag(manifest, "postProcessTextureCompression") {
        (1.0 / render_resolution).min(1.0)
    } else {
        1.0
    };
    let post = if post_enabled {
        super::postchain::Post {
            lens_distortion: scene.tuning.number(manifest, "postProcessLensDistortion") as f32,
            grain: scene.tuning.number(manifest, "postProcessGrain") as f32 * 0.35,
            contrast: scene.tuning.number(manifest, "postProcessContrast") as f32 * 0.5,
            rgb_shift: scene.tuning.number(manifest, "postProcessRgbShift") as f32,
            vignette: scene.tuning.number(manifest, "postProcessVignette") as f32,
            grain_seed: (crate::seed_hash::hash_seed(&format!(
                "{}:{}",
                program.seed,
                program.paragraphs.get(active_index).map(|paragraph| paragraph.id.as_str()).unwrap_or("empty")
            )) % 10_000) as f32
                / 10_000.0,
            texture_scale: texture_scale as f32,
        }
    } else {
        super::postchain::Post { texture_scale: texture_scale as f32, ..Default::default() }
    };
    // The original reads the beat service's heard time while playing, but that heard time is
    // null through a pause and the runtime falls back to its frozen frame time.
    let ink_time = if scene.paused { time } else { scene.smart_beat.heard };
    let ink = if scene.static_mode {
        super::ink_flash::ink_flash_frame(ink_time, width, height, 0.0, None, active_index)
    } else {
        super::ink_flash::ink_flash_frame(ink_time, width, height, ink_strength, scene.smart_beat.drums, active_index)
    };
    let post_for = |scene_index: usize| {
        let mut paragraph_post = post;
        if post_enabled {
            paragraph_post.grain_seed =
                (crate::seed_hash::hash_seed(&format!(
                    "{}:{}",
                    program.seed,
                    program.paragraphs.get(scene_index).map(|paragraph| paragraph.id.as_str()).unwrap_or("empty")
                ))
                    % 10_000) as f32
                    / 10_000.0;
        }
        paragraph_post
    };
    let paragraphs = paragraph_frames
        .into_iter()
        .map(|(scene_index, mut frame)| {
            frame.post = post_for(scene_index);
            frame
        })
        .collect();
    let quality = scene.render_quality.normalized();
    let antialias = match quality.antialias {
        folia_core::LyricAntialias::Auto => !post_enabled,
        folia_core::LyricAntialias::On => true,
        folia_core::LyricAntialias::Off => false,
    };
    let accent = rgb(palette.accent);
    gpu::Frame {
        poster_mesh,
        poster_glyphs: state.poster_batch.clone(),
        overlay_mesh,
        paragraphs,
        clear: [paper[0], paper[1], paper[2], 1.0],
        resolution: [width as f32, height as f32],
        render_resolution: render_resolution as f32,
        difference: uniforms,
        inversion,
        filter_on: inversion || tint.is_some(),
        transition_blur: transition_blur as f32,
        post,
        antialias,
        ink,
        ink_color: accent,
    }
}

/// The canvas fallback — preview thumbnails and the software path draw the print-composition
/// silhouette: a tilted mass over a flat field with a hard seam, Tempera's signature.
pub fn draw_fallback(scene: &Scene, frame: &mut folia_visualizer_core::canvas::Frame, size: Size) {
    use folia_visualizer_core::canvas::{Path, Stroke};
    if !scene.backdrop {
        return;
    }
    let ink = crate::color(scene.theme.primary, 0.85);
    let accent = crate::color(scene.theme.accent, 0.55);
    let paper = crate::color(scene.theme.background, 0.95);
    // A hard-edged tone mass across the middle, the type block on top of it, one hairline —
    // the inversion silhouette in miniature.
    frame.fill_rectangle(
        folia_visualizer_core::core::Point::new(size.width * 0.08, size.height * 0.3),
        Size::new(size.width * 0.55, size.height * 0.4),
        accent,
    );
    frame.fill_rectangle(
        folia_visualizer_core::core::Point::new(size.width * 0.3, size.height * 0.42),
        Size::new(size.width * 0.45, size.height * 0.16),
        paper,
    );
    frame.stroke(
        &Path::line(
            folia_visualizer_core::core::Point::new(size.width * 0.3, size.height * 0.5),
            folia_visualizer_core::core::Point::new(size.width * 0.75, size.height * 0.5),
        ),
        Stroke::default().with_color(ink).with_width(size.height * 0.045),
    );
    frame.stroke(
        &Path::line(
            folia_visualizer_core::core::Point::new(size.width * 0.08, size.height * 0.22),
            folia_visualizer_core::core::Point::new(size.width * 0.92, size.height * 0.22),
        ),
        Stroke::default().with_color(ink).with_width(1.4),
    );
}
