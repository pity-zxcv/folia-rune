// Original tempera/compositions/temperaBandCompositions.ts: horizontal strata. With Tempera's
// vertical flow these read as depth: the frame descends through the bands, which is what
// turns a shot hand-off into a dive rather than a cut.
use crate::seed_hash::hash01;

use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::{cross_row, dot_row, hatch_spec, rect_polygon, wavy_path};
use crate::styles::tempera::types::TemperaShotKind;

fn rect(x: f64, y: f64, width: f64, height: f64) -> Vec<(f32, f32)> {
    rect_polygon(x as f32, y as f32, width as f32, height as f32)
}

fn opts() -> BlockOptions {
    BlockOptions::default()
}

pub fn draw(ctx: &mut CompCtx) {
    match ctx.kind {
        TemperaShotKind::BandStrip => band_strip(ctx),
        TemperaShotKind::HorizonBand => horizon_band(ctx),
        TemperaShotKind::DeepDive => deep_dive(ctx),
        TemperaShotKind::ToneRamp => tone_ramp(ctx),
        TemperaShotKind::DoubleBand => double_band(ctx),
        TemperaShotKind::TiltBand => tilt_band(ctx),
        TemperaShotKind::EdgeRails => edge_rails(ctx),
        TemperaShotKind::GradientWall => gradient_wall(ctx),
        TemperaShotKind::Terrace => terrace(ctx),
        _ => {}
    }
}

fn band_strip(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let band_y = height * 0.37;
    let band_height = height * 0.3;
    let band = ctx.polygon_mesh(&rect(-bleed, band_y, width + bleed * 2.0, band_height), ctx.palette.tone3, 0.96);
    ctx.add(band, BlockOptions { span: Some(0.55), enter_dx: Some(-width * 0.5), ..opts() });
    // Guide lines hug the band edges; the lyric inverts against the mid tone between them.
    let guides = ctx.lines_mesh(
        &[
            ((-bleed) as f32, (band_y - 10.0) as f32).pair_to((width + bleed) as f32, (band_y - 22.0) as f32),
            ((-bleed) as f32, (band_y + band_height + 22.0) as f32)
                .pair_to((width + bleed) as f32, (band_y + band_height + 10.0) as f32),
        ],
        ctx.palette.tone4,
        1.4,
        0.75,
    );
    ctx.add(guides, BlockOptions { delay: Some(0.12), enter_dx: Some(width * 0.25), ..opts() });

    if !ctx.show_decor {
        return;
    }
    let crosses = ctx.cross_marks_mesh(
        &cross_row(ctx.seed, 17, width * 0.06, band_y - height * 0.16, 4, width * 0.055, 9.0, 0.0),
        ctx.palette.ink,
        2.0,
        0.8,
    );
    ctx.add(crosses, BlockOptions { delay: Some(0.2), span: Some(0.5), ..opts() });
    let squares = ctx.square_marks_mesh(
        &dot_row(
            ctx.seed,
            19,
            width * 0.94,
            band_y + band_height + height * 0.06,
            3,
            height * 0.05,
            6.0,
            std::f64::consts::FRAC_PI_2,
        ),
        ctx.palette.ink,
        0.75,
    );
    ctx.add(squares, BlockOptions { delay: Some(0.26), drift: true, ..opts() });
}

// Small helper keeping the line literals readable.
trait PairTo {
    fn pair_to(self, x2: f32, y2: f32) -> ((f32, f32), (f32, f32));
}

impl PairTo for (f32, f32) {
    fn pair_to(self, x2: f32, y2: f32) -> ((f32, f32), (f32, f32)) {
        (self, (x2, y2))
    }
}

/// A waterline: light above, dense below, with a wavy meniscus between the two.
fn horizon_band(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let waterline = height * (0.5 + hash01(ctx.seed, 1, 23) * 0.12);
    let sky = ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, waterline + bleed), ctx.palette.tone1, 0.94);
    ctx.add(sky, BlockOptions { span: Some(0.55), enter_dy: Some(-height * 0.3), ..opts() });
    let water_poly = rect(-bleed, waterline, width + bleed * 2.0, height - waterline + bleed);
    let water = ctx.polygon_mesh(&water_poly, ctx.palette.tone3, 0.95);
    ctx.add(water, BlockOptions { delay: Some(0.05), span: Some(0.55), enter_dy: Some(height * 0.3), ..opts() });
    let mut spec = hatch_spec(ctx.seed, 29, 1.0);
    spec.angle = 0.0;
    let hatch = ctx.hatch_mesh(&water_poly, spec, ctx.palette.tone4, 0.55);
    ctx.add(hatch, BlockOptions { delay: Some(0.1), span: Some(0.55), grow: true, ..opts() });
    let meniscus = ctx.polyline_mesh(
        &wavy_path(ctx.seed, 31, -bleed, width + bleed, waterline, height * 0.012, 30),
        ctx.palette.ink,
        2.2,
        0.85,
    );
    ctx.add(meniscus, BlockOptions { delay: Some(0.16), span: Some(0.5), ..opts() });
}

/// Stacked strata that get denser toward the bottom of the frame.
fn deep_dive(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tones = [ctx.palette.tone1, ctx.palette.tone2, ctx.palette.tone3, ctx.palette.tone4];
    let band_height = (height + bleed * 2.0) / tones.len() as f64;
    for (index, tone) in tones.iter().enumerate() {
        let top = -bleed + band_height * index as f64;
        let band = ctx.polygon_mesh(&rect(-bleed, top, width + bleed * 2.0, band_height + 1.0), *tone, 0.95);
        ctx.add(
            band,
            BlockOptions { delay: Some(index as f64 * 0.06), span: Some(0.55), enter_dy: Some(height * 0.3), ..opts() },
        );
        if index == 0 {
            continue;
        }
        let seam = ctx.polyline_mesh(
            &wavy_path(ctx.seed, 37 + index as u32, -bleed, width + bleed, top, height * 0.008, 24),
            ctx.palette.paper,
            1.6,
            0.5,
        );
        ctx.add(seam, BlockOptions { delay: Some(index as f64 * 0.06 + 0.05), span: Some(0.5), ..opts() });
    }
}

/// A density ramp instead of discrete panels: same hatch angle, tightening spacing.
fn tone_ramp(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let spec = hatch_spec(ctx.seed, 41, 1.0);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.92);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let steps = 4;
    for index in 0..steps {
        let column_width = (width + bleed * 2.0) / steps as f64;
        let column = rect(-bleed + column_width * index as f64, -bleed, column_width, height + bleed * 2.0);
        let mut step_spec = spec;
        step_spec.spacing *= 1.6 - index as f64 * 0.32;
        let hatch = ctx.hatch_mesh(&column, step_spec, ctx.palette.tone4, 0.6);
        ctx.add(hatch, BlockOptions { delay: Some(index as f64 * 0.06), span: Some(0.55), grow: true, ..opts() });
    }
}

/// Two rails with a bright slot between them; the lyric sits in the slot.
fn double_band(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let slot = height * (0.2 + hash01(ctx.seed, 51, 43) * 0.08);
    let rail = height * 0.3;
    let top = (height - slot) / 2.0 - rail;
    let upper = ctx.polygon_mesh(&rect(-bleed, top, width + bleed * 2.0, rail), ctx.palette.tone3, 0.95);
    ctx.add(upper, BlockOptions { span: Some(0.55), enter_dx: Some(-width * 0.4), ..opts() });
    let lower = ctx.polygon_mesh(&rect(-bleed, top + rail + slot, width + bleed * 2.0, rail), ctx.palette.tone4, 0.95);
    ctx.add(lower, BlockOptions { delay: Some(0.07), span: Some(0.55), enter_dx: Some(width * 0.4), ..opts() });
}

/// One band rotated off the horizontal, running past both edges.
fn tilt_band(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let lean = height * (0.14 + hash01(ctx.seed, 53, 47) * 0.14);
    let half = height * 0.17;
    let band: Vec<(f32, f32)> = [
        (-bleed, height / 2.0 + lean - half),
        (width + bleed, height / 2.0 - lean - half),
        (width + bleed, height / 2.0 - lean + half),
        (-bleed, height / 2.0 + lean + half),
    ]
    .iter()
    .map(|&(x, y)| (x as f32, y as f32))
    .collect();
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let slab = ctx.polygon_mesh(&band, ctx.palette.tone4, 0.95);
    ctx.add(slab, BlockOptions { delay: Some(0.06), span: Some(0.55), enter_dx: Some(-width * 0.35), ..opts() });
    let mut spec = hatch_spec(ctx.seed, 59, 1.0);
    spec.angle = std::f64::consts::FRAC_PI_2;
    let hatch = ctx.hatch_mesh(&band, spec, ctx.palette.paper, 0.3);
    ctx.add(hatch, BlockOptions { delay: Some(0.12), span: Some(0.55), grow: true, ..opts() });
}

/// Heavy rails hugging the top and bottom edges, leaving the middle open.
fn edge_rails(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let rail = height * (0.16 + hash01(ctx.seed, 61, 53) * 0.06);
    let top_rail = ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, rail + bleed), ctx.palette.tone3, 0.94);
    ctx.add(top_rail, BlockOptions { span: Some(0.55), enter_dy: Some(-height * 0.2), ..opts() });
    let bottom_rail =
        ctx.polygon_mesh(&rect(-bleed, height - rail, width + bleed * 2.0, rail + bleed), ctx.palette.tone3, 0.94);
    ctx.add(bottom_rail, BlockOptions { delay: Some(0.06), span: Some(0.55), enter_dy: Some(height * 0.2), ..opts() });
    if !ctx.show_decor {
        return;
    }
    let guides = ctx.lines_mesh(
        &[
            ((-bleed) as f32, (rail + 8.0) as f32).pair_to((width + bleed) as f32, (rail + 8.0) as f32),
            ((-bleed) as f32, (height - rail - 8.0) as f32)
                .pair_to((width + bleed) as f32, (height - rail - 8.0) as f32),
        ],
        ctx.palette.tone4,
        1.2,
        0.6,
    );
    ctx.add(guides, BlockOptions { delay: Some(0.16), span: Some(0.5), enter_dx: Some(width * 0.2), ..opts() });
}

/// One full-bleed tone whose hatch tightens toward one edge - a tonal wall, not a band.
fn gradient_wall(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let spec = hatch_spec(ctx.seed, 67, 1.0);
    let downward = hash01(ctx.seed, 71, 59) > 0.5;
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone2, 0.94);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let steps = 5;
    let band_height = height / steps as f64;
    for index in 0..steps {
        let rank = if downward { index } else { steps - 1 - index };
        let top = band_height * index as f64 - if index == 0 { bleed } else { 0.0 };
        let bottom = band_height * (index + 1) as f64 + if index == steps - 1 { bleed } else { 0.0 };
        let mut step_spec = spec;
        step_spec.spacing *= 1.9 - rank as f64 * 0.34;
        let hatch =
            ctx.hatch_mesh(&rect(-bleed, top, width + bleed * 2.0, bottom - top), step_spec, ctx.palette.tone4, 0.55);
        ctx.add(hatch, BlockOptions { delay: Some(index as f64 * 0.05), span: Some(0.55), grow: true, ..opts() });
    }
}

/// Stepped bands, each starting further in than the one above it.
fn terrace(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tones = [ctx.palette.tone1, ctx.palette.tone2, ctx.palette.tone3, ctx.palette.tone4];
    let band_height = height / tones.len() as f64;
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    for (index, tone) in tones.iter().enumerate() {
        let left = width * index as f64 * 0.14 - bleed;
        let top = band_height * index as f64 - if index == 0 { bleed } else { 0.0 };
        let bottom = band_height * (index + 1) as f64 + if index == tones.len() - 1 { bleed } else { 1.0 };
        let band = ctx.polygon_mesh(&rect(left, top, width + bleed * 2.0 - left - bleed, bottom - top), *tone, 0.94);
        ctx.add(
            band,
            BlockOptions {
                delay: Some(index as f64 * 0.06),
                span: Some(0.55),
                enter_dx: Some(-width * 0.25),
                ..opts()
            },
        );
    }
}
