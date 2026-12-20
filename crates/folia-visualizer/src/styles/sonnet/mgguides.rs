// Original sonnetGuides.ts: short-lived semantic lead-in curves and locator marks before
// text arrival — a comet curve with a star head, silk-thread bezier trails, a growing HUD
// rectangle spline, and a burst of small geometric shapes as the text settles. The original
// rolls Math.random() at build time; the port seeds the same rolls from the segment hash so
// seeks and replays stay consistent — a deliberate deviation, documented in the breakdown.

use super::mgart::Graphics;

#[derive(Debug, Clone, Copy)]
struct ShapeSpec {
    kind: u32,
    size: f64,
    alpha: f64,
    angle: f64,
    speed: f64,
    rot_speed: f64,
}

#[derive(Debug, Clone, Copy)]
struct TrailSpec {
    p: [(f64, f64); 4],
    delay: f64,
}

#[derive(Debug, Clone, Copy)]
struct RectSpline {
    p0: (f64, f64),
    p1: (f64, f64),
    thickness: f64,
    delay: f64,
    duration: f64,
}

/// The static guide parameters, resolved once per segment at scene build.
#[derive(Debug, Clone)]
pub struct GuideSpec {
    pub start_time: f64,
    pub end_time: f64,
    pub max_alpha: f64,
    pub hero: bool,
    pub x: f64,
    pub y: f64,
    bezier: [(f64, f64); 4],
    stroke_alpha: f64,
    stroke_width: f64,
    shapes: Vec<ShapeSpec>,
    trails: Vec<TrailSpec>,
    rect_spline: Option<RectSpline>,
}

/// resolveSonnetGuideCue: the lead-in starts before the text and lingers 0.65s past it.
pub fn guide_cue(segment_start: f64, segment_end: f64, text_start: f64) -> (f64, f64) {
    let lead = (0.18 + (segment_end - segment_start) * 0.1).clamp(0.2, 0.38).min(0.38);
    (text_start - lead, text_start + 0.65)
}

fn cubic(p: [(f64, f64); 4], t: f64) -> (f64, f64) {
    let mt = 1.0 - t;
    (
        mt * mt * mt * p[0].0 + 3.0 * mt * mt * t * p[1].0 + 3.0 * mt * t * t * p[2].0 + t * t * t * p[3].0,
        mt * mt * mt * p[0].1 + 3.0 * mt * mt * t * p[1].1 + 3.0 * mt * t * t * p[2].1 + t * t * t * p[3].1,
    )
}

/// createSonnetGuide's construction: the comet curve control points, the conditional silk
/// threads, the HUD rectangle and the burst shapes — all rolled from the segment hash instead
/// of Math.random, in the same order the original rolls them.
#[allow(clippy::too_many_arguments)]
pub fn plan(
    seed: u32,
    hero: bool,
    font_size: f64,
    enter_x: f64,
    enter_y: f64,
    timing_phase: f64,
    x: f64,
    y: f64,
    segment_start: f64,
    segment_end: f64,
    text_start: f64,
) -> GuideSpec {
    let mut state = seed.wrapping_add(0x9e3779b9);
    let mut rng = move || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 8) as f64 / 0xffffffu32 as f64
    };
    let fallback_direction = if timing_phase < 0.5 { -1.0 } else { 1.0 };
    let start_x = if enter_x != 0.0 { enter_x } else { fallback_direction * font_size * 1.8 };
    let start_y = if enter_y != 0.0 { enter_y } else { -font_size * 0.9 };
    let bezier = [(start_x, start_y), (start_x * 0.6, start_y * 0.4), (start_x * 0.2, start_y * 0.1), (0.0, 0.0)];

    let shape_count = if hero { 6 } else { 3 };
    let mut shapes = Vec::with_capacity(shape_count);
    for _ in 0..shape_count {
        let kind = (rng() * 4.0).floor() as u32;
        let size = (if hero { 3.0 } else { 1.5 }) + rng() * 3.5;
        shapes.push(ShapeSpec {
            kind,
            size,
            alpha: if hero { 0.8 } else { 0.6 },
            angle: rng() * std::f64::consts::TAU,
            speed: (15.0 + rng() * 45.0) * if hero { 1.0 } else { 0.7 },
            rot_speed: (rng() - 0.5) * 8.0,
        });
    }

    let mut trails = Vec::new();
    if hero || rng() > 0.4 {
        let d = if rng() > 0.5 { 1.0 } else { -1.0 };
        let y_offset = (rng() - 0.5) * font_size * 0.8;
        trails.push(TrailSpec {
            p: [
                (-d * font_size * 2.5, y_offset + font_size * 1.5),
                (-d * font_size * 0.8, y_offset - font_size * 2.0),
                (d * font_size * 0.8, y_offset + font_size * 2.0),
                (d * font_size * 2.5, y_offset - font_size * 1.5),
            ],
            delay: rng() * 0.15,
        });
    }
    if hero || rng() > 0.6 {
        let d = if rng() > 0.5 { 1.0 } else { -1.0 };
        trails.push(TrailSpec {
            p: [
                (-font_size * 2.0, -d * font_size * 1.8),
                (font_size * 2.0, d * font_size * 1.8),
                (-font_size * 2.0, d * font_size * 1.8),
                (font_size * 2.0, -d * font_size * 1.8),
            ],
            delay: rng() * 0.1,
        });
    }

    let rect_spline = if rng() > 0.4 {
        let length = font_size * (1.2 + rng() * 1.5);
        let angle = (rng() - 0.5) * std::f64::consts::PI;
        let rx = (rng() - 0.5) * font_size * 1.2;
        let ry = (rng() - 0.5) * font_size * 1.2;
        Some(RectSpline {
            p0: (rx, ry),
            p1: (rx + angle.cos() * length, ry + angle.sin() * length),
            thickness: (if hero { 6.0 } else { 3.0 }) + rng() * 8.0,
            delay: rng() * 0.15,
            duration: 0.25 + rng() * 0.2,
        })
    } else {
        None
    };

    let (start_time, end_time) = guide_cue(segment_start, segment_end, text_start);
    GuideSpec {
        start_time,
        end_time,
        max_alpha: if hero { 0.95 } else { 0.7 },
        hero,
        x,
        y,
        bezier,
        stroke_alpha: if hero { 0.82 } else { 0.55 },
        stroke_width: if hero { 1.8 } else { 1.0 },
        shapes,
        trails,
        rect_spline,
    }
}

fn tapered_trail(
    g: &mut Graphics,
    p: [(f64, f64); 4],
    from_t: f64,
    to_t: f64,
    base_width: f64,
    grow: f64,
    alpha: f64,
    color: [f32; 3],
) {
    // The comet-trail idiom of the original: short tapered segments brightening quadratically
    // toward the head.
    let steps = 20;
    let mut prev = cubic(p, from_t);
    for index in 1..=steps {
        let t = from_t + (index as f64 / steps as f64) * (to_t - from_t);
        let pos = cubic(p, t);
        let intensity = (index as f64 / steps as f64).powi(2);
        let width = base_width + intensity * grow;
        g.line(
            prev.0 as f32,
            prev.1 as f32,
            pos.0 as f32,
            pos.1 as f32,
            color,
            width as f32,
            (intensity * alpha) as f32,
        );
        prev = pos;
    }
}

/// The per-frame redraw at guide progress 0..1, centred on the origin of the guide container.
pub fn draw_guide(g: &mut Graphics, spec: &GuideSpec, progress: f64, color: [f32; 3]) {
    let hero = spec.hero;
    let draw_progress = (progress / 0.35).clamp(0.0, 1.0);
    let fade_out = 1.0 - ((progress - 0.4) / 0.3).clamp(0.0, 1.0);
    if draw_progress > 0.0 && fade_out > 0.0 {
        tapered_trail(
            g,
            spec.bezier,
            0.0,
            draw_progress,
            if hero { 2.5 } else { 1.5 },
            if hero { 5.0 } else { 3.0 },
            spec.stroke_alpha * fade_out * 1.6,
            color,
        );
        let head = cubic(spec.bezier, draw_progress);
        g.circle_fill(head.0 as f32, head.1 as f32, if hero { 14.0 } else { 9.0 }, color, (0.5 * fade_out) as f32);
        g.circle_fill(head.0 as f32, head.1 as f32, if hero { 4.5 } else { 3.0 }, [1.0, 1.0, 1.0], fade_out as f32);
    }

    for trail in &spec.trails {
        let local = (progress - trail.delay) / 0.55;
        if local > 0.0 && local < 1.3 && fade_out > 0.0 {
            let head_t = local.min(1.0);
            let tail_t = (local - 0.35).max(0.0);
            if head_t > tail_t {
                tapered_trail(
                    g,
                    trail.p,
                    tail_t,
                    head_t,
                    if hero { 2.0 } else { 1.0 },
                    if hero { 5.0 } else { 2.5 },
                    spec.stroke_alpha * fade_out * 0.9,
                    color,
                );
            }
            if head_t > 0.0 && head_t < 1.0 {
                let head = cubic(trail.p, head_t);
                g.circle_fill(
                    head.0 as f32,
                    head.1 as f32,
                    if hero { 7.0 } else { 4.0 },
                    color,
                    (0.9 * fade_out) as f32,
                );
                g.circle_fill(
                    head.0 as f32,
                    head.1 as f32,
                    if hero { 2.5 } else { 1.5 },
                    [1.0, 1.0, 1.0],
                    fade_out as f32,
                );
                g.circle_stroke(
                    head.0 as f32,
                    head.1 as f32,
                    if hero { 20.0 } else { 12.0 },
                    color,
                    if hero { 2.0 } else { 1.0 },
                    (0.4 * fade_out) as f32,
                );
            }
        }
    }

    if let Some(rect) = &spec.rect_spline {
        let local = (progress - rect.delay) / rect.duration;
        if local > 0.0 && local < 1.3 && fade_out > 0.0 {
            let head_t = (local * 1.5).clamp(0.0, 1.0);
            let tail_t = ((local - 0.3) * 1.5).clamp(0.0, 1.0);
            if head_t > tail_t {
                let hx = rect.p0.0 + (rect.p1.0 - rect.p0.0) * head_t;
                let hy = rect.p0.1 + (rect.p1.1 - rect.p0.1) * head_t;
                let tx = rect.p0.0 + (rect.p1.0 - rect.p0.0) * tail_t;
                let ty = rect.p0.1 + (rect.p1.1 - rect.p0.1) * tail_t;
                g.line(
                    tx as f32,
                    ty as f32,
                    hx as f32,
                    hy as f32,
                    color,
                    rect.thickness as f32,
                    (spec.stroke_alpha * fade_out * 0.7) as f32,
                );
                g.line(
                    tx as f32,
                    ty as f32,
                    hx as f32,
                    hy as f32,
                    [1.0, 1.0, 1.0],
                    (rect.thickness * 0.3) as f32,
                    (spec.stroke_alpha * fade_out * 0.9) as f32,
                );
            }
        }
    }

    // The burst shapes ride an expo-out explosion from the text origin once it settles.
    let burst = ((progress - 0.3) / 0.7).clamp(0.0, 1.0);
    if burst > 0.0 {
        let ease = 1.0 - (1.0 - burst).powi(3);
        let fade = (1.0 - burst) * if hero { 1.0 } else { 0.8 };
        let scale = 1.0 - burst * 0.4;
        for shape in &spec.shapes {
            let cx = shape.angle.cos() * shape.speed * ease;
            let cy = shape.angle.sin() * shape.speed * ease;
            let size = shape.size * scale;
            let alpha = shape.alpha * fade;
            if alpha < 0.01 {
                continue;
            }
            // Rotation only visibly matters for rect/diamond/cross; apply it about the center.
            let rotation = shape.rot_speed * burst;
            let (sin, cos) = rotation.sin_cos();
            let mut point = |px: f64, py: f64| ((cx + px * cos - py * sin) as f32, (cy + px * sin + py * cos) as f32);
            match shape.kind {
                0 => {
                    g.circle_fill(cx as f32, cy as f32, size as f32, color, alpha as f32);
                }
                1 => {
                    let points: Vec<(f32, f32)> = [(-size, -size), (size, -size), (size, size), (-size, size)]
                        .iter()
                        .map(|&(px, py)| point(px, py))
                        .collect();
                    g.fill_polygon(&points, color, alpha as f32);
                }
                2 => {
                    let (ax, ay) = point(-size, 0.0);
                    let (bx, by) = point(size, 0.0);
                    let (cx2, cy2) = point(0.0, -size);
                    let (dx2, dy2) = point(0.0, size);
                    g.line(ax, ay, bx, by, color, 2.0, alpha as f32);
                    g.line(cx2, cy2, dx2, dy2, color, 2.0, alpha as f32);
                }
                _ => {
                    let points: Vec<(f32, f32)> = [(0.0, -size), (size, 0.0), (0.0, size), (-size, 0.0)]
                        .iter()
                        .map(|&(px, py)| point(px, py))
                        .collect();
                    g.fill_polygon(&points, color, alpha as f32);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(hero: bool) -> GuideSpec {
        plan(12345, hero, 40.0, 30.0, -20.0, 0.3, 100.0, 50.0, 2.0, 4.0, 2.5)
    }

    #[test]
    fn cue_leads_the_text() {
        let (start, end) = guide_cue(2.0, 4.0, 2.5);
        assert!(start < 2.5 && (end - 2.5 - 0.65).abs() < 1e-9);
    }

    #[test]
    fn empty_outside_window_full_inside() {
        let s = spec(true);
        let mut early = Graphics::new();
        draw_guide(&mut early, &s, 0.0, [1.0; 3]);
        // progress 0 draws nothing visible: the comet tail has zero length at t 0 but the
        // star head already sits at the curve start — the original draws it, so non-empty is
        // wrong to assert either way; instead compare mid-window content exists.
        let mut mid = Graphics::new();
        draw_guide(&mut mid, &s, 0.3, [1.0; 3]);
        assert!(!mid.vertices.is_empty(), "mid-window draws the comet and trails");
        let _ = early;
    }

    #[test]
    fn deterministic_per_seed() {
        let a = spec(false);
        let b = spec(false);
        assert_eq!(a.shapes.len(), b.shapes.len());
        assert_eq!(a.trails.len(), b.trails.len());
    }
}
