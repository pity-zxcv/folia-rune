//! Fume's canvas renderer: the camera transform over the article, waiting/passed blocks as
//! uniform text, and live (printing) blocks glyph run by glyph run.
//!
//! Where the original clips a full shaped segment per run, runs here are drawn as their own
//! substrings placed at the boundary positions the typeset recorded — shaping is exact inside a
//! run and only kerning at style boundaries is approximated. Where Canvas2D had shadowBlur, glow
//! is the codebase's halo technique: the same text again scaled slightly up in the glow colour.

use std::time::Instant;

use folia_visualizer_core::canvas::Frame;
use folia_visualizer_core::core::{Color, Font, Point, Size, Vector};
use folia_visualizer_core::Text;

use crate::Scene;
use crate::color;

use super::article::{Article, Block, build_article};
use super::camera::{self, CameraState, StepInput, overview_camera, step_camera, sync_camera_to_article};
use super::math::{clamp, ease_in_out_cubic, ease_out_cubic, is_cjk, mix};
use super::reveal::{line_pass_cutoff, printed_grapheme_count, visual_progress_with_cutoff};
use super::text_style::{passed_dim_amount, passed_fade_duration};

/// Per-style persistent state: the composed article and the camera flying through it.
#[derive(Default)]
pub struct Cache {
    article: Option<Article>,
    /// Inputs the article was laid out from; a change rebuilds it.
    key: String,
    camera: CameraState,
    background: super::background::BackgroundScene,
    last_time: f64,
    last_instant: Option<Instant>,
}

/// `resolveFumeGlowBases`.
fn glow_bases(intensity: folia_core::AnimationIntensity, glow_intensity: f64) -> (f64, f64) {
    use folia_core::AnimationIntensity::*;
    let active = match intensity {
        Chaotic => 1.15,
        Calm => 0.72,
        Normal => 0.92,
    };
    let passed = match intensity {
        Chaotic => 0.95,
        Calm => 0.35,
        Normal => 0.62,
    };
    (active * glow_intensity, passed * glow_intensity)
}

/// `resolveFumeBlockTiming` reduced to what drawing needs.
struct Timing {
    waiting_opacity: f64,
    active_opacity: f64,
    baseline_offset: f32,
    line_end: f64,
    pass_cutoff: f64,
    reveal_completed: bool,
    pass_cutoff_reached: bool,
    line_duration: f64,
    color_trail_duration: f64,
    static_state: Option<&'static str>,
}

fn block_timing(block: &Block, time: f64, next_start: Option<f64>) -> Timing {
    let hero = block.variant.hero();
    let hints = folia_lyrics::RenderHints::of(&block.line);
    let line_end = hints.render_end;
    let pass_cutoff = line_pass_cutoff(&block.line, next_start);
    let line_duration = (line_end - block.line.start).max(0.18);
    let color_trail_duration = clamp(line_duration * if hero { 0.42 } else { 0.52 }, 0.45, 1.45);
    let static_state = if time < block.line.start {
        Some("waiting")
    } else if time >= line_end + color_trail_duration {
        Some("passed")
    } else {
        None
    };
    Timing {
        waiting_opacity: if hero { 0.06 } else { 0.035 },
        active_opacity: if hero { 0.985 } else { 0.92 },
        baseline_offset: block.line_height * if is_cjk(&block.line.text) { 0.52 } else { 0.5 },
        line_end,
        pass_cutoff,
        reveal_completed: time >= block.line.end,
        pass_cutoff_reached: time >= pass_cutoff,
        line_duration,
        color_trail_duration,
        static_state,
    }
}

fn text(content: &str, at: Point, font_px: f32, font: Font, color: Color) -> Text {
    Text {
        content: content.to_owned(),
        position: at,
        color,
        size: font_px.into(),
        font,
        align_x: folia_visualizer_core::core::text::Alignment::Left,
        align_y: folia_visualizer_core::core::alignment::Vertical::Center,
        ..Text::default()
    }
}

fn frame_text(frame: &mut Frame, content: &str, x: f32, y: f32, font_px: f32, font: Font, color: Color) {
    if color.a <= 0.004 || content.is_empty() {
        return;
    }
    frame.fill_text(text(content, Point::new(x, y), font_px, font, color));
}

pub fn draw(scene: &Scene<'_>, cache: &mut Cache, frame: &mut Frame, size: Size) {
    let manifest = super::tuning::manifest();
    let camera_speed = scene.tuning.number(manifest, "cameraSpeed") as f64;
    let glow_intensity = scene.tuning.number(manifest, "glowIntensity") as f64;
    let hero_scale = scene.tuning.number(manifest, "heroScale") as f64;
    let hold_ratio = scene.tuning.number(manifest, "textHoldRatio") as f64;
    let smooth = scene.tuning.choice(manifest, "cameraTrackingMode") == "smooth";
    let hide_stamps = scene.tuning.flag(manifest, "hidePrintSymbols");
    let time = scene.time;
    let lines = &scene.lyrics.lines;
    let viewport = (size.width, size.height);
    let font = scene.typography.font(folia_visualizer_core::core::Font::DEFAULT);

    // Rebuild the article when its inputs change. The key mirrors the original's cache key:
    // geometry-affecting inputs only.
    let mut lines_hash = 2_166_136_261_u32;
    for line in lines {
        let line_key =
            format!("{}:{}:{}:{}:{}", line.start, line.end, line.text, line.words.len(), u8::from(line.is_chorus));
        lines_hash ^= super::math::hash_string(&line_key);
        lines_hash = lines_hash.wrapping_mul(16_777_619);
    }
    let key = format!(
        "{}|{}|{}|{}|{}|{}|{}|{:?}|{}",
        lines.len(),
        lines_hash,
        size.width as i32,
        size.height as i32,
        scene.font_scale,
        hero_scale,
        scene.theme.name,
        font,
        scene.typography.subtitle_scale,
    );
    if cache.key != key {
        cache.key = key;
        cache.article = build_article(lines, viewport, font, scene.font_scale as f64, hero_scale, &scene.theme.name);
        cache.background = cache
            .article
            .as_ref()
            .map(|article| super::background::build(article, size, scene.seed))
            .unwrap_or_default();
        cache.camera = CameraState::default();
    }

    let Some(article) = cache.article.clone() else {
        return;
    };
    sync_camera_to_article(&mut cache.camera, Some(&article));

    // Frame timing: wall-clock dt clamped like the original, playback time for the lyrics.
    let now_instant = Instant::now();
    let dt = match cache.last_instant {
        Some(last) => clamp(now_instant.duration_since(last).as_secs_f64(), 1.0 / 240.0, 0.05),
        None => 1.0 / 60.0,
    };
    cache.last_instant = Some(now_instant);

    // A jump in playback time is a seek: restart the camera at the new target rather than
    // flying across the paper.
    if (time - cache.last_time).abs() > 1.5 {
        cache.camera = CameraState::default();
        sync_camera_to_article(&mut cache.camera, Some(&article));
    }
    cache.last_time = time;

    let line_index = lines.iter().rposition(|line| time >= line.start);
    let overview = Some(overview_camera(&article, viewport));
    // The overview shot opens once the last line's render window closes.
    let overview_start =
        lines.last().map(|line| folia_lyrics::RenderHints::of(line).render_end).unwrap_or(f64::INFINITY);

    let intensity = match scene.theme.intensity {
        folia_core::AnimationIntensity::Calm => 0,
        folia_core::AnimationIntensity::Chaotic => 2,
        folia_core::AnimationIntensity::Normal => 1,
    };
    let step = step_camera(
        &mut cache.camera,
        &StepInput {
            article: &article,
            lines,
            time,
            now: crate::clock::wall_ms() / 1000.0,
            dt,
            line_index,
            viewport,
            overview,
            overview_start_time: overview_start,
            camera_speed,
            smooth_tracking: smooth,
            static_mode: scene.static_mode,
            intensity,
        },
    );
    let cam = cache.camera.camera;

    let (active_glow_boost, passed_glow_base) = glow_bases(scene.theme.intensity, glow_intensity);
    let fade_duration = passed_fade_duration(lines, hold_ratio);

    let objects_disabled = scene.tuning.flag(manifest, "disableGeometricBackground");
    let object_opacity = scene.tuning.number(manifest, "backgroundObjectOpacity") as f64;

    // The geometric background lives in its own view trailing the main camera
    // (`resolveFumeBackgroundView`: parallax 0.9/0.74, scale × 0.94, vertical offset),
    // NOT under the paper's transform — upstream draws it before the blocks with its
    // own translate/scale chain and shape-level parallax at strength 0.72.
    if !objects_disabled && !scene.static_mode {
        let view = super::background::resolve_view(
            f64::from(cache.background.width),
            f64::from(cache.background.height),
            (f64::from(cam.x), f64::from(cam.y), f64::from(cam.scale)),
            size,
        );
        frame.with_save(|frame| {
            frame.translate(Vector::new(size.width * 0.5, size.height * 0.5));
            frame.scale(view.scale as f32);
            frame.translate(Vector::new(-view.camera_x as f32, -view.camera_y as f32));
            super::background::draw(frame, scene, &cache.background, &view, object_opacity);
        });
    }

    // Camera transform: the paper is drawn in world coordinates under it.
    frame.with_save(|frame| {
        frame.translate(Vector::new(size.width * 0.5, size.height * 0.5));
        frame.scale(cam.scale as f32);
        frame.translate(Vector::new(-cam.x, -cam.y));

        for block in &article.blocks {
            if !on_screen(block, &cam, size) {
                continue;
            }
            let next_start = lines.get(block.source_line_index + 1).map(|line| line.start);
            let timing = block_timing(block, time, next_start);
            match timing.static_state {
                Some(state) => draw_static_block(
                    frame,
                    block,
                    &timing,
                    state,
                    time,
                    scene,
                    font,
                    passed_glow_base,
                    fade_duration,
                    step.overview_text_restore_progress,
                ),
                None => draw_live_block(
                    frame,
                    block,
                    &timing,
                    time,
                    scene,
                    font,
                    active_glow_boost,
                    passed_glow_base,
                    hide_stamps,
                ),
            }
        }
    });
}

/// `isFumeBlockOnScreen`.
fn on_screen(block: &Block, cam: &camera::CameraTarget, size: Size) -> bool {
    let overscan = 180.0;
    let scale = cam.scale as f32;
    let left = size.width * 0.5 + (block.x - cam.x) * scale;
    let top = size.height * 0.5 + (block.y - cam.y) * scale;
    let right = left + block.width * scale;
    let bottom = top + block.height * scale;
    !(right < -overscan || left > size.width + overscan || bottom < -overscan || top > size.height + overscan)
}

/// Waiting and long-passed blocks: uniform text, the original's static snapshots drawn live.
/// Passed blocks dim over the hold-ratio driven fade, exactly `resolveFumeStaticLayers` reduced
/// to one pass (the standard/dimmed cross-fade exists only for the legacy dimmed style).
#[allow(clippy::too_many_arguments)]
fn draw_static_block(
    frame: &mut Frame,
    block: &Block,
    timing: &Timing,
    state: &str,
    time: f64,
    scene: &Scene<'_>,
    font: Font,
    passed_glow_base: f64,
    fade_duration: f64,
    overview_restore: f64,
) {
    let theme = scene.theme;
    let hero = block.variant.hero();
    let (mut alpha, glow) = if state == "waiting" {
        (timing.waiting_opacity, 0.0)
    } else {
        let style = super::text_style::passed_text_style(hero);
        let passed_at = timing.line_end + timing.color_trail_duration;
        let dim = passed_dim_amount(time, passed_at, fade_duration) * (1.0 - overview_restore);
        // Ratio 1 (hold forever) keeps the standard passed look; smaller ratios fade out.
        let fade_out = if fade_duration.is_finite() { dim } else { 0.0 };
        let opacity = style.opacity * (1.0 - fade_out * 0.86);
        (opacity, style.glow_multiplier * passed_glow_base * (1.0 - fade_out))
    };
    alpha = alpha.clamp(0.0, 1.0);
    if alpha <= 0.004 {
        return;
    }
    for (index, line) in block.render_lines.iter().enumerate() {
        let content = line_text(block, index);
        let x = block.x + line.left;
        let y = block.y + line.top + timing.baseline_offset;
        if glow > 0.05 {
            frame.with_save(|frame| {
                let center = Point::new(x + line.width * 0.5, y);
                frame.translate(Vector::new(center.x, center.y));
                frame.scale(1.04_f32);
                frame.translate(Vector::new(-center.x, -center.y));
                frame_text(
                    frame,
                    &content,
                    x,
                    y,
                    block.font_px,
                    font,
                    color(theme.primary, (alpha * glow * 0.4) as f32),
                );
            });
        }
        frame_text(frame, &content, x, y, block.font_px, font, color(theme.primary, alpha as f32));
    }
}

/// The text of render line `index` in the block: the bytes the typeset assigned to it.
fn line_text(block: &Block, index: usize) -> String {
    let Some(line) = block.render_lines.get(index) else { return String::new() };
    if line.byte_end <= line.byte_start || line.byte_end > block.line.text.len() {
        return String::new();
    }
    block.line.text[line.byte_start..line.byte_end].to_owned()
}

/// A grapheme's styling moment in the live block, `drawFumeLiveBlock`'s per-glyph decision.
struct GlyphStyle {
    alpha: f64,
    /// 0..1 blend of the word's active colour into the fill.
    color_mix: f64,
    glow_alpha: f64,
    glow_scale: f64,
    /// The word's active colour — the theme accent unless keyword colouring claims it.
    active: folia_core::Rgb,
}

#[allow(clippy::too_many_arguments)]
fn draw_live_block(
    frame: &mut Frame,
    block: &Block,
    timing: &Timing,
    time: f64,
    scene: &Scene<'_>,
    font: Font,
    active_glow_boost: f64,
    passed_glow_base: f64,
    hide_stamps: bool,
) {
    let theme = scene.theme;
    let printed = printed_grapheme_count(&block.line, &block.word_ranges, block.grapheme_count, time);
    let is_line_active = time >= block.line.start && time <= timing.pass_cutoff;
    let hero = block.variant.hero();
    let passed = super::text_style::passed_text_style(hero);

    // The line glow pass: the whole text glowing with the accent colour while active.
    if is_line_active {
        let progress = visual_progress_with_cutoff(block.line.start, timing.line_duration, time, timing.pass_cutoff);
        let envelope = super::math::delayed_glow_envelope(progress, 0.8);
        let line_glow_intensity = scene.tuning.number(super::tuning::manifest(), "glowIntensity") as f64;
        let glow_alpha =
            ((if hero { 0.16 } else { 0.12 }) + envelope * if hero { 0.26 } else { 0.2 }) * line_glow_intensity;
        if glow_alpha > 0.01 {
            for (index, _) in block.render_lines.iter().enumerate() {
                let content = line_text(block, index);
                if content.trim().is_empty() {
                    continue;
                }
                let line = &block.render_lines[index];
                let x = block.x + line.left;
                let y = block.y + line.top + timing.baseline_offset;
                frame.with_save(|frame| {
                    let center = Point::new(x + line.width * 0.5, y);
                    frame.translate(Vector::new(center.x, center.y));
                    frame.scale(1.03 + 0.03 * envelope as f32);
                    frame.translate(Vector::new(-center.x, -center.y));
                    frame_text(frame, &content, x, y, block.font_px, font, color(theme.accent, glow_alpha as f32));
                });
            }
        }
    }

    // Per-grapheme runs: same-colour neighbours draw as one substring at its boundary position.
    for (line_index, render_line) in block.render_lines.iter().enumerate() {
        let content = line_text(block, line_index);
        if content.is_empty() {
            continue;
        }
        let base_x = block.x + render_line.left;
        let base_y = block.y + render_line.top + timing.baseline_offset;
        let graphemes = folia_lyrics::graphemes(&content);
        let count = render_line.end - render_line.start;

        let mut run_start = 0usize;
        let mut run_style: Option<(f64, f64, f64, folia_core::Rgb)> = None;
        let mut frontier_stamp: Option<(usize, f64)> = None;

        for local in 0..count {
            let global = render_line.start + local;
            let style = glyph_style(
                block,
                timing,
                global,
                printed,
                time,
                theme,
                &passed,
                passed_glow_base,
                active_glow_boost,
            );
            let key = (style.alpha, style.color_mix, style.glow_alpha, style.active);
            let is_frontier = global == printed
                && printed > 0
                && printed < block.grapheme_count
                && !timing.reveal_completed
                && !timing.pass_cutoff_reached;
            match run_style {
                Some(previous) if previous == key => {}
                _ => {
                    flush_run(
                        frame,
                        run_start,
                        local,
                        run_style,
                        &graphemes,
                        &content,
                        render_line,
                        base_x,
                        base_y,
                        block,
                        font,
                        theme,
                    );
                    run_start = local;
                    run_style = Some(key);
                }
            }
            if is_frontier && !hide_stamps {
                frontier_stamp = Some((local, style.color_mix));
            }
        }
        flush_run(
            frame,
            run_start,
            count,
            run_style,
            &graphemes,
            &content,
            render_line,
            base_x,
            base_y,
            block,
            font,
            theme,
        );

        // The print stamp: a glowing block dropping onto the frontier glyph.
        if let Some((local, color_mix_amount)) = frontier_stamp {
            draw_print_stamp(frame, block, render_line, timing, local, time, base_x, base_y, color_mix_amount, scene);
        }
    }
}

/// `drawFumeLiveBlock`'s per-glyph alpha/colour/glow, reduced to continuous phases.
#[allow(clippy::too_many_arguments)]
fn glyph_style(
    block: &Block,
    timing: &Timing,
    global: usize,
    printed: usize,
    time: f64,
    theme: &folia_core::Theme,
    passed: &super::text_style::PassedStyle,
    passed_glow_base: f64,
    active_glow_boost: f64,
) -> GlyphStyle {
    let is_printed = timing.reveal_completed || global < printed;
    let is_frontier = global == printed
        && printed > 0
        && printed < block.grapheme_count
        && !timing.reveal_completed
        && !timing.pass_cutoff_reached;

    let mut alpha = if is_printed {
        timing.active_opacity
    } else if is_frontier {
        0.82
    } else {
        timing.waiting_opacity
    };
    let mut color_mix = 0.0;
    let mut glow_alpha = 0.0;
    let mut glow_scale = 0.0;

    let Some(range) = block.word_ranges.iter().find(|range| global >= range.start && global < range.end) else {
        return GlyphStyle { alpha, color_mix, glow_alpha, glow_scale, active: theme.accent };
    };
    let word = &block.line.words[range.word_index];
    // `getActiveColor`: keyword-coloured words sing in their own colour, everything
    // else in the theme accent — resolved with the bidirectional-contains CJK mode
    // exactly as upstream fume passes it.
    let active = folia_core::resolve_word_color(
        &word.text,
        &theme.word_colors,
        theme.accent,
        folia_core::CjkMatchMode::BidirectionalContains,
    );
    let word_duration = (word.end - word.start).max(0.08);
    let glyph_count = (range.end - range.start).max(1);
    let index_in_range = global - range.start;
    let glyph_start = range
        .timings
        .get(index_in_range.min(range.timings.len().saturating_sub(1)))
        .map(|timing| timing.start)
        .unwrap_or(word.start + (index_in_range as f64 / glyph_count as f64) * word_duration);
    let glyph_end = range
        .timings
        .get(index_in_range.min(range.timings.len().saturating_sub(1)))
        .map(|timing| timing.end)
        .unwrap_or(word.start + ((index_in_range + 1) as f64 / glyph_count as f64) * word_duration);
    let glyph_duration = (glyph_end - glyph_start).max(0.001);
    let glyph_progress = clamp((time - glyph_start) / glyph_duration + 0.16, 0.0, 1.0);
    let eased = ease_out_cubic(glyph_progress);
    let trail_start = glyph_start + glyph_duration * 0.18;
    let trail_progress =
        visual_progress_with_cutoff(trail_start, timing.color_trail_duration, time, timing.pass_cutoff).powf(1.35);

    if timing.pass_cutoff_reached || time > trail_start {
        alpha = mix(timing.active_opacity, passed.opacity, trail_progress);
        color_mix = (1.0 - (0.18 + trail_progress * 0.82)).max(0.0);
        glow_alpha = passed_glow_base * passed.glow_multiplier * (1.0 - trail_progress) * 0.3;
    } else if time < word.start {
        alpha = timing.waiting_opacity;
    } else {
        alpha = mix(timing.waiting_opacity, timing.active_opacity, eased);
        color_mix = 0.22 + eased * 0.78;
        glow_alpha = (0.4 + eased * 0.44) * active_glow_boost * 0.5;
        glow_scale = eased;
    }

    GlyphStyle { alpha, color_mix, glow_alpha, glow_scale, active }
}

/// The print stamp: a glowing rectangle dropping onto the glyph about to print.
#[allow(clippy::too_many_arguments)]
fn draw_print_stamp(
    frame: &mut Frame,
    block: &Block,
    render_line: &super::article::RenderLine,
    timing: &Timing,
    local: usize,
    time: f64,
    base_x: f32,
    base_y: f32,
    color_mix_amount: f64,
    scene: &Scene<'_>,
) {
    let hero = block.variant.hero();
    let count = render_line.end - render_line.start;
    if count == 0 || local >= count {
        return;
    }
    let x0 = render_line.boundary_x.get(local).copied().unwrap_or(0.0);
    let x1 = render_line.boundary_x.get(local + 1).copied().unwrap_or(render_line.width);
    let advance = (x1 - x0).max(0.0);
    if advance <= 0.0 {
        return;
    }

    // The activation window is deterministic per glyph: it opens `lead` before the glyph's
    // trail starts and closes `release` after, exactly the original's activationWindow math.
    let global = render_line.start + local;
    let Some(range) = block.word_ranges.iter().find(|range| global >= range.start && global < range.end) else {
        return;
    };
    let word = &block.line.words[range.word_index];
    let word_duration = (word.end - word.start).max(0.08);
    let glyph_count = (range.end - range.start).max(1);
    let index_in_range = global - range.start;
    let glyph_start = range
        .timings
        .get(index_in_range.min(range.timings.len().saturating_sub(1)))
        .map(|timing| timing.start)
        .unwrap_or(word.start + (index_in_range as f64 / glyph_count as f64) * word_duration);
    let glyph_end = range
        .timings
        .get(index_in_range.min(range.timings.len().saturating_sub(1)))
        .map(|timing| timing.end)
        .unwrap_or(word.start + ((index_in_range + 1) as f64 / glyph_count as f64) * word_duration);
    let glyph_duration = (glyph_end - glyph_start).max(0.001);
    let trail_start = glyph_start + glyph_duration * 0.18;
    let word_window = (word_duration / glyph_count as f64).max(0.04);
    let lead = clamp((word_window * 0.86).min(timing.line_duration * 0.16), 0.055, if hero { 0.2 } else { 0.16 });
    let release = lead * 0.42;
    let window_start = trail_start - lead;
    let window_end = trail_start + release;
    if time < window_start || time >= window_end {
        return;
    }
    // Drop phase until the trail starts, then release fade — the original's isDropping split.
    let dropping = time < trail_start;
    let (pulse, drop_progress) = if dropping {
        let span = (trail_start - window_start).max(0.001);
        let drop = ease_out_cubic(clamp((time - window_start) / span, 0.0, 1.0));
        (mix(0.18, 1.0, drop.powf(0.78)), drop)
    } else {
        let span = (window_end - trail_start).max(0.001);
        let fade = ease_in_out_cubic(clamp((time - trail_start) / span, 0.0, 1.0));
        ((1.0 - fade).powf(1.2), 1.0)
    };
    if pulse <= 0.02 {
        return;
    }

    let glyph_width = (advance * 0.88).max(block.font_px * if is_cjk(&block.line.text) { 0.56 } else { 0.38 });
    let width = glyph_width + block.font_px * if hero { 0.18 } else { 0.12 };
    let height = block.font_px * if hero { 0.72 } else { 0.62 };
    let center_x = base_x + x0 + advance * 0.5;
    let drop = block.line_height * if hero { 0.24 } else { 0.2 };
    let y = base_y - block.font_px * 0.38 - drop * (1.0 - drop_progress) as f32;
    let fill = scene.theme.primary.mix(scene.theme.accent, color_mix_amount as f32).mix(scene.theme.accent, 0.5);
    let alpha = pulse * if hero { 0.82 } else { 0.72 };
    frame.fill_rectangle(
        Point::new(center_x - width * 0.5, y - height * 0.5),
        Size::new(width, height),
        color(fill, alpha as f32),
    );
}

/// One same-style run of graphemes, drawn as a single substring at its boundary position.
/// Shaping inside the run is exact; only kerning where two runs meet is approximated.
#[allow(clippy::too_many_arguments)]
fn flush_run(
    frame: &mut Frame,
    run_start: usize,
    end: usize,
    run_style: Option<(f64, f64, f64, folia_core::Rgb)>,
    graphemes: &[std::ops::Range<usize>],
    content: &str,
    render_line: &super::article::RenderLine,
    base_x: f32,
    base_y: f32,
    block: &Block,
    font: Font,
    theme: &folia_core::Theme,
) {
    let Some((alpha, color_mix, glow_alpha, active)) = run_style else { return };
    if end <= run_start || alpha <= 0.002 {
        return;
    }
    let Some(slice) = graphemes.get(run_start..end.min(graphemes.len())) else { return };
    if slice.is_empty() {
        return;
    }
    let run_text: String = slice.iter().map(|range| &content[range.clone()]).collect();
    if run_text.is_empty() {
        return;
    }
    let x = base_x + render_line.boundary_x.get(run_start).copied().unwrap_or(0.0);
    let fill = theme.primary.mix(active, color_mix as f32);
    if glow_alpha > 0.02 {
        frame.with_save(|frame| {
            frame.translate(Vector::new(x, base_y));
            frame.scale(1.05_f32);
            frame.translate(Vector::new(-x, -base_y));
            frame_text(
                frame,
                &run_text,
                x,
                base_y,
                block.font_px,
                font,
                color(active, (alpha * glow_alpha) as f32),
            );
        });
    }
    frame_text(frame, &run_text, x, base_y, block.font_px, font, color(fill, alpha as f32));
}
