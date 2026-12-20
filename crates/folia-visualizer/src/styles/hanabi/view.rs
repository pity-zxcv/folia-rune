// Hanabi's iced integration: the compiled program cached per song, paragraph scenes built
// lazily and cached ±1 around the active one, each frame composed and emitted into meshes,
// particle sprites and glyph sprites. Composition is pure evaluation over absolute playback
// time — seeks repaint the identical frame. v1 omits: bloom/glow, transition blur, beat
// effects, the credits card and unit collage (see the porting doc).
use super::ambient::{Ambient, AmbientOptions};
use super::color::ColorMode;
use super::emit::{self, CollageCache, Emission};
use super::fireworks::Fireworks;
use super::frame::Affine;
use super::gpu;
use super::overlay::OverlayPrim;
use super::program::{self, Program};
use super::scene::{HanabiScene, SceneOptions, SceneTheme, SceneTuning};
use super::tuning as hanabi_tuning;
use super::unit::{scene_shots_of_paragraph, unit_seed};
use crate::Scene;
use folia_render::glyphs::{Batch, Mark, Sprite};
use folia_render_text::glyphs::shape;
use folia_visualizer_core as vcore;
use folia_visualizer_core::core::mouse;
use folia_visualizer_core::core::{Rectangle, Size};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
/// Per-widget caches: the compiled program, paragraph scenes, shaping and the sprite batch.
pub struct ViewState {
    program: RefCell<Option<Arc<Program>>>,
    program_key: RefCell<String>,
    scenes: RefCell<HashMap<usize, HanabiScene>>,
    ambient: RefCell<HashMap<usize, Ambient>>,
    collage: RefCell<CollageCache>,
    shaped: RefCell<HashMap<String, Arc<folia_render::glyphs::Shaped>>>,
    font: Cell<folia_visualizer_core::core::Font>,
    batch: Batch,
    geometry: gpu::GeometryBuffers,
    pub owner: Arc<AtomicBool>,
}
impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            program: RefCell::new(None),
            program_key: RefCell::new(String::new()),
            scenes: RefCell::new(HashMap::new()),
            ambient: RefCell::new(HashMap::new()),
            collage: RefCell::new(CollageCache::new()),
            shaped: RefCell::new(HashMap::new()),
            font: Cell::new(folia_visualizer_core::core::Font::DEFAULT),
            batch: Batch::default(),
            geometry: gpu::GeometryBuffers::default(),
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
fn hex(color: folia_core::Rgb) -> u32 {
    ((color.r as u32) << 16) | ((color.g as u32) << 8) | color.b as u32
}
fn rgbf(color: u32) -> [f32; 3] {
    [((color >> 16) & 0xff) as f32 / 255.0, ((color >> 8) & 0xff) as f32 / 255.0, (color & 0xff) as f32 / 255.0]
}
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
/// One glyph sprite centred on its anchor, matching tempera's emission: the pen shifts back
/// half the shaped width, axes carry rotation and scale.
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
    outline: f32,
    max_width: Option<f64>,
) {
    if alpha <= 0.004 || text.is_empty() {
        return;
    }
    let shaped = shaped_glyph(state, text, font_size as f32);
    let fit = max_width
        .filter(|cap| *cap > 0.0 && shaped.width as f64 > *cap)
        .map(|cap| cap / shaped.width as f64)
        .unwrap_or(1.0);
    let scale_x = scale_x * fit;
    let scale_y = scale_y * fit;
    let (sin, cos) = rotation.sin_cos();
    let axes = [(cos * scale_x) as f32, (sin * scale_x) as f32, (-sin * scale_y) as f32, (cos * scale_y) as f32];
    for sg in &shaped.glyphs {
        sprites.push(Sprite {
            mark: Mark::Glyph { glyph: *sg, size: font_size as f32, outline, max_scale: 2.0 },
            anchor: [x as f32, y as f32],
            pen: [sg.x - shaped.width / 2.0, shaped.baseline + sg.y],
            axes,
            color: [color[0], color[1], color[2], alpha as f32],
        });
    }
}
fn tuning_of(scene: &Scene) -> hanabi_tuning::HanabiTuning {
    let manifest = super::tuning::manifest();
    let v = &scene.tuning;
    hanabi_tuning::HanabiTuning {
        color_mode: match v.choice(manifest, "colorMode") {
            "theme" => ColorMode::Theme,
            "mixed" => ColorMode::Mixed,
            _ => ColorMode::Vivid,
        },
        spark_amount: v.number(manifest, "sparkAmount") as f64,
        ornament_amount: v.number(manifest, "ornamentAmount") as f64,
        text_motion: v.number(manifest, "textMotion") as f64,
        block_opacity: v.number(manifest, "blockOpacity") as f64,
        rise_speed: v.number(manifest, "riseSpeed") as f64,
        spin: v.number(manifest, "spin") as f64,
        ambient: v.number(manifest, "ambient") as f64,
        glow: v.number(manifest, "glow") as f64,
        bloom: v.number(manifest, "bloom") as f64,
        chorus_bloom: v.number(manifest, "chorusBloom") as f64,
        launches: v.flag(manifest, "launches"),
        overlay_frame: v.flag(manifest, "overlayFrame"),
        text_only: v.flag(manifest, "textOnly"),
        sky: v.number(manifest, "sky") as f64,
        collage: v.number(manifest, "collage") as f64,
        render_quality: match v.choice(manifest, "renderQuality") {
            "balanced" => hanabi_tuning::RenderQuality::Balanced,
            "low" => hanabi_tuning::RenderQuality::Low,
            _ => hanabi_tuning::RenderQuality::Full,
        },
    }
}
fn motion_of(scene: &Scene) -> f64 {
    match scene.theme.intensity {
        folia_core::AnimationIntensity::Calm => 0.6,
        folia_core::AnimationIntensity::Chaotic => 1.4,
        _ => 1.0,
    }
}
/// Build one paragraph's scene, the unit adapter's conversion plus the scene options.
fn build_unit(
    program: &Program,
    lines: &[folia_core::Line],
    index: usize,
    width: f64,
    height: f64,
    scene: &Scene,
    tuning: &hanabi_tuning::HanabiTuning,
) -> Option<HanabiScene> {
    let paragraph = program.paragraphs.get(index)?;
    let shots = scene_shots_of_paragraph(lines, paragraph);
    let seed = unit_seed(program, paragraph);
    let motifs: Vec<String> = {
        let mut motifs: Vec<String> = Vec::new();
        let title = scene.title.trim();
        if !title.is_empty() {
            motifs.push(title.to_string());
        }
        motifs.push("HANABI".to_string());
        motifs.push("花火".to_string());
        motifs
    };
    let opening = super::unit::opening_card(
        program,
        index,
        if scene.title.trim().is_empty() { None } else { Some(scene.title.trim()) },
        if scene.artist.trim().is_empty() { None } else { Some(scene.artist.trim()) },
    );
    let options = SceneOptions {
        width,
        height,
        seed: &seed,
        shots,
        start_time: paragraph.start_time,
        end_time: paragraph.end_time,
        font_scale: scene.font_scale.max(0.1) as f64,
        font: scene.typography.font(folia_visualizer_core::core::Font::DEFAULT),
        exit_start: paragraph.transition_out.map(|transition| transition.start_time),
        motifs: &motifs,
        opening,
        icons: &[],
        spin_direction: hanabi_tuning::spin_direction(&program.seed),
    };
    let scene_tuning = SceneTuning {
        rise_speed: tuning.rise_speed,
        spin: tuning.spin,
        collage: tuning.collage,
        ornament_amount: tuning.ornament_amount,
        spark_amount: tuning.spark_amount,
        text_motion: tuning.text_motion,
        block_opacity: tuning.block_opacity,
        text_only: tuning.text_only,
        launches: tuning.launches,
        color_mode: tuning.color_mode,
    };
    // Night sky deep enough: palette resolves against the night background, not the theme's.
    let dark = !tuning.text_only && tuning.sky >= 0.5;
    let background = if dark { 0x0b0d24 } else { hex(scene.theme.background) };
    let theme = SceneTheme {
        primary: hex(scene.theme.primary),
        accent: hex(scene.theme.accent),
        secondary: hex(scene.theme.secondary),
        background,
        motion: motion_of(scene),
        word_colors: scene
            .theme
            .word_colors
            .iter()
            .filter_map(|wc| {
                let digits = wc.color.trim_start_matches('#');
                u32::from_str_radix(if digits.len() > 6 { &digits[..6] } else { digits }, 16)
                    .ok()
                    .map(|color| (wc.word.clone(), color))
            })
            .collect(),
    };
    Some(super::scene::build_scene(&options, &scene_tuning, &theme))
}
/// Compose one frame: sky, visible paragraph layers in order, overlay frame on top.
fn shared_frame(
    geometry: &gpu::GeometryBuffers,
    glyphs: Batch,
    bloom: super::tuning::BloomPreset,
    blur: f32,
) -> gpu::Frame {
    gpu::Frame {
        sky_mesh: geometry.sky_mesh.clone(),
        mesh: geometry.mesh.clone(),
        sprites: geometry.sprites.clone(),
        additive: geometry.additive.clone(),
        overlay_mesh: geometry.overlay_mesh.clone(),
        glyphs,
        clear: [0.0, 0.0, 0.0, 0.0],
        bloom,
        blur,
    }
}

pub fn compose(scene: &Scene, state: &ViewState, size: Size) -> gpu::Frame {
    let font = scene.typography.font(folia_visualizer_core::core::Font::DEFAULT);
    state.font.set(font);
    let width = size.width.max(1.0) as f64;
    let height = size.height.max(1.0) as f64;
    let time = scene.time.max(0.0);
    let tuning = tuning_of(scene);
    // Recompile and rebuild only when a scene-baked input changes — the original's
    // requiresHanabiSceneRebuild mirror.
    let key = format!(
        "{}:{}:{}x{}:{:?}:{}:{}:{}:{}",
        scene.seed,
        scene.lyrics.lines.len(),
        width as u32,
        height as u32,
        tuning.color_mode,
        scene.font_scale,
        scene.theme.name,
        scene.title.trim(),
        scene.typography.fingerprint(),
    );
    if *state.program_key.borrow() != key {
        let program = Arc::new(program::compile(&scene.lyrics.lines, scene.seed, &program::DEFAULT_PARAMS, None));
        *state.program.borrow_mut() = Some(program);
        *state.program_key.borrow_mut() = key;
        state.scenes.borrow_mut().clear();
        state.ambient.borrow_mut().clear();
    }
    let Some(program) = state.program.borrow().clone() else {
        state.geometry.clear();
        return shared_frame(&state.geometry, state.batch.clone(), super::tuning::BloomPreset::default(), 0.0);
    };
    let mut out = Emission {
        sky_mesh: state.geometry.sky_mesh.take(),
        mesh: state.geometry.mesh.take(),
        sprites: state.geometry.sprites.take(),
        additive: state.geometry.additive.take(),
        glyphs: Vec::new(),
    };
    out.sky_mesh.clear();
    out.mesh.clear();
    out.sprites.clear();
    out.additive.clear();
    let mut overlay_mesh = state.geometry.overlay_mesh.take();
    overlay_mesh.clear();
    // Sky first: runtime-level, never fading with paragraph transitions.
    let sky_alpha = if tuning.text_only { 0.0 } else { tuning.sky };
    emit::emit_sky(&mut out.sky_mesh, width, height, hex(scene.theme.accent), sky_alpha);
    // Beat effects: the clock's events become deterministic per-beat shells inside the
    // scene; strength rides the loudness envelope (v1 uses the raw heard level — the
    // original rescales against the song's own envelope, documented as a follow-up).
    let beats: Option<Vec<super::scene::SceneBeat>> = scene.smart_beat.beats.map(|events| {
        events
            .iter()
            .map(|event| super::scene::SceneBeat {
                t: event.time,
                downbeat: event.downbeat,
                gain: super::beatfx::beat_gain(event.downbeat, event.impact, event.rhythmic, event.track_scale),
            })
            .collect()
    });
    let beat_burst_strength = f64::from(scene.smart_beat.hanabi_beat_bursts_strength);
    let beat_pulse_strength = f64::from(scene.smart_beat.hanabi_beat_pulse_strength);
    let (pulse_beat, pulse_downbeat, pulse_sign) = beats
        .as_deref()
        .map(|events| super::beatfx::pulse_envelopes(events, time, beat_pulse_strength))
        .unwrap_or((0.0, 0.0, 1.0));
    let beat_pulse = super::beatfx::resolve_hanabi_beat_pulse(pulse_beat, pulse_downbeat, pulse_sign);
    let frames = super::scene_frames::resolve_scene_frames(&program, time, !scene.static_mode);
    let has_credits_metadata =
        !scene.title.trim().is_empty() || !scene.artist.trim().is_empty() || !scene.album.trim().is_empty();
    let credits_frame = program
        .lyric_end_time
        .filter(|_| has_credits_metadata)
        .map(|end| super::credits::resolve_credits_frame(time, end));
    let lyric_alpha = credits_frame.as_ref().filter(|frame| frame.active).map(|frame| frame.lyric_alpha).unwrap_or(1.0);
    let lyric_blur = credits_frame.as_ref().filter(|frame| frame.active).map(|frame| frame.lyric_blur).unwrap_or(0.0);
    let mut scene_blur = 0.0f64;
    {
        let mut scenes = state.scenes.borrow_mut();
        let mut ambients = state.ambient.borrow_mut();
        let mut collage_cache = state.collage.borrow_mut();
        // Keep the active paragraph ±1, matching the original's scene cache window.
        let keep: Vec<usize> = frames
            .layers
            .iter()
            .map(|layer| layer.index)
            .chain(((frames.active_index - 1).max(0) as usize)..=((frames.active_index + 1).max(0) as usize))
            .collect::<Vec<_>>();
        scenes.retain(|index, _| keep.contains(index));
        ambients.retain(|index, _| keep.contains(index));
        let mut sprites_acc: Vec<Sprite> = Vec::new();
        for layer in &frames.layers {
            let layer_alpha = layer.frame.alpha * lyric_alpha;
            scene_blur = scene_blur.max(layer.frame.blur).max(lyric_blur);
            if layer_alpha <= 0.002 {
                continue;
            }
            if !scenes.contains_key(&layer.index) {
                if let Some(built) =
                    build_unit(&program, &scene.lyrics.lines, layer.index, width, height, scene, &tuning)
                {
                    scenes.insert(layer.index, built);
                }
            }
            let Some(unit) = scenes.get_mut(&layer.index) else { continue };
            // Ambient: per-unit seeded particles, density by tuning and quality tier.
            if tuning.ambient > 0.0 && !tuning.text_only && !ambients.contains_key(&layer.index) {
                let palette = unit.shots.first().map(|shot| shot.palette.clone());
                if let Some(palette) = palette {
                    let seed = format!("{}:ambient", unit_seed(&program, &program.paragraphs[layer.index]));
                    let distant_rate = unit
                        .profiles
                        .iter()
                        .map(|profile| match profile.mood {
                            super::types::Mood::Quiet => 0.08,
                            super::types::Mood::Neutral => 0.2,
                            super::types::Mood::Loud => 0.35,
                        })
                        .sum::<f64>()
                        / unit.profiles.len().max(1) as f64;
                    let density =
                        tuning.ambient.min(2.0) * super::tuning::quality_profile(tuning.render_quality).ambient_scale;
                    ambients.insert(
                        layer.index,
                        Ambient::new(&AmbientOptions {
                            width,
                            height,
                            palette: &palette,
                            density,
                            seed: &seed,
                            distant_rate,
                            start_time: program.paragraphs[layer.index].start_time,
                            end_time: program.paragraphs[layer.index].end_time,
                        }),
                    );
                }
            }
            let ambient = ambients.get_mut(&layer.index);
            let unit_collage_input = (!tuning.text_only && tuning.collage > 0.0)
                .then(|| {
                    unit.shots.first().map(|lead| {
                        let seed = unit_seed(&program, &program.paragraphs[layer.index]);
                        (seed, lead.palette.paper, tuning.collage.min(2.0), program.paragraphs[layer.index].start_time)
                    })
                })
                .flatten();
            let frame = unit.compose_frame(time, beats.as_deref(), beat_burst_strength, ambient, unit_collage_input);
            let mut layer_out = Emission::default();
            emit::emit_frame_at(&frame, unit, time, &mut collage_cache, layer_alpha, &mut layer_out);
            // The transition's layer transform: scale/rotation about the screen centre plus
            // the vertical offset. Positions bake; sprite rotations pick the rotation up.
            if layer.frame.scale != 1.0
                || layer.frame.rotation != 0.0
                || layer.frame.y != 0.0
                || beat_pulse.scale != 1.0
                || beat_pulse.rotation != 0.0
            {
                let spin_turn =
                    if tuning.text_only { 0.0 } else { tuning.spin * hanabi_tuning::spin_direction(&program.seed) };
                let rotation = layer.frame.rotation * spin_turn + beat_pulse.rotation;
                let (cx, cy) = (width / 2.0, height / 2.0);
                let (sin, cos) = rotation.sin_cos();
                let s = layer.frame.scale * beat_pulse.scale;
                let dy = layer.frame.y * height;
                let affine: Affine = [
                    cos * s,
                    sin * s,
                    -sin * s,
                    cos * s,
                    cx - cos * s * cx + sin * s * cy,
                    cy + dy - sin * s * cx - cos * s * cy,
                ];
                emit::transform_mesh(&mut layer_out.mesh, affine);
                emit::transform_mesh(&mut layer_out.sky_mesh, affine);
                transform_sprite_positions(&mut layer_out.sprites, affine, rotation, s);
                transform_sprite_positions(&mut layer_out.additive, affine, rotation, s);
            }
            out.mesh.extend_from_slice(&layer_out.mesh);
            out.sprites.extend_from_slice(&layer_out.sprites);
            out.additive.extend_from_slice(&layer_out.additive);
            // Ornament stamp glyphs and collage lettering, emitted in stage space; the
            // transition transform re-applies to their positions exactly like the sprites.
            for glyph in &layer_out.glyphs {
                let (gx, gy) = if layer.frame.scale != 1.0
                    || layer.frame.rotation != 0.0
                    || layer.frame.y != 0.0
                    || beat_pulse.scale != 1.0
                    || beat_pulse.rotation != 0.0
                {
                    let spin_turn =
                        if tuning.text_only { 0.0 } else { tuning.spin * hanabi_tuning::spin_direction(&program.seed) };
                    let rotation = layer.frame.rotation * spin_turn + beat_pulse.rotation;
                    let (sin, cos) = rotation.sin_cos();
                    let s = layer.frame.scale * beat_pulse.scale;
                    let (cx, cy) = (width / 2.0, height / 2.0);
                    let dy = layer.frame.y * height;
                    let affine: super::frame::Affine = [
                        cos * s,
                        sin * s,
                        -sin * s,
                        cos * s,
                        cx - cos * s * cx + sin * s * cy,
                        cy + dy - sin * s * cx - cos * s * cy,
                    ];
                    super::frame::apply(affine, glyph.x, glyph.y)
                } else {
                    (glyph.x, glyph.y)
                };
                emit_glyph(
                    &mut sprites_acc,
                    state,
                    &glyph.text,
                    glyph.size.max(1.0),
                    gx,
                    gy,
                    glyph.rotation,
                    glyph.scale_x,
                    glyph.scale_y,
                    rgbf(glyph.tint),
                    glyph.alpha,
                    glyph.outline,
                    glyph.max_width,
                );
            }
            // Text glyphs into the shared batch: the frame's per-glyph states positioned by
            // the same affine the mesh used.
            for shot_frame in &frame.shots {
                let Some(text_frame) = &shot_frame.text else { continue };
                let shot = &unit.shots[shot_frame.index];
                let Some(line_text) = &shot.line_text else { continue };
                if shot.text_hidden {
                    continue;
                }
                let camera = emit::camera_affine(&frame.camera, frame.width, frame.height);
                let affine = super::frame::compose(camera, shot_frame.transform);
                let rotation_add = shot_frame.rotation_add;
                for glyph in &text_frame.glyphs {
                    if !glyph.visible {
                        continue;
                    }
                    let Some(placed) = line_text.placement.glyphs.get(glyph.index) else { continue };
                    let (x, y) = super::frame::apply(affine, glyph.x, glyph.y);
                    // The frame scale composes placement size / rest size; emission sizes the
                    // shaped glyph at rest size and scales by the frame's ratio.
                    let rest = glyph.size.max(1.0);
                    let color = rgbf(glyph.tint);
                    if let Some(shadow) = &glyph.shadow {
                        let (sx, sy) = super::frame::apply(affine, shadow.x, shadow.y);
                        emit_glyph(
                            &mut sprites_acc,
                            state,
                            &placed.char,
                            rest,
                            sx,
                            sy,
                            shadow.rotation + rotation_add,
                            shadow.scale_x.max(0.0),
                            shadow.scale_y.max(0.0),
                            rgbf(shadow.tint),
                            shadow.alpha * layer_alpha,
                            0.0,
                            None,
                        );
                    }
                    emit_glyph(
                        &mut sprites_acc,
                        state,
                        &placed.char,
                        rest,
                        x,
                        y,
                        glyph.rotation + rotation_add,
                        glyph.scale_x.max(0.0),
                        glyph.scale_y.max(0.0),
                        color,
                        glyph.alpha * layer_alpha,
                        0.0,
                        None,
                    );
                }
            }
        }
        // Credits draw above the (possibly blurred) lyric scene. The title follows the
        // original's timings; detail labels and the four-shot firework finale use the exact
        // constants and deterministic burst plan from credits.rs.
        if let Some(credits) = credits_frame.as_ref().filter(|frame| frame.active && frame.poster_alpha > 0.002) {
            if let Some(end) = program.lyric_end_time {
                let elapsed = time - end;
                let palette = super::color::resolve_palette(
                    super::types::PaletteRole::Kawaii,
                    hex(scene.theme.primary),
                    hex(scene.theme.accent),
                    hex(scene.theme.secondary),
                    hex(scene.theme.background),
                    tuning.color_mode,
                );
                let alpha = credits.poster_alpha;
                let (credit_bursts, credit_launches) = super::credits::credits_events(width, height, palette.glow);
                let mut rig = Fireworks::new(width, height, palette.clone(), tuning.spark_amount.max(0.0), 1400);
                for spark in rig.update(elapsed, &credit_bursts, &credit_launches) {
                    let additive = matches!(spark.texture, super::burst_plan::SparkTexture::Flash);
                    emit::sprite(
                        if additive { &mut out.additive } else { &mut out.sprites },
                        emit::spark_texture_index(spark.texture),
                        spark.x,
                        spark.y,
                        spark.width,
                        spark.height,
                        spark.rotation,
                        spark.alpha * alpha,
                        spark.tint,
                    );
                }
                // A soft paper band behind the title, echoing the original's band block.
                let band_h = height.min(width) * 0.16;
                let bw = width * 0.72;
                let cx = width / 2.0;
                let cy = height * 0.5;
                let rgbv = rgbf(palette.blocks.first().copied().unwrap_or(palette.accent));
                let mut quad = |x0: f64, y0: f64, x1: f64, y1: f64| {
                    let v = |x: f64, y: f64| [x as f32, y as f32, rgbv[0], rgbv[1], rgbv[2], (0.72 * alpha) as f32];
                    out.mesh.extend_from_slice(&v(x0, y0));
                    out.mesh.extend_from_slice(&v(x1, y0));
                    out.mesh.extend_from_slice(&v(x0, y1));
                    out.mesh.extend_from_slice(&v(x1, y0));
                    out.mesh.extend_from_slice(&v(x1, y1));
                    out.mesh.extend_from_slice(&v(x0, y1));
                };
                quad(cx - bw / 2.0, cy - band_h / 2.0, cx + bw / 2.0, cy + band_h / 2.0);
                // The credits-specific scrapbook arrangement: film and lace strips, the bloom
                // icon pop, four title-corner stickers and six sticker balloons. The balloons'
                // clock wraps after their first full cycle, exactly like the parked pixi card.
                if tuning.collage > 0.0 && !tuning.text_only {
                    let collage_plan = super::credits::credits_collage_plan(width, height, &scene.theme.lyrics_icons);
                    let collage_time = super::credits::credits_collage_time(elapsed);
                    let prims = super::collage_view::eval_shot_collage(&collage_plan, collage_time);
                    let mut collage_out = Emission::default();
                    emit::emit_collage(
                        &prims,
                        super::frame::IDENTITY,
                        0.0,
                        alpha,
                        &mut collage_cache,
                        &mut collage_out,
                    );
                    out.mesh.extend_from_slice(&collage_out.mesh);
                    out.sprites.extend_from_slice(&collage_out.sprites);
                    out.additive.extend_from_slice(&collage_out.additive);
                    for glyph in &collage_out.glyphs {
                        emit_glyph(
                            &mut sprites_acc,
                            state,
                            &glyph.text,
                            glyph.size.max(1.0),
                            glyph.x,
                            glyph.y,
                            glyph.rotation,
                            glyph.scale_x,
                            glyph.scale_y,
                            rgbf(glyph.tint),
                            glyph.alpha,
                            glyph.outline,
                            glyph.max_width,
                        );
                    }
                }
                let title = scene.title.trim();
                if !title.is_empty() {
                    let chars: Vec<char> = title.chars().collect();
                    let step = (2.0 / chars.len().max(1) as f64).min(0.12);
                    let size = width.min(height) * 0.11;
                    let total = chars.len() as f64 * size * 0.82;
                    for (index, ch) in chars.iter().enumerate() {
                        let local = ((elapsed - 1.45 - index as f64 * step) / 0.4).clamp(0.0, 1.0);
                        if local <= 0.0 {
                            continue;
                        }
                        let pop = 1.0 + (1.0 - local) * 0.45;
                        emit_glyph(
                            &mut sprites_acc,
                            state,
                            &ch.to_string(),
                            size,
                            cx - total / 2.0 + (index as f64 + 0.5) * total / chars.len().max(1) as f64,
                            cy,
                            0.0,
                            pop,
                            pop,
                            rgbf(palette.paper),
                            local * alpha,
                            0.0,
                            None,
                        );
                    }
                }
                let title_done =
                    1.45 + (2.0 / title.chars().count().max(1) as f64).min(0.12) * title.chars().count() as f64 + 0.4;
                let detail = |text: &str,
                              y: f64,
                              size: f64,
                              at: f64,
                              spacing: f64,
                              sprites_acc: &mut Vec<Sprite>,
                              out_mesh: &mut Vec<f32>| {
                    let _ = out_mesh;
                    let a = ((elapsed - at) / 0.4).clamp(0.0, 1.0) * alpha;
                    if !text.trim().is_empty() && a > 0.0 {
                        emit_glyph(
                            sprites_acc,
                            state,
                            &text.to_uppercase(),
                            size,
                            width / 2.0,
                            y,
                            0.0,
                            1.0 + spacing * 0.0,
                            1.0,
                            rgbf(palette.paper),
                            a,
                            0.0,
                            Some(width * 0.7),
                        );
                    }
                };
                detail(
                    &scene.artist,
                    height * 0.66,
                    (height * 0.03).max(13.0),
                    title_done + 0.18,
                    0.3,
                    &mut sprites_acc,
                    &mut out.mesh,
                );
                detail(
                    &scene.album,
                    height * 0.35,
                    (height * 0.03).max(13.0) * 0.8,
                    title_done + 0.42,
                    0.16,
                    &mut sprites_acc,
                    &mut out.mesh,
                );
            }
        }
        // Move the accumulated glyphs into the shared batch.
        {
            let mut batch = state.batch.lock();
            batch.clear();
            batch.extend(sprites_acc.drain(..));
        }
    }
    // The overlay frame: static layout, screen space, no camera.
    if tuning.overlay_frame && !tuning.text_only {
        let dark = tuning.sky >= 0.5;
        let background = if dark { 0x0b0d24 } else { hex(scene.theme.background) };
        let palette = super::color::resolve_palette(
            super::types::PaletteRole::Festival,
            hex(scene.theme.primary),
            hex(scene.theme.accent),
            hex(scene.theme.secondary),
            background,
            tuning.color_mode,
        );
        for prim in super::overlay::layout_hanabi_overlay(width, height, &palette) {
            emit_overlay_prim(&mut overlay_mesh, &prim);
        }
    }
    state.geometry.sky_mesh.replace(out.sky_mesh);
    state.geometry.mesh.replace(out.mesh);
    state.geometry.sprites.replace(out.sprites);
    state.geometry.additive.replace(out.additive);
    state.geometry.overlay_mesh.replace(overlay_mesh);
    shared_frame(
        &state.geometry,
        state.batch.clone(),
        super::tuning::BloomPreset::of(if tuning.text_only { 0.0 } else { tuning.bloom }, tuning.render_quality),
        scene_blur as f32,
    )
}
/// Transition-transform sprite instances in place: positions by the affine, rotations plus
/// the layer rotation, sizes by the layer scale.
fn transform_sprite_positions(buffer: &mut [f32], affine: Affine, rotation: f64, scale: f64) {
    for instance in buffer.chunks_exact_mut(emit::SPRITE_FLOATS) {
        let (x, y) = super::frame::apply(affine, instance[0] as f64, instance[1] as f64);
        instance[0] = x as f32;
        instance[1] = y as f32;
        instance[2] *= scale as f32;
        instance[3] *= scale as f32;
        instance[4] += rotation as f32;
    }
}
/// Overlay pieces as mesh triangles, screen space.
fn emit_overlay_prim(mesh: &mut Vec<f32>, prim: &OverlayPrim) {
    match prim {
        OverlayPrim::Circle { x, y, radius, color, alpha } => {
            let points: Vec<(f64, f64)> = (0..16)
                .map(|k| {
                    let angle = std::f64::consts::TAU * k as f64 / 16.0;
                    (x + radius * angle.cos(), y + radius * angle.sin())
                })
                .collect();
            emit::push_fan(mesh, emit::rgb(*color), *alpha, &points);
        }
        OverlayPrim::Ring { x, y, radius, color, width, alpha } => {
            // Ring as a strip of quads around the circle.
            let inner = (radius - width / 2.0).max(0.5);
            let outer = radius + width / 2.0;
            for k in 0..16 {
                let a0 = std::f64::consts::TAU * k as f64 / 16.0;
                let a1 = std::f64::consts::TAU * (k + 1) as f64 / 16.0;
                let rgb = emit::rgb(*color);
                emit::push_triangle(
                    mesh,
                    rgb,
                    *alpha,
                    [
                        (x + inner * a0.cos(), y + inner * a0.sin()),
                        (x + outer * a0.cos(), y + outer * a0.sin()),
                        (x + outer * a1.cos(), y + outer * a1.sin()),
                    ],
                );
                emit::push_triangle(
                    mesh,
                    rgb,
                    *alpha,
                    [
                        (x + inner * a0.cos(), y + inner * a0.sin()),
                        (x + outer * a1.cos(), y + outer * a1.sin()),
                        (x + inner * a1.cos(), y + inner * a1.sin()),
                    ],
                );
            }
        }
        OverlayPrim::Line { x0, y0, x1, y1, color, width, alpha } => {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length = (dx * dx + dy * dy).sqrt().max(1e-6);
            let (nx, ny) = (-dy / length * width / 2.0, dx / length * width / 2.0);
            let rgb = emit::rgb(*color);
            emit::push_triangle(mesh, rgb, *alpha, [(x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny)]);
            emit::push_triangle(mesh, rgb, *alpha, [(x0 + nx, y0 + ny), (x1 - nx, y1 - ny), (x0 - nx, y0 - ny)]);
        }
        OverlayPrim::Glyph { .. } => {
            // Seal characters route through the text pipeline — v1 omits them (documented).
        }
    }
}
/// The canvas fallback for non-shader contexts (style-picker previews): a night-sky wash,
/// one firework asterisk, the lyric band — the style in miniature.
pub fn draw_fallback(scene: &Scene, frame: &mut folia_visualizer_core::canvas::Frame, size: Size) {
    use folia_visualizer_core::canvas::{Path, Stroke};
    if !scene.backdrop {
        return;
    }
    let night = folia_visualizer_core::core::Color::from_rgb8(0x0b, 0x0d, 0x24);
    let accent = crate::color(scene.theme.accent, 0.9);
    let ink = crate::color(scene.theme.primary, 0.9);
    frame.fill_rectangle(folia_visualizer_core::core::Point::ORIGIN, size, night);
    let centre = folia_visualizer_core::core::Point::new(size.width * 0.72, size.height * 0.3);
    let radius = size.height * 0.16;
    for k in 0..8 {
        let angle = std::f32::consts::TAU * k as f32 / 8.0;
        frame.stroke(
            &Path::line(centre, folia_visualizer_core::core::Point::new(centre.x + radius * angle.cos(), centre.y + radius * angle.sin())),
            Stroke::default().with_color(accent).with_width(1.6),
        );
    }
    frame.fill_rectangle(
        folia_visualizer_core::core::Point::new(size.width * 0.12, size.height * 0.52),
        Size::new(size.width * 0.5, size.height * 0.14),
        crate::color(scene.theme.secondary, 0.8),
    );
    frame.stroke(
        &Path::line(
            folia_visualizer_core::core::Point::new(size.width * 0.12, size.height * 0.59),
            folia_visualizer_core::core::Point::new(size.width * 0.62, size.height * 0.59),
        ),
        Stroke::default().with_color(ink).with_width(size.height * 0.04),
    );
}
#[cfg(test)]
mod tests {
    // End-to-end logic chain: real lines → compile → unit adapter → scene build → frame
    // compose → emission. Validates the whole stack produces geometry at lyric times and
    // stays empty when nothing has started.
    use super::super::color::ColorMode;
    use super::super::emit::{CollageCache, Emission, emit_frame_at};
    use super::super::program::{DEFAULT_PARAMS, compile};
    use super::super::scene::{SceneOptions, SceneTheme, SceneTuning, build_scene};
    use super::super::unit::scene_shots_of_paragraph;
    use folia_core::{Line, Word};
    fn line(text: &str, start: f64, end: f64) -> Line {
        let chars: Vec<&str> = text.split_whitespace().collect();
        let step = (end - start) / chars.len().max(1) as f64;
        Line {
            words: chars
                .iter()
                .enumerate()
                .map(|(i, w)| Word {
                    text: w.to_string(),
                    start: start + i as f64 * step,
                    end: start + (i + 1) as f64 * step,
                    syllables: None,
                })
                .collect(),
            start,
            end,
            text: text.to_string(),
            translation: None,
            romanization: None,
            alternate_texts: None,
            word_segments: None,
            auto_word_segments: None,
            song_part: None,
            block_index: None,
            agent_id: None,
            background_vocals: Vec::new(),
            is_chorus: false,
        }
    }
    #[test]
    fn lines_to_emission_produces_geometry() {
        let lines = vec![line("summer fireworks bloom", 1.0, 4.0), line("夜空に咲く花", 5.0, 8.0)];
        let program = compile(&lines, "test-song", &DEFAULT_PARAMS, None);
        assert!(!program.paragraphs.is_empty(), "program has paragraphs");
        let paragraph = &program.paragraphs[0];
        let shots = scene_shots_of_paragraph(&lines, paragraph);
        assert!(!shots.is_empty(), "paragraph yields shots");
        let seed = format!("{}:{}", program.seed, paragraph.id);
        let options = SceneOptions {
            width: 1280.0,
            height: 720.0,
            seed: &seed,
            shots,
            start_time: paragraph.start_time,
            end_time: paragraph.end_time,
            font_scale: 1.0,
            font: folia_visualizer_core::core::Font::DEFAULT,
            exit_start: None,
            motifs: &[],
            opening: None,
            icons: &[],
            spin_direction: 1.0,
        };
        let tuning = SceneTuning {
            rise_speed: 1.0,
            spin: 1.0,
            collage: 1.0,
            ornament_amount: 1.0,
            spark_amount: 1.0,
            text_motion: 1.0,
            block_opacity: 1.0,
            text_only: false,
            launches: true,
            color_mode: ColorMode::Vivid,
        };
        let theme = SceneTheme {
            primary: 0xffffff,
            accent: 0xff5fa2,
            secondary: 0x7461ff,
            background: 0x0b0d24,
            motion: 1.0,
            word_colors: Vec::new(),
        };
        let mut scene = build_scene(&options, &tuning, &theme);
        let mut cache = CollageCache::new();
        let mut saw_mesh = 0usize;
        let mut saw_sprites = 0usize;
        let mut saw_text = false;
        for k in 0..160 {
            let time = k as f64 * 0.05;
            let frame = scene.compose_frame(time, None, 0.0, None, None);
            let mut out = Emission::default();
            emit_frame_at(&frame, &scene, time, &mut cache, 1.0, &mut out);
            saw_mesh = saw_mesh.max(out.mesh.len());
            saw_sprites = saw_sprites.max(out.sprites.len());
            if frame.shots.iter().any(|shot| shot.text.is_some()) {
                saw_text = true;
            }
        }
        assert!(saw_text, "some frame evaluates text");
        assert!(saw_mesh > 0, "colour blocks / collage emit mesh: {saw_mesh}");
        assert!(saw_sprites > 0, "fireworks emit sprites: {saw_sprites}");
    }
}
