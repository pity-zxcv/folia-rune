// The ornaments' shared emission contract. The original builders drive pixi Graphics (stroke
// calls) and Sprites per frame; here every builder emits plain primitives — polylines to be
// tessellated and sprites to be instanced by the GPU layer. One frame of one ornament is a
// Vec of these, in draw order.

use super::ornament_kit::{AnchorFrame, Kit};
use crate::seed_hash::Rng;

/// Which sprite bitmap a primitive uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpriteTex {
    Dot,
    Glow,
    Star4,
    Streak,
    Ring,
    Square,
    Triangle,
    Petal,
}

#[derive(Debug, Clone)]
pub enum OrnamentPrim {
    /// An open polyline stroked at the given width (miter join, butt cap unless noted).
    Stroke { points: Vec<(f64, f64)>, width: f64, color: u32, alpha: f64 },
    /// A filled polygon (convex fan over the points).
    Fill { points: Vec<(f64, f64)>, color: u32, alpha: f64 },
    /// A single glyph rendered through the shared text pipeline (stamp seals).
    Glyph { ch: char, x: f64, y: f64, size: f64, rotation: f64, alpha: f64, tint: u32 },
    /// A centered sprite quad, stretched to width x height.
    Sprite { texture: SpriteTex, x: f64, y: f64, width: f64, height: f64, rotation: f64, alpha: f64, tint: u32 },
}

/// One ornament: constructed once from the kit (positions, tracks, dots are fixed then),
/// evaluated per frame. `frame` appends to `out`; nothing emitted means nothing drawn.
pub trait OrnamentBuilder: Send {
    fn frame(&self, kit: &Kit, anchors: &[AnchorFrame], time: f64, out: &mut Vec<OrnamentPrim>);
}

/// Build the ornament for a spec (the dispatch table of ornaments.ts). Returns None for kinds
/// not yet ported — the caller simply skips them.
pub fn build_ornament(kit: &Kit, rng: &mut Rng) -> Option<Box<dyn OrnamentBuilder>> {
    use super::types::OrnamentKind;
    match kit.spec.kind {
        OrnamentKind::Zigzag => Some(Box::new(super::ornament_lines::Zigzag::build(kit, rng))),
        OrnamentKind::Wave => Some(Box::new(super::ornament_lines::Wave::build(kit, rng))),
        OrnamentKind::Underline => Some(Box::new(super::ornament_lines::Underline::build(kit, rng))),
        OrnamentKind::DotsLine => Some(Box::new(super::ornament_lines::DotsLine::build(kit, rng))),
        OrnamentKind::Sparkle => Some(Box::new(super::ornament_particles::Sparkle::build(kit, rng, kit.exit_at))),
        OrnamentKind::Cross => Some(Box::new(super::ornament_particles::Cross::build(kit, rng))),
        OrnamentKind::Confetti => Some(Box::new(super::ornament_particles::Confetti::build(kit, rng))),
        OrnamentKind::Petals => Some(Box::new(super::ornament_particles::Petals::build(kit, rng))),
        OrnamentKind::Shards => Some(Box::new(super::ornament_particles::Shards::build(kit, rng))),
        OrnamentKind::Streaks => Some(Box::new(super::ornament_particles::Streaks::build(kit, rng))),
        OrnamentKind::Chevrons => Some(Box::new(super::ornament_particles::Chevrons::build(kit, rng))),
        OrnamentKind::Glints => Some(Box::new(super::ornament_particles::GlintsBuilder::build(kit, rng, kit.exit_at))),
        OrnamentKind::Ring => Some(Box::new(super::ornament_shapes::Ring::build(kit, rng))),
        OrnamentKind::Spokes => Some(Box::new(super::ornament_shapes::Spokes::build(kit, rng))),
        OrnamentKind::Orbit => Some(Box::new(super::ornament_shapes::Orbit::build(kit, rng))),
        OrnamentKind::Brackets => Some(Box::new(super::ornament_shapes::BracketsBuilder::build(kit, rng))),
        OrnamentKind::DashCircle => Some(Box::new(super::ornament_shapes::DashCircle::build(kit, rng))),
        OrnamentKind::Squares => Some(Box::new(super::ornament_shapes::Squares::build(kit, rng))),
        OrnamentKind::Rays => Some(Box::new(super::ornament_shapes::Rays::build(kit, rng))),
        OrnamentKind::Stamp => Some(Box::new(super::ornament_shapes::Stamp::build(kit, rng))),
        OrnamentKind::Halftone => Some(Box::new(super::ornament_shapes::Halftone::build(kit, rng))),
    }
}
