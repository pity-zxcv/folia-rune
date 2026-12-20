// Original sonnetTextFixedGeo.ts: deterministic fixed geometry that sits behind ordinary
// text — hollow variants (straight/rotated frames, orbit crosshair, split arches) and solid
// variants (orb-hatch, music steps, bent lines), planned by the text seed and chorus state.

use super::mgart::Graphics;
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextGeoVariant {
    StraightFrame,
    RotatedFrame,
    OrbitCrosshair,
    SplitArches,
    OrbHatch,
    MusicSteps,
    BentLines,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextGeoPlan {
    pub hollow: bool,
    pub variant: TextGeoVariant,
}

const HOLLOW: [TextGeoVariant; 4] = [
    TextGeoVariant::StraightFrame,
    TextGeoVariant::RotatedFrame,
    TextGeoVariant::OrbitCrosshair,
    TextGeoVariant::SplitArches,
];
const SOLID: [TextGeoVariant; 3] = [TextGeoVariant::OrbHatch, TextGeoVariant::MusicSteps, TextGeoVariant::BentLines];

fn resolve_hollow(seed: i64, divisor: i64, offset: i64) -> TextGeoVariant {
    let index = (seed / divisor) + offset;
    HOLLOW[index.rem_euclid(HOLLOW.len() as i64) as usize]
}

/// resolveSonnetTextFixedGeoPlan: chorus texts nearly always draw hollow frames, legacy texts
/// split by seed % 4, solids only on the remainder.
pub fn resolve_plan(seed: i64, chorus: bool) -> TextGeoPlan {
    if chorus {
        let chorus_seed = seed.rem_euclid(10);
        if chorus_seed < 9 {
            return TextGeoPlan { hollow: true, variant: resolve_hollow(seed, 10, chorus_seed) };
        }
        return TextGeoPlan { hollow: false, variant: SOLID[(seed / 10).rem_euclid(3) as usize] };
    }
    let legacy = seed.rem_euclid(4);
    if legacy == 1 || legacy == 2 {
        return TextGeoPlan { hollow: true, variant: resolve_hollow(seed, 4, legacy) };
    }
    TextGeoPlan { hollow: false, variant: SOLID[(seed / 4).rem_euclid(3) as usize] }
}

/// buildSonnetTextFixedGeo: the width/height derive from the font size and the layout width,
/// scaled up for chorus-effect texts; alpha drifts with the seed.
pub struct TextGeoSpec {
    pub width: f64,
    pub height: f64,
    pub alpha: f64,
    pub primary_first: bool,
    /// rotated-frame turns the whole shape 45 degrees — baked into the mesh like the original's
    /// graphic.rotation, since the shape counter-rotates with its segment anyway.
    pub flat_rotation: f64,
}

pub fn spec(seed: i64, chorus: bool, font_size: f64, layout_width: f64) -> TextGeoSpec {
    let scale = if chorus { 1.5 + (seed.rem_euclid(5)) as f64 * 0.3 } else { 1.0 };
    TextGeoSpec {
        width: (font_size * 2.5 * scale).max(layout_width * 0.12 * scale),
        height: (font_size * 1.8 * scale).max(layout_width * 0.08 * scale),
        alpha: (if chorus { 0.4 } else { 0.25 }) + (seed.rem_euclid(10)) as f64 * 0.03,
        primary_first: seed % 2 == 0,
        flat_rotation: if resolve_plan(seed, chorus).variant == TextGeoVariant::RotatedFrame { PI / 4.0 } else { 0.0 },
    }
}

fn music_steps(g: &mut Graphics, width: f64, height: f64, alpha: f64, accent: [f32; 3], secondary: [f32; 3]) {
    let heights = [0.24, 0.35, 0.2, 0.82, 0.3, 0.1, 0.23, 0.16];
    let spacing = width / (heights.len() as f64 + 1.0);
    for (index, ratio) in heights.iter().enumerate() {
        let x = -width / 2.0 + spacing * (index as f64 + 1.0);
        let baseline = height * (0.12 - index as f64 * 0.035);
        let color = if index % 2 == 0 { accent } else { secondary };
        g.move_to((x - spacing * 0.12) as f32, (baseline - height * ratio * 0.5) as f32);
        g.line_to((x + spacing * 0.12) as f32, (baseline + height * ratio * 0.5) as f32);
        g.stroke(color, (2.0f64).max(height * 0.025) as f32, (alpha * 0.52) as f32);
    }
}

fn bent_lines(g: &mut Graphics, width: f64, height: f64, alpha: f64, accent: [f32; 3], secondary: [f32; 3]) {
    for index in 0..5 {
        let fi = index as f64;
        let x = -width * 0.34 + fi * width * 0.17;
        let top = -height * (0.42 - fi * 0.035);
        let elbow = -height * (0.08 - fi * 0.025);
        let bottom = height * (0.35 + fi * 0.035);
        let color = if index % 2 == 0 { accent } else { secondary };
        g.move_to((x - width * 0.16) as f32, top as f32);
        g.line_to(x as f32, elbow as f32);
        g.line_to((x - width * 0.015) as f32, bottom as f32);
        g.stroke(color, (2.0f64).max(height * 0.022) as f32, (alpha * 0.52) as f32);
    }
}

fn orbit_crosshair(g: &mut Graphics, width: f64, height: f64, alpha: f64, color: [f32; 3], secondary: [f32; 3]) {
    let radius = width.min(height) * 0.46;
    g.circle_stroke(0.0, 0.0, radius as f32, color, 1.5, alpha as f32);
    g.circle_stroke((-width * 0.17) as f32, 0.0, (radius * 0.72) as f32, secondary, 1.0, (alpha * 0.72) as f32);
    g.circle_stroke((width * 0.17) as f32, 0.0, (radius * 0.72) as f32, secondary, 1.0, (alpha * 0.72) as f32);
    g.move_to((-width * 0.62) as f32, 0.0);
    g.line_to((width * 0.62) as f32, 0.0);
    g.move_to(0.0, (-height * 0.62) as f32);
    g.line_to(0.0, (height * 0.62) as f32);
    g.stroke(color, 1.0, (alpha * 0.64) as f32);
}

fn split_arches(g: &mut Graphics, width: f64, height: f64, alpha: f64, color: [f32; 3], secondary: [f32; 3]) {
    let half_width = width * 0.46;
    let arch = (width * 0.34).min(height * 0.52);
    for (index, direction) in [-1.0f64, 1.0].iter().enumerate() {
        let x = direction * half_width * 0.42;
        let (outer, inner) = if index == 0 { (color, secondary) } else { (secondary, color) };
        g.move_to((x - arch * 0.72) as f32, (height * 0.42) as f32);
        g.line_to((x - arch * 0.72) as f32, 0.0);
        g.arc(x as f32, 0.0, (arch * 0.72) as f32, PI as f32, 0.0, false);
        g.line_to((x + arch * 0.72) as f32, (height * 0.42) as f32);
        g.stroke(outer, 1.5, alpha as f32);
        g.move_to((x - arch * 0.48) as f32, (height * 0.42) as f32);
        g.line_to((x - arch * 0.48) as f32, 0.0);
        g.arc(x as f32, 0.0, (arch * 0.48) as f32, PI as f32, 0.0, false);
        g.line_to((x + arch * 0.48) as f32, (height * 0.42) as f32);
        g.stroke(inner, 1.0, (alpha * 0.58) as f32);
    }
    g.move_to((-half_width) as f32, (height * 0.42) as f32);
    g.line_to(half_width as f32, (height * 0.42) as f32);
    g.stroke(color, 2.0, (alpha * 0.72) as f32);
}

/// buildSonnetTextFixedGeo body: tessellate the planned shape centred on the origin in the
/// segment's local space; the caller poses it with the segment transform.
pub fn draw_text_fixed_geo(
    g: &mut Graphics,
    plan: TextGeoPlan,
    spec: &TextGeoSpec,
    font_size: f64,
    chorus_double: bool,
    primary: [f32; 3],
    secondary: [f32; 3],
    accent: [f32; 3],
) {
    let width = spec.width;
    let height = spec.height;
    let alpha = spec.alpha;
    let color = if spec.primary_first { primary } else { secondary };
    match plan.variant {
        TextGeoVariant::OrbitCrosshair => orbit_crosshair(g, width, height, alpha, color, secondary),
        TextGeoVariant::SplitArches => split_arches(g, width, height, alpha, color, secondary),
        TextGeoVariant::StraightFrame | TextGeoVariant::RotatedFrame => {
            let scale = if plan.variant == TextGeoVariant::RotatedFrame { 0.8 } else { 1.0 };
            let fw = (width * scale) as f32;
            let fh = (height * scale) as f32;
            let stroke = (1.5f64).max(font_size * 0.02) as f32;
            g.rect_stroke(-fw / 2.0, -fh / 2.0, fw, fh, color, stroke, alpha as f32);
            if chorus_double {
                g.rect_stroke(-fw * 0.6, -fh * 0.6, fw * 1.2, fh * 1.2, color, 1.0, (alpha * 0.5) as f32);
            }
        }
        TextGeoVariant::MusicSteps => music_steps(g, width, height, alpha, accent, secondary),
        TextGeoVariant::BentLines => bent_lines(g, width, height, alpha, accent, secondary),
        TextGeoVariant::OrbHatch => {
            let radius = width * 0.5;
            g.circle_fill(0.0, 0.0, radius as f32, color, (alpha * 0.15) as f32);
            // The original's hatch, clipped by the circle: each vertical stroke is trimmed to
            // the chord length at its x offset, all shifted along the radius * 0.4 diagonal.
            let spacing = (4.0f64).max(width * 0.05);
            let mut offset = -radius;
            while offset < radius {
                let chord = (radius * radius - offset * offset).max(0.0).sqrt();
                g.move_to((offset + radius * 0.4) as f32, (-chord + radius * 0.4) as f32);
                g.line_to((offset + radius * 0.4) as f32, (chord + radius * 0.4) as f32);
                offset += spacing;
            }
            g.stroke(color, 1.5, (alpha * 0.6) as f32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_matches_original_probabilities() {
        // chorus seeds 0..8 mod 10 are hollow, 9 is solid; legacy 1/2 mod 4 hollow.
        assert!(resolve_plan(0, true).hollow);
        assert!(resolve_plan(18, true).hollow);
        assert!(!resolve_plan(9, true).hollow);
        assert!(resolve_plan(1, false).hollow);
        assert!(resolve_plan(2, false).hollow);
        assert!(!resolve_plan(0, false).hollow);
        assert!(!resolve_plan(3, false).hollow);
    }

    #[test]
    fn rotated_frame_carries_flat_rotation() {
        // Find a seed whose hollow variant is rotated-frame and check the rotation flag.
        let mut found = false;
        for seed in 0..200 {
            let plan = resolve_plan(seed, false);
            if plan.variant == TextGeoVariant::RotatedFrame {
                let s = spec(seed, false, 40.0, 200.0);
                assert!((s.flat_rotation - PI / 4.0).abs() < 1e-9);
                found = true;
                break;
            }
        }
        assert!(found, "some seed in range plans a rotated frame");
    }

    #[test]
    fn all_variants_tessellate() {
        for seed in 0..40 {
            for chorus in [false, true] {
                let plan = resolve_plan(seed, chorus);
                let s = spec(seed, chorus, 40.0, 200.0);
                let mut g = Graphics::new();
                draw_text_fixed_geo(&mut g, plan, &s, 40.0, true, [1.0; 3], [0.8; 3], [0.6; 3]);
                assert!(!g.vertices.is_empty(), "seed {seed} chorus {chorus} variant {:?}", plan.variant);
            }
        }
    }
}
