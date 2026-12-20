// The composition registry plus the shared drawing contract. The per-kind drawing lives in
// the family modules; every drawer fills a Blocks collection with finished static meshes.
use folia_core::Rgb;

use super::blocks::{BlockOptions, Blocks};
use super::hatch::{HatchSpec, hatch_lines};
use super::palette::Palette;
use super::tgart::{Fill, Mesh, fill_polygon, stroke_polyline, stroke_segments};
use super::types::TemperaShotKind;

pub mod aperture;
pub mod band;
pub mod charm;
pub mod cinema;
pub mod corridor;
pub mod frame;
pub mod monogatari;
pub mod monolith;
pub mod poster;
pub mod signal;
pub mod sparse;
pub mod split;
pub mod terrain;

/// The original's boundsCenter: centre of a polygon's axis-aligned bounds.
pub fn bounds_center(polygon: &[(f32, f32)]) -> (f64, f64) {
    let mut min = (f32::INFINITY, f32::INFINITY);
    let mut max = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for &(x, y) in polygon {
        min.0 = min.0.min(x);
        min.1 = min.1.min(y);
        max.0 = max.0.max(x);
        max.1 = max.1.max(y);
    }
    ((f64::from(min.0) + f64::from(max.0)) / 2.0, (f64::from(min.1) + f64::from(max.1)) / 2.0)
}

/// The original's discsCenter: centre of a disc field's bounds, radius included.
pub fn discs_center(discs: &[(f64, f64, f64)]) -> (f64, f64) {
    if discs.is_empty() {
        return (0.0, 0.0);
    }
    let mut min = (f64::INFINITY, f64::INFINITY);
    let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(x, y, radius) in discs {
        min.0 = min.0.min(x - radius);
        min.1 = min.1.min(y - radius);
        max.0 = max.0.max(x + radius);
        max.1 = max.1.max(y + radius);
    }
    ((min.0 + max.0) / 2.0, (min.1 + max.1) / 2.0)
}

/// rgb + alpha as the mesh vertex color.
pub fn rgba(color: Rgb, alpha: f64) -> [f32; 4] {
    [f32::from(color.r) / 255.0, f32::from(color.g) / 255.0, f32::from(color.b) / 255.0, alpha as f32]
}

/// Gradient-mode ramp data for one shot: colors plus the seeded axis.
pub struct GradientInfo {
    pub colors: Vec<[f32; 4]>,
    pub angle: f64,
}

/// The drawing contract shared by every composition family — the port of
/// TemperaCompositionContext. Drawers only add finished, static meshes; all timing and
/// motion state stays in blocks.
pub struct CompCtx<'a> {
    pub kind: TemperaShotKind,
    pub palette: &'a Palette,
    pub width: f64,
    pub height: f64,
    pub seed: u32,
    pub show_decor: bool,
    /// Extra margin every full-bleed shape must extend past the viewport, since compositions
    /// travel along the flow vector for the whole shot.
    pub bleed: f64,
    /// Direction the whole shot travels in, shared with the camera and the hand-off.
    pub flow_angle: f64,
    /// Non-null only in gradient colour mode; tone fills become four-colour ramps.
    pub gradient: Option<GradientInfo>,
    /// Screentone decor resolved at compile time; compositions read the motif and seeds.
    pub decor: super::types::DecorSpec,
    pub blocks: &'a mut Blocks,
}

impl CompCtx<'_> {
    pub fn add(&mut self, mesh: Mesh, options: BlockOptions) {
        self.blocks.add(mesh, options, self.seed);
    }

    /// The fill for a tone in this shot: gradient ramp in gradient mode, solid otherwise.
    pub fn tone_fill(&self, tone: Rgb, alpha: f64) -> Fill {
        match &self.gradient {
            Some(gradient) if gradient.colors.len() > 1 => {
                Fill::Gradient { colors: gradient.colors.clone(), angle: gradient.angle, tone: rgba(tone, alpha) }
            }
            _ => Fill::Solid(rgba(tone, alpha)),
        }
    }

    /// drawPolygonFill: one filled polygon as a block mesh.
    pub fn polygon_mesh(&self, polygon: &[(f32, f32)], tone: Rgb, alpha: f64) -> Mesh {
        let mut mesh = Mesh::default();
        fill_polygon(&mut mesh, polygon, &[], &self.tone_fill(tone, alpha));
        mesh
    }

    /// drawPolygonOutline.
    pub fn outline_mesh(&self, polygon: &[(f32, f32)], color: Rgb, width: f32, alpha: f64) -> Mesh {
        let mut mesh = Mesh::default();
        stroke_polyline(&mut mesh, polygon, width, rgba(color, alpha), true);
        mesh
    }

    /// drawHatchFill: parallel strokes clipped to the polygon. The original pivots the node
    /// on the polygon's bounds centre so `grow` opens it in place.
    pub fn hatch_mesh(&self, polygon: &[(f32, f32)], spec: HatchSpec, color: Rgb, alpha: f64) -> Mesh {
        let mut mesh = Mesh::default();
        let lines = hatch_lines(polygon, spec, 1.0);
        stroke_segments(&mut mesh, &lines, spec.width as f32, rgba(color, alpha));
        mesh.pivot = Some(bounds_center(polygon));
        mesh
    }
}

/// One tone panel of a split-style composition.
pub struct Panel {
    pub polygon: Vec<(f32, f32)>,
    pub tone: Tone,
    pub enter_dx: f64,
    pub enter_dy: f64,
}

/// The palette tones compositions pick from.
#[derive(Clone, Copy)]
pub enum Tone {
    T1,
    T2,
    T3,
    T4,
    Ink,
    BlockA,
    BlockB,
    BlockC,
    Accent,
}

impl Tone {
    pub fn resolve(self, palette: &Palette) -> Rgb {
        match self {
            Tone::T1 => palette.tone1,
            Tone::T2 => palette.tone2,
            Tone::T3 => palette.tone3,
            Tone::T4 => palette.tone4,
            Tone::Ink => palette.ink,
            Tone::BlockA => palette.block_a,
            Tone::BlockB => palette.block_b,
            Tone::BlockC => palette.block_c,
            Tone::Accent => palette.accent,
        }
    }
}

/// Lays panels in with a stagger and drops a hatch pass over one of them, so the split never
/// reads as flat vector art — the shared split-family helper.
pub fn add_panels(ctx: &mut CompCtx, panels: &[Panel], hatch_index: usize) {
    let hatch = super::hatch::hatch_spec(ctx.seed, 5, 1.0);
    for (index, panel) in panels.iter().enumerate() {
        let tone = panel.tone.resolve(ctx.palette);
        let mesh = ctx.polygon_mesh(&panel.polygon, tone, 0.96);
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.05),
                span: Some(0.5),
                enter_dx: Some(panel.enter_dx),
                enter_dy: Some(panel.enter_dy),
                ..BlockOptions::default()
            },
        );
        if index == hatch_index {
            let hatch_mesh = ctx.hatch_mesh(&panel.polygon, hatch, ctx.palette.tone4, 0.5);
            ctx.add(
                hatch_mesh,
                BlockOptions {
                    delay: Some(index as f64 * 0.05 + 0.06),
                    span: Some(0.5),
                    grow: true,
                    ..BlockOptions::default()
                },
            );
        }
    }
}

/// The dark seam strip where two panels meet.
pub fn add_seam(ctx: &mut CompCtx, polygon: &[(f32, f32)], delay: f64) {
    let mesh = ctx.polygon_mesh(polygon, ctx.palette.ink, 0.85);
    ctx.add(mesh, BlockOptions { delay: Some(delay), span: Some(0.5), ..BlockOptions::default() });
}

/// Every kind must resolve to a drawer; the original registry test asserts there are no gaps.
pub fn draw_composition(ctx: &mut CompCtx) {
    split::draw(ctx);
    aperture::draw(ctx);
    band::draw(ctx);
    monogatari::draw(ctx);
    cinema::draw(ctx);
    charm::draw(ctx);
    sparse::draw(ctx);
    frame::draw(ctx);
    signal::draw(ctx);
    poster::draw(ctx);
    corridor::draw(ctx);
    terrain::draw(ctx);
    monolith::draw(ctx);
    // Interstitial cards are a bare field by definition; the shared overlays would undo them.
    if !super::shot_profiles::shot_profile(ctx.kind).shared_decor {
        return;
    }
    add_crossing_lines(ctx);
    if ctx.show_decor {
        add_motif(ctx);
    }
}

/// Shallow full-bleed guide lines shared by every kind; they carry the eye between shots.
fn add_crossing_lines(ctx: &mut CompCtx) {
    let lines = super::hatch::crossing_lines(ctx.seed, 31, ctx.width, ctx.height, ctx.decor.cross_count);
    if lines.is_empty() {
        return;
    }
    let mesh = ctx.lines_mesh(&lines, ctx.palette.tone4, 1.3, 0.6);
    ctx.add(
        mesh,
        BlockOptions {
            delay: Some(0.14),
            span: Some(0.6),
            enter_dx: Some(ctx.width * 0.25),
            ..BlockOptions::default()
        },
    );
}

/// Motif overlay: one extra screentone element chosen at compile time, layered on any kind.
fn add_motif(ctx: &mut CompCtx) {
    use super::types::DecorMotif;
    use crate::seed_hash::hash01;
    let (width, height) = (ctx.width, ctx.height);
    let corner_x = if hash01(ctx.seed, 61, 7) > 0.5 { width * 0.14 } else { width * 0.86 };
    let corner_y = if hash01(ctx.seed, 63, 7) > 0.5 { height * 0.18 } else { height * 0.82 };
    match ctx.decor.motif {
        DecorMotif::Diamonds => {
            let mesh = ctx.concentric_diamonds_mesh(corner_x, corner_y, 34.0, 34.0, 3, ctx.palette.tone4, 0.8);
            ctx.add(mesh, BlockOptions { delay: Some(0.34), drift: true, ..BlockOptions::default() });
        }
        DecorMotif::HatchTwin => {
            let mut spec = super::hatch::hatch_spec(ctx.seed, 67, 1.0);
            spec.angle = ctx.decor.hatch_angle;
            for index in 0..2 {
                let bx = super::hatch::rect_polygon(
                    (corner_x - 34.0 + index as f64 * 46.0) as f32,
                    (corner_y - 26.0) as f32,
                    38.0,
                    38.0,
                );
                let mut use_spec = spec;
                if index == 1 {
                    use_spec.spacing *= 0.55;
                }
                let hatch = ctx.hatch_mesh(&bx, use_spec, ctx.palette.tone4, 0.75);
                ctx.add(
                    hatch,
                    BlockOptions { delay: Some(0.34 + index as f64 * 0.05), grow: true, ..BlockOptions::default() },
                );
                let outline = ctx.outline_mesh(&bx, ctx.palette.tone4, 1.2, 0.6);
                ctx.add(outline, BlockOptions { delay: Some(0.38 + index as f64 * 0.05), ..BlockOptions::default() });
            }
        }
        DecorMotif::BandCross => {
            let marks = super::hatch::cross_row(
                ctx.seed,
                71,
                corner_x - width * 0.1,
                corner_y,
                5,
                width * 0.05,
                8.0,
                ctx.decor.hatch_angle * 0.4,
            );
            let mesh = ctx.cross_marks_mesh(&marks, ctx.palette.tone4, 2.0, 0.8);
            ctx.add(mesh, BlockOptions { delay: Some(0.34), span: Some(0.5), ..BlockOptions::default() });
        }
        DecorMotif::PosterDiamond => {
            // Deliberately parked past the edge so the shape bleeds off frame.
            let cx = if corner_x < width / 2.0 { -width * 0.04 } else { width * 1.04 };
            let diamond =
                super::hatch::diamond_polygon(cx as f32, corner_y as f32, (width * 0.14) as f32, (height * 0.2) as f32);
            let mesh = ctx.polygon_mesh(&diamond, ctx.palette.tone3, 0.85);
            ctx.add(
                mesh,
                BlockOptions {
                    delay: Some(0.32),
                    span: Some(0.55),
                    enter_dx: Some(if corner_x < width / 2.0 { -1.0 } else { 1.0 } * width * 0.1),
                    ..BlockOptions::default()
                },
            );
        }
        DecorMotif::Doodle => {
            let radius = width.min(height) * 0.08;
            let path = super::hatch::scribble_path(ctx.decor.scribble_seed, 73, corner_x, corner_y, radius, 3);
            let mesh = ctx.polyline_mesh(&path, ctx.palette.tone4, 1.5, 0.72);
            ctx.add(mesh, BlockOptions { delay: Some(0.34), span: Some(0.6), ..BlockOptions::default() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::tempera::blocks::Blocks;
    use crate::styles::tempera::palette;
    use crate::styles::tempera::types::TemperaShotKind;
    use folia_core::Theme;

    fn test_ctx<'a>(kind: TemperaShotKind, palette: &'a Palette, blocks: &'a mut Blocks) -> CompCtx<'a> {
        CompCtx {
            kind,
            palette,
            width: 800.0,
            height: 500.0,
            seed: 42,
            show_decor: true,
            bleed: 80.0,
            flow_angle: 1.2,
            gradient: None,
            decor: test_decor(),
            blocks,
        }
    }

    fn test_decor() -> crate::styles::tempera::types::DecorSpec {
        crate::styles::tempera::types::DecorSpec {
            motif: crate::styles::tempera::types::DecorMotif::Doodle,
            hatch_angle: 0.7,
            cross_count: 2,
            scribble_seed: 99,
            fragments: Vec::new(),
            watermark: None,
        }
    }

    #[test]
    fn every_split_kind_draws_blocks() {
        let palette = palette::resolve_palette(&Theme::MIDNIGHT, palette::ColorMode::Gradient, &[]);
        let kinds = [
            TemperaShotKind::DuoSplit,
            TemperaShotKind::QuadSplit,
            TemperaShotKind::TriColumn,
            TemperaShotKind::ThirdsStack,
            TemperaShotKind::CheckerQuad,
            TemperaShotKind::CornerWedge,
            TemperaShotKind::DiagonalHalves,
            TemperaShotKind::CrossAxis,
            TemperaShotKind::OffsetHalves,
            TemperaShotKind::StairBlocks,
            TemperaShotKind::PillarGap,
            TemperaShotKind::CornerQuad,
            TemperaShotKind::SliverStack,
            TemperaShotKind::BandStrip,
            TemperaShotKind::HorizonBand,
            TemperaShotKind::DeepDive,
            TemperaShotKind::ToneRamp,
            TemperaShotKind::DoubleBand,
            TemperaShotKind::TiltBand,
            TemperaShotKind::EdgeRails,
            TemperaShotKind::GradientWall,
            TemperaShotKind::Terrace,
            TemperaShotKind::MonogatariCard,
            TemperaShotKind::MonogatariRule,
            TemperaShotKind::MonogatariEdge,
            TemperaShotKind::MonogatariStack,
            TemperaShotKind::MonogatariFlash,
            TemperaShotKind::CinemaScope,
            TemperaShotKind::CinemaWide,
            TemperaShotKind::CinemaAcademy,
            TemperaShotKind::CinemaSquare,
            TemperaShotKind::CinemaPortrait,
            TemperaShotKind::CinemaTall,
            TemperaShotKind::CinemaTwin,
            TemperaShotKind::QuietLine,
            TemperaShotKind::StarfieldDots,
            TemperaShotKind::RippleLines,
            TemperaShotKind::HairGrid,
            TemperaShotKind::MarginRule,
            TemperaShotKind::DotDrift,
            TemperaShotKind::ArcSweep,
            TemperaShotKind::BlankPage,
            TemperaShotKind::FrameWindow,
            TemperaShotKind::DoubleFrame,
            TemperaShotKind::CircleWindow,
            TemperaShotKind::LadderFrame,
            TemperaShotKind::CornerBrackets,
            TemperaShotKind::InsetBox,
            TemperaShotKind::BracketPair,
            TemperaShotKind::ArchWindow,
            TemperaShotKind::GridCells,
            TemperaShotKind::Keyhole,
            TemperaShotKind::PosterPanel,
            TemperaShotKind::DiamondStack,
            TemperaShotKind::SlashPoster,
            TemperaShotKind::ArrowWedge,
            TemperaShotKind::EdgeBleed,
            TemperaShotKind::TriangleMass,
            TemperaShotKind::RibbonCross,
            TemperaShotKind::HalfDisc,
            TemperaShotKind::StackedSlabs,
            TemperaShotKind::WedgePair,
            TemperaShotKind::IrisHole,
            TemperaShotKind::SlotRail,
            TemperaShotKind::PunchRow,
            TemperaShotKind::FilmGate,
            TemperaShotKind::CrossVent,
            TemperaShotKind::LouvreSlats,
            TemperaShotKind::RingEye,
            TemperaShotKind::NotchStack,
            TemperaShotKind::WedgeGap,
            TemperaShotKind::DotSieve,
            TemperaShotKind::FlowChannel,
            TemperaShotKind::TwinChannel,
            TemperaShotKind::ReedRun,
            TemperaShotKind::TaperChannel,
            TemperaShotKind::ChainPorts,
            TemperaShotKind::DashChannel,
            TemperaShotKind::WindowRun,
            TemperaShotKind::BridgeSpan,
            TemperaShotKind::BraidChannel,
            TemperaShotKind::PortLadder,
            TemperaShotKind::RidgeLine,
            TemperaShotKind::Chasm,
            TemperaShotKind::Overhang,
            TemperaShotKind::StepWell,
            TemperaShotKind::PierRow,
            TemperaShotKind::Revetment,
            TemperaShotKind::TowerCrop,
            TemperaShotKind::Lintel,
            TemperaShotKind::RubbleFan,
            TemperaShotKind::Gnomon,
            TemperaShotKind::ApexMass,
            TemperaShotKind::Ziggurat,
            TemperaShotKind::SlabWall,
            TemperaShotKind::Cantilever,
            TemperaShotKind::PylonPair,
            TemperaShotKind::BunkerSlit,
            TemperaShotKind::PlinthStack,
            TemperaShotKind::ButtressRun,
            TemperaShotKind::VoidCore,
            TemperaShotKind::ShearBlock,
            TemperaShotKind::SightMark,
            TemperaShotKind::DialScale,
            TemperaShotKind::ChevronRun,
            TemperaShotKind::TallyColumn,
            TemperaShotKind::GridFocus,
            TemperaShotKind::AxisCaps,
            TemperaShotKind::StrobeSlats,
            TemperaShotKind::OffsetPlate,
            TemperaShotKind::RadialComb,
            TemperaShotKind::BracketTarget,
            TemperaShotKind::BubbleDrift,
            TemperaShotKind::CloudWindow,
            TemperaShotKind::HeartBurst,
            TemperaShotKind::SparkleField,
            TemperaShotKind::PetalArc,
            TemperaShotKind::ScallopBand,
            TemperaShotKind::RibbonLoop,
            TemperaShotKind::RoundPlate,
            TemperaShotKind::HaloBurst,
        ];
        for kind in kinds {
            let mut blocks = Blocks::new(800.0, 500.0, 1.2);
            {
                let mut ctx = test_ctx(kind, &palette, &mut blocks);
                draw_composition(&mut ctx);
            }
            assert!(!blocks.items.is_empty(), "{kind:?} adds blocks");
            let empty = blocks.items.iter().filter(|item| item.mesh.is_empty()).count();
            assert_eq!(empty, 0, "{kind:?} meshes are all non-empty");
        }
    }
}

// ---- mesh helpers for the shared decor primitives (temperaShapes.ts draw* functions) ----

impl CompCtx<'_> {
    /// drawLines: independent stroke segments.
    pub fn lines_mesh(&self, lines: &[((f32, f32), (f32, f32))], color: Rgb, width: f32, alpha: f64) -> Mesh {
        let mut mesh = Mesh::default();
        stroke_segments(&mut mesh, lines, width, rgba(color, alpha));
        mesh
    }

    /// drawPolyline: one open stroked path.
    pub fn polyline_mesh(&self, points: &[(f32, f32)], color: Rgb, width: f32, alpha: f64) -> Mesh {
        let mut mesh = Mesh::default();
        if points.len() >= 2 {
            stroke_polyline(&mut mesh, points, width, rgba(color, alpha), false);
        }
        mesh
    }

    /// drawConcentricDiamonds: 45°-rotated frames with alternating stroke weight.
    pub fn concentric_diamonds_mesh(
        &self,
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
        rings: u32,
        color: Rgb,
        alpha: f64,
    ) -> Mesh {
        let mut mesh = Mesh::default();
        for ring in 0..rings.max(1) {
            let shrink = 1.0 - ring as f64 * 0.22;
            let diamond = [
                (cx as f32, (cy - ry * shrink) as f32),
                ((cx + rx * shrink) as f32, cy as f32),
                (cx as f32, (cy + ry * shrink) as f32),
                ((cx - rx * shrink) as f32, cy as f32),
            ];
            let width = if ring % 2 == 0 { 3.5 } else { 1.4 };
            stroke_polyline(&mut mesh, &diamond, width, rgba(color, alpha), true);
        }
        mesh
    }

    /// drawCrossMarks: rotated plus-sign strokes at each mark.
    pub fn cross_marks_mesh(&self, marks: &[super::hatch::DecorMark], color: Rgb, width: f32, alpha: f64) -> Mesh {
        let mut mesh = Mesh::default();
        let mut segments = Vec::new();
        for mark in marks {
            let cos = ((mark.rotation + std::f64::consts::FRAC_PI_4).cos() * mark.size) as f32;
            let sin = ((mark.rotation + std::f64::consts::FRAC_PI_4).sin() * mark.size) as f32;
            let (x, y) = (mark.x as f32, mark.y as f32);
            segments.push(((x - cos, y - sin), (x + cos, y + sin)));
            segments.push(((x - sin, y + cos), (x + sin, y - cos)));
        }
        stroke_segments(&mut mesh, &segments, width, rgba(color, alpha));
        mesh
    }

    /// drawSquareMarks: filled squares at each mark.
    pub fn square_marks_mesh(&self, marks: &[super::hatch::DecorMark], color: Rgb, alpha: f64) -> Mesh {
        let mut mesh = Mesh::default();
        for mark in marks {
            let half = (mark.size / 2.0) as f32;
            let (x, y) = (mark.x as f32, mark.y as f32);
            fill_polygon(
                &mut mesh,
                &[(x - half, y - half), (x + half, y - half), (x + half, y + half), (x - half, y + half)],
                &[],
                &Fill::Solid(rgba(color, alpha)),
            );
        }
        mesh
    }

    /// drawRings: stroked circle outlines at each disc centre.
    pub fn rings_mesh(&self, discs: &[(f64, f64, f64)], color: Rgb, width: f32, alpha: f64) -> Mesh {
        let mut mesh = Mesh::default();
        for &(x, y, radius) in discs {
            let ring = super::hatch::circle_polygon(x as f32, y as f32, radius as f32, 56);
            stroke_polyline(&mut mesh, &ring, width, rgba(color, alpha), true);
        }
        mesh.pivot = Some(discs_center(discs));
        mesh
    }

    /// drawPolygonFillWithHoles: a filled plate with genuine transparent holes cut through.
    pub fn holes_mesh(&self, polygon: &[(f32, f32)], holes: &[Vec<(f32, f32)>], tone: Rgb, alpha: f64) -> Mesh {
        let mut mesh = Mesh::default();
        fill_polygon(&mut mesh, polygon, holes, &self.tone_fill(tone, alpha));
        mesh
    }
}
