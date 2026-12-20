// Original hanabi/mg/ornamentParticles.ts: the particle ornaments — four-point star sparkles,
// plus-signs, confetti, triangle shards, cherry petals, speed lines, >>> chevrons, glyph-edge
// glints. Everything positions by closed forms of (seed, time). The pixi Sprite management
// drops out; builders emit sprite primitives. The plus and chevron shapes (shared
// GraphicsContexts in the original) bake into primitives per frame — the plus is two stretched
// squares (rotationally symmetric), the chevron a three-point stroke.
use super::mg_math::{
    TAU, beat_steps, clamp01, ease_in_cubic, ease_out_back, ease_out_cubic, fract, hash01, lerp, spring, wrap,
};
use super::ornament::{OrnamentPrim, SpriteTex};
use super::ornament_kit::{AnchorFrame, GlyphInfo, Kit, Site};
use super::types::OrnamentPlacement;
use crate::seed_hash::Rng;
/// Sung-glyph trigger moments; without glyphs (interlude) spread evenly enter → exit.
struct Trigger {
    at: f64,
    glyph: Option<usize>,
}
fn triggers(kit: &Kit, count: usize, exit_at: f64) -> Vec<Trigger> {
    if !kit.glyphs.is_empty() {
        let limit = kit.glyphs.len().min(count).max(1);
        return (0..limit)
            .map(|i| {
                let g = kit.glyphs[((i as f64 + 0.5) * kit.glyphs.len() as f64 / limit as f64).floor() as usize];
                Trigger { at: kit.start.max(g.sung_at), glyph: Some(g.index) }
            })
            .collect();
    }
    let span = (exit_at - kit.start).max(0.5);
    (0..count).map(|i| Trigger { at: kit.start + (span * i as f64) / count as f64, glyph: None }).collect()
}
// ─── sparkle ───────────────────────────────────────────────────────────
struct SparkleItem {
    trigger: Trigger,
    side: f64,
    ox: f64,
    oy: f64,
    size: f64,
    spin: f64,
    scatter_site: Site,
    tints: [u32; 3],
}
pub struct Sparkle {
    items: Vec<SparkleItem>,
    on_glyph: bool,
    exit_at: f64,
}
impl Sparkle {
    pub fn build(kit: &Kit, rng: &mut Rng, exit_at: f64) -> Sparkle {
        let on_glyph = kit.spec.placement == OrnamentPlacement::Glyphs;
        let sites = kit.sites(true, 1);
        let items = triggers(kit, kit.count(14.0, 3), exit_at)
            .into_iter()
            .enumerate()
            .map(|(i, trigger)| {
                let side = if rng.next() < 0.5 { -1.0 } else { 1.0 };
                let site = sites[i % sites.len()];
                let (sx, sy) = kit.scatter(&site, rng);
                SparkleItem {
                    trigger,
                    side,
                    ox: if on_glyph { side * 0.48 } else { sx },
                    oy: if on_glyph { -0.45 - rng.next() * 0.1 } else { sy },
                    size: kit.size * (0.55 + rng.next() * 0.35),
                    spin: (rng.next() - 0.5) * 1.2,
                    scatter_site: site,
                    tints: [kit.color(i as i32), kit.color(i as i32 + 1), kit.color(i as i32 + 2)],
                }
            })
            .collect();
        Sparkle { items, on_glyph, exit_at }
    }
    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        for (i, it) in self.items.iter().enumerate() {
            let local = time - it.trigger.at;
            let x = kit.exit(time, (i % 6) as f64 * 0.03);
            if local < 0.0 || x >= 1.0 {
                continue;
            }
            let mut cx;
            let mut cy;
            let mut alpha = 1.0;
            if self.on_glyph {
                if let Some(glyph_index) = it.trigger.glyph {
                    let anchor = anchors.get(glyph_index);
                    let glyph = kit.glyphs.iter().find(|g| g.index == glyph_index);
                    let rest = glyph.map(|g| (g.x, g.y, g.size)).unwrap_or((0.0, 0.0, kit.size));
                    let size = anchor.map(|a| a.size).unwrap_or(rest.2);
                    cx = anchor.map(|a| a.x).unwrap_or(rest.0) + it.ox * size;
                    cy = anchor.map(|a| a.y).unwrap_or(rest.1) + it.oy * size;
                    alpha = anchor.map(|a| a.alpha).unwrap_or(1.0);
                } else {
                    let pos = kit.pos(&it.scatter_site, anchors);
                    cx = pos.x + it.ox;
                    cy = pos.y + it.oy;
                }
            } else {
                let pos = kit.pos(&it.scatter_site, anchors);
                cx = pos.x + it.ox;
                cy = pos.y + it.oy;
                alpha = pos.alpha;
            }
            // Pop out → shrink to a small star 0.7s in, twinkling slowly for the rest.
            let pop = spring(local, 3.2, 8.0);
            let settle = clamp01((local - 0.45) / 0.35);
            let idle = 0.32 + 0.1 * (time * 5.0 + i as f64 * 1.7).sin();
            let scale = lerp(1.25 * pop, idle, ease_out_cubic(settle)) * (1.0 - ease_in_cubic(x));
            let s = it.size * scale.max(0.0);
            if s > 0.5 {
                out.push(OrnamentPrim::Sprite {
                    texture: SpriteTex::Star4,
                    x: cx,
                    y: cy,
                    width: s,
                    height: s,
                    rotation: -std::f64::consts::FRAC_PI_4 * (1.0 - ease_out_cubic(local / 0.3))
                        + it.spin * local
                        + x * 3.0,
                    alpha: alpha * (1.0 - x),
                    tint: it.tints[0],
                });
            }
            let sat = |out: &mut Vec<OrnamentPrim>,
                       delay: f64,
                       dx: f64,
                       dy: f64,
                       size_k: f64,
                       texture: SpriteTex,
                       tint: u32| {
                let l = local - delay;
                let k = clamp01(l / 0.5);
                if l < 0.0 || k >= 1.0 {
                    return;
                }
                let ss = it.size * size_k * (std::f64::consts::PI * k).sin();
                out.push(OrnamentPrim::Sprite {
                    texture,
                    x: cx + dx * it.size,
                    y: cy + dy * it.size,
                    width: ss,
                    height: ss,
                    rotation: 0.0,
                    alpha,
                    tint,
                });
            };
            sat(out, 0.08, it.side * 0.55, 0.35, 0.45, SpriteTex::Star4, it.tints[1]);
            sat(out, 0.15, -it.side * 0.4, -0.5, 0.16, SpriteTex::Dot, it.tints[2]);
        }
    }
}
// ─── cross ─────────────────────────────────────────────────────────────
struct CrossItem {
    site: Site,
    ox: f64,
    oy: f64,
    size: f64,
    delay: f64,
    offset: f64,
    rise: f64,
    tint: u32,
}
pub struct Cross {
    items: Vec<CrossItem>,
    one_shot: bool,
}
impl Cross {
    pub fn build(kit: &Kit, rng: &mut Rng) -> Cross {
        let one_shot = kit.spec.placement == OrnamentPlacement::Glyphs;
        let sites = kit.sites(true, 8);
        let n = if one_shot { sites.len() * 2 } else { kit.count(12.0, 4) };
        let items = (0..n)
            .map(|i| {
                let site = sites[i % sites.len()];
                let (ox, oy) = if one_shot {
                    ((rng.next() - 0.5) * site.w * 3.0, -site.h * (0.9 + rng.next() * 0.6))
                } else {
                    kit.scatter(&site, rng)
                };
                CrossItem {
                    site,
                    ox,
                    oy,
                    size: kit.size * (0.18 + rng.next() * 0.22) / 10.0,
                    delay: if one_shot { if i >= sites.len() { 0.08 } else { 0.0 } } else { i as f64 * 0.06 },
                    offset: rng.next(),
                    rise: kit.size * (0.1 + rng.next() * 0.2),
                    tint: kit.color(i as i32),
                }
            })
            .collect();
        Cross { items, one_shot }
    }
    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        for (i, it) in self.items.iter().enumerate() {
            let local = time - it.site.start - it.delay;
            let x = kit.exit(time, (i % 8) as f64 * 0.03);
            if local < 0.0 || x >= 1.0 || (self.one_shot && local > 1.4) {
                continue;
            }
            let pos = kit.pos(&it.site, anchors);
            let mut scale = ease_out_back(local / 0.3, 3.0) * (1.0 - ease_in_cubic(x));
            let mut alpha = pos.alpha * (1.0 - x);
            if self.one_shot {
                let k = clamp01((local - 0.6) / 0.8);
                scale *= 1.0 - k;
                alpha *= 1.0 - k;
            }
            if scale <= 0.01 {
                continue;
            }
            // The plus shape: two rectangles ±5 x ±1.4 at unit scale, the item size dividing by
            // ten — as sprites the pair is one horizontal bar plus its 90° rotation.
            let px = pos.x + it.ox;
            let py = pos.y + it.oy - it.rise * (time * 0.8 + it.offset * TAU).sin();
            let k = (it.size * scale).max(0.001);
            let rotation = beat_steps(local / 1.2 + it.offset, 0.35) * std::f64::consts::FRAC_PI_2 + x * 4.0;
            out.push(OrnamentPrim::Sprite {
                texture: SpriteTex::Square,
                x: px,
                y: py,
                width: 10.0 * k,
                height: 2.8 * k,
                rotation,
                alpha,
                tint: it.tint,
            });
            out.push(OrnamentPrim::Sprite {
                texture: SpriteTex::Square,
                x: px,
                y: py,
                width: 10.0 * k,
                height: 2.8 * k,
                rotation: rotation + std::f64::consts::FRAC_PI_2,
                alpha,
                tint: it.tint,
            });
        }
    }
}
// ─── shared faller layout ──────────────────────────────────────────────
fn faller_layout(kit: &Kit, site: &Site) -> (f64, f64) {
    (-site.h - kit.size * 2.0, site.h + kit.size * 1.5)
}
struct Faller {
    site: Site,
    x0: f64,
    period: f64,
    offset: f64,
    sway: f64,
    sway_freq: f64,
    flip: f64,
    spin: f64,
    size: f64,
    aspect: f64,
    delay: f64,
    vx: f64,
    vy: f64,
    triangle: bool,
    tint: u32,
}
// ─── confetti ──────────────────────────────────────────────────────────
pub struct Confetti {
    pieces: Vec<Faller>,
}
impl Confetti {
    pub fn build(kit: &Kit, rng: &mut Rng) -> Confetti {
        let sites = kit.sites(true, 6);
        let n = kit.count(26.0, 8);
        Confetti {
            pieces: (0..n)
                .map(|i| {
                    let site = sites[i % sites.len()];
                    let angle = -std::f64::consts::FRAC_PI_2 + (rng.next() - 0.5) * 2.4;
                    let speed = kit.size * (3.0 + rng.next() * 4.0);
                    Faller {
                        site,
                        x0: (rng.next() * 2.0 - 1.0) * (site.w + kit.size),
                        period: 3.0 + rng.next() * 2.5,
                        offset: rng.next(),
                        sway: kit.size * (0.2 + rng.next() * 0.35),
                        sway_freq: 0.4 + rng.next() * 0.5,
                        flip: 3.0 + rng.next() * 6.0,
                        spin: (rng.next() - 0.5) * 6.0,
                        size: kit.size * (0.2 + rng.next() * 0.14),
                        aspect: if i % 3 == 2 { 1.0 } else { 0.5 + rng.next() * 0.3 },
                        delay: (i % 5) as f64 * 0.02,
                        vx: angle.cos() * speed,
                        vy: angle.sin() * speed,
                        triangle: i % 3 == 2,
                        tint: kit.color(i as i32),
                    }
                })
                .collect(),
        }
    }
    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        const BURST_LIFE: f64 = 2.2;
        let x = kit.exit(time, 0.0);
        for it in &self.pieces {
            let local = time - it.site.start - it.delay;
            if local < 0.0 || x >= 1.0 {
                continue;
            }
            let pos = kit.pos(&it.site, anchors);
            let (top, bottom) = faller_layout(kit, &it.site);
            let (mut ox, mut oy, alpha);
            if local < BURST_LIFE {
                // First leg: bursting out of the site's centre — drag + gravity closed form,
                // the fade hands over to the loop.
                let drag = 2.6;
                let fall = kit.size * 1.6;
                let e = (-drag * local).exp();
                let f = (1.0 - e) / drag;
                ox = it.vx * f + (local * it.sway_freq * TAU).sin() * it.sway * (1.0 - e);
                oy = it.vy * f + fall * (local - f);
                alpha = 1.0 - clamp01((local - BURST_LIFE + 0.4) / 0.4);
            } else {
                let cycle = fract((local - BURST_LIFE) / it.period + it.offset);
                ox = it.x0 + (local * it.sway_freq * TAU).sin() * it.sway;
                oy = lerp(top, bottom, cycle);
                alpha = clamp01(cycle / 0.1) * clamp01((1.0 - cycle) / 0.15);
            }
            oy += kit.size * 3.0 * x * x;
            let flip = (local * it.flip).cos();
            if alpha <= 0.01 {
                continue;
            }
            out.push(OrnamentPrim::Sprite {
                texture: if it.triangle { SpriteTex::Triangle } else { SpriteTex::Square },
                x: pos.x + ox,
                y: pos.y + oy,
                width: it.size * flip.abs().max(0.08),
                height: it.size * it.aspect,
                rotation: local * it.spin,
                alpha: alpha * (1.0 - x) * pos.alpha * (0.75 + 0.25 * flip.abs()),
                tint: it.tint,
            });
        }
    }
}
// ─── petals ────────────────────────────────────────────────────────────
pub struct Petals {
    petals: Vec<Faller>,
}
impl Petals {
    pub fn build(kit: &Kit, rng: &mut Rng) -> Petals {
        let sites = kit.sites(true, 4);
        let n = kit.count(16.0, 5);
        Petals {
            petals: (0..n)
                .map(|i| {
                    let site = sites[i % sites.len()];
                    Faller {
                        site,
                        x0: (rng.next() * 2.0 - 1.0) * (site.w + kit.size * 1.5),
                        period: 4.5 + rng.next() * 3.0,
                        offset: rng.next(),
                        sway: kit.size * (0.3 + rng.next() * 0.4),
                        sway_freq: 0.25 + rng.next() * 0.3,
                        flip: 1.5 + rng.next() * 2.5,
                        spin: (rng.next() - 0.5) * 2.0,
                        size: kit.size * (0.22 + rng.next() * 0.16),
                        aspect: 1.35,
                        delay: i as f64 * 0.05,
                        vx: 0.0,
                        vy: 0.0,
                        triangle: false,
                        tint: kit.color(i as i32),
                    }
                })
                .collect(),
        }
    }
    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        for it in &self.petals {
            let local = time - it.site.start - it.delay;
            if local < 0.0 || x >= 1.0 {
                continue;
            }
            let pos = kit.pos(&it.site, anchors);
            let (top, bottom) = faller_layout(kit, &it.site);
            let cycle = fract(local / it.period + it.offset);
            let span = it.site.w + kit.size * 2.0;
            // Wind left to right: drifting sideways while falling, wrapping inside the site's
            // width; the exit gusts them away.
            let drift = wrap(it.x0 + span + cycle * kit.size * 2.5 + span, span * 2.0) - span;
            let ox = drift + (local * it.sway_freq * TAU).sin() * it.sway + kit.size * 6.0 * x * x;
            let oy = lerp(top, bottom, cycle);
            let flip = (local * it.flip).cos();
            let alpha = clamp01(cycle / 0.1) * clamp01((1.0 - cycle) / 0.15) * clamp01(local / 0.3);
            let pop = ease_out_back(local / 0.35, 2.0);
            if alpha <= 0.01 {
                continue;
            }
            out.push(OrnamentPrim::Sprite {
                texture: SpriteTex::Petal,
                x: pos.x + ox,
                y: pos.y + oy,
                width: it.size * flip.abs().max(0.1) * pop,
                height: it.size * it.aspect * pop,
                rotation: 0.6 + (local * 0.9 + it.offset * TAU).sin() * 0.7 + local * it.spin * 0.2,
                alpha: alpha * (1.0 - x) * pos.alpha * 0.9,
                tint: it.tint,
            });
        }
    }
}
// ─── shards ────────────────────────────────────────────────────────────
struct Shard {
    site: Site,
    cos: f64,
    sin: f64,
    edge: f64,
    reach: f64,
    size: f64,
    rot: f64,
    spin: f64,
    stretch: f64,
    tint: u32,
}
pub struct Shards {
    shards: Vec<Shard>,
    one_shot: bool,
}
impl Shards {
    pub fn build(kit: &Kit, rng: &mut Rng) -> Shards {
        let one_shot = kit.spec.placement == OrnamentPlacement::Glyphs;
        let big = kit.spec.placement == OrnamentPlacement::Behind
            || kit.spec.placement == OrnamentPlacement::Around
            || kit.spec.placement == OrnamentPlacement::Screen;
        let sites = kit.sites(false, 8);
        let per = if one_shot { 4 } else { (kit.count(18.0, 5) as f64 / sites.len().max(1) as f64).round().max(3.0) as usize };
        let mut shards = Vec::new();
        for (si, site) in sites.iter().enumerate() {
            for i in 0..per {
                let angle = (TAU * (i as f64 + rng.next() * 0.8)) / per as f64 + si as f64;
                let cos = angle.cos();
                let sin = angle.sin();
                let edge = if big {
                    1.0 / ((cos / (site.w + kit.size * 0.2)).powi(2) + (sin / (site.h + kit.size * 0.2)).powi(2)).sqrt()
                } else {
                    site.w * 0.8
                };
                shards.push(Shard {
                    site: *site,
                    cos,
                    sin,
                    edge,
                    reach: kit.size * if one_shot { 0.6 + rng.next() * 0.6 } else { 0.8 + rng.next() * 1.6 },
                    size: kit.size * if one_shot { 0.14 + rng.next() * 0.1 } else { 0.18 + rng.next() * 0.22 },
                    rot: rng.next() * TAU,
                    spin: (rng.next() - 0.5) * 10.0,
                    stretch: 1.3 + rng.next() * 0.8,
                    tint: kit.color((si + i) as i32),
                });
            }
        }
        Shards { shards, one_shot }
    }
    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        for s in &self.shards {
            let local = time - s.site.start;
            if local < 0.0 || x >= 1.0 || (self.one_shot && local > 1.1) {
                continue;
            }
            let pos = kit.pos(&s.site, anchors);
            // Rushing out fast (damped), then drifting slowly outward.
            let out_dist =
                s.reach * (1.0 - (-5.0 * local).exp()) + kit.size * 0.08 * local + kit.size * 4.0 * ease_in_cubic(x);
            let r = s.edge + out_dist;
            let mut scale = ease_out_back(local / 0.2, 2.0) * lerp(1.0, 0.7, clamp01(local / 3.0)) * (1.0 - x);
            let mut alpha = pos.alpha * (1.0 - x);
            if self.one_shot {
                let k = clamp01((local - 0.4) / 0.7);
                scale *= 1.0 - k;
                alpha *= 1.0 - k;
            }
            if scale <= 0.01 {
                continue;
            }
            out.push(OrnamentPrim::Sprite {
                texture: SpriteTex::Triangle,
                x: pos.x + s.cos * r,
                y: pos.y + s.sin * r,
                width: s.size * scale,
                height: s.size * scale * s.stretch,
                rotation: s.rot + s.spin * (1.0 - (-2.0 * local).exp()) + 0.2 * local,
                alpha,
                tint: s.tint,
            });
        }
    }
}
// ─── streaks ───────────────────────────────────────────────────────────
struct StreakLine {
    site: Site,
    ox: f64,
    y0: f64,
    length: f64,
    thick: f64,
    speed: f64,
    delay: f64,
    salt: f64,
    tint: u32,
}
pub struct Streaks {
    lines: Vec<StreakLine>,
}
impl Streaks {
    pub fn build(kit: &Kit, rng: &mut Rng) -> Streaks {
        let sites = kit.sites(true, 6);
        let n = kit.count(if kit.spec.placement == OrnamentPlacement::Screen { 30.0 } else { 20.0 }, 6);
        Streaks {
            lines: (0..n)
                .map(|i| {
                    let site = sites[i % sites.len()];
                    let (ox, _) = kit.scatter(&site, rng);
                    StreakLine {
                        site,
                        ox,
                        y0: rng.next(),
                        length: kit.size * (1.4 + rng.next() * 2.6),
                        thick: (kit.size * (0.025 + rng.next() * 0.05)).max(1.0),
                        speed: kit.size * (5.0 + rng.next() * 7.0),
                        delay: rng.next() * 0.3,
                        salt: i as f64 * 13.0 + 1.0,
                        tint: kit.color(i as i32),
                    }
                })
                .collect(),
        }
    }
    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        for l in &self.lines {
            let local = time - l.site.start - l.delay;
            if local < 0.0 || x >= 1.0 {
                continue;
            }
            let pos = kit.pos(&l.site, anchors);
            let top = -l.site.h - kit.size * 2.0 - l.length;
            let span = l.site.h * 2.0 + kit.size * 4.0 + l.length * 2.0;
            // Accelerating in at enter, one more rush at exit.
            let travel = l.speed * (local + 2.0 * x * x);
            let y = top + wrap(l.y0 * span + travel, span);
            let cycle = (y - top) / span;
            let window = clamp01(cycle / 0.15) * clamp01((1.0 - cycle) / 0.15);
            let flicker = if hash01((time * 15.0).floor(), l.salt) < 0.2 { 0.3 } else { 1.0 };
            if window <= 0.01 {
                continue;
            }
            // The texture is bright at the top, dim at the bottom; lines sweep downward (the
            // world rises) with the bright head down — rotation PI.
            out.push(OrnamentPrim::Sprite {
                texture: SpriteTex::Streak,
                x: pos.x + l.ox,
                y: pos.y + y,
                width: l.thick,
                height: l.length * (1.0 + x),
                rotation: std::f64::consts::PI,
                alpha: window * flicker * clamp01(local / 0.25) * (1.0 - x) * pos.alpha * 0.85,
                tint: l.tint,
            });
        }
    }
}
// ─── chevrons ──────────────────────────────────────────────────────────
struct ChevronColumn {
    site: Site,
    dx: f64,
    scale: f64,
    alpha: f64,
}
pub struct Chevrons {
    columns: Vec<ChevronColumn>,
    per_column: usize,
    spacing: f64,
    size: f64,
    one_shot: bool,
    tints: Vec<u32>,
}
impl Chevrons {
    pub fn build(kit: &Kit, _rng: &mut Rng) -> Chevrons {
        let placement = kit.spec.placement;
        let sites = kit.sites(false, 6);
        let columns: Vec<ChevronColumn> = if placement == OrnamentPlacement::Around {
            let site = sites[0];
            [-1.0, 1.0]
                .iter()
                .map(|side| ChevronColumn { site, dx: side * (site.w + kit.size * 0.8), scale: 1.0, alpha: 1.0 })
                .collect()
        } else if placement == OrnamentPlacement::Screen {
            let site = sites[0];
            [-0.4, -0.2, 0.2, 0.4]
                .iter()
                .map(|k| ChevronColumn { site, dx: k * kit.screen_width, scale: 1.2, alpha: 0.7 })
                .collect()
        } else if placement == OrnamentPlacement::Behind {
            vec![ChevronColumn { site: sites[0], dx: 0.0, scale: 2.2, alpha: 0.35 }]
        } else {
            sites
                .iter()
                .map(|site| ChevronColumn {
                    site: *site,
                    dx: 0.0,
                    scale: if placement == OrnamentPlacement::Glyphs { 0.6 } else { 1.0 },
                    alpha: 1.0,
                })
                .collect()
        };
        let per_column = kit.count(4.0, 2).clamp(2, 6);
        let mut tints = Vec::new();
        for (ci, _) in columns.iter().enumerate() {
            for j in 0..per_column {
                tints.push(kit.color((ci + j) as i32));
            }
        }
        Chevrons {
            columns,
            per_column,
            spacing: kit.size * 0.42,
            size: kit.size,
            one_shot: placement == OrnamentPlacement::Glyphs,
            tints,
        }
    }
    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        for (ci, col) in self.columns.iter().enumerate() {
            for j in 0..self.per_column {
                let local = time - col.site.start - j as f64 * 0.05;
                if local < 0.0 || x >= 1.0 || (self.one_shot && local > 1.6) {
                    continue;
                }
                let pos = kit.pos(&col.site, anchors);
                let s = self.spacing * col.scale;
                let total = self.per_column as f64 * s;
                // Beat-stepping upward, overshooting as each cell lands.
                let travel = beat_steps(local * 3.2, 0.4) * s * 0.5 + x * x * s * 6.0;
                let y = wrap(j as f64 * s - travel, total);
                let k = y / total;
                let fade = (std::f64::consts::PI * clamp01(k)).sin();
                let pop = ease_out_back(local / 0.3, 2.4);
                let base_y = if self.one_shot { pos.y - pos.size * 0.8 - total * 0.5 } else { pos.y - total / 2.0 };
                let mut alpha = fade * col.alpha * (1.0 - x) * pos.alpha;
                if self.one_shot {
                    alpha *= 1.0 - clamp01((local - 1.0) / 0.6);
                }
                if alpha <= 0.005 {
                    continue;
                }
                // The chevron shape: (-5,3)-(0,-2)-(5,3) stroked at 2.4 in shape units, scaled
                // by size*0.06*col.scale*pop.
                let scale = (self.size * 0.06) * col.scale * pop.max(0.0);
                if scale <= 0.001 {
                    continue;
                }
                let cx = pos.x + col.dx;
                let cy = base_y + y;
                let points: Vec<(f64, f64)> = [(-5.0, 3.0), (0.0, -2.0), (5.0, 3.0)]
                    .iter()
                    .map(|(px, py)| (cx + px * scale, cy + py * scale))
                    .collect();
                out.push(OrnamentPrim::Stroke {
                    points,
                    width: 2.4 * scale,
                    color: self.tints[ci * self.per_column + j],
                    alpha,
                });
            }
        }
    }
}
// ─── glints ────────────────────────────────────────────────────────────
/// Box perimeter parametrization: u in [0, 1) → a point on the edge, clockwise from the
/// top-left corner.
pub fn around_box(u: f64, half_w: f64, half_h: f64) -> (f64, f64) {
    let perimeter = 4.0 * (half_w + half_h);
    let mut d = fract(u) * perimeter;
    if d < 2.0 * half_w {
        return (-half_w + d, -half_h);
    }
    d -= 2.0 * half_w;
    if d < 2.0 * half_h {
        return (half_w, -half_h + d);
    }
    d -= 2.0 * half_h;
    if d < 2.0 * half_w {
        return (half_w - d, half_h);
    }
    d -= 2.0 * half_w;
    (-half_w, half_h - d)
}
struct GlintItem {
    trigger: Trigger,
    corner: f64,
    tint: u32,
}
pub enum Glints {
    /// On glyphs: a light running the glyph's outline once per sung trigger, leaving a
    /// twinkling star at a corner.
    OnGlyph { items: Vec<GlintItem>, site: Site, run: f64 },
    /// Circling: lights looping the site's box, speeding and brightening on each sung beat.
    Circling { runners: Vec<CircleRunner> },
}
pub struct CircleRunner {
    site: Site,
    phase: f64,
    tint: u32,
}
pub struct GlintsBuilder {
    mode: Glints,
}
impl GlintsBuilder {
    pub fn build(kit: &Kit, rng: &mut Rng, exit_at: f64) -> GlintsBuilder {
        const RUN: f64 = 0.55;
        let on_glyph = kit.spec.placement == OrnamentPlacement::Glyphs || kit.glyphs.is_empty();
        if on_glyph {
            let items = triggers(kit, kit.count(16.0, 4), exit_at)
                .into_iter()
                .enumerate()
                .map(|(i, trigger)| GlintItem {
                    trigger,
                    corner: (rng.next() * 4.0).floor() / 4.0,
                    tint: kit.color(i as i32),
                })
                .collect();
            let site = kit.sites(false, 1)[0];
            return GlintsBuilder { mode: Glints::OnGlyph { items, site, run: RUN } };
        }
        let sites = kit.sites(false, 1);
        let runners = sites
            .iter()
            .enumerate()
            .flat_map(|(si, site)| {
                [0.0, 0.5].iter().map(move |phase| CircleRunner {
                    site: *site,
                    phase: *phase,
                    tint: kit.color((si + if *phase > 0.0 { 1 } else { 0 }) as i32),
                })
            })
            .collect();
        GlintsBuilder { mode: Glints::Circling { runners } }
    }
    pub fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        let x = kit.exit(time, 0.0);
        match &self.mode {
            Glints::OnGlyph { items, site, run } => {
                for it in items {
                    let local = time - it.trigger.at;
                    if local < 0.0 || x >= 1.0 {
                        continue;
                    }
                    let (gx, gy, size, alpha) = if let Some(glyph_index) = it.trigger.glyph {
                        let anchor = anchors.get(glyph_index);
                        let glyph = kit.glyphs.iter().find(|g| g.index == glyph_index);
                        let rest = glyph.map(|g| (g.x, g.y, g.size)).unwrap_or((0.0, 0.0, kit.size));
                        (
                            anchor.map(|a| a.x).unwrap_or(rest.0),
                            anchor.map(|a| a.y).unwrap_or(rest.1),
                            anchor.map(|a| a.size).unwrap_or(rest.2),
                            anchor.map(|a| a.alpha).unwrap_or(1.0),
                        )
                    } else {
                        let pos = kit.pos(site, anchors);
                        (pos.x, pos.y, kit.size, 1.0)
                    };
                    let half = size * 0.56;
                    let k = clamp01(local / run);
                    let running = k < 1.0;
                    let u = ease_out_cubic(k);
                    let hs = kit.size * 0.35;
                    if running {
                        let (hx, hy) = around_box(u, half, half);
                        let (tx, ty) = around_box((u - 0.08).max(0.0), half, half);
                        out.push(OrnamentPrim::Sprite {
                            texture: SpriteTex::Glow,
                            x: gx + hx,
                            y: gy + hy,
                            width: hs,
                            height: hs,
                            rotation: 0.0,
                            alpha,
                            tint: it.tint,
                        });
                        out.push(OrnamentPrim::Sprite {
                            texture: SpriteTex::Dot,
                            x: gx + tx,
                            y: gy + ty,
                            width: hs * 0.25,
                            height: hs * 0.25,
                            rotation: 0.0,
                            alpha: alpha * 0.7,
                            tint: it.tint,
                        });
                    }
                    // After the lap: a small twinkling star stays at a corner.
                    let (cx, cy) = around_box(it.corner, half, half);
                    let after = local - run;
                    let twinkle = if after < 0.0 {
                        0.0
                    } else {
                        spring(after, 2.5, 6.0) * (0.55 + 0.45 * (time * 7.0 + it.corner * 20.0).sin())
                    };
                    let ss = kit.size * 0.4 * twinkle * (1.0 - ease_in_cubic(x));
                    if ss > 0.5 {
                        out.push(OrnamentPrim::Sprite {
                            texture: SpriteTex::Star4,
                            x: gx + cx,
                            y: gy + cy,
                            width: ss,
                            height: ss,
                            rotation: 0.0,
                            alpha: alpha * (1.0 - x),
                            tint: it.tint,
                        });
                    }
                }
            }
            Glints::Circling { runners } => {
                let boost = (-(time - kit.last_sung(time)) / 0.2).exp();
                for r in runners {
                    let local = time - r.site.start;
                    if local < 0.0 || x >= 1.0 {
                        continue;
                    }
                    let pos = kit.pos(&r.site, anchors);
                    let half_w = r.site.w + kit.size * 0.15;
                    let half_h = r.site.h + kit.size * 0.15;
                    let u = r.phase + local / 2.8 + 0.1 * beat_steps(local * 1.2, 0.3) / 1.2;
                    let alpha = clamp01(local / 0.2) * (1.0 - x) * pos.alpha;
                    let (hx, hy) = around_box(u, half_w, half_h);
                    let hs = kit.size * (0.3 + 0.25 * boost);
                    out.push(OrnamentPrim::Sprite {
                        texture: SpriteTex::Glow,
                        x: pos.x + hx,
                        y: pos.y + hy,
                        width: hs,
                        height: hs,
                        rotation: 0.0,
                        alpha,
                        tint: r.tint,
                    });
                    for k in 0..3 {
                        let (tx, ty) = around_box(u - 0.012 * (k as f64 + 1.0), half_w, half_h);
                        let ts = hs * 0.3 * (1.0 - k as f64 * 0.25);
                        out.push(OrnamentPrim::Sprite {
                            texture: SpriteTex::Dot,
                            x: pos.x + tx,
                            y: pos.y + ty,
                            width: ts,
                            height: ts,
                            rotation: 0.0,
                            alpha: alpha * (0.7 - k as f64 * 0.2),
                            tint: r.tint,
                        });
                    }
                }
            }
        }
    }
}
impl super::ornament::OrnamentBuilder for Sparkle {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Sparkle::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Cross {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Cross::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Confetti {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Confetti::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Petals {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Petals::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Shards {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Shards::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Streaks {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Streaks::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for Chevrons {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        Chevrons::frame(self, kit, anchors, time, out);
    }
}
impl super::ornament::OrnamentBuilder for GlintsBuilder {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>) {
        GlintsBuilder::frame(self, kit, anchors, time, out);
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
    fn count_sprites(out: &[OrnamentPrim]) -> usize {
        out.iter().filter(|p| matches!(p, OrnamentPrim::Sprite { .. })).count()
    }
    #[test]
    fn sparkle_pops_then_idles() {
        let (kit, anchor_list) = kit(OrnamentKind::Sparkle, OrnamentPlacement::Glyphs);
        let mut rng = Rng::from_str("sp");
        let sparkle = Sparkle::build(&kit, &mut rng, 5.0);
        let mut out = Vec::new();
        sparkle.frame(&kit, &anchor_list, 0.4, &mut out);
        assert!(out.is_empty(), "nothing before the first trigger");
        sparkle.frame(&kit, &anchor_list, 1.1, &mut out);
        assert!(count_sprites(&out) > 0, "sparkles after the first sung glyph");
        let mut late = Vec::new();
        sparkle.frame(&kit, &anchor_list, 6.0, &mut late);
        assert!(late.is_empty(), "gone after exit");
    }
    #[test]
    fn cross_emits_paired_bars() {
        let (kit, anchor_list) = kit(OrnamentKind::Cross, OrnamentPlacement::Around);
        let mut rng = Rng::from_str("cr");
        let cross = Cross::build(&kit, &mut rng);
        let mut out = Vec::new();
        cross.frame(&kit, &anchor_list, 1.5, &mut out);
        assert!(count_sprites(&out) >= 2, "bars in pairs");
        assert_eq!(count_sprites(&out) % 2, 0, "always pairs");
    }
    #[test]
    fn confetti_bursts_then_loops() {
        let (kit, anchor_list) = kit(OrnamentKind::Confetti, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("cf");
        let confetti = Confetti::build(&kit, &mut rng);
        let mut early = Vec::new();
        confetti.frame(&kit, &anchor_list, 0.7, &mut early);
        assert!(!early.is_empty(), "burst phase visible");
        let mut late = Vec::new();
        confetti.frame(&kit, &anchor_list, 4.0, &mut late);
        assert!(!late.is_empty(), "looping fall after the burst");
        // Seek stability.
        let mut again = Vec::new();
        confetti.frame(&kit, &anchor_list, 0.7, &mut again);
        assert_eq!(early.len(), again.len(), "deterministic");
    }
    #[test]
    fn petals_drift_sideways() {
        let (kit, anchor_list) = kit(OrnamentKind::Petals, OrnamentPlacement::Around);
        let mut rng = Rng::from_str("pt");
        let petals = Petals::build(&kit, &mut rng);
        let xs = |time: f64| {
            let mut out = Vec::new();
            petals.frame(&kit, &anchor_list, time, &mut out);
            out.iter()
                .filter_map(|p| match p {
                    OrnamentPrim::Sprite { x, .. } => Some(*x),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let a = xs(2.0);
        let b = xs(3.0);
        assert!(!a.is_empty() && !b.is_empty(), "petals falling");
        assert_ne!(a, b, "positions drift over time");
    }
    #[test]
    fn shards_fly_outward() {
        let (kit, anchor_list) = kit(OrnamentKind::Shards, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("sh");
        let shards = Shards::build(&kit, &mut rng);
        let dist = |time: f64| {
            let mut out = Vec::new();
            shards.frame(&kit, &anchor_list, time, &mut out);
            out.iter()
                .filter_map(|p| match p {
                    OrnamentPrim::Sprite { x, y, .. } => Some(x.hypot(*y)),
                    _ => None,
                })
                .fold(0.0, f64::max)
        };
        assert!(dist(1.5) > dist(0.55), "rushing outward: {} → {}", dist(0.55), dist(1.5));
    }
    #[test]
    fn streaks_flicker_and_loop() {
        let (kit, anchor_list) = kit(OrnamentKind::Streaks, OrnamentPlacement::Behind);
        let mut rng = Rng::from_str("st");
        let streaks = Streaks::build(&kit, &mut rng);
        let mut out = Vec::new();
        streaks.frame(&kit, &anchor_list, 2.0, &mut out);
        assert!(!out.is_empty(), "streaks mid-flight");
        assert!(out.iter().all(|p| matches!(p, OrnamentPrim::Sprite { rotation, .. } if (*rotation - std::f64::consts::PI).abs() < 1e-9)), "heads down");
    }
    #[test]
    fn chevrons_step_upward() {
        let (kit, anchor_list) = kit(OrnamentKind::Chevrons, OrnamentPlacement::Around);
        let mut rng = Rng::from_str("ch");
        let chevrons = Chevrons::build(&kit, &mut rng);
        let mut out = Vec::new();
        chevrons.frame(&kit, &anchor_list, 1.5, &mut out);
        assert!(out.iter().any(|p| matches!(p, OrnamentPrim::Stroke { .. })), "chevron strokes");
    }
    #[test]
    fn around_box_walks_the_perimeter() {
        // Corners at u = 0, and proceeding clockwise.
        let (x0, y0) = around_box(0.0, 2.0, 1.0);
        assert_eq!((x0, y0), (-2.0, -1.0), "starts top-left");
        let (x1, _) = around_box(0.0001, 2.0, 1.0);
        assert!(x1 > x0, "moving right along the top");
        // Total perimeter fraction 1.0 returns to start.
        let (xa, ya) = around_box(0.999, 2.0, 1.0);
        assert!((xa - x0).abs() < 0.2 && (ya - y0).abs() < 0.2, "nearly home");
    }
    #[test]
    fn glints_run_the_box_once() {
        let (kit, anchor_list) = kit(OrnamentKind::Glints, OrnamentPlacement::Glyphs);
        let mut rng = Rng::from_str("gl");
        let glints = GlintsBuilder::build(&kit, &mut rng, 5.0);
        let mut during = Vec::new();
        glints.frame(&kit, &anchor_list, 1.2, &mut during);
        assert!(!during.is_empty(), "head running");
        let count_at = |time: f64| {
            let mut out = Vec::new();
            glints.frame(&kit, &anchor_list, time, &mut out);
            count_sprites(&out)
        };
        assert!(count_at(3.5) > 0, "corner stars remain after laps");
    }
    #[test]
    fn glints_circle_sites_off_glyph() {
        let (kit, anchor_list) = kit(OrnamentKind::Glints, OrnamentPlacement::Around);
        let mut rng = Rng::from_str("gl");
        let glints = GlintsBuilder::build(&kit, &mut rng, 5.0);
        let mut out = Vec::new();
        glints.frame(&kit, &anchor_list, 2.0, &mut out);
        assert!(count_sprites(&out) >= 4, "two runners with tails: {}", count_sprites(&out));
    }
}
