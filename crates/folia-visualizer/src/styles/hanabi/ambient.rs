// Original hanabi/mg/ambient.ts: the ambient layer (one per unit) — back: thin smoke, far
// twinkling stars, distant small fireworks; front: rising embers, foreground bokeh. Both draw
// in screen coordinates; every dot lives in its own parallax layer scrolling down with `rise`
// and wrapping seamlessly inside [-margin, height+margin), so any amount of rising never
// empties the frame. Distant bursts are seeded across the unit's whole timeline and reuse the
// burstPlan closed forms. Sprite pools drop out like in fireworks.rs.

use std::collections::HashMap;

use super::burst_plan::{BurstEnv, BurstPlan, SparkSprite, draw_bursts, plan_burst};
use super::color::HanabiPalette;
use super::mg_math::{GOLD, TAU, WHITE, clamp01, hash_string, hash01, mix_color, wrap};
use super::types::{BurstEvent, BurstKind, BurstSpec};
use crate::seed_hash::Rng;

/// Parallax factors per layer: far 0.2-0.6, foreground 1.2-1.5.
pub mod parallax {
    pub const STARS_NEAR: f64 = 0.42;
    pub const STARS_FAR: f64 = 0.2;
    pub const SMOKE: f64 = 0.3;
    pub const DISTANT: f64 = 0.55;
    pub const EMBERS: f64 = 1.25;
    pub const BOKEH: f64 = 1.45;
}

/// A dot's screen y in its parallax layer: y0 + rise x parallax + drift, wrapped inside
/// [-margin, height+margin) (swaps only happen offscreen).
pub fn parallax_y(y0: f64, rise: f64, parallax: f64, drift: f64, height: f64, margin: f64) -> f64 {
    wrap(y0 + rise * parallax + drift + margin, height + margin * 2.0) - margin
}

/// A distant small burst: the k-th shell's moment, position and spec (pure, seeded).
#[derive(Debug, Clone)]
pub struct DistantBurst {
    pub at: f64,
    pub x: f64,
    /// Vertical position inside the parallax layer (0..span).
    pub y0: f64,
    pub event: BurstEvent,
}

const DISTANT_KINDS: [BurstKind; 9] = [
    BurstKind::Kiku,
    BurstKind::Botan,
    BurstKind::Ring,
    BurstKind::Yanagi,
    BurstKind::Senrin,
    BurstKind::Kamuro,
    BurstKind::Strobe,
    BurstKind::Kiku,
    BurstKind::Botan,
];
pub const DISTANT_DURATION: f64 = 2.6;

pub fn distant_burst_at(seed: &str, k: i32, rate: f64, start_time: f64, width: f64, span: f64) -> DistantBurst {
    let salt = (hash_string(seed) % 9973) as f64;
    let h = |i: i32| hash01(k as f64 * 17.0 + i as f64, salt + 0.37);
    let at = start_time + (k as f64 + 0.1 + h(1) * 0.8) / rate;
    let kind = DISTANT_KINDS[(h(2) * DISTANT_KINDS.len() as f64).floor() as usize % DISTANT_KINDS.len()];
    let x = width * (0.06 + h(3) * 0.88);
    let y0 = span * h(4);
    DistantBurst {
        at,
        x,
        y0,
        event: BurstEvent {
            x,
            y: 0.0,
            at,
            seed: format!("{seed}:distant:{k}"),
            instance: super::types::next_burst_instance(),
            scale: 1.0,
            squash: 0.35 + h(6) * 0.65,
            rotation: (h(7) - 0.5) * 0.8,
            spec: BurstSpec {
                kind,
                count: 26 + (h(5) * 20.0).floor() as u32,
                radius: 0.045 + h(8) * 0.045,
                duration: DISTANT_DURATION * (0.75 + h(9) * 0.25),
                colors: vec![(h(10) * 5.0).floor() as u32, (h(11) * 5.0).floor() as u32, (h(12) * 5.0).floor() as u32],
                trail: 0.3 + h(13) * 0.4,
                twinkle: h(14) * 0.6,
            },
        },
    }
}

/// The range of distant shells possibly burning at time, [first, last] (inclusive; empty when
/// first > last).
pub fn distant_range(time: f64, rate: f64, start_time: f64, end_time: f64) -> (i32, i32) {
    if rate <= 0.0 {
        return (0, -1);
    }
    let count = ((end_time - start_time) * rate).floor().max(0.0) as i32;
    let first = (((time - DISTANT_DURATION - start_time) * rate).floor() as i32 - 1).max(0);
    let last = (count - 1).min(((time - start_time) * rate).floor() as i32);
    (first, last)
}

/// One ambient dot's fixed parameters.
#[derive(Debug, Clone, Copy)]
struct Dot {
    x: f64,
    y0: f64,
    size: f64,
    alpha: f64,
    parallax: f64,
    speed: f64,
    freq: f64,
    phase: f64,
    sway: f64,
    tint: u32,
    bright: bool,
}

/// What kind of sprite a dot uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmbientTexture {
    Dot,
    Glow,
    Star4,
}

/// A placed ambient sprite for one frame.
#[derive(Debug, Clone, Copy)]
pub struct AmbientSprite {
    pub texture: AmbientTexture,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub alpha: f64,
    pub tint: u32,
    /// Smoke and bokeh and embers draw in the front/back layers — the GPU keeps the order.
    pub front: bool,
}

fn tinted_spark(palette: &HanabiPalette, i: usize) -> u32 {
    if palette.sparks.is_empty() { WHITE } else { palette.sparks[i % palette.sparks.len()] }
}

pub struct Ambient {
    width: f64,
    height: f64,
    margin: f64,
    span: f64,
    stars: Vec<Dot>,
    smoke: Vec<Dot>,
    embers: Vec<Dot>,
    bokeh: Vec<Dot>,
    distant_max: usize,
    distant_plans: HashMap<i32, (DistantBurst, BurstPlan)>,
    seed: String,
    distant_rate: f64,
    start_time: f64,
    end_time: f64,
    palette: HanabiPalette,
    amount: f64,
}

pub struct AmbientOptions<'a> {
    pub width: f64,
    pub height: f64,
    pub palette: &'a HanabiPalette,
    pub density: f64,
    pub seed: &'a str,
    /// Distant shells per second across the unit (0 disables).
    pub distant_rate: f64,
    pub start_time: f64,
    pub end_time: f64,
}

impl Ambient {
    pub fn new(options: &AmbientOptions) -> Ambient {
        let (width, height, palette) = (options.width, options.height, options.palette);
        let unit = width.min(height);
        let density = options.density.clamp(0.0, 2.0);
        let mut rng = Rng::from_str(&format!("{}:ambient", options.seed));
        let margin = unit * 0.36;
        let span = height + margin * 2.0;

        let star_tint = mix_color(WHITE, palette.glow, 0.25);
        let stars = (0..(110.0 * density).round() as usize)
            .map(|_| {
                let bright = rng.next() < 0.08;
                let depth = rng.next();
                Dot {
                    x: rng.next() * width,
                    y0: rng.next() * span,
                    size: unit * if bright { 0.012 + rng.next() * 0.01 } else { 0.002 + rng.next() * 0.004 },
                    alpha: if bright { 0.7 } else { 0.2 + rng.next() * 0.55 },
                    parallax: parallax::STARS_FAR + depth * (parallax::STARS_NEAR - parallax::STARS_FAR),
                    speed: 0.0,
                    freq: 0.15 + rng.next() * 0.7,
                    phase: rng.next() * TAU,
                    sway: 0.0,
                    tint: if bright { mix_color(WHITE, palette.glow, 0.4) } else { star_tint },
                    bright,
                }
            })
            .collect();
        // Thin smoke: large (0.6-1.1 units) and very faint; the original crops the glow texture
        // to its middle 80% (the rim contributes less than 1/255 at these alphas) — the crop is
        // a GPU sampling detail, the sprite carries the shrunken size.
        let smoke = (0..(5.0 * density.min(1.5)).round() as usize)
            .map(|i| Dot {
                x: width * (0.1 + rng.next() * 0.8),
                y0: rng.next() * span,
                size: unit * (0.6 + rng.next() * 0.5) * 0.8,
                alpha: 0.035 + rng.next() * 0.035,
                parallax: parallax::SMOKE,
                speed: 0.0,
                freq: 0.03 + rng.next() * 0.04,
                phase: rng.next() * TAU,
                sway: unit * (0.05 + rng.next() * 0.08),
                tint: mix_color(tinted_spark(palette, i), 0x9aa0b4, 0.6),
                bright: false,
            })
            .collect();
        let embers = (0..(40.0 * density).round() as usize)
            .map(|i| Dot {
                x: rng.next() * width,
                y0: rng.next() * span,
                // The glow texture's bright core is only a third: 3-7px embers on screen.
                size: unit * (0.012 + rng.next() * 0.016),
                alpha: 0.55 + rng.next() * 0.45,
                parallax: parallax::EMBERS + rng.next() * 0.1,
                speed: unit * (0.05 + rng.next() * 0.12),
                freq: 0.4 + rng.next() * 0.9,
                phase: rng.next() * TAU,
                sway: unit * (0.008 + rng.next() * 0.02),
                tint: mix_color(GOLD, tinted_spark(palette, i), 0.3),
                bright: false,
            })
            .collect();
        let bokeh = (0..(6.0 * density).round() as usize)
            .map(|i| Dot {
                x: rng.next() * width,
                y0: rng.next() * span,
                size: unit * (0.08 + rng.next() * 0.1),
                alpha: 0.06 + rng.next() * 0.08,
                parallax: parallax::BOKEH,
                speed: unit * (0.01 + rng.next() * 0.02),
                freq: 0.1 + rng.next() * 0.2,
                phase: rng.next() * TAU,
                sway: unit * 0.02,
                tint: tinted_spark(palette, i + 2),
                bright: false,
            })
            .collect();

        Ambient {
            width,
            height,
            margin,
            span,
            stars,
            smoke,
            embers,
            bokeh,
            distant_max: (240.0 * density.min(1.5)).round() as usize,
            distant_plans: HashMap::new(),
            seed: options.seed.to_owned(),
            distant_rate: options.distant_rate,
            start_time: options.start_time,
            end_time: options.end_time,
            palette: palette.clone(),
            amount: density.min(1.5),
        }
    }

    fn place(
        &self,
        out: &mut Vec<AmbientSprite>,
        dot: &Dot,
        x: f64,
        y: f64,
        size: f64,
        alpha: f64,
        texture: AmbientTexture,
        front: bool,
    ) {
        if alpha <= 0.004 || y <= -size || y >= self.height + size {
            return;
        }
        out.push(AmbientSprite { texture, x, y, size, alpha: alpha.min(1.0), tint: dot.tint, front });
    }

    /// One frame: back-layer sprites first, then the distant bursts, then the front layer.
    /// `rise` is the unit's parallax scroll in px.
    pub fn update(&mut self, time: f64, rise: f64) -> (Vec<AmbientSprite>, Vec<SparkSprite>, Vec<AmbientSprite>) {
        let mut star_sprites: Vec<AmbientSprite> = Vec::new();
        let mut smoke_sprites: Vec<AmbientSprite> = Vec::new();
        let mut ember_sprites: Vec<AmbientSprite> = Vec::new();
        let mut bokeh_sprites: Vec<AmbientSprite> = Vec::new();
        for dot in &self.stars {
            let y = parallax_y(dot.y0, rise, dot.parallax, 0.0, self.height, self.margin);
            let twinkle = 0.55 + 0.45 * (time * dot.freq * TAU + dot.phase).sin();
            let texture = if dot.bright { AmbientTexture::Star4 } else { AmbientTexture::Dot };
            self.place(
                &mut star_sprites,
                dot,
                dot.x,
                y,
                dot.size * (0.85 + 0.3 * twinkle),
                dot.alpha * twinkle,
                texture,
                false,
            );
        }
        let unit = self.width.min(self.height);
        for dot in &self.smoke {
            let y = parallax_y(dot.y0, rise, dot.parallax, -time * unit * 0.01, self.height, self.margin);
            let x = dot.x + (time * dot.freq * TAU + dot.phase).sin() * dot.sway;
            self.place(
                &mut smoke_sprites,
                dot,
                x,
                y,
                dot.size * (1.0 + 0.1 * (time * 0.2 + dot.phase).sin()),
                dot.alpha,
                AmbientTexture::Glow,
                false,
            );
        }
        for dot in &self.embers {
            let y = parallax_y(dot.y0, rise, dot.parallax, -time * dot.speed, self.height, self.margin);
            let x = dot.x + (time * dot.freq * TAU + dot.phase).sin() * dot.sway;
            let flicker = if hash01((time * 14.0 + dot.phase * 10.0).floor(), dot.phase) < 0.25 { 0.35 } else { 1.0 };
            // Dimmer higher up: drifting embers burning out.
            let fade = 0.35 + 0.65 * clamp01(y / self.height);
            self.place(
                &mut ember_sprites,
                dot,
                x,
                y,
                dot.size * (0.8 + 0.4 * flicker),
                dot.alpha * flicker * fade,
                AmbientTexture::Glow,
                true,
            );
        }
        for dot in &self.bokeh {
            let y = parallax_y(dot.y0, rise, dot.parallax, -time * dot.speed, self.height, self.margin);
            let x = dot.x + (time * dot.freq * TAU + dot.phase).sin() * dot.sway;
            self.place(
                &mut bokeh_sprites,
                dot,
                x,
                y,
                dot.size,
                dot.alpha * (0.8 + 0.2 * (time * 0.5 + dot.phase).sin()),
                AmbientTexture::Glow,
                true,
            );
        }

        // Distant small bursts: planned on demand, dimmed, drawn into their own budget.
        let mut distant: Vec<SparkSprite> = Vec::new();
        if self.distant_rate > 0.0 && self.distant_max > 0 {
            let (first, last) = distant_range(time, self.distant_rate, self.start_time, self.end_time);
            self.distant_plans.retain(|key, _| *key >= first && *key <= last);
            for k in first..=last {
                if !self.distant_plans.contains_key(&k) {
                    let burst =
                        distant_burst_at(&self.seed, k, self.distant_rate, self.start_time, self.width, self.span);
                    let plan = plan_burst(&burst.event, &self.palette, BurstEnv { unit, amount: self.amount });
                    self.distant_plans.insert(k, (burst, plan));
                }
                let Some((burst, plan)) = self.distant_plans.get(&k) else { continue };
                if time < plan.at || time > plan.end {
                    continue;
                }
                let offset_y = parallax_y(burst.y0, rise, parallax::DISTANT, 0.0, self.height, self.margin);
                let budget = self.distant_max.saturating_sub(distant.len());
                let mut sprites = draw_bursts(std::slice::from_ref(plan), time, budget);
                for sprite in &mut sprites {
                    sprite.y += offset_y;
                    sprite.alpha *= 0.6;
                }
                distant.extend(sprites);
            }
        }
        // The original container order is smoke, stars, distant shells, then — above the
        // shots — bokeh and embers. Keep those layers separate instead of flattening them.
        let mut back = smoke_sprites;
        back.extend(star_sprites);
        let mut front = bokeh_sprites;
        front.extend(ember_sprites);
        (back, distant, front)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::color::{ColorMode, resolve_palette};
    use crate::styles::hanabi::types::PaletteRole;

    fn palette() -> HanabiPalette {
        resolve_palette(PaletteRole::Night, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Vivid)
    }

    fn options<'a>(palette: &'a HanabiPalette) -> AmbientOptions<'a> {
        AmbientOptions {
            width: 1280.0,
            height: 720.0,
            palette,
            density: 1.0,
            seed: "42",
            distant_rate: 0.2,
            start_time: 0.0,
            end_time: 60.0,
        }
    }

    #[test]
    fn parallax_wraps_inside_the_margin_band() {
        for rise in [0.0, 100.0, 1000.0, 5000.0] {
            let y = parallax_y(50.0, rise, 0.42, 0.0, 720.0, 260.0);
            assert!((-260.0..980.0).contains(&y), "wrapped: {y} at rise {rise}");
        }
        // Continuity: nearby rises give nearby positions (modulo the wrap).
        let a = parallax_y(50.0, 100.0, 0.42, 0.0, 720.0, 260.0);
        let b = parallax_y(50.0, 100.1, 0.42, 0.0, 720.0, 260.0);
        assert!((a - b).abs() < 1.0, "continuous");
    }

    #[test]
    fn distant_shells_are_deterministic_and_bounded() {
        let a = distant_burst_at("7", 3, 0.2, 0.0, 1280.0, 1000.0);
        let b = distant_burst_at("7", 3, 0.2, 0.0, 1280.0, 1000.0);
        assert_eq!(a.at, b.at);
        assert!((0.06 * 1280.0..0.94 * 1280.0).contains(&a.x), "inside the width");
        assert!(a.event.spec.duration <= DISTANT_DURATION, "duration bounded");
        // Shells ordered in time.
        let later = distant_burst_at("7", 4, 0.2, 0.0, 1280.0, 1000.0);
        assert!(later.at > a.at, "k+1 fires after k");
    }

    #[test]
    fn distant_range_tracks_time() {
        let (first, last) = distant_range(10.0, 0.2, 0.0, 60.0);
        assert!(first <= last, "non-empty mid-timeline: {first}..{last}");
        let (first, last) = distant_range(10.0, 0.0, 0.0, 60.0);
        assert!(first > last, "empty when rate is zero");
    }

    #[test]
    fn frame_has_stars_smoke_embers() {
        let mut ambient = Ambient::new(&options(&palette()));
        let (back, _, front) = ambient.update(10.0, 0.0);
        assert!(back.len() > 50, "a full sky: {}", back.len());
        assert!(!front.is_empty(), "front layer populated");
        assert!(back.iter().all(|s| !s.front), "back vector carries the back layer");
        assert!(front.iter().all(|s| s.front), "front vector carries the front layer");
    }

    #[test]
    fn distant_bursts_burn_in_the_frame() {
        let mut ambient = Ambient::new(&options(&palette()));
        // Find a time when a shell is mid-burn.
        let mut found = false;
        for step in 0..600 {
            let time = step as f64 * 0.1;
            let (_, distant, _) = ambient.update(time, 0.0);
            if !distant.is_empty() {
                found = true;
                // Distant sprites are dimmed.
                assert!(distant.iter().all(|s| s.alpha <= 0.61), "dimmed to 60%");
                break;
            }
        }
        assert!(found, "some shell burns across 60s at 0.2/s");
    }

    #[test]
    fn seek_stable_frames() {
        let mut ambient = Ambient::new(&options(&palette()));
        let a: Vec<i32> =
            ambient.update(15.0, 100.0).0.iter().map(|s| (s.x * 10.0) as i32 + (s.y * 10.0) as i32).collect();
        ambient.update(3.0, 40.0);
        let b: Vec<i32> =
            ambient.update(15.0, 100.0).0.iter().map(|s| (s.x * 10.0) as i32 + (s.y * 10.0) as i32).collect();
        assert_eq!(a, b, "same inputs, same sky");
    }
}
