//! The additive beat-FX overlay geometry, ported line-by-line from pendoloBeatFxDraw.ts:
//! lit dial ticks, glowing dial rings, jewel flares and spark trails, built per frame on
//! the CPU (the pools are small) and drawn in one additive pass.

use super::beatfx;
use super::parallax;
use super::scene::{ClockworkAnchors, ClockworkLayout};

const TICK_COUNT: u32 = 60;
const DIAL_SEGMENTS: u32 = 120;
const DIAL_GLOW_WIDTH: f32 = 10.0;

/// x, y, r, g, b, a (premultiplied), u, v (u < -1 = solid), height ratio.
pub const OVERLAY_STRIDE: usize = 9;
/// Enough for every tick, the dial twice, every jewel and two segments per spark.
pub const OVERLAY_MAX_VERTICES: usize = (TICK_COUNT as usize + DIAL_SEGMENTS as usize * 4 + 8 + beatfx::MAX_SPARKS * 2) * 6;

const SPARK_TRAIL: f32 = 0.045;
const SPARK_HEAD: f32 = 0.012;
const SPARK_WIDTH: f32 = 2.2;
const SPARK_HEAD_WIDTH: f32 = 2.6;

fn flare_radius(flare: f32, small: bool) -> f32 {
    (if small { 26.0 } else { 40.0 }) * (0.6 + flare.min(1.5))
}

fn spark_alpha(life: f32) -> f32 {
    (life / 0.3).clamp(0.0, 1.0)
}

fn heat(color: [u8; 3], heat: f32) -> [u8; 3] {
    [
        (color[0] as f32 + (255.0 - color[0] as f32) * heat).round() as u8,
        (color[1] as f32 + (255.0 - color[1] as f32) * heat).round() as u8,
        (color[2] as f32 + (255.0 - color[2] as f32) * heat).round() as u8,
    ]
}

/// The jewel bearings that flare: the hub and the balance are the large ones.
fn resolve_jewels(layout: &ClockworkLayout, anchors: &ClockworkAnchors, escapement_angle: f32) -> [(f32, f32, bool, f32); 8] {
    let mut jewels = [(0.0f32, 0.0f32, false, 0.0f32); 8];
    jewels[0] = (layout.center_x, layout.center_y, false, parallax::part_height("main-jewel"));
    jewels[1] = (anchors.balance_cx, anchors.balance_cy, false, parallax::part_height("balance-static"));
    jewels[2] = (anchors.trans_cx, anchors.trans_cy, true, parallax::part_height("trans-jewel"));
    jewels[3] = (anchors.second_cx, anchors.second_cy, true, parallax::part_height("second-jewel"));
    jewels[4] = (anchors.idler_cx, anchors.idler_cy, true, parallax::part_height("idler-static"));
    for index in 0..3u32 {
        let angle = escapement_angle * 0.4 + (index as f32) * std::f32::consts::TAU / 3.0;
        jewels[5 + index as usize] = (
            layout.center_x + anchors.orbit_r * angle.cos(),
            layout.center_y + anchors.orbit_r * angle.sin(),
            true,
            parallax::part_height(&format!("planet-{index}-jewel")),
        );
    }
    jewels
}

/// Where the gears mesh, for the sparks (same space as the layout).
pub fn mesh_points(layout: &ClockworkLayout) -> Vec<beatfx::MeshPoint> {
    let anchors = super::scene::anchors(layout);
    let between = |ax: f32, ay: f32, bx: f32, by: f32| beatfx::MeshPoint {
        x: (ax + bx) / 2.0,
        y: (ay + by) / 2.0,
        tx: -(by - ay),
        ty: bx - ax,
    };
    let toward_trans_x = anchors.trans_cx - layout.center_x;
    let toward_trans_y = anchors.trans_cy - layout.center_y;
    let length = { let l = toward_trans_x.hypot(toward_trans_y); if l == 0.0 { 1.0 } else { l } };
    vec![
        between(anchors.trans_cx, anchors.trans_cy, anchors.idler_cx, anchors.idler_cy),
        between(anchors.idler_cx, anchors.idler_cy, anchors.second_cx, anchors.second_cy),
        beatfx::MeshPoint {
            x: layout.center_x + (toward_trans_x / length) * layout.base_radius,
            y: layout.center_y + (toward_trans_y / length) * layout.base_radius,
            tx: -toward_trans_y,
            ty: toward_trans_x,
        },
    ]
}

fn push_quad(
    out: &mut Vec<f32>,
    corners: [f32; 8],
    color: [u8; 3],
    alpha: f32,
    radial: bool,
    height: f32,
) {
    let [x0, y0, x1, y1, x2, y2, x3, y3] = corners;
    let r = (color[0] as f32 / 255.0) * alpha;
    let g = (color[1] as f32 / 255.0) * alpha;
    let b = (color[2] as f32 / 255.0) * alpha;
    let verts: [(f32, f32, f32, f32); 6] = [
        (x0, y0, -1.0, -1.0),
        (x1, y1, 1.0, -1.0),
        (x2, y2, -1.0, 1.0),
        (x2, y2, -1.0, 1.0),
        (x1, y1, 1.0, -1.0),
        (x3, y3, 1.0, 1.0),
    ];
    for (x, y, u, v) in verts {
        out.extend_from_slice(&[x, y, r, g, b, alpha, if radial { u } else { -2.0 }, if radial { v } else { -2.0 }, height]);
    }
}

/// A line segment as a quad `width` px wide.
#[allow(clippy::too_many_arguments)]
fn push_segment(out: &mut Vec<f32>, ax: f32, ay: f32, bx: f32, by: f32, width: f32, color: [u8; 3], alpha: f32, height: f32) {
    let length = { let l = (bx - ax).hypot(by - ay); if l == 0.0 { 1.0 } else { l } };
    let nx = (-(by - ay) / length) * width * 0.5;
    let ny = ((bx - ax) / length) * width * 0.5;
    push_quad(
        out,
        [ax + nx, ay + ny, bx + nx, by + ny, ax - nx, ay - ny, bx - nx, by - ny],
        color,
        alpha,
        false,
        height,
    );
}

/// A dial ring lit as bright as `light`: a soft wide glow under a hot thin line.
fn push_lit_ring(out: &mut Vec<f32>, center_x: f32, center_y: f32, dial_r: f32, light: f32, color: [u8; 3]) {
    let height = 0.0;
    let hot = heat(color, 0.3 * light);
    for index in 0..DIAL_SEGMENTS {
        let a0 = (index as f32) * std::f32::consts::TAU / DIAL_SEGMENTS as f32;
        let a1 = ((index + 1) as f32) * std::f32::consts::TAU / DIAL_SEGMENTS as f32;
        let x0 = center_x + dial_r * a0.cos();
        let y0 = center_y + dial_r * a0.sin();
        let x1 = center_x + dial_r * a1.cos();
        let y1 = center_y + dial_r * a1.sin();
        push_segment(out, x0, y0, x1, y1, DIAL_GLOW_WIDTH, color, 0.22 * light, height);
        push_segment(out, x0, y0, x1, y1, 1.5 + 1.5 * light, hot, light, height);
    }
}

pub struct OverlayInput<'a> {
    pub layout: &'a ClockworkLayout,
    pub anchors: &'a ClockworkAnchors,
    pub escapement_angle: f32,
    pub color: [u8; 3],
}

/// Whether a frame has anything for the overlay pass to draw.
pub fn has_overlay(fx: &beatfx::BeatFxState) -> bool {
    if fx.jewel_flare > 0.01 || fx.small_jewel_flare > 0.01 {
        return true;
    }
    if fx.tick_dial_light > 0.0 || fx.outer_dial_light > 0.0 {
        return true;
    }
    (4..fx.sparks.len()).step_by(beatfx::SPARK_STRIDE).any(|at| fx.sparks[at] > 0.0)
}

/// Builds the overlay for this frame; empty = skip the pass.
pub fn build_overlay(input: &OverlayInput, fx: &beatfx::BeatFxState) -> Vec<f32> {
    if !has_overlay(fx) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let layout = input.layout;
    let (center_x, center_y, base_radius) = (layout.center_x, layout.center_y, layout.base_radius);
    if fx.tick_dial_light > 0.0 {
        let outer_tick_r = base_radius * beatfx::TICK_DIAL;
        let light = fx.tick_dial_light;
        for index in 0..TICK_COUNT {
            let angle = (index as f32) * std::f32::consts::TAU / TICK_COUNT as f32 + input.escapement_angle * 0.2;
            let tick_len = if index % 5 == 0 { 12.0 } else { 6.0 };
            let (sin, cos) = angle.sin_cos();
            push_segment(
                &mut out,
                center_x + outer_tick_r * cos,
                center_y + outer_tick_r * sin,
                center_x + (outer_tick_r + tick_len) * cos,
                center_y + (outer_tick_r + tick_len) * sin,
                1.5 + 2.5 * light,
                heat(input.color, 0.25 * light),
                0.35 + 0.65 * light,
                parallax::BEAT_OVERLAY_HEIGHT,
            );
        }
    }
    if fx.tick_dial_light > 0.0 {
        push_lit_ring(&mut out, center_x, center_y, base_radius * beatfx::TICK_DIAL, fx.tick_dial_light, input.color);
    }
    if fx.outer_dial_light > 0.0 {
        push_lit_ring(&mut out, center_x, center_y, base_radius * beatfx::OUTER_DIAL, fx.outer_dial_light, input.color);
    }
    if fx.jewel_flare > 0.01 || fx.small_jewel_flare > 0.01 {
        let hot = heat(input.color, 0.6);
        for (x, y, small, height) in resolve_jewels(layout, input.anchors, input.escapement_angle) {
            let flare = if small { fx.jewel_flare.max(fx.small_jewel_flare) } else { fx.jewel_flare };
            if flare <= 0.01 {
                continue;
            }
            let r = flare_radius(flare, small);
            push_quad(
                &mut out,
                [x - r, y - r, x + r, y - r, x - r, y + r, x + r, y + r],
                hot,
                flare.min(1.0),
                true,
                height,
            );
        }
    }
    let tail = input.color;
    let head = heat(input.color, 0.8);
    for p in (0..fx.sparks.len()).step_by(beatfx::SPARK_STRIDE) {
        let life = fx.sparks[p + 4];
        if life <= 0.0 {
            continue;
        }
        let x = fx.sparks[p];
        let y = fx.sparks[p + 1];
        let vx = fx.sparks[p + 2];
        let vy = fx.sparks[p + 3];
        let alpha = spark_alpha(life);
        push_segment(&mut out, x, y, x - vx * SPARK_TRAIL, y - vy * SPARK_TRAIL, SPARK_WIDTH, tail, alpha, parallax::BEAT_OVERLAY_HEIGHT);
        push_segment(&mut out, x, y, x - vx * SPARK_HEAD, y - vy * SPARK_HEAD, SPARK_HEAD_WIDTH, head, alpha, parallax::BEAT_OVERLAY_HEIGHT);
    }
    out
}
