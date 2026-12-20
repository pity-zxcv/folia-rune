// Original sonnet/sonnetBackgroundDecor.ts: seed-driven floating particle decorations (the
// BackgroundDecor layer). Each variant pairs a shape palette with a spatial arrangement so
// consecutive shots read as clearly different ornament systems. Theme icon sprites keep their
// audio-reactive entry regardless of variant; shape slots tessellate ahead while icon slots are
// returned as particles for per-frame vector emission.

use super::mgart::Graphics;
use super::mghud::{hash01, mix_seed};
use super::mgicons::{IconParticle, ResolvedIcon, icon_particle_indices};

pub const BACKGROUND_DECOR_VARIANT_COUNT: u32 = 6;

/// resolveSonnetBackgroundDecorVariant — seeded pick on its own stream.
pub fn background_decor_variant(seed: u32) -> u32 {
    mix_seed(seed, 0xc2b2ae35) % BACKGROUND_DECOR_VARIANT_COUNT
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Square,
    Diamond,
    Sparkle,
    Plus,
    Ring,
    Triangle,
    Hexagon,
    Bar,
    Dot,
    Chevron,
}

const SHAPE_PALETTES: [[Shape; 3]; 6] = [
    [Shape::Square, Shape::Diamond, Shape::Sparkle],
    [Shape::Ring, Shape::Hexagon, Shape::Dot],
    [Shape::Bar, Shape::Plus, Shape::Square],
    [Shape::Triangle, Shape::Diamond, Shape::Plus],
    [Shape::Dot, Shape::Ring, Shape::Sparkle],
    [Shape::Chevron, Shape::Bar, Shape::Hexagon],
];

/// drawShape — one particle glyph centered on (0,0); p_size is the nominal half-size.
fn draw_shape(g: &mut Graphics, shape: Shape, p_size: f32, color: [f32; 3], alpha: f32) {
    match shape {
        Shape::Diamond => {
            g.move_to(0.0, -p_size)
                .line_to(p_size, 0.0)
                .line_to(0.0, p_size)
                .line_to(-p_size, 0.0)
                .fill(color, alpha * 0.85);
        }
        Shape::Sparkle => {
            g.move_to(0.0, -p_size * 1.5)
                .quadratic_curve_to(0.0, 0.0, p_size * 1.5, 0.0)
                .quadratic_curve_to(0.0, 0.0, 0.0, p_size * 1.5)
                .quadratic_curve_to(0.0, 0.0, -p_size * 1.5, 0.0)
                .quadratic_curve_to(0.0, 0.0, 0.0, -p_size * 1.5)
                .fill(color, alpha * 1.2);
        }
        Shape::Plus => {
            let arm = p_size * 0.34;
            g.rect_fill(-p_size, -arm, p_size * 2.0, arm * 2.0, color, alpha * 0.9);
            g.rect_fill(-arm, -p_size, arm * 2.0, p_size * 2.0, color, alpha * 0.9);
        }
        Shape::Ring => {
            g.circle_stroke(0.0, 0.0, p_size, color, p_size.mul_add(0.22, 0.0).max(1.0), alpha * 0.9);
        }
        Shape::Triangle => {
            g.move_to(0.0, -p_size)
                .line_to(p_size * 0.9, p_size * 0.7)
                .line_to(-p_size * 0.9, p_size * 0.7)
                .line_to(0.0, -p_size)
                .fill(color, alpha * 0.85);
        }
        Shape::Hexagon => {
            for j in 0..=6u32 {
                let angle = j as f32 * std::f32::consts::PI / 3.0;
                let x = angle.sin() * p_size;
                let y = -angle.cos() * p_size;
                if j == 0 {
                    g.move_to(x, y);
                } else {
                    g.line_to(x, y);
                }
            }
            g.stroke(color, (p_size * 0.16).max(1.0), alpha);
        }
        Shape::Bar => {
            g.rect_fill(-p_size, -p_size * 0.18, p_size * 2.0, p_size * 0.36, color, alpha * 0.85);
        }
        Shape::Dot => {
            g.circle_fill(0.0, 0.0, p_size * 0.34, color, alpha);
        }
        Shape::Chevron => {
            g.move_to(-p_size * 0.5, -p_size * 0.55)
                .line_to(p_size * 0.35, 0.0)
                .line_to(-p_size * 0.5, p_size * 0.55)
                .stroke(color, (p_size * 0.2).max(1.5), alpha);
        }
        Shape::Square => {
            g.rect_fill(-p_size / 2.0, -p_size / 2.0, p_size, p_size, color, alpha);
        }
    }
}

/// resolvePlacement — the seeded position/rotation of one particle for each arrangement.
pub fn placement(variant: u32, index: u32, count: u32, seed: u32, width: f32, height: f32) -> (f32, f32, f32) {
    let hw = width / 2.0;
    let hh = height / 2.0;
    let radius = width.min(height);
    let jitter = |salt: u32, range: f32| (hash01(seed, index, salt) - 0.5) * range;
    let base_rotation = hash01(seed, index, 11) * std::f32::consts::TAU;
    match variant {
        1 => {
            // Two concentric orbit rings; particles advance along the ring.
            let ring = index % 2;
            let ring_radius = radius * (0.36 + ring as f32 * 0.26);
            let angle = (index as f32 / count as f32) * std::f32::consts::PI * 4.0 + jitter(13, 0.35);
            (angle.cos() * ring_radius, angle.sin() * ring_radius * 0.86, angle + std::f32::consts::FRAC_PI_2)
        }
        2 => {
            // Alternating top/bottom edge band.
            let side = if index % 2 == 0 { -1.0f32 } else { 1.0 };
            let t = ((index / 2) as f32 + 0.5) / (count / 2).max(1) as f32;
            (
                -hw + width * (0.06 + 0.88 * t) + jitter(17, width * 0.03),
                side * hh * 0.78 + jitter(19, height * 0.05),
                if side < 0.0 { 0.0 } else { std::f32::consts::PI },
            )
        }
        3 => {
            // Loose clusters anchored at the four corners.
            let corner = index % 4;
            let sx = if corner % 2 == 0 { -1.0f32 } else { 1.0 };
            let sy = if corner < 2 { -1.0f32 } else { 1.0 };
            (sx * hw * 0.68 + jitter(23, width * 0.12), sy * hh * 0.62 + jitter(29, height * 0.12), base_rotation)
        }
        4 => {
            // Jittered constellation grid.
            let cols = 6u32;
            let rows = 4u32;
            let col = index % cols;
            let row = (index / cols) % rows;
            (
                -hw * 0.8 + (col as f32 / (cols - 1) as f32) * hw * 1.6 + jitter(31, width * 0.06),
                -hh * 0.72 + (row as f32 / (rows - 1) as f32) * hh * 1.44 + jitter(37, height * 0.06),
                base_rotation,
            )
        }
        5 => {
            // Mirrored left/right vertical columns.
            let side = if index % 2 == 0 { -1.0f32 } else { 1.0 };
            let t = ((index / 2) as f32 + 0.5) / ((count + 1) / 2).max(1) as f32;
            (
                side * hw * 0.74 + jitter(41, width * 0.04),
                -hh * 0.8 + t * hh * 1.6 + jitter(43, height * 0.05),
                if side < 0.0 { std::f32::consts::PI } else { 0.0 },
            )
        }
        _ => {
            // Classic uniform scatter (original behavior).
            (-hw + width * hash01(seed, index, 47), -hh + height * hash01(seed, index, 53), base_rotation)
        }
    }
}

/// buildSonnetBackgroundDecor — shape particles tessellate into one mesh in shot-local space,
/// while slots claimed by the icon schedule return as live icon particles. The per-frame swim
/// rotation / parallax / scale depth are applied by the frame renderer, matching the original's
/// live particle layer. `type_impact` selects the denser particle count.
#[allow(clippy::too_many_arguments)]
pub fn draw_background_decor(
    g: &mut Graphics,
    type_impact: bool,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
    accent: [f32; 3],
    icons: &[ResolvedIcon],
) -> Vec<IconParticle> {
    let variant = background_decor_variant(seed);
    let palette = SHAPE_PALETTES[variant as usize];
    let count = if type_impact { 24u32 } else { 12 };
    let icon_indices = icon_particle_indices(icons.len(), count as usize, seed);
    let mut icon_particles = Vec::new();
    for i in 0..count {
        // JavaScript performs these additions before the modulo without uint32 wrapping; keep
        // the arithmetic in u64 so high FNV seeds pick the same sizes and shapes as the original.
        let seed_i = seed as u64 + i as u64;
        let p_size = 4.0 + (seed_i % 12) as f32;
        let (px, py, rotation) = placement(variant, i, count, seed, width, height);
        if let Some(icon_index) = icon_indices[i as usize] {
            let Some(icon) = icons.get(icon_index) else { continue };
            let texture_size = 192.0 + (icon_index % 4) as f32 * 32.0;
            let display_size = p_size * 7.0;
            let icon_seed = seed as u64 + i as u64 * 17;
            let color = match icon_index % 3 {
                0 => accent,
                1 => secondary,
                _ => primary,
            };
            icon_particles.push(IconParticle {
                outline: icon.outline.clone(),
                x: px,
                y: py,
                rotation,
                p_size,
                texture_size,
                base_scale: display_size / texture_size,
                base_alpha: 0.85,
                entry_phase: 0.0,
                preferred_duration: 0.62 + (icon_seed % 4) as f64 * 0.08,
                phase: (icon_seed % 31) as f64 * 0.2,
                color,
            });
            continue;
        }
        let shape = palette[(seed_i as usize) % palette.len()];
        let color = if i % 2 == 0 { primary } else { secondary };
        let alpha = 0.55 + hash01(seed, i, 59) * 0.3;
        // Each shape particle is drawn around the origin and then baked into place — the static
        // part of the transform. The animated part (swim/parallax/scale) stays per-frame.
        let start = g.vertices.len();
        draw_shape(g, shape, p_size, color, alpha);
        let (sin, cos) = rotation.sin_cos();
        for vertex in g.vertices[start..].chunks_exact_mut(6) {
            let (x, y) = (vertex[0], vertex[1]);
            vertex[0] = x * cos - y * sin + px;
            vertex[1] = x * sin + y * cos + py;
        }
    }
    let icon_count = icon_particles.len();
    for (index, particle) in icon_particles.iter_mut().enumerate() {
        particle.entry_phase = super::mgicons::icon_entry_phase(index, icon_count);
    }
    icon_particles
}
