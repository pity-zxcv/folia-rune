// The original's GlowWord shared by classic and partita: word poses, line enter/exit, breathing float and word drawing.

use folia_core::{AnimationIntensity, Line, Theme};
use folia_lyrics::{RenderHints, Reveal, Transition, active_line};
use folia_visualizer_core::canvas::{Frame, Text};
use folia_visualizer_core::core::{Point, Radians, Size, Vector};

use crate::anim::{Ease, keyframes, spring, tween};
use crate::color;

/// One word's resting geometry; offsets in pixels, angles in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WordConfig {
    pub x: f64,
    pub y: f64,
    pub rotate: f64,
    pub scale: f64,
    pub passed_rotate: f64,
    pub margin_right: f64,
}

/// Maximum half-width and half-height across the active pose and eight passed-turn intervals.
pub fn word_reach(width: f64, font_size: f64, config: &WordConfig) -> [f64; 2] {
    let bounds = |scale: f64, degrees: f64| {
        let angle = degrees.to_radians();
        let (sin, cos) = (angle.sin().abs(), angle.cos().abs());
        [scale * (width * cos + font_size * sin) / 2.0, scale * (font_size * cos + width * sin) / 2.0]
    };
    let mut reach = bounds(config.scale * 1.4, config.rotate);
    for step in 0..=8 {
        let passed = bounds(config.scale, config.rotate + config.passed_rotate * f64::from(step) / 8.0);
        reach[0] = reach[0].max(passed[0]);
        reach[1] = reach[1].max(passed[1]);
    }
    reach
}

/// The gap between two layout boxes that keeps their scaled and turned word drawings apart.
pub fn word_pair_gap(widths: [f64; 2], configs: [&WordConfig; 2], font_size: f64) -> f64 {
    word_pair_gap_direction(widths, configs, font_size, false)
}

/// `word_pair_gap`, with the horizontal offset difference read in the line's writing direction.
pub fn word_pair_gap_direction(widths: [f64; 2], configs: [&WordConfig; 2], font_size: f64, rtl: bool) -> f64 {
    let first = word_reach(widths[0], font_size, configs[0]);
    let second = word_reach(widths[1], font_size, configs[1]);
    let toward_each_other = if rtl { configs[1].x - configs[0].x } else { configs[0].x - configs[1].x };
    first[0] - widths[0] / 2.0 + second[0] - widths[1] / 2.0 + toward_each_other
}

/// A word's animated state at one instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub opacity: f64,
    pub scale: f64,
    pub x: f64,
    pub y: f64,
    pub rotate: f64,
    /// 0 is the theme's primary colour, 1 the accent colour.
    pub color: f64,
    pub glow: f64,
}

/// A word's pose at `time`: waiting until its lookahead, active until its active end, passed after.
pub fn word_pose(
    config: &WordConfig,
    start: f64,
    end: f64,
    hints: RenderHints,
    intensity: AnimationIntensity,
    rotation: bool,
    time: f64,
) -> Pose {
    let waiting = Pose {
        opacity: 0.0,
        scale: 0.5,
        x: config.x + config.y.sin() * 100.0,
        y: config.y + config.x.cos() * 50.0,
        rotate: if rotation { config.rotate + 20.0 } else { 0.0 },
        color: 0.0,
        glow: 0.0,
    };
    let active_at = start - hints.word_lookahead();
    let passed_at = hints.word_active_end(start, end);
    let duration = (passed_at - start).max(match hints.reveal {
        Reveal::Instant => 0.08,
        Reveal::Fast => 0.12,
        Reveal::Normal => 0.1,
    });
    if time < active_at {
        return waiting;
    }

    let active = |elapsed: f64| Pose {
        opacity: tween(0.0, 1.0, elapsed, 0.1, Ease::OUT),
        scale: spring(waiting.scale, config.scale * 1.4, elapsed, 200.0, 20.0),
        x: spring(waiting.x, config.x, elapsed, 200.0, 20.0),
        y: spring(waiting.y, config.y, elapsed, 200.0, 20.0),
        rotate: spring(waiting.rotate, config.rotate, elapsed, 200.0, 20.0),
        color: tween(0.0, 1.0, elapsed, duration, Ease::LINEAR),
        glow: glow(hints.reveal, elapsed, duration),
    };
    if time <= passed_at {
        return active(time - active_at);
    }

    let from = active(passed_at - active_at);
    let elapsed = time - passed_at;
    let color_duration = match hints.reveal {
        Reveal::Instant => 0.12,
        Reveal::Fast => 0.24,
        Reveal::Normal => 0.8,
    };
    let rest = if intensity == AnimationIntensity::Chaotic { 0.9 } else { 0.82 };
    Pose {
        opacity: tween(from.opacity, rest, elapsed, 0.5, Ease::OUT),
        scale: tween(from.scale, config.scale, elapsed, 0.5, Ease::OUT),
        x: tween(from.x, config.x, elapsed, 0.5, Ease::OUT),
        y: tween(from.y, config.y, elapsed, 0.5, Ease::OUT),
        rotate: tween(from.rotate, config.rotate + config.passed_rotate, elapsed, 5.0, Ease::LINEAR),
        color: tween(from.color, 0.0, elapsed, color_duration, Ease::IN_OUT),
        glow: tween(
            from.glow,
            0.0,
            elapsed,
            match hints.reveal {
                Reveal::Instant => 0.12,
                Reveal::Fast => 0.22,
                Reveal::Normal => 0.9,
            },
            Ease::OUT,
        ),
    }
}

fn glow(reveal: Reveal, elapsed: f64, duration: f64) -> f64 {
    match reveal {
        Reveal::Instant => keyframes(&[0.0, 1.0, 0.0], &[0.0, 0.35, 1.0], elapsed, duration.min(0.12), Ease::OUT),
        Reveal::Fast => keyframes(&[0.0, 1.0, 0.0], &[0.0, 0.4, 1.0], elapsed, duration.clamp(0.12, 0.2), Ease::IN_OUT),
        Reveal::Normal => keyframes(&[0.0, 1.0, 1.0], &[0.0, 0.9, 1.0], elapsed, duration, Ease::IN_OUT),
    }
}

/// Calls `draw` for every line on screen at `time` with its container opacity and scale:
/// the lines still leaving, then the active line entering.
pub fn visible_lines<'a>(lines: &'a [Line], time: f64, mut draw: impl FnMut(&'a Line, f64, f64, bool)) {
    let active = active_line(lines, time);
    let leaving = lines.iter().enumerate().rev().filter(|(i, line)| Some(*i) != active && line.start <= time).take(2);
    for (_, line) in leaving {
        let (exit_at, duration) = exit_timing(lines, line);
        if time >= exit_at && time < exit_at + duration {
            let (opacity, scale) = exit_pose(RenderHints::of(line).transition, time - exit_at, duration);
            draw(line, opacity, scale, false);
        }
    }
    if let Some(index) = active {
        let line = &lines[index];
        let (opacity, scale) = enter_pose(RenderHints::of(line).transition, time - line.start);
        draw(line, opacity, scale, true);
    }
}

/// When a line starts leaving: its render end, or the next line's start when that is sooner.
pub fn exit_at(lines: &[Line], line: &Line) -> f64 {
    let end = RenderHints::of(line).render_end;
    let next = lines.iter().map(|other| other.start).find(|start| *start > line.start);
    next.map_or(end, |start| end.min(start))
}

/// How long the shared glow exit runs after [`exit_at`].
fn exit_timing(lines: &[Line], line: &Line) -> (f64, f64) {
    let duration = match RenderHints::of(line).transition {
        Transition::Normal => 0.3,
        Transition::Fast => 0.16,
        Transition::None => 0.12,
    };
    (exit_at(lines, line), duration)
}

fn enter_pose(transition: Transition, elapsed: f64) -> (f64, f64) {
    match transition {
        Transition::None => (1.0, 1.0),
        Transition::Fast => (tween(0.35, 1.0, elapsed, 0.16, Ease::OUT), tween(0.96, 1.0, elapsed, 0.16, Ease::OUT)),
        Transition::Normal => (tween(0.0, 1.0, elapsed, 0.3, Ease::OUT), spring(0.9, 1.0, elapsed, 500.0, 25.0)),
    }
}

fn exit_pose(transition: Transition, elapsed: f64, duration: f64) -> (f64, f64) {
    let (ease, scale) = match transition {
        Transition::Normal => (Ease::OUT, 1.1),
        Transition::Fast => (Ease::IN_OUT, 1.04),
        Transition::None => (Ease::OUT, 1.02),
    };
    (tween(1.0, 0.0, elapsed, duration, ease), tween(1.0, scale, elapsed, duration, ease))
}

/// The whole line's slow float: a vertical offset in pixels and a scale.
pub fn breathing(time: f64, intensity: AnimationIntensity, multiplier: f64) -> (f64, f64) {
    if multiplier <= 0.0 {
        return (0.0, 1.0);
    }
    let (distance, period) = match intensity {
        AnimationIntensity::Calm => (10.0, 8.5),
        AnimationIntensity::Normal => (14.0, 7.0),
        AnimationIntensity::Chaotic => (18.0, 5.8),
    };
    let d = distance * multiplier;
    let phase = time.rem_euclid(period);
    let times = [0.0, 0.25, 0.5, 0.75, 1.0];
    let y = keyframes(&[0.0, -d, 0.0, d * 0.45, 0.0], &times, phase, period, Ease::IN_OUT);
    let scale = keyframes(
        &[1.0, 1.0 + 0.01 * multiplier, 1.0, 1.0 - 0.005 * multiplier, 1.0],
        &times,
        phase,
        period,
        Ease::IN_OUT,
    );
    (y, scale)
}

/// Playback data the glow layer needs for upstream's per-grapheme sweep.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowTiming {
    pub start: f64,
    pub end: f64,
    pub hints: RenderHints,
    pub time: f64,
}

/// The upstream radii behind one reveal mode, in CSS px: `[inner, outer]`.
fn halo_radii(reveal: Reveal) -> [f32; 2] {
    match reveal {
        Reveal::Instant => [14.0, 24.0],
        Reveal::Fast => [18.0, 32.0],
        Reveal::Normal => [20.0, 40.0],
    }
}

/// A glyph halo painted by the sprite text pipeline. There is no compositor
/// `drop-shadow` in the canvas backend, so the same glyph is stamped in two
/// concentric rings (plus a faint centre copy). The radii are scaled by the
/// upstream text-shadow→drop-shadow fit and split across the stamps; the
/// visual result is the same soft double halo at capture resolution.
fn draw_halo(
    frame: &mut Frame,
    content: &str,
    font_px: f32,
    font: folia_visualizer_core::core::Font,
    rgb: folia_core::Rgb,
    strength: f32,
    reveal: Reveal,
) {
    if strength <= 0.004 {
        return;
    }
    let [inner, outer] = halo_radii(reveal);
    let stamp = |frame: &mut Frame, dx: f32, dy: f32, alpha: f32, scale: f32| {
        if alpha <= 0.002 {
            return;
        }
        frame.with_save(|frame| {
            frame.translate(Vector::new(dx, dy));
            frame.scale(scale);
            frame.fill_text(word_text(content, font_px, color(rgb, alpha), font));
        });
    };
    stamp(frame, 0.0, 0.0, strength * 0.22, 1.02);
    for (radius, alpha, count, phase) in [
        (inner * 0.28, strength * 0.13, 8usize, 0.0_f32),
        (outer * 0.30, strength * 0.065, 12usize, std::f32::consts::PI / 12.0),
    ] {
        for index in 0..count {
            let angle = phase + index as f32 * std::f32::consts::TAU / count as f32;
            stamp(frame, angle.cos() * radius, angle.sin() * radius, alpha, 1.0);
        }
    }
}

/// Upstream wordGlow's normal-mode letter sweep: each grapheme rises to its
/// peak over its own timing, then fades across roughly six letters. Instant
/// and fast modes deliberately ignore the split and use the word-wide ramp.
fn grapheme_glow(text: &str, word: &folia_core::Word, timing: GlowTiming, fallback: f64) -> Vec<(String, f64)> {
    let parts = folia_lyrics::graphemes(text);
    if parts.len() <= 1 || timing.hints.reveal != Reveal::Normal {
        return vec![(text.to_owned(), fallback)];
    }
    let active_at = timing.start - timing.hints.word_lookahead();
    let passed_at = timing.hints.word_active_end(timing.start, timing.end);
    let timings = folia_lyrics::word_grapheme_timings(word);
    let count = timings.len().max(1) as f64;
    let single_duration = (passed_at - timing.start).max(0.1) / count;
    let evaluate = |at: f64, grapheme: folia_lyrics::GraphemeTiming| {
        let char_duration = (grapheme.end - grapheme.start).max(0.001);
        let delay = if grapheme.start.is_finite() && timing.start.is_finite() {
            (grapheme.start - timing.start).max(0.0)
        } else {
            single_duration
        };
        let elapsed = at - active_at - delay;
        keyframes(&[0.0, 1.0, 0.0], &[0.0, 0.3, 1.0], elapsed, char_duration * 6.0, Ease::IN_OUT)
    };
    parts
        .iter()
        .enumerate()
        .map(|(index, range)| {
            let value = if timing.time <= passed_at {
                evaluate(timing.time, timings.get(index).copied().unwrap_or(folia_lyrics::GraphemeTiming { start: timing.start, end: timing.end }))
            } else {
                let frozen = evaluate(passed_at, timings.get(index).copied().unwrap_or(folia_lyrics::GraphemeTiming { start: timing.start, end: timing.end }));
                tween(frozen, 0.0, timing.time - passed_at, 0.9, Ease::OUT)
            };
            (text[range.clone()].to_owned(), value)
        })
        .collect()
}

/// Draws one word at `at` with its pose: a soft double halo while it glows, then the body.
pub fn draw_word(
    frame: &mut Frame,
    scene: &crate::Scene<'_>,
    text: &str,
    word: &folia_core::Word,
    timing: GlowTiming,
    at: Point,
    pose: &Pose,
    line_opacity: f64,
    font_px: f32,
) {
    let theme = scene.theme;
    let font = scene.typography.font(crate::BOLD);
    let alpha = (pose.opacity * line_opacity) as f32;
    if alpha <= 0.002 {
        return;
    }
    // Upstream classic/partita resolve the per-word keyword colour for
    // every word of the active line (Visualizer.tsx:384 `resolveWordColor`)
    // and feed it to GlowWord as `activeColor`: the active body transitions
    // baseColor -> activeColor and the glow halo shadows in activeColor.
    // Both port callers of draw_word are exactly those two styles, so the
    // resolution lives here; it falls back to the accent when nothing
    // matches, which reproduces the un-themed behaviour bit for bit.
    let active = folia_core::resolve_word_color(
        text,
        &theme.word_colors,
        theme.accent,
        folia_core::CjkMatchMode::TargetContainsToken,
    );
    let body = color(theme.primary.mix(active, pose.color as f32), alpha);
    let glow = (pose.glow * pose.opacity * line_opacity * 0.45) as f32;
    frame.with_save(|frame| {
        frame.translate(Vector::new(at.x + pose.x as f32, at.y + pose.y as f32));
        frame.rotate(Radians(pose.rotate.to_radians() as f32));
        frame.scale(pose.scale as f32);
        if glow > 0.01 {
            let layers = grapheme_glow(text, word, timing, pose.glow);
            if layers.len() == 1 {
                draw_halo(frame, text, font_px, font, active, glow, timing.hints.reveal);
            } else {
                // The halo is a per-grapheme sweep upstream. Independent shaping
                // is approximate at ligature boundaries, but this layer is only
                // the blurred light; the readable body below remains one shaped
                // word, so glyph joining is never broken visually.
                let total_width = crate::measure(text, font_px, font, f32::INFINITY).width.max(1.0);
                let mut pen = -total_width / 2.0;
                let base_strength = (pose.opacity * line_opacity * 0.45) as f32;
                for (part, part_glow) in layers {
                    let width = crate::measure(&part, font_px, font, f32::INFINITY).width;
                    if part_glow > 0.004 {
                        frame.with_save(|frame| {
                            frame.translate(Vector::new(pen + width / 2.0, 0.0));
                            draw_halo(frame, &part, font_px, font, active, (part_glow as f32) * base_strength, timing.hints.reveal);
                        });
                    }
                    pen += width;
                }
            }
        }
        frame.fill_text(word_text(text, font_px, body, font));
    });
}

fn word_text(content: &str, size: f32, color: folia_visualizer_core::core::Color, font: folia_visualizer_core::core::Font) -> Text {
    Text {
        content: content.to_owned(),
        position: Point::ORIGIN,
        color,
        size: size.into(),
        font,
        align_x: folia_visualizer_core::core::text::Alignment::Center,
        align_y: folia_visualizer_core::core::alignment::Vertical::Center,
        ..Text::default()
    }
}

/// Scales the frame by `scale` around `center` after shifting it down by `offset_y`.
pub fn scale_around(frame: &mut Frame, center: Point, scale: f64, offset_y: f64) {
    frame.translate(Vector::new(center.x, center.y + offset_y as f32));
    frame.scale(scale as f32);
    frame.translate(Vector::new(-center.x, -center.y));
}

/// The active line's translation under the lyrics, in the theme's secondary colour.
pub fn draw_translation(frame: &mut Frame, theme: &Theme, line: &Line, size: Size, font_scale: f32, opacity: f64) {
    let Some(translation) = &line.translation else { return };
    frame.fill_text(Text {
        content: translation.clone(),
        position: Point::new(size.width / 2.0, size.height * 0.86),
        color: color(theme.secondary, opacity as f32),
        size: (20.0 * font_scale).into(),
        align_x: folia_visualizer_core::core::text::Alignment::Center,
        align_y: folia_visualizer_core::core::alignment::Vertical::Center,
        ..Text::default()
    });
}
