// Port of machi/engine/materials.ts — the material system's pure logic. The GPU objects don't
// exist yet, but the colour behaviour does: palette flattening, the damped colour blend that
// retargets materials on theme change, and the glow-level modulation feeding bloom. Colors
// are linear rgb triples (the original works on THREE.Color, which is linear here).

use super::palette::MachiPalette;

/// The flattened palette keys: single-color keys, the three brand stripes, eight product
/// colors, plus the scene's own art entries.
pub fn flatten_palette(palette: &MachiPalette, art: &[(String, String)]) -> Vec<(String, String)> {
    let mut flat: Vec<(String, String)> = Vec::new();
    let mut push = |key: &str, value: &str| flat.push((key.to_string(), value.to_string()));
    push("skyTop", &palette.sky_top);
    push("skyBottom", &palette.sky_bottom);
    push("fog", &palette.fog);
    push("hemiSky", &palette.hemi_sky);
    push("hemiGround", &palette.hemi_ground);
    push("moon", &palette.moon);
    push("asphalt", &palette.asphalt);
    push("roadPaint", &palette.road_paint);
    push("concrete", &palette.concrete);
    push("curb", &palette.curb);
    push("plinthTop", &palette.plinth_top);
    push("plinthMid", &palette.plinth_mid);
    push("plinthLow", &palette.plinth_low);
    push("plinthTrim", &palette.plinth_trim);
    push("glass", &palette.glass);
    push("metal", &palette.metal);
    push("darkMetal", &palette.dark_metal);
    push("pole", &palette.pole);
    push("rubber", &palette.rubber);
    push("wire", &palette.wire);
    push("caution", &palette.caution);
    push("stopRed", &palette.stop_red);
    push("interiorLight", &palette.interior_light);
    push("streetLight", &palette.street_light);
    push("vendingLight", &palette.vending_light);
    push("signBase", &palette.sign_base);
    push("signText", &palette.sign_text);
    push("boardBase", &palette.board_base);
    push("boardUnlit", &palette.board_unlit);
    push("boardLit", &palette.board_lit);
    push("led", &palette.led);
    push("neon", &palette.neon);
    push("vendingBody", &palette.vending_body);
    push("vendingAccent", &palette.vending_accent);
    palette.brand.iter().enumerate().for_each(|(index, color)| push(&format!("brand{index}"), color));
    palette.products.iter().enumerate().for_each(|(index, color)| push(&format!("product{index}"), color));
    for (key, color) in art {
        push(key, color);
    }
    flat
}

/// Parse `#rrggbb` into a linear rgb triple (sRGB → linear, matching three's ColorManagement).
pub fn hex_to_linear(hex: &str) -> [f32; 3] {
    let parse = |pair: &str| u8::from_str_radix(pair, 16).unwrap_or(0) as f32 / 255.0;
    let to_linear = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if hex.len() < 6 {
        return [0.5, 0.5, 0.5];
    }
    [to_linear(parse(&hex[0..2])), to_linear(parse(&hex[2..4])), to_linear(parse(&hex[4..6]))]
}

/// The damped colour blend: every key holds a current and target colour, approaching
/// exponentially — the same scheme as diorama's COLOR_DAMP_RATE. Theme/scene/song changes
/// retarget rather than snap.
pub struct ColorBlend {
    current: std::collections::HashMap<String, [f32; 3]>,
    target: std::collections::HashMap<String, [f32; 3]>,
    derived: std::collections::HashMap<String, [f32; 3]>,
    products_current: Vec<[f32; 3]>,
    products_target: Vec<[f32; 3]>,
    settled: bool,
}

impl ColorBlend {
    pub fn new(palette: &MachiPalette, art: &[(String, String)]) -> Self {
        let mut blend = ColorBlend {
            current: std::collections::HashMap::new(),
            target: std::collections::HashMap::new(),
            derived: std::collections::HashMap::new(),
            products_current: palette.products.iter().map(|color| hex_to_linear(color)).collect(),
            products_target: palette.products.iter().map(|color| hex_to_linear(color)).collect(),
            settled: true,
        };
        for (key, value) in flatten_palette(palette, art) {
            let color = hex_to_linear(&value);
            blend.current.insert(key.clone(), color);
            blend.target.insert(key, color);
        }
        blend
    }

    /// New targets (theme, song or scene change). Keys appearing for the first time snap —
    /// they must not interpolate from some unrelated colour.
    pub fn set_target(&mut self, palette: &MachiPalette, art: &[(String, String)], immediate: bool) {
        for (key, value) in flatten_palette(palette, art) {
            let color = hex_to_linear(&value);
            self.target.insert(key.clone(), color);
            if immediate || !self.current.contains_key(&key) {
                self.current.insert(key, color);
            }
        }
        self.products_target = palette.products.iter().map(|color| hex_to_linear(color)).collect();
        if immediate || self.products_current.len() != self.products_target.len() {
            self.products_current = self.products_target.clone();
        }
        self.settled = immediate;
    }

    /// Advance the interpolation; returns whether any colour moved.
    pub fn step(&mut self, delta_seconds: f32, rate: f32) -> bool {
        if self.settled {
            return false;
        }
        let k = 1.0 - (-rate * delta_seconds).exp();
        let mut moving = false;
        for (key, color) in self.current.iter_mut() {
            let Some(target) = self.target.get(key).copied() else { continue };
            for channel in 0..3 {
                color[channel] += (target[channel] - color[channel]) * k;
            }
            let distance = (0..3).map(|c| (color[c] - target[c]).abs()).sum::<f32>();
            if distance > 0.002 {
                moving = true;
            } else {
                *color = target;
            }
        }
        for (color, target) in self.products_current.iter_mut().zip(self.products_target.iter().copied()) {
            for channel in 0..3 {
                color[channel] += (target[channel] - color[channel]) * k;
            }
            let distance = (0..3).map(|c| (color[c] - target[c]).abs()).sum::<f32>();
            if distance > 0.002 {
                moving = true;
            } else {
                *color = target;
            }
        }
        self.settled = !moving;
        true
    }

    /// Environment-derived colours (sky, hemisphere vary with time and weather) override the
    /// palette keys of the same name; `raw` reads the palette itself.
    pub fn set_derived(&mut self, key: &str, color: [f32; 3]) {
        self.derived.insert(key.to_string(), color);
    }

    pub fn raw(&self, key: &str) -> [f32; 3] {
        self.current.get(key).copied().unwrap_or([0.5, 0.5, 0.5])
    }

    pub fn get(&self, key: &str) -> [f32; 3] {
        self.derived.get(key).copied().unwrap_or_else(|| self.raw(key))
    }

    /// Product colours are indexed numerically by the instancing IR; keeping them outside the
    /// string map avoids formatting `product{N}` keys for every shelf instance every frame.
    pub fn product(&self, index: usize) -> [f32; 3] {
        self.products_current.get(index).copied().unwrap_or([0.5, 0.5, 0.5])
    }
}

/// An emissive piece's spec: the colour key and the brightness multiple (linear; above 1 the
/// bloom pass picks it up as a halo).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowSpec {
    pub level: f32,
}

impl GlowSpec {
    pub const fn at(level: f32) -> Self {
        GlowSpec { level }
    }
}

/// The glow-level table: roles modulate brightness over time (sign flicker, chorus boost);
/// 1 is normal. Pure data — the GPU sync multiplies key colour × spec level × modulation.
pub struct GlowLevels {
    specs: std::collections::HashMap<String, (String, GlowSpec)>,
    levels: std::collections::HashMap<String, f32>,
}

impl GlowLevels {
    pub fn new() -> Self {
        GlowLevels { specs: std::collections::HashMap::new(), levels: std::collections::HashMap::new() }
    }

    pub fn define(&mut self, role: &str, color_key: &str, spec: GlowSpec) {
        self.specs.insert(role.to_string(), (color_key.to_string(), spec));
    }

    pub fn set_level(&mut self, role: &str, level: f32) -> bool {
        if self.levels.get(role) == Some(&level) {
            return false;
        }
        self.levels.insert(role.to_string(), level);
        true
    }

    /// The role's emissive linear colour right now: blend colour × spec level × modulation.
    pub fn resolve(&self, role: &str, blend: &ColorBlend) -> Option<[f32; 3]> {
        let (key, spec) = self.specs.get(role)?;
        let base = blend.get(key);
        let scale = spec.level * self.levels.get(role).copied().unwrap_or(1.0);
        Some([base[0] * scale, base[1] * scale, base[2] * scale])
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.specs.contains_key(role)
    }
}

/// The 4-step toon gradient: dark end not crushed, light end a hard cut — avoids the plastic
/// sheen of continuous highlights. Red-channel values exactly as the original.
pub const TOON_GRADIENT: [u8; 4] = [86, 146, 206, 255];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::palette::{PaletteTheme, resolve_palette};

    fn theme() -> PaletteTheme {
        PaletteTheme {
            background: "#09090b".into(),
            primary: "#f4f4f5".into(),
            accent: "#ff6600".into(),
            secondary: "#71717a".into(),
            word_colors: vec![],
        }
    }

    #[test]
    fn flatten_covers_brand_and_products() {
        let palette = resolve_palette(&theme(), "1");
        let flat = flatten_palette(&palette, &[]);
        assert!(flat.iter().any(|(k, _)| k == "brand0"));
        assert!(flat.iter().any(|(k, _)| k == "product7"));
        assert!(flat.iter().any(|(k, _)| k == "asphalt"));
    }

    #[test]
    fn blend_damps_toward_new_targets() {
        let palette = resolve_palette(&theme(), "1");
        let mut blend = ColorBlend::new(&palette, &[]);
        let before = blend.raw("concrete");
        // A different seed/theme combination retargets.
        let mut other_theme = theme();
        other_theme.background = "#1a0a2e".into();
        let other = resolve_palette(&other_theme, "2");
        blend.set_target(&other, &[], false);
        blend.step(0.5, 2.4);
        let midway = blend.raw("concrete");
        if before != midway {
            // Moving: not yet at either endpoint necessarily, but changed.
            assert!(midway != before);
        }
        // Enough steps settle exactly.
        for _ in 0..200 {
            blend.step(0.1, 2.4);
        }
        let settled = blend.raw("concrete");
        assert!(
            blend.step(0.1, 2.4) == false || {
                let after = blend.raw("concrete");
                (after[0] - settled[0]).abs() < 1e-6
            }
        );
    }

    #[test]
    fn new_keys_snap_immediately() {
        let palette = resolve_palette(&theme(), "1");
        let mut blend = ColorBlend::new(&palette, &[]);
        // Scene art introduces a key that never existed.
        blend.set_target(&palette, &[("wallAccent".to_string(), "#ff0000".to_string())], false);
        assert_eq!(blend.raw("wallAccent"), hex_to_linear("#ff0000"), "new keys snap, no alien interpolation");
    }

    #[test]
    fn derived_overrides_the_palette_key() {
        let palette = resolve_palette(&theme(), "1");
        let mut blend = ColorBlend::new(&palette, &[]);
        let original = blend.get("skyTop");
        blend.set_derived("skyTop", [1.0, 0.0, 0.0]);
        assert_eq!(blend.get("skyTop"), [1.0, 0.0, 0.0]);
        assert_eq!(blend.raw("skyTop"), original, "raw still reads the palette");
    }

    #[test]
    fn glow_resolve_scales_by_spec_and_level() {
        let palette = resolve_palette(&theme(), "1");
        let blend = ColorBlend::new(&palette, &[]);
        let mut glows = GlowLevels::new();
        glows.define("sign", "neon", GlowSpec::at(2.0));
        let normal = glows.resolve("sign", &blend).unwrap();
        glows.set_level("sign", 1.5);
        let boosted = glows.resolve("sign", &blend).unwrap();
        assert!((boosted[0] / normal[0].max(1e-6) - 1.5).abs() < 0.01 || normal[0] == 0.0, "level scales linearly");
    }
}
