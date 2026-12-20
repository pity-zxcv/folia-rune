// Original hanabi/mg/ornamentShapes.ts: the geometric ornaments — spreading rings, focus
// spokes, orbiting dot trains, corner brackets, dashed circles, concentric squares, sunburst
// rays, stamp seals, halftone dot fields. The original draws each shape once into a Graphics
// and only transforms it per frame; here primitives are reborn every frame anyway, so the
// transform (scale, rotation) is baked into the emitted points.

use super::mg_math::{
    TAU, beat_steps, clamp01, ease_in_back, ease_in_cubic, ease_out_back, ease_out_cubic, ease_out_expo, fract, hash01,
    lerp, spring,
};
use super::ornament::{OrnamentPrim, SpriteTex};
use super::ornament_kit::{AnchorFrame, Kit, Site};
use super::types::OrnamentPlacement;
use crate::seed_hash::Rng;

/// The site's "big piece" radius: behind/around enclose the glyph group, the rest are small.
fn site_radius(placement: OrnamentPlacement, site: &Site, fallback: f64) -> f64 {
    match placement {
        OrnamentPlacement::Behind => site.w.hypot(site.h) * 0.8,
        OrnamentPlacement::Around => site.w.hypot(site.h) * 0.95,
        OrnamentPlacement::Screen => site.w.min(site.h) * 0.75,
        _ => site.w.max(fallback) * 1.3,
    }
}

/// A circle as a closed polyline, scaled and positioned.
fn circle_points(cx: f64, cy: f64, radius: f64, rotation: f64, segments: usize) -> Vec<(f64, f64)> {
    (0..=segments)
        .map(|i| {
            let a = rotation + TAU * i as f64 / segments as f64;
            (cx + a.cos() * radius, cy + a.sin() * radius)
        })
        .collect()
}

/// An ellipse as a closed polyline (rotated by tilt after scaling).
fn ellipse_points(cx: f64, cy: f64, rx: f64, ry: f64, tilt: f64, segments: usize) -> Vec<(f64, f64)> {
    let (cos_t, sin_t) = (tilt.cos(), tilt.sin());
    (0..=segments)
        .map(|i| {
            let a = TAU * i as f64 / segments as f64;
            let (ox, oy) = (a.cos() * rx, a.sin() * ry);
            (cx + ox * cos_t - oy * sin_t, cy + ox * sin_t + oy * cos_t)
        })
        .collect()
}

/// Rotate + translate a local shape into place.
fn bake(points: &[(f64, f64)], cx: f64, cy: f64, rotation: f64, scale: f64) -> Vec<(f64, f64)> {
    let (cos_r, sin_r) = (rotation.cos(), rotation.sin());
    points.iter().map(|(x, y)| (cx + (x * cos_r - y * sin_r) * scale, cy + (x * sin_r + y * cos_r) * scale)).collect()
}

// ─── ring ──────────────────────────────────────────────────────────────

struct RingUnit {
    site: Site,
    radii: Vec<f64>,
    widths: Vec<f64>,
    tints: Vec<u32>,
    pulse_radius: f64,
    pulse_width: f64,
    pulse_tint: u32,
}

pub struct Ring {
    units: Vec<RingUnit>,
    one_shot: bool,
    segments: usize,
}

impl Ring {
    pub fn build(kit: &Kit, _rng: &mut Rng) -> Ring {
        let one_shot = kit.spec.placement == OrnamentPlacement::Glyphs;
        let layers = if one_shot { 1 } else { kit.count(2.4, 1).min(3) };
        let line = (kit.size * 0.055).max(1.5);
        Ring {
            units: kit
                .sites(false, 8)
                .iter()
                .enumerate()
                .map(|(si, site)| {
                    let radius =
                        site_radius(kit.spec.placement, site, kit.size * 0.5) * if one_shot { 1.3 } else { 1.0 };
                    RingUnit {
                        site: *site,
                        radii: (0..layers).map(|j| radius * (1.0 + 0.14 * j as f64)).collect(),
                        widths: (0..layers).map(|j| line * if j == 0 { 1.6 } else { 0.8 }).collect(),
                        tints: (0..layers).map(|j| kit.color((si + j) as i32)).collect(),
                        pulse_radius: radius,
                        pulse_width: line * 0.6,
                        pulse_tint: kit.color((si + 1) as i32),
                    }
                })
                .collect(),
            one_shot,
            segments: 56,
        }
    }

    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        for u in &self.units {
            let pos = kit.pos(&u.site, anchors);
            let e = time - u.site.start;
            for j in 0..u.radii.len() {
                let local = e - j as f64 * 0.09;
                let x = kit.exit(time, j as f64 * 0.05);
                if local < 0.0 || x >= 1.0 {
                    continue;
                }
                let (scale, alpha) = if self.one_shot {
                    let k = clamp01(local / 0.8);
                    (0.3 + 1.1 * ease_out_expo(k), (1.0 - k).powf(1.5))
                } else {
                    let mut scale = lerp(0.2, 1.0, ease_out_back(local / 0.55, 2.4))
                        * (1.0 + 0.025 * (TAU * (time * 0.5 + j as f64 / 3.0)).sin());
                    scale *= 1.0 - ease_in_back(x, 2.0);
                    (scale, clamp01(local / 0.08) * (1.0 - x))
                };
                if alpha <= 0.005 || scale <= 0.001 {
                    continue;
                }
                // Upstream scales the whole Graphics object, so the stroke width scales
                // with the radius exactly (no floor).
                out.push(OrnamentPrim::Stroke {
                    points: circle_points(pos.x, pos.y, u.radii[j] * scale, 0.0, self.segments),
                    width: u.widths[j] * scale,
                    color: u.tints[j],
                    alpha: alpha * pos.alpha,
                });
            }
            if !self.one_shot {
                let q = fract((e - 0.6) / 1.8);
                let x = kit.exit(time, 0.0);
                if e > 0.6 && x < 1.0 {
                    let scale = 1.0 + 0.55 * ease_out_cubic(q);
                    out.push(OrnamentPrim::Stroke {
                        points: circle_points(pos.x, pos.y, u.pulse_radius * scale, 0.0, self.segments),
                        width: u.pulse_width * scale,
                        color: u.pulse_tint,
                        alpha: 0.55 * (1.0 - q).powi(2) * (1.0 - x) * pos.alpha,
                    });
                }
            }
        }
    }
}

// ─── spokes ────────────────────────────────────────────────────────────

struct Spoke {
    cos: f64,
    sin: f64,
    inner: f64,
    length: f64,
    thick: f64,
    delay: f64,
    salt: f64,
    tint: u32,
}

pub struct Spokes {
    units: Vec<(Site, Vec<Spoke>)>,
    one_shot: bool,
}

impl Spokes {
    pub fn build(kit: &Kit, rng: &mut Rng) -> Spokes {
        let one_shot = kit.spec.placement == OrnamentPlacement::Glyphs;
        let big = matches!(
            kit.spec.placement,
            OrnamentPlacement::Behind | OrnamentPlacement::Around | OrnamentPlacement::Screen
        );
        let pad = kit.size * 0.45;
        Spokes {
            units: kit
                .sites(false, 6)
                .iter()
                .enumerate()
                .map(|(si, site)| {
                    let n = if one_shot { 8 } else { kit.count(if big { 28.0 } else { 10.0 }, 6) };
                    let spokes = (0..n)
                        .map(|i| {
                            let angle = (TAU * i as f64) / n as f64 + (rng.next() - 0.5) * (TAU / n as f64) * 0.7;
                            let (cos, sin) = (angle.cos(), angle.sin());
                            // Big pieces: the inner edge hugs the group's ellipse envelope.
                            let inner = if big {
                                1.0 / ((cos / (site.w + pad)).powi(2) + (sin / (site.h + pad)).powi(2)).sqrt()
                            } else {
                                site.w * 1.1
                            };
                            Spoke {
                                cos,
                                sin,
                                inner,
                                length: kit.size
                                    * if one_shot { 0.5 + rng.next() * 0.5 } else { 0.7 + rng.next() * 1.7 },
                                thick: (kit.size * (0.035 + rng.next() * 0.05)).max(1.2),
                                delay: (i % 6) as f64 * 0.015,
                                salt: (si * 97 + i) as f64,
                                tint: kit.color((si + i) as i32),
                            }
                        })
                        .collect();
                    (*site, spokes)
                })
                .collect(),
            one_shot,
        }
    }

    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let beat = (time * 12.0).floor();
        let x = kit.exit(time, 0.0);
        for (site, spokes) in &self.units {
            let pos = kit.pos(site, anchors);
            let e = time - site.start;
            for s in spokes {
                let local = e - s.delay;
                if local < 0.0 || x >= 1.0 {
                    continue;
                }
                let grow = ease_out_expo(local / 0.25);
                // Beat-stepped jitter: the manga focus-line tremble.
                let jitter = 0.72 + 0.45 * hash01(beat, s.salt);
                let mut length = s.length * grow * jitter * (1.0 - x);
                let mut push = kit.size * 2.5 * ease_in_cubic(x);
                let mut alpha = (0.55 + 0.45 * hash01(beat + 7.0, s.salt)) * pos.alpha;
                if self.one_shot {
                    let k = clamp01((local - 0.3) / 0.35);
                    push += kit.size * 0.8 * ease_out_cubic(k);
                    length *= 1.0 - k;
                    alpha *= 1.0 - k;
                }
                let r = s.inner + push + length / 2.0;
                if length <= 0.5 || alpha <= 0.01 {
                    continue;
                }
                out.push(OrnamentPrim::Sprite {
                    texture: SpriteTex::Streak,
                    x: pos.x + s.cos * r,
                    y: pos.y + s.sin * r,
                    width: s.thick * (1.0 - x * 0.5),
                    height: length,
                    rotation: s.sin.atan2(s.cos) + std::f64::consts::FRAC_PI_2,
                    alpha,
                    tint: s.tint,
                });
            }
        }
    }
}

// ─── orbit ─────────────────────────────────────────────────────────────

struct OrbitDot {
    theta: f64,
    omega: f64,
    rx: f64,
    ry: f64,
    size: f64,
    delay: f64,
    leader: bool,
    tint: u32,
}

struct OrbitUnit {
    site: Site,
    dots: Vec<OrbitDot>,
    /// Ellipse path radii per ring: (rx, ry, delay, tint).
    paths: Vec<(f64, f64, f64, u32)>,
}

pub struct Orbit {
    units: Vec<OrbitUnit>,
    tilt: f64,
}

impl Orbit {
    pub fn build(kit: &Kit, _rng: &mut Rng) -> Orbit {
        let big = matches!(
            kit.spec.placement,
            OrnamentPlacement::Behind | OrnamentPlacement::Around | OrnamentPlacement::Screen
        );
        Orbit {
            units: kit
                .sites(false, 4)
                .iter()
                .enumerate()
                .map(|(si, site)| {
                    let rx = if big { site.w + kit.size * 0.5 } else { site.w * 1.5 };
                    let ry = if big { site.h + kit.size * 0.6 } else { site.h * 0.8 };
                    // Trains per ring: a leading four-point star plus a tapering string of dots,
                    // the two rings counter-rotating.
                    let trains = if big { kit.count(4.0, 2).clamp(2, 6) } else { 2 };
                    let cars = if big { 5 } else { 3 };
                    let rings: [(f64, f64, usize); 2] = [(0.55, 1.0, trains), (-0.85, 1.2, trains.max(1) - 1)];
                    let paths = rings
                        .iter()
                        .enumerate()
                        .map(|(r, (_, reach, _))| (rx * reach, ry * reach, r as f64 * 0.12, kit.color((si + r) as i32)))
                        .collect();
                    let mut dots = Vec::new();
                    for (r, (omega, reach, ring_trains)) in rings.iter().enumerate() {
                        for index in 0..(ring_trains * cars) {
                            let train = index / cars;
                            let car = index % cars;
                            let leader = car == 0;
                            dots.push(OrbitDot {
                                theta: (TAU * train as f64) / *ring_trains as f64 + r as f64 * 0.5
                                    - (*omega).signum() * car as f64 * 0.11,
                                omega: *omega,
                                rx: rx * reach,
                                ry: ry * reach,
                                size: kit.size
                                    * if leader { 0.34 } else { 0.14 * (1.0 - car as f64 / (cars + 1) as f64) },
                                delay: train as f64 * 0.06 + car as f64 * 0.03 + r as f64 * 0.12,
                                leader,
                                tint: kit.color((si + r + train) as i32),
                            });
                        }
                    }
                    OrbitUnit { site: *site, dots, paths }
                })
                .collect(),
            tilt: -0.18,
        }
    }

    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let (cos_t, sin_t) = (self.tilt.cos(), self.tilt.sin());
        for u in &self.units {
            let pos = kit.pos(&u.site, anchors);
            let e = time - u.site.start;
            for (rx, ry, delay, tint) in &u.paths {
                let local = e - delay;
                let x = kit.exit(time, 0.0);
                if local < 0.0 || x >= 1.0 {
                    continue;
                }
                let scale = (ease_out_back(local / 0.5, 1.8) * (1.0 + 1.2 * ease_in_cubic(x))).max(0.001);
                let alpha = 0.3 * clamp01(local / 0.1) * (1.0 - x) * pos.alpha;
                if alpha <= 0.005 {
                    continue;
                }
                out.push(OrnamentPrim::Stroke {
                    points: ellipse_points(pos.x, pos.y, rx * scale, ry * scale, self.tilt, 64),
                    width: (kit.size * 0.02).max(1.0) * scale,
                    color: *tint,
                    alpha,
                });
            }
            for (i, d) in u.dots.iter().enumerate() {
                let local = e - d.delay;
                let x = kit.exit(time, (i % 8) as f64 * 0.02);
                if local < 0.0 || x >= 1.0 {
                    continue;
                }
                let reach = spring(local, 1.6, 5.5) * (1.0 + 1.2 * ease_in_cubic(x));
                let theta = d.theta + d.omega * time - d.omega.signum() * 2.2 * (1.0 - ease_out_cubic(local / 0.9));
                let ox = theta.cos() * d.rx * reach;
                let oy = theta.sin() * d.ry * reach;
                // Lower half of the ellipse in front, upper behind: dimmer and smaller at back.
                let near = 0.5 + 0.5 * theta.sin();
                let s = d.size * (0.65 + 0.35 * near);
                out.push(OrnamentPrim::Sprite {
                    texture: if d.leader { SpriteTex::Star4 } else { SpriteTex::Dot },
                    x: pos.x + ox * cos_t - oy * sin_t,
                    y: pos.y + ox * sin_t + oy * cos_t,
                    width: s,
                    height: s,
                    rotation: theta,
                    alpha: clamp01(local / 0.05) * (0.45 + 0.55 * near) * (1.0 - x) * pos.alpha,
                    tint: d.tint,
                });
            }
        }
    }
}

// ─── brackets ──────────────────────────────────────────────────────────

const CORNERS: [(f64, f64, f64); 4] = [
    (-1.0, -1.0, 0.0),
    (1.0, -1.0, std::f64::consts::FRAC_PI_2),
    (1.0, 1.0, std::f64::consts::PI),
    (-1.0, 1.0, std::f64::consts::PI * 1.5),
];

struct BracketPiece {
    /// Local L shape: (a,0)-(0,0)-(0,b) before rotation.
    points: [(f64, f64); 3],
    rotation: f64,
    sx: f64,
    sy: f64,
    delay: f64,
    tint: u32,
    width: f64,
}

pub enum Brackets {
    /// Glyph mode: a reticle jumping to the currently sung glyph.
    Glyph { corners: Vec<BracketPiece>, arm: f64 },
    /// Frame mode: corners or 「」 quotes around the group.
    Frame { pieces: Vec<BracketPiece>, cx: f64, cy: f64, rw: f64, rh: f64 },
}

pub struct BracketsBuilder {
    mode: Brackets,
}

impl BracketsBuilder {
    pub fn build(kit: &Kit, _rng: &mut Rng) -> BracketsBuilder {
        let placement = kit.spec.placement;
        let thick = (kit.size * 0.08).max(2.0);
        let pad = kit.size * 0.4;
        let make = |a: f64, b: f64, rotation: f64, sx: f64, sy: f64, delay: f64, tint: u32| BracketPiece {
            points: [(a, 0.0), (0.0, 0.0), (0.0, b)],
            rotation,
            sx,
            sy,
            delay,
            tint,
            width: thick,
        };

        if placement == OrnamentPlacement::Glyphs && !kit.glyphs.is_empty() {
            let arm = kit.size * 0.28;
            let corners = CORNERS
                .iter()
                .enumerate()
                .map(|(k, (sx, sy, rot))| make(arm, arm, *rot, *sx, *sy, 0.0, kit.color(k as i32)))
                .collect();
            return BracketsBuilder { mode: Brackets::Glyph { corners, arm } };
        }

        let mut rw = kit.hw + pad;
        let mut rh = kit.hh + pad * 0.7;
        let mut cx = kit.cx;
        let mut cy = kit.cy;
        if placement == OrnamentPlacement::Screen {
            rw = kit.screen_width * 0.42;
            rh = kit.screen_height * 0.38;
            cx = 0.0;
            cy = 0.0;
        }
        let mut chosen: &[(f64, f64, f64)] = &CORNERS;
        let mut arm_a = (rw * 0.35).min(kit.size * 0.9);
        let mut arm_b = arm_a;
        if matches!(
            placement,
            OrnamentPlacement::Behind
                | OrnamentPlacement::Around
                | OrnamentPlacement::LineStart
                | OrnamentPlacement::LineEnd
        ) {
            // 「」: horizontal arm short, vertical arm long (swapped for vertical lines).
            chosen = if placement == OrnamentPlacement::LineStart {
                &CORNERS[0..1]
            } else if placement == OrnamentPlacement::LineEnd {
                &CORNERS[2..3]
            } else {
                &[CORNERS[0], CORNERS[2]]
            };
            arm_a = if kit.vertical { rw * 1.2 } else { kit.size * 0.55 };
            arm_b = if kit.vertical { kit.size * 0.55 } else { rh * 1.2 };
        }
        let pieces = chosen
            .iter()
            .enumerate()
            .map(|(k, (sx, sy, rot))| {
                // Rotated corners swap arm lengths by direction.
                let swap = k % 2 == 1 && chosen.len() == 4;
                make(
                    if swap { arm_b } else { arm_a },
                    if swap { arm_a } else { arm_b },
                    *rot,
                    *sx,
                    *sy,
                    k as f64 * 0.06,
                    kit.color(k as i32),
                )
            })
            .collect();
        let _ = (rw, rh);
        BracketsBuilder { mode: Brackets::Frame { pieces, cx, cy, rw, rh } }
    }

    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        match &self.mode {
            Brackets::Glyph { corners, .. } => {
                let x = kit.exit(time, 0.0);
                let mut order: Vec<&super::ornament_kit::GlyphInfo> = kit.glyphs.iter().collect();
                order.sort_by(|a, b| a.sung_at.total_cmp(&b.sung_at));
                let mut current: i32 = -1;
                for (i, glyph) in order.iter().enumerate() {
                    if glyph.sung_at <= time {
                        current = i as i32;
                    }
                }
                if current < 0 || time < kit.start || x >= 1.0 {
                    return;
                }
                let cur = order[current as usize];
                let prev = order[(current as usize).saturating_sub(1)];
                let a = anchors.get(cur.index);
                let b = anchors.get(prev.index);
                let k = if current == 0 { 1.0 } else { ease_out_back((time - cur.sung_at) / 0.2, 1.8) };
                let px = lerp(b.map(|an| an.x).unwrap_or(prev.x), a.map(|an| an.x).unwrap_or(cur.x), k);
                let py = lerp(b.map(|an| an.y).unwrap_or(prev.y), a.map(|an| an.y).unwrap_or(cur.y), k);
                let half =
                    lerp(b.map(|an| an.size).unwrap_or(prev.size), a.map(|an| an.size).unwrap_or(cur.size), k) * 0.62;
                let snap = 1.0 + 0.35 * (-(time - cur.sung_at) / 0.08).exp();
                let alpha = (1.0 - x) * a.map(|an| an.alpha).unwrap_or(1.0);
                for c in corners {
                    let bx = px + c.sx * half * snap * (1.0 + x);
                    let by = py + c.sy * half * snap * (1.0 + x);
                    out.push(OrnamentPrim::Stroke {
                        points: bake(&c.points, bx, by, c.rotation, 1.0),
                        width: c.width,
                        color: c.tint,
                        alpha,
                    });
                }
            }
            Brackets::Frame { pieces, cx, cy, rw, rh } => {
                let beat = (-(time - kit.last_sung(time)) / 0.12).exp();
                for (k, piece) in pieces.iter().enumerate() {
                    let local = time - kit.start - piece.delay;
                    let x = kit.exit(time, k as f64 * 0.04);
                    if local < 0.0 || x >= 1.0 {
                        continue;
                    }
                    let mut off = (1.0 - ease_out_back(local / 0.45, 2.6)) * kit.size * 1.4;
                    off += kit.size * 0.06 * (TAU * time * 0.7).sin() - kit.size * 0.15 * beat;
                    off += ease_in_cubic(x) * kit.size * 2.0;
                    // The first 0.12s flickers twice like an unstable signal.
                    let flick = if local < 0.12 {
                        if (local * 40.0).floor() as i64 % 2 == 0 { 1.0 } else { 0.25 }
                    } else {
                        1.0
                    };
                    let bx = cx + piece.sx * (rw + off);
                    let by = cy + piece.sy * (rh + off);
                    out.push(OrnamentPrim::Stroke {
                        points: bake(&piece.points, bx, by, piece.rotation, 1.0),
                        width: piece.width,
                        color: piece.tint,
                        alpha: flick * (1.0 - x),
                    });
                }
            }
        }
    }
}

// ─── dash-circle ───────────────────────────────────────────────────────

struct DashUnit {
    site: Site,
    r1: f64,
    r2: f64,
    dashes: usize,
    dots: usize,
    outer_tint: u32,
    inner_tint: u32,
}

pub struct DashCircle {
    units: Vec<DashUnit>,
    one_shot: bool,
    line: f64,
}

impl DashCircle {
    pub fn build(kit: &Kit, _rng: &mut Rng) -> DashCircle {
        let one_shot = kit.spec.placement == OrnamentPlacement::Glyphs;
        let line = (kit.size * 0.05).max(1.5);
        DashCircle {
            units: kit
                .sites(false, 6)
                .iter()
                .enumerate()
                .map(|(si, site)| {
                    let r1 = if one_shot {
                        site.w * 1.35
                    } else {
                        site_radius(kit.spec.placement, site, kit.size * 0.6) * 1.05
                    };
                    let dashes = if r1 > kit.size * 2.0 { 36 } else { 18 };
                    DashUnit {
                        site: *site,
                        r1,
                        r2: r1 * 0.84,
                        dashes,
                        dots: dashes * 2,
                        outer_tint: kit.color(si as i32),
                        inner_tint: kit.color((si + 1) as i32),
                    }
                })
                .collect(),
            one_shot,
            line,
        }
    }

    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        for u in &self.units {
            let pos = kit.pos(&u.site, anchors);
            let local = time - u.site.start;
            // On glyphs the circle accompanies its glyph only a while (fading out after 1.4s),
            // not piling circles over the whole line.
            let fade_out = if self.one_shot { clamp01((local - 1.0) / 0.4) } else { 0.0 };
            if local < 0.0 || x >= 1.0 || fade_out >= 1.0 {
                continue;
            }
            let scale = lerp(0.55, 1.0, ease_out_back(local / 0.5, 2.0)) * (1.0 + 0.3 * ease_in_cubic(x));
            let spin_in = (1.0 - ease_out_cubic(local / 0.9)) * std::f64::consts::PI * 1.2;
            let alpha = clamp01(local / 0.1) * (1.0 - x) * (1.0 - fade_out) * pos.alpha;
            // Outer dashes: each an arc segment, rotating steadily.
            let outer_rotation = 0.35 * time + spin_in + x * x * 3.0;
            for k in 0..u.dashes {
                let a0 = (k as f64 * TAU) / u.dashes as f64 + outer_rotation;
                let a1 = a0 + (TAU / u.dashes as f64) * 0.55;
                let segs = 6;
                let points: Vec<(f64, f64)> = (0..=segs)
                    .map(|i| {
                        let a = lerp(a0, a1, i as f64 / segs as f64);
                        (pos.x + a.cos() * u.r1 * scale, pos.y + a.sin() * u.r1 * scale)
                    })
                    .collect();
                out.push(OrnamentPrim::Stroke {
                    points,
                    width: self.line * scale,
                    color: u.outer_tint,
                    alpha,
                });
            }
            // Inner dots: counter-rotating, beat-stepped.
            let inner_rotation =
                -beat_steps((time - u.site.start) / 0.5, 0.35) * (std::f64::consts::PI / 18.0) - spin_in;
            let dot_size = self.line * 0.7 * 2.0 * scale;
            for k in 0..u.dots {
                let a = (k as f64 * TAU) / u.dots as f64 + inner_rotation;
                out.push(OrnamentPrim::Sprite {
                    texture: SpriteTex::Dot,
                    x: pos.x + a.cos() * u.r2 * scale,
                    y: pos.y + a.sin() * u.r2 * scale,
                    width: dot_size,
                    height: dot_size,
                    rotation: 0.0,
                    alpha: alpha * 0.85,
                    tint: u.inner_tint,
                });
            }
        }
    }
}

// ─── squares ───────────────────────────────────────────────────────────

struct SquareLayer {
    w: f64,
    h: f64,
    dir: f64,
    delay: f64,
    offset: f64,
    tint: u32,
    width: f64,
}

pub struct Squares {
    units: Vec<(Site, Vec<SquareLayer>)>,
    big: bool,
    one_shot: bool,
    layers: usize,
}

impl Squares {
    pub fn build(kit: &Kit, _rng: &mut Rng) -> Squares {
        let big = matches!(
            kit.spec.placement,
            OrnamentPlacement::Behind | OrnamentPlacement::Around | OrnamentPlacement::Screen
        );
        let one_shot = kit.spec.placement == OrnamentPlacement::Glyphs;
        let layers = kit.count(3.2, 2).clamp(2, 4);
        let line = (kit.size * 0.05).max(1.5);
        let pad = kit.size * 0.35;
        Squares {
            units: kit
                .sites(false, 5)
                .iter()
                .enumerate()
                .map(|(si, site)| {
                    let squares = (0..layers)
                        .map(|j| {
                            // Big pieces follow the group's aspect ratio, rocking at small
                            // angles; small pieces are squares stepping 45 degrees per beat.
                            let w = if big { site.w + pad * (j as f64 + 1.0) } else { site.w * (1.1 + 0.3 * j as f64) };
                            let h = if big { site.h + pad * (j as f64 + 1.0) } else { w };
                            SquareLayer {
                                w,
                                h,
                                dir: if j % 2 == 0 { 1.0 } else { -1.0 },
                                delay: j as f64 * 0.07,
                                offset: j as f64 * 0.25,
                                tint: kit.color((si + j) as i32),
                                width: line * if j == 0 { 1.5 } else { 1.0 },
                            }
                        })
                        .collect();
                    (*site, squares)
                })
                .collect(),
            big,
            one_shot,
            layers,
        }
    }

    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        for (site, squares) in &self.units {
            let pos = kit.pos(site, anchors);
            for (j, s) in squares.iter().enumerate() {
                let local = time - site.start - s.delay;
                // On glyphs the square spins away one and a half beats after the glyph; at exit
                // the whole set contracts.
                let x = kit.exit(time, (self.layers - 1 - j) as f64 * 0.05).max(if self.one_shot {
                    clamp01((local - 1.1) / 0.4)
                } else {
                    0.0
                });
                if local < 0.0 || x >= 1.0 {
                    continue;
                }
                let beats = local / 1.0 + s.offset;
                let rotation = if self.big {
                    let phase = if beats.floor() as i64 % 2 == 0 { 1.0 } else { -1.0 };
                    s.dir * 0.09 * lerp(-phase, phase, ease_out_back(fract(beats) / 0.35, 2.0))
                } else {
                    s.dir * beat_steps(beats, 0.35) * (std::f64::consts::PI / 4.0)
                };
                let scale = ease_out_back(local / 0.4, 2.2) * (1.0 - ease_in_back(x, 2.0));
                if scale.abs() <= 0.001 {
                    continue;
                }
                let rect: [(f64, f64); 5] = [(-s.w, -s.h), (s.w, -s.h), (s.w, s.h), (-s.w, s.h), (-s.w, -s.h)];
                out.push(OrnamentPrim::Stroke {
                    points: bake(&rect, pos.x, pos.y, rotation, scale.max(0.001)),
                    width: s.width * scale.max(0.001),
                    color: s.tint,
                    alpha: clamp01(local / 0.06) * (1.0 - x) * pos.alpha,
                });
            }
        }
    }
}

// ─── rays ──────────────────────────────────────────────────────────────

struct RayUnit {
    site: Site,
    radius: f64,
    wedges: usize,
    dir: f64,
    tint: u32,
}

pub struct Rays {
    units: Vec<RayUnit>,
    one_shot: bool,
    base_alpha: f64,
}

impl Rays {
    pub fn build(kit: &Kit, _rng: &mut Rng) -> Rays {
        let one_shot = kit.spec.placement == OrnamentPlacement::Glyphs;
        let faint = matches!(kit.spec.placement, OrnamentPlacement::Behind | OrnamentPlacement::Screen);
        Rays {
            units: kit
                .sites(false, 3)
                .iter()
                .enumerate()
                .map(|(si, site)| {
                    let radius = if kit.spec.placement == OrnamentPlacement::Screen {
                        kit.screen_width.hypot(kit.screen_height) * 0.6
                    } else if matches!(kit.spec.placement, OrnamentPlacement::Behind | OrnamentPlacement::Around) {
                        site.w.hypot(site.h) * 1.7
                    } else {
                        site.w * 2.4
                    };
                    RayUnit {
                        site: *site,
                        radius,
                        wedges: if one_shot { 8 } else { kit.count(12.0, 6).max(6) },
                        dir: if si % 2 == 0 { 1.0 } else { -1.0 },
                        tint: kit.color(si as i32),
                    }
                })
                .collect(),
            one_shot,
            base_alpha: if faint { 0.26 } else { 0.45 },
        }
    }

    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        let tick = (-(time - kit.last_sung(time)) / 0.15).exp();
        for u in &self.units {
            let pos = kit.pos(&u.site, anchors);
            let local = time - u.site.start;
            if local < 0.0 || x >= 1.0 || (self.one_shot && local > 1.2) {
                continue;
            }
            let mut scale = ease_out_back(local / 0.6, 1.6)
                * (1.0 + 0.03 * (TAU * time * 0.8).sin() + 0.04 * tick)
                * (1.0 + 0.25 * x);
            let mut alpha = self.base_alpha * clamp01(local / 0.1) * (1.0 - x);
            if self.one_shot {
                let k = clamp01((local - 0.5) / 0.7);
                alpha *= 1.0 - k;
                scale *= 1.0 + 0.3 * k;
            }
            let rotation = u.dir * (time * 0.12 - 0.8 * (1.0 - ease_out_cubic(local / 0.8)) + x * x * 1.5);
            // Wedges: alternating sectors of a sunburst, filled.
            let (cos_r, sin_r) = (rotation.cos(), rotation.sin());
            for k in 0..u.wedges {
                let a0 = (k as f64 * TAU) / u.wedges as f64;
                let a1 = a0 + (TAU / u.wedges as f64) * 0.5;
                // Upstream draws straight-edged triangular wedges (moveTo/lineTo/lineTo).
                let mut points = vec![(pos.x, pos.y)];
                for a in [a0, a1] {
                    let (lx, ly) = (a.cos() * u.radius * scale, a.sin() * u.radius * scale);
                    points.push((pos.x + lx * cos_r - ly * sin_r, pos.y + lx * sin_r + ly * cos_r));
                }
                out.push(OrnamentPrim::Fill { points, color: u.tint, alpha: alpha * pos.alpha });
            }
        }
    }
}

// ─── stamp ─────────────────────────────────────────────────────────────

const STAMP_CHARS: [char; 6] = ['花', '火', '夏', '夜', '空', '光'];

pub struct Stamp {
    x0: f64,
    y0: f64,
    radius: f64,
    faint: bool,
    ch: char,
    tilt: f64,
    tints: [u32; 2],
}

impl Stamp {
    pub fn build(kit: &Kit, rng: &mut Rng) -> Stamp {
        let placement = kit.spec.placement;
        let pad = kit.size * 0.6;
        let mut radius = kit.size * 0.72;
        let corner = (rng.next() * 4.0).floor() as i32;
        let sx = if corner == 0 || corner == 3 { -1.0 } else { 1.0 };
        let sy = if corner < 2 { -1.0 } else { 1.0 };
        let mut faint = false;
        let (x0, y0) = match placement {
            OrnamentPlacement::Behind => {
                radius = kit.hw.min(kit.hh) * 1.1 + kit.size * 0.3;
                faint = true;
                (kit.cx, kit.cy)
            }
            OrnamentPlacement::Screen => {
                radius = kit.screen_width.min(kit.screen_height) * 0.08 * kit.spec.scale;
                (sx * kit.screen_width * 0.36, sy * kit.screen_height * 0.32)
            }
            OrnamentPlacement::LineStart => {
                if kit.vertical {
                    (kit.cx, kit.cy - kit.hh - pad - radius)
                } else {
                    (kit.cx - kit.hw - pad - radius, kit.cy)
                }
            }
            OrnamentPlacement::LineEnd | OrnamentPlacement::Glyphs => {
                if kit.vertical {
                    (kit.cx, kit.cy + kit.hh + pad * 0.6 + radius)
                } else {
                    (kit.cx + kit.hw + pad * 0.6 + radius, kit.cy + kit.hh * 0.4)
                }
            }
            _ => (kit.cx + sx * (kit.hw + radius * 0.6), kit.cy + sy * (kit.hh + radius * 0.5)),
        };
        let ch = STAMP_CHARS[(rng.next() * STAMP_CHARS.len() as f64).floor() as usize % STAMP_CHARS.len()];
        Stamp { x0, y0, radius, faint, ch, tilt: (rng.next() - 0.5) * 0.3, tints: [kit.color(0), kit.color(1)] }
    }

    pub fn frame(&self, kit: &Kit, _anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        const SLAM: f64 = 0.18;
        let local = time - kit.start;
        let x = kit.exit(time, 0.0);
        if local < 0.0 || x >= 1.0 {
            return;
        }
        let (mut scale, mut rotation);
        if local < SLAM {
            // Accelerating down from 2.4x.
            let k = ease_in_cubic(local / SLAM);
            scale = lerp(2.4, 1.0, k);
            rotation = lerp(-0.5, self.tilt, k);
        } else {
            let after = local - SLAM;
            scale = 1.0 + 0.14 * (-after * 9.0).exp() * (after * 38.0).cos();
            rotation = self.tilt + 0.02 * (time * 0.6).sin();
        }
        scale *= 1.0 - ease_in_back(x, 2.4);
        scale = scale.max(0.001);
        let alpha = clamp01(local / 0.06)
            * if self.faint { 0.3 } else { 1.0 }
            * if x > 0.6 { if (x * 20.0).floor() as i64 % 2 == 0 { 1.0 } else { 0.3 } } else { 1.0 };
        // Two concentric circle frames.
        for (radius_k, width_k) in [(1.0, 0.1), (0.8, 0.035)] {
            out.push(OrnamentPrim::Stroke {
                points: circle_points(0.0, 0.0, self.radius * radius_k, 0.0, 48)
                    .iter()
                    .map(|(px, py)| {
                        let (lx, ly) = (px * scale, py * scale);
                        let (cos_r, sin_r) = (rotation.cos(), rotation.sin());
                        (self.x0 + lx * cos_r - ly * sin_r, self.y0 + lx * sin_r + ly * cos_r)
                    })
                    .collect(),
                width: self.radius * width_k * scale,
                color: self.tints[0],
                alpha,
            });
        }
        out.push(OrnamentPrim::Glyph {
            ch: self.ch,
            x: self.x0,
            y: self.y0,
            size: (self.radius * 1.02).max(8.0) * scale,
            rotation,
            alpha,
            tint: self.tints[0],
        });
        // Impact shockwave ring.
        let impact = local - SLAM;
        let k = clamp01(impact / 0.45);
        if impact >= 0.0 && k < 1.0 {
            let size = self.radius * 2.0 * (1.0 + 0.9 * ease_out_cubic(k));
            out.push(OrnamentPrim::Sprite {
                texture: SpriteTex::Ring,
                x: self.x0,
                y: self.y0,
                width: size,
                height: size,
                rotation: 0.0,
                alpha: (1.0 - k).powi(2) * if self.faint { 0.3 } else { 0.8 },
                tint: self.tints[1],
            });
        }
    }
}

// ─── halftone ──────────────────────────────────────────────────────────

struct HalftoneDot {
    ox: f64,
    oy: f64,
    proj: f64,
}

pub struct Halftone {
    units: Vec<(Site, Vec<HalftoneDot>, f64, u32)>,
}

impl Halftone {
    pub fn build(kit: &Kit, rng: &mut Rng) -> Halftone {
        let placement = kit.spec.placement;
        let per_site = if placement == OrnamentPlacement::Glyphs {
            25.0
        } else if placement == OrnamentPlacement::Corners {
            36.0
        } else {
            kit.count(170.0, 40) as f64
        };
        Halftone {
            units: kit
                .sites(false, 6)
                .iter()
                .enumerate()
                .map(|(si, site)| {
                    let mut w = site.w;
                    let mut h = site.h;
                    if placement == OrnamentPlacement::Around {
                        w = w * 1.2 + kit.size * 0.4;
                        h = h * 1.35 + kit.size * 0.6;
                    } else if placement == OrnamentPlacement::Behind {
                        // The dot field is wider than the group and taller, showing through at
                        // an angle.
                        w = w * 1.15 + kit.size * 0.3;
                        h = h * 1.6 + kit.size * 0.4;
                    } else if placement == OrnamentPlacement::Glyphs {
                        w *= 1.4;
                        h *= 1.4;
                    }
                    let spacing = (kit.size * 0.18).max(((4.0 * w * h) / per_site.min(260.0)).sqrt());
                    let cols = ((2.0 * w) / spacing).round().max(2.0) as usize;
                    let rows = ((2.0 * h) / spacing).round().max(2.0) as usize;
                    // Gradient along a diagonal, one of four directions by seed.
                    let dir_a = ((rng.next() * 4.0).floor() * std::f64::consts::PI) / 2.0 + std::f64::consts::FRAC_PI_4;
                    let (dx, dy) = (dir_a.cos(), dir_a.sin());
                    let mut dots = Vec::new();
                    for r in 0..rows {
                        for c in 0..cols {
                            let ox = (c as f64 - (cols as f64 - 1.0) / 2.0) * spacing
                                + if r % 2 == 0 { 0.0 } else { spacing * 0.5 };
                            let oy = (r as f64 - (rows as f64 - 1.0) / 2.0) * spacing;
                            let proj = clamp01(0.5 + (ox * dx + oy * dy) / (2.0 * w.hypot(h)) * 1.4);
                            dots.push(HalftoneDot { ox, oy, proj });
                        }
                    }
                    (*site, dots, spacing, kit.color(si as i32))
                })
                .collect(),
        }
    }

    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        for (site, dots, spacing, tint) in &self.units {
            let pos = kit.pos(site, anchors);
            let local = time - site.start;
            for d in dots {
                // Enter sweeps in along the gradient, exit sweeps back out.
                let reveal = local - d.proj * 0.55;
                let leave = x * 1.6 - (1.0 - d.proj) * 0.6;
                let pop = ease_out_back(reveal / 0.22, 2.5) * (1.0 - clamp01(leave / 0.4));
                let wave = 0.22 * (TAU * (d.proj * 1.5 - time * 0.4)).sin();
                let value = clamp01(1.0 - d.proj * 0.9 + wave);
                let size = spacing * 0.92 * value * pop;
                if size <= 0.4 || reveal <= 0.0 {
                    continue;
                }
                out.push(OrnamentPrim::Sprite {
                    texture: SpriteTex::Dot,
                    x: pos.x + d.ox,
                    y: pos.y + d.oy,
                    width: size,
                    height: size,
                    rotation: 0.0,
                    alpha: 0.75 * pos.alpha,
                    tint: *tint,
                });
            }
        }
    }
}

impl super::ornament::OrnamentBuilder for Ring {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Ring::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Spokes {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Spokes::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Orbit {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Orbit::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for BracketsBuilder {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        BracketsBuilder::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for DashCircle {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        DashCircle::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Squares {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Squares::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Rays {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Rays::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Stamp {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Stamp::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Halftone {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Halftone::frame(self, kit, anchors, time, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::color::{ColorMode, resolve_palette};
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
    fn ring_spreads_and_pulses() {
        let (kit, anchor_list) = kit(OrnamentKind::Ring, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("r");
        let ring = Ring::build(&kit, &mut rng);
        let mut out = Vec::new();
        ring.frame(&kit, &anchor_list, 1.5, &mut out);
        assert!(out.iter().any(|p| matches!(p, OrnamentPrim::Stroke { .. })), "ring strokes");
        let mut late = Vec::new();
        ring.frame(&kit, &anchor_list, 6.0, &mut late);
        assert!(late.is_empty(), "gone after exit");
    }

    #[test]
    fn spokes_radiate_outward() {
        let (kit, anchor_list) = kit(OrnamentKind::Spokes, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("sp");
        let spokes = Spokes::build(&kit, &mut rng);
        let mut out = Vec::new();
        spokes.frame(&kit, &anchor_list, 1.5, &mut out);
        let count = out.iter().filter(|p| matches!(p, OrnamentPrim::Sprite { .. })).count();
        assert!(count >= 6, "spokes visible: {count}");
    }

    #[test]
    fn orbit_trains_circle() {
        let (kit, anchor_list) = kit(OrnamentKind::Orbit, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("o");
        let orbit = Orbit::build(&kit, &mut rng);
        let positions = |time: f64| {
            let mut out = Vec::new();
            orbit.frame(&kit, &anchor_list, time, &mut out);
            out.iter()
                .filter_map(|p| match p {
                    OrnamentPrim::Sprite { x, y, .. } => Some((*x * 10.0) as i32 + (*y * 10.0) as i32 * 1000),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_ne!(positions(1.5), positions(2.0), "trains move");
        assert!(!positions(1.5).is_empty(), "dots visible");
    }

    #[test]
    fn brackets_glyph_jump_to_sung() {
        let (kit, anchor_list) = kit(OrnamentKind::Brackets, OrnamentPlacement::Glyphs);
        let mut rng = Rng::from_str("b");
        let brackets = BracketsBuilder::build(&kit, &mut rng);
        let mut out = Vec::new();
        brackets.frame(&kit, &anchor_list, 1.1, &mut out);
        assert_eq!(out.len(), 4, "four corners");
        brackets.frame(&kit, &anchor_list, 2.6, &mut out);
    }

    #[test]
    fn dash_circle_rotates_counter_directions() {
        let (kit, anchor_list) = kit(OrnamentKind::DashCircle, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("d");
        let dash = DashCircle::build(&kit, &mut rng);
        let mut out = Vec::new();
        dash.frame(&kit, &anchor_list, 1.5, &mut out);
        let strokes = out.iter().filter(|p| matches!(p, OrnamentPrim::Stroke { .. })).count();
        assert!(strokes >= 18, "dashes: {strokes}");
        assert!(out.iter().any(|p| matches!(p, OrnamentPrim::Sprite { .. })), "inner dots");
    }

    #[test]
    fn squares_step_rotate() {
        let (kit, anchor_list) = kit(OrnamentKind::Squares, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("sq");
        let squares = Squares::build(&kit, &mut rng);
        let mut out = Vec::new();
        squares.frame(&kit, &anchor_list, 1.5, &mut out);
        assert!(out.len() >= 2, "layered squares");
    }

    #[test]
    fn rays_fill_wedges() {
        let (kit, anchor_list) = kit(OrnamentKind::Rays, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("ry");
        let rays = Rays::build(&kit, &mut rng);
        let mut out = Vec::new();
        rays.frame(&kit, &anchor_list, 1.5, &mut out);
        assert!(out.iter().any(|p| matches!(p, OrnamentPrim::Fill { .. })), "filled wedges");
    }

    #[test]
    fn stamp_slams_and_rebounds() {
        let (kit, anchor_list) = kit(OrnamentKind::Stamp, OrnamentPlacement::LineEnd);
        let mut rng = Rng::from_str("st");
        let stamp = Stamp::build(&kit, &mut rng);
        let mut early = Vec::new();
        stamp.frame(&kit, &anchor_list, 0.55, &mut early);
        assert!(early.iter().any(|p| matches!(p, OrnamentPrim::Glyph { .. })), "seal character emitted");
        let mut impact = Vec::new();
        stamp.frame(&kit, &anchor_list, 0.5 + 0.18 + 0.1, &mut impact);
        assert!(
            impact.iter().any(|p| matches!(p, OrnamentPrim::Sprite { texture: SpriteTex::Ring, .. })),
            "shockwave after impact"
        );
    }

    #[test]
    fn halftone_sweeps_in_by_projection() {
        let (kit, anchor_list) = kit(OrnamentKind::Halftone, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("h");
        let halftone = Halftone::build(&kit, &mut rng);
        let count = |time: f64| {
            let mut out = Vec::new();
            halftone.frame(&kit, &anchor_list, time, &mut out);
            out.len()
        };
        let early = count(0.7);
        let late = count(1.5);
        assert!(late > early, "dot field sweeping in: {early} → {late}");
        assert!(count(6.0) == 0, "swept out after exit");
    }
}
