// Original sonnet/sonnetSceneBuilder.ts + sonnetTextViewBuilder.ts: the scene as pure data.
// The original builds a pixi scene graph; the port builds a frame-independent description —
// every glyph's rest position, entry animation, timing, colouring and chromatic-aberration and
// ghost specs — which `frame.rs` then poses for a given time and the renderer draws.
use folia_core::{AnimationIntensity, Theme};

use super::glyphs::{self, SegmentPlacement};
use super::motion;
use super::roles::{self, SegmentRole};
use super::types::{Paragraph, Shot, ShotKind};
use super::typography::{self, Measurer};
use crate::seed_hash::hash_seed;

/// One seeded background stroke of the scene backdrop (a horizontal rule).
#[derive(Debug, Clone, Copy)]
pub struct BackdropStroke {
    pub x: f64,
    pub y: f64,
    pub length: f64,
    pub accent: bool,
    pub width: f64,
    pub alpha: f64,
}

/// A semi-hero glyph's ghost echo: stroke-only copies spreading along the segment normal.
#[derive(Debug, Clone, Copy)]
pub struct GhostSpec {
    pub dir_x: f64,
    pub dir_y: f64,
    pub alpha_base: f64,
}

/// Everything needed to pose one glyph at any time — positions in the shot's local space.
#[derive(Debug, Clone)]
pub struct SceneGlyph {
    pub text: String,
    pub base_x: f64,
    pub base_y: f64,
    pub enter_x: f64,
    pub enter_y: f64,
    pub entry_rotation: f64,
    pub final_rotation: f64,
    pub start_time: f64,
    pub settle_time: f64,
    pub z_depth: f64,
    pub is_text_glyph: bool,
    /// Chromatic aberration offset in pixels at full separation, plus its alpha; emphasis 0.8,
    /// support 0.5. Absent for decorations.
    pub ca_offset: Option<f64>,
    pub ca_alpha: f64,
    pub ghosts: Vec<GhostSpec>,
    pub ghost_duration: Option<f64>,
}

/// The deterministic shape behind ordinary text. Vertices are baked at the segment's final
/// pose; the entry offset, parallax depth and timing stay live because the original treats the
/// shape as a background pseudo-glyph rather than as static print furniture.
#[derive(Debug, Clone)]
pub struct TextGeo {
    pub vertices: Vec<f32>,
    pub x: f64,
    pub y: f64,
    pub enter_x: f64,
    pub enter_y: f64,
    pub z_depth: f64,
    pub start_time: f64,
    pub settle_time: f64,
}

/// One segment's worth of glyphs plus its shared rendering facts.
#[derive(Debug, Clone)]
pub struct SceneSegment {
    pub segment_index: usize,
    pub display_text: String,
    pub role: SegmentRole,
    pub font_scale: f64,
    pub font_size: f64,
    pub weight: u16,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub enter_x: f64,
    pub enter_y: f64,
    pub vertical: bool,
    pub timing_phase: f64,
    /// Body ink; decorations are stroke-only in the glow colour instead.
    pub body_color: [f32; 3],
    pub glow_color: [f32; 3],
    /// resolveGlowColorStrength of the glow color — dark colors cast no shadow.
    pub glow_strength: f64,
    pub is_decoration: bool,
    pub glyphs: Vec<SceneGlyph>,
    /// Indices into `glyphs` the camera tracking follows (all but background shapes).
    pub tracking: Vec<usize>,
    /// sonnetTextFixedGeo: the deterministic shape behind ordinary text, tessellated once in
    /// shot-local space (segment rotation and position baked). Emitted behind the glyphs with
    /// the first glyph's timing alpha; None when the seed/trigger roll declines the shape.
    pub text_geo: Option<TextGeo>,
    /// sonnetFrameDecor: the open frame around the segment, re-tessellated per frame as its
    /// sides trace in. Static parameters only; the per-frame drawing lives in the view.
    pub frame_decor: Option<super::mgframedecor::FrameDecor>,
    /// sonnetStaffView: a segment whose text is exactly '♪' becomes the looping La Folia
    /// staff instead of drawn glyphs — the original replaces the glyph list wholesale.
    pub staff: Option<super::mgstaff::StaffSpec>,
    /// sonnetGuides: the lead-in comet curve, silk threads and shape burst playing shortly
    /// before the text arrives. Every segment carries one in the original.
    pub guide: Option<super::mgguides::GuideSpec>,
}

/// One shot: its segments in local coordinates and the container facts the camera poses.
#[derive(Debug, Clone)]
pub struct SceneShot {
    pub kind: ShotKind,
    pub start_time: f64,
    pub end_time: f64,
    pub camera_x: f64,
    pub camera_y: f64,
    pub camera_zoom: f64,
    pub camera_rotation: f64,
    pub segments: Vec<SceneSegment>,
    pub base_x: f64,
    pub base_y: f64,
    pub base_pivot_x: f64,
    pub base_pivot_y: f64,
    /// `sceneSeed + shotIndex * 97`, the seed every shot-level MG/decor variant consumes.
    pub shot_seed: u32,
    /// Fixed phase offset of the camera breath, seeded per shot.
    pub breath_phase: f64,
    /// The geometric-chaos motion graphics, tessellated once in the shot's origin-centred
    /// local space — the same space the glyph placements live in, so the camera transform
    /// applies uniformly. Empty for shots and variants without one.
    pub mg_mesh: Vec<f32>,
    /// The fixed-geometry print blocks (solid/hollow/hatch), tessellated in the same space.
    /// The original counter-rotates this layer against the live camera rotation so it reads
    /// as stable print furniture; the frame renderer reproduces that per frame.
    pub fixed_mesh: Vec<f32>,
    /// The floating shape decor, tessellated upright in shot-local space. The original
    /// animates this layer per frame (swim rotation, reduced parallax, damped scale), so the
    /// frame renderer poses it with its own transform on top of the container's.
    pub decor_mesh: Vec<f32>,
    /// The live Lucide icon particles spliced into that decor layer. Unlike the shape slots they
    /// breathe/enter per frame, so only their placement and animation facts are baked here.
    pub icon_particles: Vec<super::mgicons::IconParticle>,
    /// The shot's compiled lyric cues, retained for the smart-beat icon onset pop.
    pub cues: Vec<super::types::AnimationCue>,
    /// Growth-animation command slices of `mg_mesh` / `fixed_mesh` (staggered draw-in).
    pub mg_commands: Vec<super::mgart::CmdMeta>,
    pub fixed_commands: Vec<super::mgart::CmdMeta>,
    /// The last lyric onset inside this shot — the growth draw duration aims to finish around
    /// it (never before 95% of the shot), exactly as the original resolves targetFinishTime.
    pub last_cue_time: f64,
}

/// The whole scene for one paragraph: shots plus the backdrop.
#[derive(Debug, Clone)]
pub struct Scene {
    pub shots: Vec<SceneShot>,
    pub backdrop: Vec<BackdropStroke>,
    pub width: f64,
    pub height: f64,
}

fn rgbf(color: folia_core::Rgb) -> [f32; 3] {
    [color.r as f32 / 255.0, color.g as f32 / 255.0, color.b as f32 / 255.0]
}

fn parse_hex(color: &str) -> [f32; 3] {
    let hex = color.trim_start_matches('#');
    let parse = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).unwrap_or(0) as f32 / 255.0;
    if hex.len() >= 6 { [parse(0..2), parse(2..4), parse(4..6)] } else { [1.0, 1.0, 1.0] }
}

/// The base font size of a shot: the width shared fairly across the words, clamped, scaled by
/// the kind's heroism and the user's lyric scale.
pub fn base_font_size(width: f64, word_count: usize, kind: ShotKind, lyrics_font_scale: f64) -> f64 {
    let hero_scale = match kind {
        ShotKind::TypeImpact => 1.55,
        ShotKind::QuietTableau => 0.82,
        _ => 1.0,
    };
    ((width / (7.0f64).max(word_count as f64 * 2.15)) * hero_scale * lyrics_font_scale).clamp(24.0, 112.0)
}

/// The seeded backdrop strokes of the scene (the original's sceneBackgroundLayer lines).
pub fn backdrop_strokes(scene_seed: u32, density: usize, width: f64, height: f64) -> Vec<BackdropStroke> {
    (0..density)
        .map(|index| {
            let seed = scene_seed as usize;
            BackdropStroke {
                x: ((seed + index * 97) % 997) as f64 / 997.0 * width,
                y: ((seed + index * 193) % 991) as f64 / 991.0 * height,
                length: 32.0 + ((seed + index * 43) % 180) as f64,
                accent: index % 2 == 0,
                width: if index % 3 == 0 { 2.0 } else { 1.0 },
                alpha: 0.12 + (index % 4) as f64 * 0.04,
            }
        })
        .collect()
}

/// Build the data scene of one paragraph, following buildSonnetScene exactly minus pixi.
/// `mg_density` is the tuning's 0..1 backdrop density.
pub fn build_scene(
    measurer: &mut Measurer,
    paragraph: &Paragraph,
    program_seed: &str,
    width: f64,
    height: f64,
    theme: &Theme,
    font_weight: Option<u16>,
    lyrics_font_scale: f64,
    mg_density: f64,
    intensity: AnimationIntensity,
) -> Scene {
    let _ = intensity;
    let scene_seed = hash_seed(&format!("{}:{}", program_seed, paragraph.id));
    let density = (4.0 + mg_density * 5.0).round() as usize;
    let backdrop = backdrop_strokes(scene_seed, density, width, height);
    let body_color = rgbf(theme.primary);
    let mut shots: Vec<SceneShot> = Vec::with_capacity(paragraph.shots.len());
    for (shot_index, shot) in paragraph.shots.iter().enumerate() {
        shots.push(build_shot(
            measurer,
            paragraph,
            shot,
            shot_index,
            scene_seed,
            width,
            height,
            theme,
            font_weight,
            lyrics_font_scale,
            body_color,
        ));
    }
    Scene { shots, backdrop, width, height }
}

#[allow(clippy::too_many_arguments)]
/// The geometric-chaos layer of type-impact and fragment-collage shots, tessellated once at
/// scene build. The original draws centred on the origin inside the shot container — the same
/// space the glyph placements live in, so the vertices pass through unchanged.
fn build_mg_mesh(
    kind: ShotKind,
    shot_seed: u32,
    width: f64,
    height: f64,
    theme: &Theme,
) -> (Vec<f32>, Vec<super::mgart::CmdMeta>) {
    let radius = width.min(height) as f32;
    let primary = rgbf(theme.primary);
    let secondary = rgbf(theme.secondary);
    let mut graphics = super::mgart::Graphics::new();
    // The HUD frame composition is drawn on every shot; the geo chaos stacks on top of it for
    // type-impact and fragment-collage.
    let hud_variant = super::mghud::background_mg_variant(shot_seed);
    super::mghud::draw_background_hud(
        &mut graphics,
        hud_variant,
        width as f32,
        height as f32,
        shot_seed,
        primary,
        secondary,
    );
    let hud_end = graphics.vertices.len();
    let hud_commands = graphics.commands.len();
    if matches!(kind, ShotKind::TypeImpact | ShotKind::FragmentCollage) {
        let variant = super::mggeo::geo_variant(shot_seed);
        if super::mggeo::draw_geo_variant(
            &mut graphics,
            variant,
            shot_seed,
            width as f32,
            height as f32,
            radius,
            primary,
            secondary,
        ) {
            // The original rotates the geo node once by a seeded angle (it never animates), so
            // the rotation is baked into the vertices — only the chaos vertices, which start
            // after the HUD furniture.
            let rotation = super::mggeo::geo_rotation(variant, shot_seed);
            if rotation != 0.0 {
                for command in &mut graphics.commands[hud_commands..] {
                    command.rotation = rotation;
                }
                let (sin, cos) = rotation.sin_cos();
                for vertex in graphics.vertices[hud_end..].chunks_exact_mut(6) {
                    let (x, y) = (vertex[0], vertex[1]);
                    vertex[0] = x * cos - y * sin;
                    vertex[1] = x * sin + y * cos;
                }
            }
        }
    } else {
        super::mghud::draw_kind_decoration(
            &mut graphics,
            matches!(kind, ShotKind::EditorialColumn),
            shot_seed,
            width as f32,
            height as f32,
            primary,
        );
    }
    (graphics.vertices, graphics.commands)
}

fn build_shot(
    measurer: &mut Measurer,
    paragraph: &Paragraph,
    shot: &Shot,
    shot_index: usize,
    scene_seed: u32,
    width: f64,
    height: f64,
    theme: &Theme,
    font_weight: Option<u16>,
    lyrics_font_scale: f64,
    body_color: [f32; 3],
) -> SceneShot {
    let compiled: Vec<&super::types::CompiledLine> = shot
        .line_indices
        .iter()
        .filter_map(|line_index| paragraph.lines.iter().find(|item| item.source_index == *line_index))
        .collect();
    let lines_segments: Vec<Vec<super::types::SemanticSegment>> = compiled
        .iter()
        .map(|line| line.segments.iter().filter(|segment| !segment.text.trim().is_empty()).cloned().collect::<Vec<_>>())
        .filter(|segs| !segs.is_empty())
        .collect();
    let segments: Vec<&super::types::SemanticSegment> = lines_segments.iter().flatten().collect();
    let word_count = segments.iter().filter(|segment| segment.is_word_like).count().max(1);
    let font_size = base_font_size(width, word_count, shot.kind, lyrics_font_scale);
    let placements = typography::resolve_typography_layout(
        measurer,
        &lines_segments,
        shot.kind,
        paragraph.kind,
        width,
        height,
        font_size,
        font_weight,
    );
    let mut scene_segments: Vec<SceneSegment> = Vec::with_capacity(placements.len());
    for placement in &placements {
        let Some(segment) = segments.get(placement.segment_index) else { continue };
        scene_segments.push(build_segment(
            measurer,
            segment,
            placement,
            font_size,
            shot,
            width,
            font_weight,
            theme,
            body_color,
            paragraph.kind == super::types::ParagraphKind::Chorus,
        ));
    }
    let hero = placements.iter().find(|p| p.role == SegmentRole::Hero);
    let poster = shot.kind == ShotKind::PosterBlocks;
    let focus_x = if poster { 0.0 } else { hero.map_or(0.0, |p| p.x) };
    let focus_y = if poster { 0.0 } else { hero.map_or(0.0, |p| p.y) };
    let base_x = width * if poster { 0.5 } else { 0.5 + shot.camera.x };
    let base_y =
        height * if poster { 0.5 } else { 0.48 + shot.camera.y + if shot_index % 2 == 1 { 0.025 } else { -0.025 } };
    // sonnetSceneBuilder.ts: MG variants seed from the paragraph scene seed plus the shot slot,
    // not from the shot id — keeps every layer deterministic while decorrelating neighbours.
    let shot_seed = scene_seed.wrapping_add((shot_index as u32).wrapping_mul(97));
    let (mg_mesh, mg_commands) = build_mg_mesh(shot.kind, shot_seed, width, height, theme);
    let (fixed_mesh, fixed_commands) = build_fixed_mesh(shot.kind, shot_seed, width, height, theme);
    let (decor_mesh, icon_particles) = build_decor_mesh(shot.kind, shot_seed, width, height, theme);
    // The last word onset in the shot drives how long the growth draw spans; decoration-only
    // shots without word glyphs fall back to the 95%-of-duration window.
    let last_cue_time = scene_segments
        .iter()
        .flat_map(|segment| segment.glyphs.iter())
        .filter(|glyph| glyph.is_text_glyph)
        .map(|glyph| glyph.start_time)
        .fold(shot.start_time, f64::max);
    SceneShot {
        kind: shot.kind,
        start_time: shot.start_time,
        end_time: shot.end_time,
        camera_x: shot.camera.x,
        camera_y: shot.camera.y,
        camera_zoom: shot.camera.zoom,
        camera_rotation: shot.camera.rotation,
        segments: scene_segments,
        base_x,
        base_y,
        base_pivot_x: focus_x,
        base_pivot_y: focus_y,
        shot_seed,
        // Unlike the MG seed, the original breath phase hashes the shot id directly.
        breath_phase: (hash_seed(&shot.id) % 1024) as f64 / 1024.0 * std::f64::consts::PI * 2.0,
        mg_mesh,
        mg_commands,
        fixed_mesh,
        fixed_commands,
        decor_mesh,
        icon_particles,
        cues: shot.cues.clone(),
        last_cue_time,
    }
}

/// The floating decor particles — present on every shot kind in the original, denser on
/// type-impact. Static per-particle placement is baked; the swim/parallax motion is per-frame.
fn build_decor_mesh(
    kind: ShotKind,
    shot_seed: u32,
    width: f64,
    height: f64,
    theme: &Theme,
) -> (Vec<f32>, Vec<super::mgicons::IconParticle>) {
    let primary = rgbf(theme.primary);
    let secondary = rgbf(theme.secondary);
    let accent = rgbf(theme.accent);
    let icons = super::mgicons::resolve_icons(&theme.lyrics_icons);
    let mut graphics = super::mgart::Graphics::new();
    let icon_particles = super::mgdecor::draw_background_decor(
        &mut graphics,
        matches!(kind, ShotKind::TypeImpact),
        width as f32,
        height as f32,
        shot_seed,
        primary,
        secondary,
        accent,
        &icons,
    );
    (graphics.vertices, icon_particles)
}

/// The fixed-geometry layer of type-impact and fragment-collage shots — the same shots that
/// carry the geometric chaos. Tessellated upright; the per-frame counter-rotation lives in
/// the renderer because the camera rotation is animated there.
fn build_fixed_mesh(
    kind: ShotKind,
    shot_seed: u32,
    width: f64,
    height: f64,
    theme: &Theme,
) -> (Vec<f32>, Vec<super::mgart::CmdMeta>) {
    if !matches!(kind, ShotKind::TypeImpact | ShotKind::FragmentCollage) {
        return (Vec::new(), Vec::new());
    }
    let radius = width.min(height) as f32;
    let primary = rgbf(theme.primary);
    let secondary = rgbf(theme.secondary);
    let mut graphics = super::mgart::Graphics::new();
    let variant = super::mgfixed::fixed_geo_variant(shot_seed);
    super::mgfixed::draw_fixed_geo(&mut graphics, variant, radius, shot_seed, primary, secondary);
    (graphics.vertices, graphics.commands)
}

#[allow(clippy::too_many_arguments)]
fn build_segment(
    measurer: &mut Measurer,
    segment: &super::types::SemanticSegment,
    placement: &typography::TypographyPlacement,
    base_font_size: f64,
    shot: &Shot,
    width: f64,
    font_weight: Option<u16>,
    theme: &Theme,
    body_color: [f32; 3],
    chorus_paragraph: bool,
) -> SceneSegment {
    let _ = width;
    let font_size = base_font_size * placement.font_scale;
    let normal_offset_seed = hash_seed(
        &[
            segment.text.clone(),
            segment.start_offset.to_string(),
            segment.end_offset.to_string(),
            placement.segment_index.to_string(),
            "normal-offset".to_string(),
        ]
        .join(":"),
    );
    let is_support = placement.role == SegmentRole::Support;
    let vertical_layout = !placement.layout_horizontal;
    let (nx, ny) = motion::segment_normal_offset(
        is_support,
        vertical_layout,
        placement.rotation,
        font_size,
        normal_offset_seed as f64 / 0xffffffffu32 as f64,
    );
    let px = placement.x + nx;
    let py = placement.y + ny;
    let keyword = theme.word_colors.iter().find(|w| w.word.eq_ignore_ascii_case(&segment.text));
    let glow_color = if let Some(keyword) = keyword {
        parse_hex(&keyword.color)
    } else if roles::is_emphasis(placement.role) {
        rgbf(theme.primary)
    } else {
        rgbf(theme.accent)
    };
    let is_decoration = placement.role == SegmentRole::Decoration;
    let weight = roles::role_font_weight(font_weight, placement.role);
    let z_depth = {
        let mut seed_state = normal_offset_seed ^ 0x9e3779b9;
        let mut rng = move || {
            seed_state = seed_state.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed_state >> 8) as f64 / 0xffffffu32 as f64
        };
        motion::segment_depth(is_decoration, &mut rng)
    };
    /// The original's resolveGlowColorStrength: the brightest channel decides, colors at or under
    /// 110/255 cast nothing and 160/255 and up cast fully, smoothstepped between.
    fn glow_strength_of(color: [f32; 3]) -> f64 {
        let value = color[0].max(color[1]).max(color[2]) * 255.0;
        let progress = ((value - 110.0) / 50.0).clamp(0.0, 1.0) as f64;
        progress * progress * (3.0 - 2.0 * progress)
    }

    // The glyph layout: grapheme timings drive start/settle, placement carries the rotation.
    let grapheme_chars = typography_grapheme_chars(segment);
    let grapheme_starts: Vec<f64> = if segment.graphemes.is_empty() {
        let count = grapheme_chars.len().max(1);
        (0..grapheme_chars.len())
            .map(|index| segment.start_time + (segment.end_time - segment.start_time) * index as f64 / count as f64)
            .collect()
    } else {
        segment.graphemes.iter().map(|item| item.timing.start).collect()
    };
    let emphasis = roles::is_emphasis(placement.role);
    let seg_placement = SegmentPlacement {
        x: px,
        y: py,
        rotation: placement.rotation,
        enter_x: placement.enter_x,
        enter_y: placement.enter_y,
        vertical: placement.vertical,
        emphasis,
    };
    let measured: Vec<f64> = grapheme_chars.iter().map(|c| measurer.measure(c, weight, font_size)).collect();
    let measure = |index: usize| measured.get(index).copied().unwrap_or(font_size * 0.6);
    let glyph_placements =
        glyphs::layout_glyphs(&grapheme_starts, font_size, &measure, &seg_placement, shot.start_time, shot.end_time);
    let ghost_duration = ((shot.end_time - shot.start_time) * 0.12 + 0.1).clamp(0.4, 0.7);
    let is_semi_hero = placement.role == SegmentRole::SemiHero;
    // The ghost normal: screen-space perpendicular of the reading direction, unrotated.
    let ghost_normal = {
        let screen = if vertical_layout { (1.0f64, 0.0f64) } else { (0.0f64, 1.0f64) };
        let cosine = (-placement.rotation).cos();
        let sine = (-placement.rotation).sin();
        (screen.0 * cosine - screen.1 * sine, screen.0 * sine + screen.1 * cosine)
    };
    let ghost_spread = font_size * 0.85;
    let ghost_side = if normal_offset_seed % 2 == 0 { 1.0 } else { -1.0 };
    let ca_offset = if is_decoration { None } else { Some(font_size * if emphasis { 0.025 } else { 0.010 }) };
    let ca_alpha = if emphasis { 0.8 } else { 0.5 };
    let mut glyphs_out: Vec<SceneGlyph> = Vec::with_capacity(glyph_placements.len());
    for (index, glyph) in glyph_placements.iter().enumerate() {
        let ghosts = if is_semi_hero {
            (1..=2)
                .map(|layer| {
                    let factor = if layer == 1 { 1.0 } else { 1.7 };
                    GhostSpec {
                        dir_x: ghost_normal.0 * ghost_side * factor * ghost_spread,
                        dir_y: ghost_normal.1 * ghost_side * factor * ghost_spread,
                        alpha_base: if layer == 1 { 0.3 } else { 0.16 },
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        glyphs_out.push(SceneGlyph {
            text: grapheme_chars.get(index).cloned().unwrap_or_default(),
            base_x: glyph.base_x,
            base_y: glyph.base_y,
            enter_x: glyph.enter_x,
            enter_y: glyph.enter_y,
            entry_rotation: glyph.entry_rotation,
            final_rotation: placement.rotation,
            start_time: glyph.start_time,
            settle_time: glyph.settle_time,
            z_depth,
            is_text_glyph: true,
            ca_offset,
            ca_alpha,
            ghost_duration: if ghosts.is_empty() { None } else { Some(ghost_duration) },
            ghosts,
        });
    }
    let tracking: Vec<usize> = (0..glyphs_out.len()).collect();
    // sonnetGuides: every segment leads in with the comet curve. Seeded by the segment hash
    // where the original rolls Math.random — seeks stay consistent, documented deviation.
    let guide = {
        let seed = crate::seed_hash::hash_seed(&format!(
            "{}:{}:{}:guide",
            segment.text, segment.start_offset, segment.end_offset
        ));
        Some(super::mgguides::plan(
            seed,
            roles::is_emphasis(placement.role),
            font_size,
            placement.enter_x,
            placement.enter_y,
            placement.timing_phase,
            placement.x,
            placement.y,
            segment.start_time,
            segment.end_time,
            segment.start_time,
        ))
    };
    // sonnetStaffView: the exact '♪' segment becomes the staff — positioned at the raw
    // placement like the original's wrapper, rotating with it.
    let staff = if segment.text == "♪" {
        Some(super::mgstaff::plan(placement.rotation, placement.x, placement.y, base_font_size, shot.start_time, width))
    } else {
        None
    };
    // sonnetFrameDecor: the deterministic 40% open-frame roll. Non-decoration segments only,
    // planned here so text fixed geo can yield to it exactly like the original's builder.
    let frame_decor = if is_decoration {
        None
    } else {
        let spec = super::mgframedecor::resolve_spec(&segment.text, segment.start_offset, segment.end_offset);
        if spec.applied && !glyphs_out.is_empty() {
            let first_start =
                glyphs_out.iter().find(|glyph| glyph.is_text_glyph).map_or(shot.start_time, |glyph| glyph.start_time);
            Some(super::mgframedecor::plan(
                spec.variant,
                font_size,
                placement.measured_width,
                placement.measured_height,
                placement.rotation,
                shot.start_time,
                shot.end_time,
                first_start,
                placement.x,
                placement.y,
            ))
        } else {
            None
        }
    };
    // sonnetTextFixedGeo trigger roll: the text seed is the character sum plus the segment
    // index times 13; chorus-effect texts draw far more often (26% vs 15%). Segments carrying
    // a frame decor never draw the shape — the original's builder makes them exclusive.
    let text_geo = {
        let text_seed: i64 = segment.text.chars().map(|c| c as i64).sum::<i64>() + placement.segment_index as i64 * 13;
        let chorus = chorus_paragraph || text_seed.rem_euclid(100) < 35;
        let threshold = if chorus { 26 } else { 15 };
        let triggered = segment.is_word_like
            && !is_decoration
            && !glyphs_out.is_empty()
            && frame_decor.is_none()
            && text_seed.rem_euclid(100) < threshold;
        if triggered {
            let plan = super::mgtext::resolve_plan(text_seed, chorus);
            let spec = super::mgtext::spec(text_seed, chorus, font_size, placement.measured_width);
            let mut graphics = super::mgart::Graphics::new();
            super::mgtext::draw_text_fixed_geo(
                &mut graphics,
                plan,
                &spec,
                font_size,
                chorus && text_seed % 2 == 0,
                rgbf(theme.primary),
                rgbf(theme.secondary),
                rgbf(theme.accent),
            );
            // Bake the segment pose into the vertices: the shape is glyph-like, pinned to the
            // text block, so it inherits the segment rotation (plus the rotated-frame tilt).
            let angle = placement.rotation + spec.flat_rotation;
            let (sin, cos) = angle.sin_cos();
            let mut baked = graphics.vertices;
            for vertex in baked.chunks_exact_mut(6) {
                let (x, y) = (f64::from(vertex[0]), f64::from(vertex[1]));
                vertex[0] = (x * cos - y * sin + px) as f32;
                vertex[1] = (x * sin + y * cos + py) as f32;
            }
            let first = glyphs_out.first().cloned();
            first.map(|first| TextGeo {
                vertices: baked,
                x: px,
                y: py,
                enter_x: placement.enter_x,
                enter_y: placement.enter_y,
                z_depth: -0.5 - (text_seed % 5) as f64 * 0.1,
                start_time: first.start_time,
                settle_time: first.settle_time,
            })
        } else {
            None
        }
    };
    SceneSegment {
        segment_index: placement.segment_index,
        display_text: placement.display_text.clone(),
        role: placement.role,
        font_scale: placement.font_scale,
        font_size,
        weight,
        x: px,
        y: py,
        rotation: placement.rotation,
        enter_x: placement.enter_x,
        enter_y: placement.enter_y,
        vertical: placement.vertical,
        timing_phase: placement.timing_phase,
        body_color,
        glow_color,
        glow_strength: glow_strength_of(glow_color),
        is_decoration,
        glyphs: glyphs_out,
        tracking,
        text_geo,
        frame_decor,
        staff,
        guide,
    }
}

/// Same re-split helper as typography.rs (grapheme chars aligned with the timing list).
fn typography_grapheme_chars(segment: &super::types::SemanticSegment) -> Vec<String> {
    let chars: Vec<String> =
        folia_lyrics::graphemes(&segment.text).iter().map(|range| segment.text[range.clone()].to_string()).collect();
    if chars.is_empty() { segment.text.chars().map(|c| c.to_string()).collect() } else { chars }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_lines() -> Vec<folia_core::Line> {
        (0..5)
            .map(|index| folia_core::Line {
                start: index as f64,
                end: index as f64 + 0.8,
                text: format!("夜の歌{index}"),
                ..Default::default()
            })
            .collect()
    }

    fn fixture_scene(seed: &str) -> (super::super::types::Program, Scene) {
        let lines = fixture_lines();
        let program = super::super::program::compile(&lines, seed);
        let paragraph = &program.paragraphs[0];
        let mut measurer = Measurer::new();
        let scene = build_scene(
            &mut measurer,
            paragraph,
            seed,
            800.0,
            600.0,
            &Theme::MIDNIGHT,
            None,
            1.0,
            0.5,
            AnimationIntensity::Normal,
        );
        (program, scene)
    }

    #[test]
    fn shot_seed_is_scene_seed_plus_index_times_97() {
        let seed = "scene-seed-test";
        let (program, scene) = fixture_scene(seed);
        assert!(scene.shots.len() >= 2, "fixture should compile to at least two shots");
        let paragraph = &program.paragraphs[0];
        let scene_seed = hash_seed(&format!("{}:{}", seed, paragraph.id));
        assert_eq!(scene.shots[0].shot_seed, scene_seed);
        assert_eq!(scene.shots[1].shot_seed, scene_seed.wrapping_add(97));
        // Camera breath intentionally stays on the shot-id hash instead of the MG seed.
        let expected_breath =
            (hash_seed(&program.paragraphs[0].shots[0].id) % 1024) as f64 / 1024.0 * std::f64::consts::PI * 2.0;
        assert_eq!(scene.shots[0].breath_phase, expected_breath);
    }

    #[test]
    fn fallback_flower_icons_join_the_decor_particles() {
        let (_program, scene) = fixture_scene("scene-icons-test");
        for shot in &scene.shots {
            let expected_count = if shot.kind == ShotKind::TypeImpact { 6 } else { 3 };
            assert_eq!(shot.icon_particles.len(), expected_count);
            assert!(shot.icon_particles.iter().all(|particle| !particle.outline.is_empty()));
            let last = shot.icon_particles.len() - 1;
            assert!((shot.icon_particles[0].entry_phase - 0.04).abs() < 1e-12);
            assert!((shot.icon_particles[last].entry_phase - 0.86).abs() < 1e-12);
        }
    }
}
