// Original hanabi/mg/ornamentKit.ts: the ornaments' shared base — placement modes resolving
// into "sites" (static points or glyph-following), colour picking, counts by density, enter /
// exit progress. The pixi object management (sprites, graphics contexts, render groups) has no
// counterpart here: builders emit per-frame mesh data like the text blocks do.

use super::color::HanabiPalette;
use super::types::{OrnamentColor, OrnamentPlacement, OrnamentSpec};
use crate::seed_hash::Rng;

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// One ornament site: centre, half extents, outward direction; glyph >= 0 follows that glyph
/// every frame.
#[derive(Debug, Clone, Copy)]
pub struct Site {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub angle: f64,
    pub glyph: i32,
    /// The site's enter moment (glyph-following sites = when the glyph starts being sung).
    pub start: f64,
    /// around: scatter avoids the glyph group itself.
    pub hollow: bool,
}

/// A non-blank glyph at rest.
#[derive(Debug, Clone, Copy)]
pub struct GlyphInfo {
    pub index: usize,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub sung_at: f64,
    pub sung_end: f64,
    pub landed_at: f64,
}

/// Live site resolution.
#[derive(Debug, Clone, Copy)]
pub struct SitePos {
    pub x: f64,
    pub y: f64,
    /// The followed glyph's visibility (1 for static sites).
    pub alpha: f64,
    pub size: f64,
}

/// Static ornament context — everything resolvable at construction.
pub struct Kit {
    pub spec: OrnamentSpec,
    /// Enter start (enterAt + delay) and the fully-exited moment.
    pub start: f64,
    pub end: f64,
    /// Reference size: the median rest glyph size (already multiplied by spec.scale).
    pub size: f64,
    pub glyphs: Vec<GlyphInfo>,
    pub vertical: bool,
    /// The glyph group bounds centre and half extents.
    pub cx: f64,
    pub cy: f64,
    pub hw: f64,
    pub hh: f64,
    pub exit_at: f64,
    exit_span: f64,
    factor: f64,
    pub screen_width: f64,
    pub screen_height: f64,
    /// Sung times sorted for lastSung.
    sung: Vec<f64>,
    palette: KitPalette,
    /// Base size before scaling (scatter ranges).
    base: f64,
}

/// The palette slices ornaments pick from, as hex ints.
#[derive(Clone)]
pub struct KitPalette {
    pub sparks: Vec<u32>,
    pub blocks: Vec<u32>,
    pub paper: u32,
    pub glow: u32,
    pub accent: u32,
}

impl From<&HanabiPalette> for KitPalette {
    fn from(palette: &HanabiPalette) -> Self {
        KitPalette {
            sparks: palette.sparks.clone(),
            blocks: palette.blocks.clone(),
            paper: palette.paper,
            glow: palette.glow,
            accent: palette.accent,
        }
    }
}

/// The anchors interface the kit needs — one frame of glyph positions.
#[derive(Debug, Clone, Copy)]
pub struct AnchorFrame {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub alpha: f64,
    pub blank: bool,
    pub sung_at: f64,
    pub sung_end: f64,
    pub landed_at: f64,
}

pub struct KitInput<'a> {
    pub spec: &'a OrnamentSpec,
    pub enter_at: f64,
    pub exit_at: f64,
    pub exit_duration: f64,
    /// The text bounds in the text view's local coordinates.
    pub bounds: (f64, f64, f64, f64),
    /// Anchors at rest: first sampled at enterAt, then re-sampled after everything landed.
    pub anchors_rest: &'a [AnchorFrame],
    /// tuning.ornament amount multiplier.
    pub amount: f64,
    pub width: f64,
    pub height: f64,
    pub palette: &'a HanabiPalette,
}

impl Kit {
    pub fn build(input: &KitInput) -> Kit {
        let spec = input.spec;
        let start = input.enter_at + spec.delay;
        let end = input.exit_at + input.exit_duration.max(0.0);
        let b = input.bounds;
        let cx = b.0 + b.2 / 2.0;
        let cy = b.1 + b.3 / 2.0;
        let hw = (b.2 / 2.0).max(1.0);
        let hh = (b.3 / 2.0).max(1.0);

        let glyphs: Vec<GlyphInfo> = input
            .anchors_rest
            .iter()
            .enumerate()
            .filter(|(_, anchor)| !anchor.blank)
            .map(|(index, anchor)| GlyphInfo {
                index,
                x: anchor.x,
                y: anchor.y,
                size: anchor.size,
                sung_at: anchor.sung_at,
                sung_end: anchor.sung_end,
                landed_at: anchor.landed_at,
            })
            .collect();
        let mut sizes: Vec<f64> = glyphs.iter().map(|g| g.size).collect();
        sizes.sort_by(f64::total_cmp);
        let base = if !sizes.is_empty() {
            sizes[sizes.len() / 2]
        } else {
            (hw.min(hh) * 0.8)
                .max(12.0)
                .max(input.width.min(input.height) * 0.06)
                .min((hw.min(hh) * 0.8).max(12.0).max(input.width.min(input.height) * 0.06))
        };
        // The original: max(12, min(hw, hh) * 0.8, min(width, height) * 0.06) — pick the
        // largest of the three when no glyphs exist.
        let base = if sizes.is_empty() {
            12.0f64.max(hw.min(hh) * 0.8).max(input.width.min(input.height) * 0.06)
        } else {
            base
        };
        let size = base * spec.scale.max(0.1);
        let mut vertical = false;
        if glyphs.len() > 1 {
            let xs: Vec<f64> = glyphs.iter().map(|g| g.x).collect();
            let ys: Vec<f64> = glyphs.iter().map(|g| g.y).collect();
            let span = |v: &[f64]| {
                v.iter().copied().fold(f64::NEG_INFINITY, f64::max) - v.iter().copied().fold(f64::INFINITY, f64::min)
            };
            vertical = span(&ys) > span(&xs) * 1.3;
        }
        let mut sung: Vec<f64> = glyphs.iter().map(|g| g.sung_at).collect();
        sung.sort_by(f64::total_cmp);

        let factor = input.amount.max(0.0) * (0.35 + 0.9 * clamp01(spec.density));
        Kit {
            spec: spec.clone(),
            start,
            end,
            size,
            glyphs,
            vertical,
            cx,
            cy,
            hw,
            hh,
            exit_at: input.exit_at,
            exit_span: input.exit_duration.max(0.05),
            factor,
            screen_width: input.width,
            screen_height: input.height,
            sung,
            palette: KitPalette::from(input.palette),
            base,
        }
    }

    /// base x density x amount multiplier (at least min; zero when the multiplier is zero).
    pub fn count(&self, base_count: f64, min: usize) -> usize {
        if self.factor <= 0.0 { 0 } else { (base_count * self.factor).round().max(min as f64) as usize }
    }

    /// The ornament colour by spec.color role, cycled by index.
    pub fn color(&self, i: i32) -> u32 {
        let pick = |list: &[u32], fallback: u32| {
            if list.is_empty() {
                fallback
            } else {
                list[((i % list.len() as i32) + list.len() as i32) as usize % list.len()]
            }
        };
        match self.spec.color {
            OrnamentColor::Spark => pick(&self.palette.sparks, self.palette.accent),
            OrnamentColor::Block => pick(&self.palette.blocks, self.palette.accent),
            OrnamentColor::Paper => self.palette.paper,
            OrnamentColor::Glow => self.palette.glow,
            OrnamentColor::Accent => self.palette.accent,
        }
    }

    /// Sites by placement; mode selects single vs scatter behaviour, maxGlyphSites caps the
    /// glyph-following sites (evenly chosen across the line).
    pub fn sites(&self, scatter_mode: bool, max_glyph_sites: usize) -> Vec<Site> {
        let make = |x: f64, y: f64, w: f64, h: f64, angle: f64, glyph: i32, start: f64, hollow: bool| Site {
            x,
            y,
            w,
            h,
            angle,
            glyph,
            start,
            hollow,
        };
        let pad = self.base * 0.35;
        let start = self.start;
        match self.spec.placement {
            OrnamentPlacement::Behind => {
                vec![make(self.cx, self.cy, self.hw, self.hh, -std::f64::consts::FRAC_PI_2, -1, start, false)]
            }
            OrnamentPlacement::Around => vec![make(
                self.cx,
                self.cy,
                self.hw + pad,
                self.hh + pad,
                -std::f64::consts::FRAC_PI_2,
                -1,
                start,
                scatter_mode,
            )],
            OrnamentPlacement::Corners => [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .iter()
                .enumerate()
                .map(|(k, (sx, sy))| {
                    make(
                        self.cx + sx * (self.hw + pad * 0.6),
                        self.cy + sy * (self.hh + pad * 0.6),
                        self.base * 0.6,
                        self.base * 0.6,
                        sy.atan2(*sx),
                        -1,
                        start + k as f64 * 0.07,
                        false,
                    )
                })
                .collect(),
            OrnamentPlacement::LineStart => vec![if self.vertical {
                make(
                    self.cx,
                    self.cy - self.hh - pad,
                    self.base * 0.7,
                    self.base * 0.7,
                    -std::f64::consts::FRAC_PI_2,
                    -1,
                    start,
                    false,
                )
            } else {
                make(
                    self.cx - self.hw - pad,
                    self.cy,
                    self.base * 0.7,
                    self.base * 0.7,
                    std::f64::consts::PI,
                    -1,
                    start,
                    false,
                )
            }],
            OrnamentPlacement::LineEnd => vec![if self.vertical {
                make(
                    self.cx,
                    self.cy + self.hh + pad,
                    self.base * 0.7,
                    self.base * 0.7,
                    std::f64::consts::FRAC_PI_2,
                    -1,
                    start,
                    false,
                )
            } else {
                make(self.cx + self.hw + pad, self.cy, self.base * 0.7, self.base * 0.7, 0.0, -1, start, false)
            }],
            OrnamentPlacement::Screen => vec![make(
                0.0,
                0.0,
                self.screen_width * 0.55,
                self.screen_height * 0.55,
                -std::f64::consts::FRAC_PI_2,
                -1,
                start,
                false,
            )],
            OrnamentPlacement::Glyphs => {
                if self.glyphs.is_empty() {
                    return vec![make(
                        self.cx,
                        self.cy,
                        self.hw,
                        self.hh,
                        -std::f64::consts::FRAC_PI_2,
                        -1,
                        start,
                        false,
                    )];
                }
                let limit = self.glyphs.len().min(max_glyph_sites).max(1);
                let mut chosen = Vec::new();
                for i in 0..limit {
                    let glyph =
                        self.glyphs[((i as f64 + 0.5) * self.glyphs.len() as f64 / limit as f64).floor() as usize];
                    chosen.push(make(
                        glyph.x,
                        glyph.y,
                        glyph.size * 0.55,
                        glyph.size * 0.55,
                        -std::f64::consts::FRAC_PI_2,
                        glyph.index as i32,
                        start.max(glyph.sung_at),
                        false,
                    ));
                }
                chosen
            }
        }
    }

    /// Resolve a site at a frame: glyph-following sites track the anchor, static sites rest.
    pub fn pos(&self, site: &Site, anchors: &[AnchorFrame]) -> SitePos {
        if site.glyph >= 0 {
            if let Some(anchor) = anchors.get(site.glyph as usize) {
                return SitePos { x: anchor.x, y: anchor.y, alpha: anchor.alpha, size: anchor.size };
            }
        }
        SitePos { x: site.x, y: site.y, alpha: 1.0, size: site.w.max(site.h) }
    }

    /// Exit progress 0..1 (stagger seconds lets different pieces offset).
    pub fn exit(&self, time: f64, stagger: f64) -> f64 {
        clamp01((time - self.exit_at - stagger) / (self.exit_span - stagger).max(0.05))
    }

    /// A scatter offset relative to the site centre. hollow sites land outside the glyph
    /// group's box.
    pub fn scatter(&self, site: &Site, rng: &mut Rng) -> (f64, f64) {
        if !site.hollow {
            return ((rng.next() * 2.0 - 1.0) * site.w, (rng.next() * 2.0 - 1.0) * site.h);
        }
        // around: land in the ring outside the bounds.
        let ow = site.w + self.base * 1.3;
        let oh = site.h + self.base * 1.0;
        for _ in 0..12 {
            let x = (rng.next() * 2.0 - 1.0) * ow;
            let y = (rng.next() * 2.0 - 1.0) * oh;
            if x.abs() > site.w || y.abs() > site.h {
                return (x, y);
            }
        }
        let a = rng.next() * std::f64::consts::PI * 2.0;
        (a.cos() * ow, a.sin() * oh)
    }

    /// The most recent glyph sung before time (-inf when none).
    pub fn last_sung(&self, time: f64) -> f64 {
        let mut result = f64::NEG_INFINITY;
        for at in &self.sung {
            if *at > time {
                break;
            }
            result = *at;
        }
        result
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

    fn spec(placement: OrnamentPlacement) -> OrnamentSpec {
        OrnamentSpec {
            kind: super::super::types::OrnamentKind::Ring,
            placement,
            color: OrnamentColor::Accent,
            density: 0.7,
            scale: 1.0,
            delay: 0.0,
            layer: super::super::types::OrnamentLayer::Front,
        }
    }

    fn anchors() -> Vec<AnchorFrame> {
        // Ten glyphs in a horizontal row.
        (0..10)
            .map(|i| AnchorFrame {
                x: i as f64 * 40.0 - 180.0,
                y: 0.0,
                size: 32.0,
                alpha: 1.0,
                blank: false,
                sung_at: 1.0 + i as f64 * 0.2,
                sung_end: 1.2 + i as f64 * 0.2,
                landed_at: 0.8,
            })
            .collect()
    }

    fn kit(placement: OrnamentPlacement) -> (Kit, Vec<AnchorFrame>) {
        let anchor_list = anchors();
        let input = KitInput {
            spec: &spec(placement),
            enter_at: 0.5,
            exit_at: 4.0,
            exit_duration: 0.6,
            bounds: (-200.0, -30.0, 400.0, 60.0),
            anchors_rest: &anchor_list,
            amount: 1.0,
            width: 1280.0,
            height: 720.0,
            palette: &palette(),
        };
        (Kit::build(&input), anchor_list)
    }

    #[test]
    fn glyph_sites_follow_evenly_chosen_glyphs() {
        let (kit, _) = kit(OrnamentPlacement::Glyphs);
        let sites = kit.sites(false, 4);
        assert_eq!(sites.len(), 4, "capped at maxGlyphSites");
        assert!(sites.iter().all(|site| site.glyph >= 0), "all follow glyphs");
        // Evenly spread across 10 glyphs.
        let indices: Vec<i32> = sites.iter().map(|site| site.glyph).collect();
        assert!(indices.windows(2).all(|pair| pair[1] > pair[0]), "strictly increasing: {indices:?}");
    }

    #[test]
    fn glyph_site_start_is_the_sung_time() {
        let (kit, _) = kit(OrnamentPlacement::Glyphs);
        let sites = kit.sites(false, 10);
        for site in &sites {
            let glyph_index = site.glyph as usize;
            let expected = (1.0 + glyph_index as f64 * 0.2).max(kit.start);
            assert!((site.start - expected).abs() < 1e-9, "starts when sung: {} vs {expected}", site.start);
        }
    }

    #[test]
    fn behind_and_around_centre_on_the_bounds() {
        let (kit, _) = kit(OrnamentPlacement::Behind);
        let sites = kit.sites(false, 4);
        assert_eq!(sites.len(), 1);
        assert_eq!((sites[0].x, sites[0].y), (0.0, 0.0), "centre of the test bounds");
    }

    #[test]
    fn corners_fan_out_staggered() {
        let (kit, _) = kit(OrnamentPlacement::Corners);
        let sites = kit.sites(false, 4);
        assert_eq!(sites.len(), 4);
        assert!(sites[1].start > sites[0].start, "staggered entry");
    }

    #[test]
    fn count_scales_with_density_and_amount() {
        let (kit, _) = kit(OrnamentPlacement::Glyphs);
        let n = kit.count(10.0, 1);
        assert!(n >= 1, "at least min");
        // factor = 1.0 * (0.35 + 0.9*0.7) = 0.98 → ~10.
        assert!((n as f64 - 9.8).abs() <= 1.0, "scaled: {n}");
    }

    #[test]
    fn colors_cycle_the_spark_list() {
        let (kit, _) = kit(OrnamentPlacement::Glyphs);
        let mut spec_kit_spec = kit.spec.clone();
        spec_kit_spec.color = OrnamentColor::Spark;
        let input = KitInput {
            spec: &spec_kit_spec,
            enter_at: 0.5,
            exit_at: 4.0,
            exit_duration: 0.6,
            bounds: (-200.0, -30.0, 400.0, 60.0),
            anchors_rest: &anchors(),
            amount: 1.0,
            width: 1280.0,
            height: 720.0,
            palette: &palette(),
        };
        let spark_kit = Kit::build(&input);
        let c0 = spark_kit.color(0);
        let palette = palette();
        assert_eq!(c0, palette.sparks[0], "first spark");
        let cycled = spark_kit.color(palette.sparks.len() as i32);
        assert_eq!(cycled, palette.sparks[0], "cycles around");
    }

    #[test]
    fn exit_progress_clamps() {
        let (kit, _) = kit(OrnamentPlacement::Glyphs);
        assert_eq!(kit.exit(3.0, 0.0), 0.0, "before the exit");
        assert_eq!(kit.exit(5.0, 0.0), 1.0, "after");
        let mid = kit.exit(4.3, 0.0);
        assert!((0.0..1.0).contains(&mid), "mid-exit: {mid}");
    }

    #[test]
    fn scatter_hollow_avoids_the_centre() {
        let (kit, _) = kit(OrnamentPlacement::Around);
        let sites = kit.sites(true, 4);
        assert!(sites[0].hollow, "around scatter is hollow");
        let mut rng = Rng::from_str("test");
        for _ in 0..20 {
            let (x, y) = kit.scatter(&sites[0], &mut rng);
            assert!(x.abs() > sites[0].w || y.abs() > sites[0].h, "outside the bounds: ({x}, {y})");
        }
    }

    #[test]
    fn pos_follows_anchor_frames() {
        let (kit, anchor_list) = kit(OrnamentPlacement::Glyphs);
        let sites = kit.sites(false, 10);
        let site = sites[0];
        let pos = kit.pos(&site, &anchor_list);
        let glyph_index = site.glyph as usize;
        assert_eq!(pos.x, anchor_list[glyph_index].x, "follows the anchor");
        let static_site = Site { x: 5.0, y: 6.0, w: 10.0, h: 8.0, angle: 0.0, glyph: -1, start: 0.0, hollow: false };
        let pos = kit.pos(&static_site, &anchor_list);
        assert_eq!((pos.x, pos.y), (5.0, 6.0), "static sites rest");
    }
}
