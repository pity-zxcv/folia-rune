// Original hanabi/mg/ornamentLines.ts: the line ornaments — zigzag pulled out of the glyph
// group's flanks, sine waves crossing it, the underline under sung glyphs, dot lines lighting
// one by one. Zigzag and wave deform every frame: they emit stroked polylines; underline and
// dots-line emit stretched sprites.
use super::mg_math::{TAU, clamp01, ease_in_cubic, ease_out_back, ease_out_cubic, ease_out_expo, fract, lerp};
use super::ornament::{OrnamentPrim, SpriteTex};
use super::ornament_kit::{AnchorFrame, GlyphInfo, Kit};
use super::types::OrnamentPlacement;
use crate::seed_hash::Rng;
/// A line's course: origin, direction, length; several tracks share one stroke batch.
#[derive(Debug, Clone, Copy)]
struct Track {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
    length: f64,
    start: f64,
}
/// Tracks by placement: around/behind/glyphs pull out of the group's flanks, line-* out of one
/// end, corners diagonal, screen across the whole screen.
fn tracks_for(kit: &Kit, reach: f64, across: bool) -> Vec<Track> {
    let pad = kit.size * 0.35;
    let (cx, cy, hw, hh, vertical, start) = (kit.cx, kit.cy, kit.hw, kit.hh, kit.vertical, kit.start);
    let along = |sign: f64| -> Track {
        if vertical {
            Track { x: cx, y: cy + sign * (hh + pad), dx: 0.0, dy: sign, length: reach, start }
        } else {
            Track { x: cx + sign * (hw + pad), y: cy, dx: sign, dy: 0.0, length: reach, start }
        }
    };
    match kit.spec.placement {
        OrnamentPlacement::LineStart => vec![along(-1.0)],
        OrnamentPlacement::LineEnd => vec![along(1.0)],
        OrnamentPlacement::Corners => [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .enumerate()
            .map(|(k, (sx, sy))| Track {
                x: cx + sx * (hw + pad * 0.5),
                y: cy + sy * (hh + pad * 0.5),
                dx: sx * std::f64::consts::FRAC_1_SQRT_2,
                dy: sy * std::f64::consts::FRAC_1_SQRT_2,
                length: reach * 0.6,
                start: start + k as f64 * 0.06,
            })
            .collect(),
        OrnamentPlacement::Screen => {
            let w = kit.screen_width * 0.55;
            let h = kit.screen_height * 0.55;
            if vertical {
                vec![
                    Track { x: cx - hw - pad * 2.0, y: -h, dx: 0.0, dy: 1.0, length: h * 2.0, start },
                    Track { x: cx + hw + pad * 2.0, y: h, dx: 0.0, dy: -1.0, length: h * 2.0, start: start + 0.1 },
                ]
            } else {
                vec![
                    Track { x: -w, y: cy - hh - pad * 2.0, dx: 1.0, dy: 0.0, length: w * 2.0, start },
                    Track { x: w, y: cy + hh + pad * 2.0, dx: -1.0, dy: 0.0, length: w * 2.0, start: start + 0.1 },
                ]
            }
        }
        _ => {
            if across {
                // Crossing: along the group's bottom edge (right edge when vertical), end to end.
                return if vertical {
                    vec![Track {
                        x: cx + hw + pad,
                        y: cy - hh - reach * 0.5,
                        dx: 0.0,
                        dy: 1.0,
                        length: hh * 2.0 + reach,
                        start,
                    }]
                } else {
                    vec![Track {
                        x: cx - hw - reach * 0.5,
                        y: cy + hh + pad,
                        dx: 1.0,
                        dy: 0.0,
                        length: hw * 2.0 + reach,
                        start,
                    }]
                };
            }
            vec![along(-1.0), along(1.0)]
        }
    }
}
/// Emit the [from, to] (0..1) section of a track as a polyline, offset(s) displacing along the
/// normal; ox/oy shift the whole track (echo lines).
fn stroke_track(
    points: &mut Vec<(f64, f64)>,
    track: &Track,
    from: f64,
    to: f64,
    steps: usize,
    offset: impl Fn(f64) -> f64,
    ox: f64,
    oy: f64,
) -> bool {
    if to - from <= 1e-4 {
        return false;
    }
    let nx = -track.dy;
    let ny = track.dx;
    for i in 0..=steps {
        let s = lerp(from, to, i as f64 / steps as f64);
        let d = s * track.length;
        let o = offset(s);
        points.push((track.x + ox + track.dx * d + nx * o, track.y + oy + track.dy * d + ny * o));
    }
    true
}
// ─── zigzag ────────────────────────────────────────────────────────────
pub struct Zigzag {
    tracks: Vec<Track>,
    amp: f64,
    width: f64,
    color: u32,
    echo_color: u32,
    size: f64,
}
impl Zigzag {
    pub fn build(kit: &Kit, rng: &mut Rng) -> Zigzag {
        let reach = kit.size * (2.6 + rng.next() * 1.4);
        Zigzag {
            tracks: tracks_for(kit, reach, false),
            amp: kit.size * 0.18,
            width: (kit.size * 0.06).max(1.5),
            color: kit.color(0),
            echo_color: kit.color(1),
            size: kit.size,
        }
    }
    pub fn frame(&self, kit: &Kit, _anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        // The teeth flip phase once per beat (stepped), amplitude pumping with the beat.
        let flip = if (time * 6.0).floor() as i64 % 2 == 0 { 0.0 } else { 0.5 };
        let pump = 1.0 + 0.3 * if (time * 3.0).floor() as i64 % 3 == 0 { 1.0 } else { 0.0 };
        let mut main_points: Vec<(f64, f64)> = Vec::new();
        let mut echo_points: Vec<(f64, f64)> = Vec::new();
        let mut any = false;
        for track in &self.tracks {
            let local = time - track.start;
            if local < 0.0 || x >= 1.0 {
                continue;
            }
            let teeth = (track.length / (self.size * 0.34)).round().max(3.0);
            let to = ease_out_cubic(local / 0.5);
            let from = ease_in_cubic(x);
            let steps = (teeth * 2.0) as usize;
            // Polyline samples only at tooth tips: steps = teeth x 2, offsets alternate ±amp.
            let zig = |s: f64| {
                let k = ((s * teeth + flip) * 2.0).round() as i64;
                (if k % 2 == 0 { 1.0 } else { -1.0 }) * self.amp * pump * (s * 6.0).min(1.0)
            };
            any = stroke_track(&mut main_points, track, from, to, steps, zig, 0.0, 0.0) || any;
            stroke_track(
                &mut echo_points,
                track,
                from,
                to * 0.8,
                steps,
                |s| zig(s) * 0.6,
                -track.dy * self.amp * 1.8,
                track.dx * self.amp * 1.8,
            );
        }
        if any {
            out.push(OrnamentPrim::Stroke {
                points: echo_points,
                width: self.width * 0.5,
                color: self.echo_color,
                alpha: 0.6 * (1.0 - x),
            });
            out.push(OrnamentPrim::Stroke {
                points: main_points,
                width: self.width,
                color: self.color,
                alpha: 1.0 - x,
            });
        }
    }
}
// ─── wave ──────────────────────────────────────────────────────────────
struct WaveLayer {
    phase: f64,
    amp: f64,
    speed: f64,
    width: f64,
    color: u32,
}
pub struct Wave {
    tracks: Vec<Track>,
    layers: Vec<WaveLayer>,
    wavelength: f64,
    layer_delay: f64,
}
impl Wave {
    pub fn build(kit: &Kit, _rng: &mut Rng) -> Wave {
        let reach = kit.size * 4.0;
        let layers = kit.count(2.4, 2).clamp(2, 3);
        Wave {
            tracks: tracks_for(kit, reach, true),
            layers: (0..layers)
                .map(|j| WaveLayer {
                    phase: j as f64 * 1.9,
                    amp: kit.size * (0.22 - j as f64 * 0.05),
                    speed: 0.6 + j as f64 * 0.25,
                    width: (kit.size * (0.06 - j as f64 * 0.015)).max(1.2),
                    color: kit.color(j as i32),
                })
                .collect(),
            wavelength: kit.size * 1.6,
            layer_delay: 0.08,
        }
    }
    pub fn frame(&self, kit: &Kit, _anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        let bump = 1.0 + 0.6 * (-(time - kit.last_sung(time)) / 0.25).exp();
        for (j, layer) in self.layers.iter().enumerate() {
            let mut points: Vec<(f64, f64)> = Vec::new();
            let mut any = false;
            for track in &self.tracks {
                let local = time - track.start - j as f64 * self.layer_delay;
                if local < 0.0 || x >= 1.0 {
                    continue;
                }
                let to = ease_out_cubic(local / 0.7);
                let from = ease_in_cubic(x);
                let steps = (track.length / (kit.size * 0.12)).round().clamp(16.0, 140.0) as usize;
                let cycles = track.length / self.wavelength;
                any = stroke_track(
                    &mut points,
                    track,
                    from,
                    to,
                    steps,
                    |s| {
                        ((s * cycles - time * layer.speed) * TAU + layer.phase).sin()
                            * layer.amp
                            * bump
                            * (std::f64::consts::PI * s).sin()
                    },
                    0.0,
                    0.0,
                ) || any;
            }
            if any {
                out.push(OrnamentPrim::Stroke {
                    points,
                    width: layer.width,
                    color: layer.color,
                    alpha: (1.0 - x) * if j == 0 { 1.0 } else { 0.65 },
                });
            }
        }
    }
}
// ─── underline ─────────────────────────────────────────────────────────
/// Which underline mode: one bar per glyph, or one for the whole row.
enum UnderlineMode {
    Glyphs,
    Row,
}
pub struct Underline {
    mode: UnderlineMode,
    colors: Vec<u32>,
    scale: f64,
}
fn thick_of(size: f64, scale: f64) -> f64 {
    (size * 0.09 * scale).max(2.0)
}
/// One bar: from..to are fractions along a line of `length` starting at (x, y), drawn as a
/// stretched square sprite. Emits nothing when invisible.
fn emit_bar(
    out: &mut Vec<OrnamentPrim>,
    vertical: bool,
    x: f64,
    y: f64,
    length: f64,
    from: f64,
    to: f64,
    height: f64,
    alpha: f64,
    tint: u32,
) {
    if to - from <= 0.002 || alpha <= 0.01 {
        return;
    }
    let mid = (from + to) / 2.0 * length;
    let len = (to - from) * length;
    if vertical {
        out.push(OrnamentPrim::Sprite {
            texture: SpriteTex::Square,
            x,
            y: y + mid,
            width: height,
            height: len,
            rotation: 0.0,
            alpha,
            tint,
        });
    } else {
        out.push(OrnamentPrim::Sprite {
            texture: SpriteTex::Square,
            x: x + mid,
            y,
            width: len,
            height,
            rotation: 0.0,
            alpha,
            tint,
        });
    }
}
impl Underline {
    pub fn build(kit: &Kit, _rng: &mut Rng) -> Underline {
        let mode = if kit.spec.placement == OrnamentPlacement::Glyphs
            || kit.spec.placement == OrnamentPlacement::Corners
            || kit.glyphs.is_empty()
        {
            UnderlineMode::Glyphs
        } else {
            UnderlineMode::Row
        };
        Underline {
            mode,
            colors: (0..kit.glyphs.len().max(2) as i32 + 2).map(|i| kit.color(i)).collect(),
            scale: kit.spec.scale,
        }
    }
    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        let vertical = kit.vertical;
        match self.mode {
            UnderlineMode::Glyphs => {
                for (i, glyph) in kit.glyphs.iter().enumerate() {
                    let anchor = anchors.get(glyph.index);
                    let size = anchor.map(|a| a.size).unwrap_or(glyph.size);
                    let gx = anchor.map(|a| a.x).unwrap_or(glyph.x);
                    let gy = anchor.map(|a| a.y).unwrap_or(glyph.y);
                    let alpha = anchor.map(|a| a.alpha).unwrap_or(1.0) * (1.0 - x);
                    let local = time - glyph.sung_at;
                    // Pulls out from the head when sung, retracts from the head 0.1s after the
                    // glyph's sung end.
                    let retract = ease_in_cubic((time - glyph.sung_end - 0.1) / 0.25);
                    let grow = ease_out_expo(local / 0.18);
                    let length = size * 1.04;
                    let ox = if vertical { gx + size * 0.6 } else { gx - length / 2.0 };
                    let oy = if vertical { gy - length / 2.0 } else { gy + size * 0.6 };
                    let thick = thick_of(size, self.scale);
                    emit_bar(
                        out,
                        vertical,
                        ox,
                        oy,
                        length,
                        retract,
                        if local < 0.0 { 0.0 } else { grow },
                        thick,
                        alpha,
                        self.colors[i % self.colors.len()],
                    );
                    let grow_echo = ease_out_expo((local - 0.06) / 0.2);
                    let retract_echo = ease_in_cubic((time - glyph.sung_end - 0.16) / 0.25);
                    emit_bar(
                        out,
                        vertical,
                        ox + if vertical { thick * 1.6 } else { 0.0 },
                        oy + if vertical { 0.0 } else { thick * 1.6 },
                        length,
                        retract_echo,
                        if local < 0.06 { 0.0 } else { grow_echo },
                        thick * 0.35,
                        alpha * 0.9,
                        self.colors[(i + 1) % self.colors.len()],
                    );
                }
            }
            UnderlineMode::Row => {
                let mut order: Vec<&GlyphInfo> = kit.glyphs.iter().collect();
                order.sort_by(|a, b| a.sung_at.total_cmp(&b.sung_at));
                if order.is_empty() {
                    return;
                }
                let first = order[0];
                let last = order[order.len() - 1];
                let pad = kit.size * 0.3;
                let line_start = kit.spec.placement == OrnamentPlacement::LineStart;
                let line_end = kit.spec.placement == OrnamentPlacement::LineEnd;
                let length = if vertical { kit.hh * 2.0 } else { kit.hw * 2.0 };
                let short = kit.size * 1.2;
                let mut progress = 0.0;
                for glyph in &order {
                    if time >= glyph.sung_at {
                        progress += clamp01((time - glyph.sung_at) / (glyph.sung_end - glyph.sung_at).max(0.08));
                    }
                }
                let k = ease_out_cubic(progress / order.len() as f64);
                let retract = ease_in_cubic((time - last.sung_end - 0.15) / 0.35);
                let pulse = 1.0 + 0.5 * (-(time - kit.last_sung(time)) / 0.15).exp();
                let height =
                    thick_of(kit.size / self.scale, self.scale) * if line_start || line_end { pulse } else { 1.2 };
                let alpha = (1.0 - x) * if time >= first.sung_at { 1.0 } else { 0.0 };
                if line_start || line_end {
                    // The short dash at the row's end: it jumps once per sung glyph.
                    let bx = if vertical {
                        kit.cx - short / 2.0
                    } else if line_start {
                        kit.cx - kit.hw - pad - short
                    } else {
                        kit.cx + kit.hw + pad
                    };
                    let by = if vertical {
                        if line_start { kit.cy - kit.hh - pad - short } else { kit.cy + kit.hh + pad }
                    } else {
                        kit.cy - short / 2.0
                    };
                    let grow = ease_out_back((time - first.sung_at) / 0.3, 2.0);
                    emit_bar(
                        out,
                        vertical,
                        if vertical { kit.cx } else { bx },
                        if vertical { by } else { kit.cy },
                        short,
                        retract,
                        grow,
                        height,
                        alpha,
                        self.colors[0],
                    );
                    return;
                }
                let bx = if vertical { kit.cx + kit.hw + pad } else { kit.cx - kit.hw };
                let by = if vertical { kit.cy - kit.hh } else { kit.cy + kit.hh + pad };
                emit_bar(out, vertical, bx, by, length, retract, k, height, alpha, self.colors[0]);
                emit_bar(
                    out,
                    vertical,
                    bx + if vertical { height * 1.6 } else { 0.0 },
                    by + if vertical { 0.0 } else { height * 1.6 },
                    length,
                    retract,
                    (k - 0.04).max(0.0),
                    height * 0.35,
                    alpha * 0.9,
                    self.colors[1 % self.colors.len()],
                );
            }
        }
    }
}
// ─── dots-line ─────────────────────────────────────────────────────────
struct LineDot {
    x: f64,
    y: f64,
    glyph: Option<usize>,
    order: f64,
    lit_at: f64,
    size: f64,
    tint: u32,
}
pub struct DotsLine {
    dots: Vec<LineDot>,
}
impl DotsLine {
    pub fn build(kit: &Kit, _rng: &mut Rng) -> DotsLine {
        let placement = kit.spec.placement;
        let vertical = kit.vertical;
        let spacing = kit.size * 0.3;
        let mut dots: Vec<LineDot> = Vec::new();
        // A dot lights when the glyph nearest along the line is sung.
        let lit_of = |along: f64| {
            let mut best = f64::INFINITY;
            let mut at = kit.start + 0.6;
            for glyph in &kit.glyphs {
                let d = ((if vertical { glyph.y } else { glyph.x }) - along).abs();
                if d < best {
                    best = d;
                    at = glyph.sung_at;
                }
            }
            at
        };
        let mut push = |x: f64, y: f64, order: f64, lit_at: f64, size: f64, glyph: Option<usize>| {
            let tint = kit.color(dots.len() as i32);
            dots.push(LineDot { x, y, glyph, order, lit_at, size, tint });
        };
        let pad = kit.size * 0.45;
        macro_rules! line_along {
            ($from_x:expr, $from_y:expr, $dx:expr, $dy:expr, $length:expr, $fade:expr) => {{
                let length: f64 = $length;
                // max(3, min(count, round)): the original's floor applies even when a zero density
                // factor zeroes the count, so this is not a plain clamp (which would invert
                // its bounds there).
                let n = (length / spacing).round().min(kit.count(48.0, 8) as f64).max(3.0) as usize;
                for i in 0..n {
                    let s = if n == 1 { 0.0 } else { i as f64 / (n - 1) as f64 };
                    let x = $from_x + $dx * s * length;
                    let y = $from_y + $dy * s * length;
                    push(
                        x,
                        y,
                        s,
                        lit_of(if vertical { y } else { x }),
                        kit.size * if $fade { 0.14 * (1.0 - s * 0.7) } else { 0.12 },
                        None,
                    );
                }
            }};
        }
        if placement == OrnamentPlacement::Glyphs {
            for (i, glyph) in kit.glyphs.iter().enumerate() {
                push(
                    if vertical { glyph.size * 0.62 } else { 0.0 },
                    if vertical { 0.0 } else { glyph.size * 0.62 },
                    i as f64 / (kit.glyphs.len() - 1).max(1) as f64,
                    glyph.sung_at,
                    kit.size * 0.16,
                    Some(glyph.index),
                );
            }
        } else if placement == OrnamentPlacement::LineStart || placement == OrnamentPlacement::LineEnd {
            let sign = if placement == OrnamentPlacement::LineStart { -1.0 } else { 1.0 };
            let length = kit.size * 3.0;
            if vertical {
                line_along!(kit.cx, kit.cy + sign * (kit.hh + pad), 0.0, sign, length, true);
            } else {
                line_along!(kit.cx + sign * (kit.hw + pad), kit.cy, sign, 0.0, length, true);
            }
        } else if placement == OrnamentPlacement::Screen {
            let w = kit.screen_width * 0.5;
            if vertical {
                line_along!(kit.cx + kit.hw + pad * 2.0, -kit.screen_height * 0.5, 0.0, 1.0, kit.screen_height, false);
            } else {
                line_along!(-w, kit.cy + kit.hh + pad * 1.8, 1.0, 0.0, w * 2.0, false);
            }
        } else if placement == OrnamentPlacement::Corners {
            let arm = kit.size * 1.5;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let x0 = kit.cx + sx * (kit.hw + pad);
                let y0 = kit.cy + sy * (kit.hh + pad);
                line_along!(x0, y0, -sx, 0.0, arm, true);
                line_along!(x0, y0, 0.0, -sy, arm * 0.7, true);
            }
        } else {
            // around / behind: one row below the group (at its right when vertical), around adds
            // a reverse row above.
            if vertical {
                line_along!(kit.cx + kit.hw + pad, kit.cy - kit.hh, 0.0, 1.0, kit.hh * 2.0, false);
            } else {
                line_along!(kit.cx - kit.hw, kit.cy + kit.hh + pad, 1.0, 0.0, kit.hw * 2.0, false);
            }
            if placement == OrnamentPlacement::Around {
                if vertical {
                    line_along!(kit.cx - kit.hw - pad, kit.cy + kit.hh, 0.0, -1.0, kit.hh * 2.0, false);
                } else {
                    line_along!(kit.cx + kit.hw, kit.cy - kit.hh - pad, -1.0, 0.0, kit.hw * 2.0, false);
                }
            }
        }
        DotsLine { dots }
    }
    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        let runner = fract((time - kit.start) / 2.4);
        for d in &self.dots {
            // Enter appearing dot by dot (dim), pop when sung; exit extinguishes dot by dot
            // from the head (stepped).
            let appear = time - kit.start - d.order * 0.5;
            let off = x * 1.4 - d.order * 0.4 >= 0.5;
            if appear < 0.0 || off {
                continue;
            }
            let mut px = d.x;
            let mut py = d.y;
            let mut alpha = 1.0;
            if let Some(glyph_index) = d.glyph {
                let anchor = anchors.get(glyph_index);
                // Upstream falls back to the glyph's rest position when the frame has no anchor.
                let rest = kit.glyphs.iter().find(|g| g.index == glyph_index);
                px += anchor.map(|a| a.x).or_else(|| rest.map(|g| g.x)).unwrap_or(0.0);
                py += anchor.map(|a| a.y).or_else(|| rest.map(|g| g.y)).unwrap_or(0.0);
                alpha = anchor.map(|a| a.alpha).unwrap_or(1.0);
            }
            let lit = time >= d.lit_at;
            let pop = if lit { 1.0 + 0.8 * (-(time - d.lit_at) / 0.12).exp() } else { 1.0 };
            let run = (1.0 - (runner - d.order).abs() * 12.0).max(0.0);
            let size =
                d.size * if lit { 1.0 } else { 0.6 } * pop * ease_out_back(appear / 0.2, 2.5) * (1.0 + run * 0.6);
            if size <= 0.3 {
                continue;
            }
            // The original multiplies by a SitePos alpha that is never written — always 1.
            let alpha = alpha * if lit { 1.0 } else { 0.35 + run * 0.5 };
            out.push(OrnamentPrim::Sprite {
                texture: SpriteTex::Dot,
                x: px,
                y: py,
                width: size,
                height: size,
                rotation: 0.0,
                alpha,
                tint: d.tint,
            });
        }
    }
}
impl super::ornament::OrnamentBuilder for Zigzag {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Zigzag::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Wave {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Wave::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Underline {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Underline::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for DotsLine {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        DotsLine::frame(self, kit, anchors, time, out);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::color::{ColorMode, resolve_palette};
    use crate::styles::hanabi::ornament::OrnamentPrim;
    use crate::styles::hanabi::types::{OrnamentColor, OrnamentKind, OrnamentLayer, OrnamentSpec, PaletteRole};
    fn palette() -> super::super::color::HanabiPalette {
        resolve_palette(PaletteRole::Night, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Vivid)
    }
    fn spec(kind: OrnamentKind, placement: OrnamentPlacement) -> OrnamentSpec {
        OrnamentSpec {
            kind,
            placement,
            color: OrnamentColor::Accent,
            density: 0.7,
            scale: 1.0,
            delay: 0.0,
            layer: OrnamentLayer::Front,
        }
    }
    fn anchors() -> Vec<AnchorFrame> {
        (0..8)
            .map(|i| AnchorFrame {
                x: i as f64 * 40.0 - 140.0,
                y: 0.0,
                size: 32.0,
                alpha: 1.0,
                blank: false,
                sung_at: 1.0 + i as f64 * 0.25,
                sung_end: 1.2 + i as f64 * 0.25,
                landed_at: 0.8,
            })
            .collect()
    }
    fn kit(kind: OrnamentKind, placement: OrnamentPlacement) -> (Kit, Vec<AnchorFrame>) {
        let anchor_list = anchors();
        let input = super::super::ornament_kit::KitInput {
            spec: &spec(kind, placement),
            enter_at: 0.5,
            exit_at: 5.0,
            exit_duration: 0.6,
            bounds: (-160.0, -30.0, 320.0, 60.0),
            anchors_rest: &anchor_list,
            amount: 1.0,
            width: 1280.0,
            height: 720.0,
            palette: &palette(),
        };
        (Kit::build(&input), anchor_list)
    }
    #[test]
    fn zigzag_grows_then_extinguishes() {
        let (kit, anchor_list) = kit(OrnamentKind::Zigzag, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("zz");
        let zz = Zigzag::build(&kit, &mut rng);
        let mut out = Vec::new();
        zz.frame(&kit, &anchor_list, 0.4, &mut out);
        assert!(out.is_empty(), "nothing before enter");
        zz.frame(&kit, &anchor_list, 0.9, &mut out);
        assert!(out.iter().any(|p| matches!(p, OrnamentPrim::Stroke { .. })), "strokes after enter");
        let mut late = Vec::new();
        zz.frame(&kit, &anchor_list, 6.0, &mut late);
        assert!(late.is_empty(), "gone after exit");
    }
    #[test]
    fn zigzag_points_alternate() {
        let (kit, anchor_list) = kit(OrnamentKind::Zigzag, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("zz");
        let zz = Zigzag::build(&kit, &mut rng);
        let mut out = Vec::new();
        zz.frame(&kit, &anchor_list, 1.2, &mut out);
        if let Some(OrnamentPrim::Stroke { points, .. }) = out.iter().find(|p| matches!(p, OrnamentPrim::Stroke { .. }))
        {
            assert!(points.len() > 6, "toothed polyline");
            // Adjacent teeth displace to opposite sides of the track direction.
            let ys: Vec<f64> = points.iter().map(|p| p.1).collect();
            let up = ys.iter().filter(|y| **y > 1.0).count();
            let down = ys.iter().filter(|y| **y < -1.0).count();
            assert!(up > 0 && down > 0, "teeth on both sides");
        } else {
            panic!("no stroke");
        }
    }
    #[test]
    fn wave_emits_layered_strokes() {
        let (kit, anchor_list) = kit(OrnamentKind::Wave, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("w");
        let wave = Wave::build(&kit, &mut rng);
        let mut out = Vec::new();
        wave.frame(&kit, &anchor_list, 1.5, &mut out);
        assert!(out.len() >= 2, "multiple wave layers: {}", out.len());
    }
    #[test]
    fn underline_row_grows_with_sung_progress() {
        let (kit, anchor_list) = kit(OrnamentKind::Underline, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("u");
        let underline = Underline::build(&kit, &mut rng);
        let width_at = |time: f64| {
            let mut out = Vec::new();
            underline.frame(&kit, &anchor_list, time, &mut out);
            out.iter()
                .filter_map(|p| match p {
                    OrnamentPrim::Sprite { width, .. } => Some(*width),
                    _ => None,
                })
                .fold(0.0, f64::max)
        };
        let early = width_at(1.3);
        let late = width_at(2.8);
        assert!(late > early, "the row bar grows as more glyphs are sung: {early} → {late}");
    }
    #[test]
    fn underline_glyph_bars_retract_after_sung() {
        let (kit, anchor_list) = kit(OrnamentKind::Underline, OrnamentPlacement::Glyphs);
        let mut rng = Rng::from_str("u");
        let underline = Underline::build(&kit, &mut rng);
        let count_at = |time: f64| {
            let mut out = Vec::new();
            underline.frame(&kit, &anchor_list, time, &mut out);
            out.len()
        };
        assert!(count_at(1.3) > 0, "first glyph underlined while sung");
        // Well after every glyph: bars retracted (but before the ornament exit at 5.0).
        assert_eq!(count_at(4.5), 0, "retracted after sung end");
    }
    #[test]
    fn dots_line_lights_in_reading_order() {
        let (kit, anchor_list) = kit(OrnamentKind::DotsLine, OrnamentPlacement::Glyphs);
        let mut rng = Rng::from_str("d");
        let dots = DotsLine::build(&kit, &mut rng);
        assert_eq!(dots.dots.len(), 8, "one dot per glyph");
        assert!(dots.dots.windows(2).all(|pair| pair[1].lit_at >= pair[0].lit_at), "lit in order");
        let mut out = Vec::new();
        dots.frame(&kit, &anchor_list, 1.5, &mut out);
        assert!(!out.is_empty(), "dots visible mid-line");
    }
    #[test]
    fn dots_line_runner_pulse_seek_stable() {
        let (kit, anchor_list) = kit(OrnamentKind::DotsLine, OrnamentPlacement::Around);
        let mut rng = Rng::from_str("d");
        let dots = DotsLine::build(&kit, &mut rng);
        let frame_at = |time: f64| {
            let mut out = Vec::new();
            dots.frame(&kit, &anchor_list, time, &mut out);
            out.len()
        };
        assert_eq!(frame_at(2.0), frame_at(2.0), "deterministic");
    }
}
