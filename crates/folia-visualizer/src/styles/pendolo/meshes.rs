// Original pendoloClockworkMeshes.ts: the cached local-space clockwork mesh with a per-vertex
// part id — one draw, uniform transform table. Strokes are tessellated the way Canvas2D does:
// miter joins falling back to bevels past a limit of 10, butt caps, neighbouring segments sharing
// their join vertices so translucent strokes cover every pixel once.
use super::parallax::part_height;
use super::scene::{ClockworkLayout, anchors};
use folia_core::Rgb;

/// x, y, r, g, b, a, partId
pub const MESH_STRIDE: usize = 7;
/// Part limit: the original parts (about 24) plus the parallax base lines.
pub const MAX_PARTS: usize = 44;
/// Canvas2D's default miterLimit; sharper joins are bevelled, as Canvas2D does.
const MITER_LIMIT: f32 = 10.0;

/// The gear wall's opacity relative to the teeth stroke.
const GEAR_WALL_ALPHA: f32 = 0.18;

pub fn rgba(rgb: Rgb, alpha: f32) -> [f32; 4] {
    [rgb.r as f32 / 255.0, rgb.g as f32 / 255.0, rgb.b as f32 / 255.0, alpha]
}

#[derive(Clone, Copy, Default)]
pub struct MotionSample {
    pub escapement_angle: f32,
    pub phase: f32,
    pub bass_oscillation: f32,
    pub second_gear_angle: f32,
    /// Added to the transmission gear's turn; 0 without the beat effect.
    pub trans_beat_angle: f32,
}

type OriginFn = std::sync::Arc<dyn Fn(&MotionSample) -> (f32, f32) + Send + Sync>;
type RotationFn = std::sync::Arc<dyn Fn(&MotionSample) -> f32 + Send + Sync>;

pub struct Part {
    /// World-space origin for the local vertices (supports the planetary orbit).
    pub origin: OriginFn,
    /// Spin around the origin in radians.
    pub rotation: RotationFn,
    /// Height above the dial plane as a share of the wheel radius, for layered parallax.
    pub height: f32,
}

enum Outline {
    Polyline { pts: Vec<(f32, f32)>, width: f32, rgba: [f32; 4], part_key: String },
    Circle { cx: f32, cy: f32, radius: f32, segments: u32, width: f32, rgba: [f32; 4], part_key: String },
}

struct FaceOutline {
    part_key: String,
    pts: Vec<(f32, f32)>,
    filled: bool,
}

struct FaceHole {
    part_key: String,
    cx: f32,
    cy: f32,
    radius: f32,
}

#[derive(Default)]
struct MeshBuilder {
    data: Vec<f32>,
    active_part: u32,
    active_key: String,
    gear_outlines: Vec<Outline>,
    face_outlines: Vec<FaceOutline>,
    face_holes: Vec<FaceHole>,
    record_outlines: bool,
}

impl MeshBuilder {
    fn vertex_count(&self) -> usize {
        self.data.len() / MESH_STRIDE
    }

    fn push_vert(&mut self, x: f32, y: f32, rgba: [f32; 4]) {
        self.data.extend_from_slice(&[x, y, rgba[0], rgba[1], rgba[2], rgba[3], self.active_part as f32]);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_tri(&mut self, ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32, rgba: [f32; 4]) {
        self.push_vert(ax, ay, rgba);
        self.push_vert(bx, by, rgba);
        self.push_vert(cx, cy, rgba);
    }

    fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, rgba: [f32; 4], extend: f32) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = dx.hypot(dy);
        if len < 1e-6 {
            return;
        }
        let ux = dx / len;
        let uy = dy / len;
        let hw = width * 0.5;
        let nx = -uy * hw;
        let ny = ux * hw;
        let ax = x0 - ux * extend;
        let ay = y0 - uy * extend;
        let bx = x1 + ux * extend;
        let by = y1 + uy * extend;
        self.push_tri(ax + nx, ay + ny, ax - nx, ay - ny, bx + nx, by + ny, rgba);
        self.push_tri(ax - nx, ay - ny, bx - nx, by - ny, bx + nx, by + ny, rgba);
    }

    /// Strokes a polyline the way Canvas2D does by default: miter joins (bevel past the limit)
    /// and butt caps. Neighbouring segments share their join vertices, so a translucent stroke
    /// covers every pixel once.
    fn polyline(&mut self, points: &[(f32, f32)], width: f32, rgba: [f32; 4], closed: bool) {
        // Coincident points would give a zero-length segment with no direction.
        let mut pts: Vec<(f32, f32)> = Vec::with_capacity(points.len());
        for (index, point) in points.iter().enumerate() {
            let keep = match index.checked_sub(1).map(|previous| points[previous]) {
                Some(previous) => (point.0 - previous.0).hypot(point.1 - previous.1) > 1e-6,
                None => true,
            };
            if keep {
                pts.push(*point);
            }
        }
        if closed && pts.len() > 2 {
            let first = pts[0];
            let last = pts[pts.len() - 1];
            if (first.0 - last.0).hypot(first.1 - last.1) <= 1e-6 {
                pts.pop();
            }
        }
        let n = pts.len();
        if n < 2 {
            return;
        }
        let hw = width * 0.5;
        let segment_count = if closed { n } else { n - 1 };
        // Unit normal of segment i (from pts[i] to pts[i + 1]).
        let mut normals = Vec::with_capacity(segment_count);
        for i in 0..segment_count {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            normals.push((-(b.1 - a.1) / len, (b.0 - a.0) / len));
        }
        // Offsets of each segment's start and end corners: shared miters where they fit,
        // the segment's own normal (butt end or bevel side) where they do not.
        let mut starts: Vec<(f32, f32)> = normals.iter().map(|n| (n.0 * hw, n.1 * hw)).collect();
        let mut ends = starts.clone();
        let mut bevels: Vec<((f32, f32), (f32, f32), (f32, f32))> = Vec::new();
        let join_count = if closed { n } else { n.saturating_sub(2) };
        for j in 0..join_count {
            let incoming = if closed { (j + segment_count - 1) % segment_count } else { j };
            let outgoing = if closed { j } else { j + 1 };
            if outgoing >= segment_count {
                break;
            }
            let vertex = pts[if closed { j } else { j + 1 }];
            let n1 = normals[incoming];
            let n2 = normals[outgoing];
            let mx = n1.0 + n2.0;
            let my = n1.1 + n2.1;
            let m_len = mx.hypot(my);
            let cos_half = m_len / 2.0;
            if m_len > 1e-6 && cos_half > 1e-9 && 1.0 / cos_half <= MITER_LIMIT {
                let scale = hw / cos_half / m_len;
                let miter = (mx * scale, my * scale);
                ends[incoming] = miter;
                starts[outgoing] = miter;
            } else {
                // Which side is outside the turn decides which corners the bevel joins.
                let turn = n1.0 * n2.1 - n1.1 * n2.0;
                let side = if turn > 0.0 { -1.0 } else { 1.0 };
                bevels.push((vertex, (n1.0 * hw * side, n1.1 * hw * side), (n2.0 * hw * side, n2.1 * hw * side)));
            }
        }
        for i in 0..segment_count {
            let p0 = pts[i];
            let p1 = pts[(i + 1) % n];
            let s0 = starts[i];
            let e0 = ends[i];
            self.push_tri(p0.0 + s0.0, p0.1 + s0.1, p0.0 - s0.0, p0.1 - s0.1, p1.0 + e0.0, p1.1 + e0.1, rgba);
            self.push_tri(p0.0 - s0.0, p0.1 - s0.1, p1.0 - e0.0, p1.1 - e0.1, p1.0 + e0.0, p1.1 + e0.1, rgba);
        }
        for (point, from, to) in bevels {
            self.push_tri(point.0, point.1, point.0 + from.0, point.1 + from.1, point.0 + to.0, point.1 + to.1, rgba);
        }
    }

    fn circle_stroke(&mut self, cx: f32, cy: f32, radius: f32, width: f32, rgba: [f32; 4], segments: u32) {
        if radius <= 0.0 || width <= 0.0 {
            return;
        }
        let hw = width * 0.5;
        let inner = (radius - hw).max(0.0);
        let outer = radius + hw;
        let segs = segments.max((radius * 1.25).ceil() as u32).max(3);
        for i in 0..segs {
            let a0 = (i as f32) * std::f32::consts::TAU / segs as f32;
            let a1 = ((i + 1) as f32) * std::f32::consts::TAU / segs as f32;
            let (c0, s0) = (a0.cos(), a0.sin());
            let (c1, s1) = (a1.cos(), a1.sin());
            self.push_tri(
                cx + outer * c0,
                cy + outer * s0,
                cx + inner * c0,
                cy + inner * s0,
                cx + outer * c1,
                cy + outer * s1,
                rgba,
            );
            self.push_tri(
                cx + inner * c0,
                cy + inner * s0,
                cx + inner * c1,
                cy + inner * s1,
                cx + outer * c1,
                cy + outer * s1,
                rgba,
            );
        }
    }

    fn filled_polygon_from_center(&mut self, cx: f32, cy: f32, points: &[(f32, f32)], rgba: [f32; 4]) {
        if points.len() < 3 {
            return;
        }
        for i in 0..points.len() {
            let p0 = points[i];
            let p1 = points[(i + 1) % points.len()];
            self.push_tri(cx, cy, p0.0, p0.1, p1.0, p1.1, rgba);
        }
    }

    /// The gear side wall for layered parallax: a quad along each outline segment, the top edge
    /// owned by `top_part` (the gear itself), the bottom by `bottom_part` (its base line) — same
    /// origin and rotation, different height; projected they connect into the gear's flank.
    fn wall(&mut self, points: &[(f32, f32)], top_part: u32, bottom_part: u32, rgba: [f32; 4]) {
        for i in 0..points.len() {
            let p0 = points[i];
            let p1 = points[(i + 1) % points.len()];
            let vert = |mesh: &mut MeshBuilder, p: (f32, f32), part: u32| {
                mesh.data.extend_from_slice(&[p.0, p.1, rgba[0], rgba[1], rgba[2], rgba[3], part as f32]);
            };
            vert(self, p0, top_part);
            vert(self, p0, bottom_part);
            vert(self, p1, top_part);
            vert(self, p1, top_part);
            vert(self, p0, bottom_part);
            vert(self, p1, bottom_part);
        }
    }

    fn arrow_head(&mut self, tip_x: f32, tip_y: f32, rgba: [f32; 4]) {
        self.push_tri(tip_x, tip_y - 4.0, tip_x + 8.0, tip_y, tip_x, tip_y + 4.0, rgba);
    }
}

fn gear_teeth_points(radius: f32, teeth_count: u32, tooth_depth: f32) -> Vec<(f32, f32)> {
    let inner_r = radius - tooth_depth;
    let outer_r = radius;
    let angle_per_tooth = std::f32::consts::TAU / teeth_count as f32;
    let mut pts = Vec::with_capacity(teeth_count as usize * 4);
    for i in 0..teeth_count {
        let base_angle = i as f32 * angle_per_tooth;
        let angles = [
            base_angle - angle_per_tooth * 0.22,
            base_angle - angle_per_tooth * 0.12,
            base_angle + angle_per_tooth * 0.12,
            base_angle + angle_per_tooth * 0.22,
        ];
        let radii = [inner_r, outer_r, outer_r, inner_r];
        for k in 0..4 {
            pts.push((radii[k] * angles[k].cos(), radii[k] * angles[k].sin()));
        }
    }
    pts
}

fn append_gear(
    mesh: &mut MeshBuilder,
    radius: f32,
    teeth: u32,
    depth: f32,
    stroke: [f32; 4],
    width: f32,
    fill: Option<[f32; 4]>,
) {
    let pts = gear_teeth_points(radius, teeth, depth);
    if let Some(fill) = fill {
        mesh.filled_polygon_from_center(0.0, 0.0, &pts, fill);
    }
    mesh.polyline(&pts, width, stroke, true);
    if mesh.record_outlines {
        mesh.gear_outlines.push(Outline::Polyline {
            pts: pts.clone(),
            width,
            rgba: stroke,
            part_key: mesh.active_key.clone(),
        });
        mesh.face_outlines.push(FaceOutline { part_key: mesh.active_key.clone(), pts, filled: fill.is_some() });
    }
}

fn append_spoked_wheel(mesh: &mut MeshBuilder, hub_r: f32, rim_r: f32, spokes: u32, stroke: [f32; 4], width: f32) {
    // The hub ring, the rim ring and the holes need base lines under parallax too: through a hole
    // its own lower edge shows.
    let circle = |mesh: &mut MeshBuilder, cx: f32, cy: f32, radius: f32, segments: u32| {
        mesh.circle_stroke(cx, cy, radius, width, stroke, segments);
        if mesh.record_outlines {
            mesh.gear_outlines.push(Outline::Circle {
                cx,
                cy,
                radius,
                segments,
                width,
                rgba: stroke,
                part_key: mesh.active_key.clone(),
            });
        }
    };
    circle(mesh, 0.0, 0.0, hub_r, 64);
    circle(mesh, 0.0, 0.0, rim_r, 64);
    let angle_step = std::f32::consts::TAU / spokes as f32;
    for i in 0..spokes {
        let a = i as f32 * angle_step;
        mesh.line(hub_r * a.cos(), hub_r * a.sin(), rim_r * a.cos(), rim_r * a.sin(), width, stroke, 0.0);
    }
    let mid_r = (hub_r + rim_r) * 0.5;
    let hole_r = (rim_r - hub_r) * 0.22;
    for i in 0..spokes {
        let a = i as f32 * angle_step + angle_step * 0.5;
        circle(mesh, mid_r * a.cos(), mid_r * a.sin(), hole_r, 24);
        if mesh.record_outlines {
            mesh.face_holes.push(FaceHole {
                part_key: mesh.active_key.clone(),
                cx: mid_r * a.cos(),
                cy: mid_r * a.sin(),
                radius: hole_r,
            });
        }
    }
}

fn append_hairspring(mesh: &mut MeshBuilder, start_r: f32, end_r: f32, coils: f32, stroke: [f32; 4], width: f32) {
    let total_angle = coils * std::f32::consts::TAU;
    let steps = (coils * 60.0).round() as u32;
    let pts: Vec<(f32, f32)> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let angle = t * total_angle;
            let r = start_r + (end_r - start_r) * t.powf(0.9);
            (r * angle.cos(), r * angle.sin())
        })
        .collect();
    mesh.polyline(&pts, width, stroke, false);
}

fn append_jewel(
    mesh: &mut MeshBuilder,
    outer_r: f32,
    inner_r: f32,
    stroke_outer: [f32; 4],
    stroke_inner: [f32; 4],
    outer_width: f32,
    inner_width: f32,
) {
    mesh.circle_stroke(0.0, 0.0, outer_r, outer_width, stroke_outer, 28);
    mesh.circle_stroke(0.0, 0.0, inner_r, inner_width, stroke_inner, 20);
}

/// The decor palette: theme-tinted stroke/fill colours scaled by the decor intensity.
pub struct Palette {
    pub multiplier: f32,
    pub primary10: [f32; 4],
    pub primary15: [f32; 4],
    pub accent35: [f32; 4],
    pub gear_primary: [f32; 4],
    pub gear_primary_subtle: [f32; 4],
    pub gear_accent: [f32; 4],
    pub gear_accent_strong: [f32; 4],
    pub planet_gear: [f32; 4],
    pub jewel_fill: [f32; 4],
    pub jewel_stroke: [f32; 4],
    pub main_gear_fill: [f32; 4],
    pub balance_gear_fill: [f32; 4],
    pub second_gear_fill: [f32; 4],
    pub bevel_ring: [f32; 4],
    pub rivet_stroke: [f32; 4],
    pub guilloche_alt: [f32; 4],
    pub geneva_alt: [f32; 4],
    pub idler_stroke: [f32; 4],
    pub idler_inner: [f32; 4],
}

pub fn palette(primary: Rgb, accent: Rgb, full_decor: bool) -> Palette {
    let m = if full_decor { 1.0 } else { 0.6 };
    // The lyric guide rings/ticks stay subtle; only the mechanical assembly lifts above them.
    Palette {
        multiplier: m,
        primary10: rgba(primary, 0.10 * m),
        primary15: rgba(primary, 0.15 * m),
        accent35: rgba(accent, 0.35 * m),
        gear_primary: rgba(primary, 0.42 * m),
        gear_primary_subtle: rgba(primary, 0.32 * m),
        gear_accent: rgba(accent, 0.58 * m),
        gear_accent_strong: rgba(accent, 0.72 * m),
        planet_gear: rgba(primary, 0.24 * m),
        jewel_fill: rgba(accent, 0.28 * m),
        jewel_stroke: rgba(accent, 0.65 * m),
        main_gear_fill: rgba(accent, 0.08 * m),
        balance_gear_fill: rgba(accent, 0.10 * m),
        second_gear_fill: rgba(accent, 0.06 * m),
        bevel_ring: rgba(primary, 0.18 * m),
        rivet_stroke: rgba(primary, 0.25 * m),
        guilloche_alt: rgba(primary, 0.07 * m),
        geneva_alt: rgba(primary, 0.06 * m),
        idler_stroke: rgba(primary, 0.28 * m),
        idler_inner: rgba(primary, 0.18 * m),
    }
}

/// One occluder face for the depth pass: the fan triangulating the gear's teeth outline and the
/// holes punched out of it (through a hole the layer below shows).
pub struct OccluderFace {
    pub fan_start: usize,
    pub fan_count: usize,
    pub hole_start: usize,
    pub hole_count: usize,
}

pub struct CachedScene {
    pub data: Vec<f32>,
    pub parts: Vec<Part>,
    pub vertex_count: usize,
    /// The gear top faces for the occlusion pass (same vertex format); only with parallax.
    pub face_data: Vec<f32>,
    pub faces: Vec<OccluderFace>,
}

fn fixed_origin(x: f32, y: f32) -> OriginFn {
    std::sync::Arc::new(move |_| (x, y))
}

fn fixed_rotation(angle: f32) -> RotationFn {
    std::sync::Arc::new(move |_| angle)
}

/// When a hole's owner and the face it punches are different parts (they turn differently),
/// they line up here.
fn hole_face_part(part_key: &str) -> &str {
    match part_key {
        "second-spoke" => "second-spin",
        other => other,
    }
}

/// Builds the rest-pose mesh scene. Pieces sharing a transform share a part id for one draw call.
/// `parallax` adds the base lines, side walls and occluder faces of the layered projection.
#[allow(clippy::too_many_arguments)]
pub fn build_scene(layout: &ClockworkLayout, decor: &str, primary: Rgb, accent: Rgb, parallax: bool) -> CachedScene {
    let mut mesh = MeshBuilder::default();
    let mut parts: Vec<Part> = Vec::new();
    let mut part_keys = std::collections::HashMap::new();

    if decor == "none" {
        return CachedScene { data: mesh.data, parts, vertex_count: 0, face_data: Vec::new(), faces: Vec::new() };
    }

    let &ClockworkLayout { center_x, center_y, base_radius, .. } = layout;
    let geo = anchors(layout);
    let pal = palette(primary, accent, decor == "full");
    let m = pal.multiplier;
    let main_origin = fixed_origin(center_x, center_y);

    mesh.record_outlines = parallax;

    macro_rules! push_part {
        ($key:expr, $build:expr, $origin:expr, $rotation:expr) => {{
            let key: &str = $key;
            let next = parts.len() as u32;
            let part_id = *part_keys.entry(key.to_owned()).or_insert_with(|| {
                parts.push(Part { origin: $origin, rotation: $rotation, height: part_height(key) });
                next
            });
            mesh.active_part = part_id;
            mesh.active_key = key.to_owned();
            #[allow(clippy::redundant_closure_call)]
            ($build)(&mut mesh);
        }};
    }

    // Note: closures for origins/rotations are constructed before the macro invocations that move them.
    push_part!(
        "main-static",
        |mesh: &mut MeshBuilder| {
            let ring = pal.primary15;
            for f in [0.3f32, 0.6, 0.85, 1.15, 1.4] {
                mesh.circle_stroke(0.0, 0.0, base_radius * f, 1.0, ring, 64);
            }
            mesh.circle_stroke(0.0, 0.0, base_radius * 0.88, 0.8, pal.bevel_ring, 64);
            mesh.circle_stroke(0.0, 0.0, base_radius * 0.92, 0.8, pal.bevel_ring, 64);
        },
        main_origin,
        fixed_rotation(0.0)
    );

    // The centre jewel is its own part: under parallax it floats above the sun gear and must not
    // stay on the dial plane to be covered.
    push_part!(
        "main-jewel",
        |mesh: &mut MeshBuilder| {
            append_jewel(mesh, 4.5, 2.5, pal.jewel_stroke, pal.jewel_fill, 1.2, 0.8);
        },
        fixed_origin(center_x, center_y),
        fixed_rotation(0.0)
    );

    push_part!(
        "main-ticks",
        |mesh: &mut MeshBuilder| {
            let outer_tick_r = base_radius * 1.15;
            for i in 0..60 {
                let angle = (i as f32) * std::f32::consts::TAU / 60.0;
                let major = i % 5 == 0;
                let tick_len = if major { 12.0 } else { 6.0 };
                mesh.line(
                    outer_tick_r * angle.cos(),
                    outer_tick_r * angle.sin(),
                    (outer_tick_r + tick_len) * angle.cos(),
                    (outer_tick_r + tick_len) * angle.sin(),
                    if major { 1.5 } else { 1.0 },
                    if major { pal.accent35 } else { pal.primary15 },
                    0.0,
                );
            }
        },
        fixed_origin(center_x, center_y),
        std::sync::Arc::new(|motion: &MotionSample| motion.escapement_angle * 0.2)
    );

    push_part!(
        "main-esc",
        |mesh: &mut MeshBuilder| {
            append_gear(mesh, base_radius + 8.0, 36, 10.0, pal.gear_accent, 2.2, Some(pal.main_gear_fill));
            append_spoked_wheel(mesh, base_radius * 0.2, base_radius * 0.85, 6, pal.gear_primary, 1.8);
            let guilloche_inner = base_radius * 0.62;
            let guilloche_outer = base_radius * 0.83;
            for i in 0..48 {
                let a = (i as f32) * std::f32::consts::TAU / 48.0;
                let inner = if i % 2 == 0 {
                    guilloche_inner
                } else {
                    guilloche_inner + (guilloche_outer - guilloche_inner) * 0.3
                };
                mesh.line(
                    inner * a.cos(),
                    inner * a.sin(),
                    guilloche_outer * a.cos(),
                    guilloche_outer * a.sin(),
                    0.7,
                    if i % 2 == 0 { pal.primary10 } else { pal.guilloche_alt },
                    0.0,
                );
            }
            let rivet_r = base_radius * 0.96;
            for i in 0..12 {
                let a = (i as f32) * std::f32::consts::TAU / 12.0;
                mesh.circle_stroke(rivet_r * a.cos(), rivet_r * a.sin(), 2.2, 0.8, pal.rivet_stroke, 16);
            }
        },
        fixed_origin(center_x, center_y),
        std::sync::Arc::new(|motion: &MotionSample| motion.escapement_angle)
    );

    push_part!(
        "main-sun",
        |mesh: &mut MeshBuilder| {
            append_gear(mesh, base_radius * 0.22, 12, 6.0, pal.gear_accent_strong, 2.1, None);
        },
        fixed_origin(center_x, center_y),
        std::sync::Arc::new(|motion: &MotionSample| -motion.escapement_angle * 2.5)
    );

    for idx in 0..3u32 {
        let orbit_r = geo.orbit_r;
        let planet_origin: OriginFn = std::sync::Arc::new(move |motion: &MotionSample| {
            let planet_angle = motion.escapement_angle * 0.4 + (idx as f32) * std::f32::consts::TAU / 3.0;
            (center_x + orbit_r * planet_angle.cos(), center_y + orbit_r * planet_angle.sin())
        });
        let planet_r = geo.planet_r;
        let key = format!("planet-{idx}-gear");
        push_part!(
            &key,
            |mesh: &mut MeshBuilder| {
                append_gear(mesh, planet_r, 14, 5.0, pal.planet_gear, 1.7, None);
            },
            std::sync::Arc::clone(&planet_origin),
            std::sync::Arc::new(move |motion: &MotionSample| -motion.escapement_angle * 3.0 + idx as f32 * 0.5)
        );
        let key = format!("planet-{idx}-jewel");
        push_part!(
            &key,
            |mesh: &mut MeshBuilder| {
                append_jewel(mesh, 3.5, 1.8, pal.jewel_stroke, pal.jewel_fill, 1.0, 0.7);
            },
            planet_origin,
            fixed_rotation(0.0)
        );
    }

    push_part!(
        "balance-gear",
        |mesh: &mut MeshBuilder| {
            append_gear(mesh, geo.balance_r, 20, 7.0, pal.gear_accent_strong, 2.1, Some(pal.balance_gear_fill));
        },
        fixed_origin(geo.balance_cx, geo.balance_cy),
        std::sync::Arc::new(|motion: &MotionSample| motion.phase * 0.1)
    );

    push_part!(
        "balance-static",
        |mesh: &mut MeshBuilder| {
            mesh.circle_stroke(0.0, 0.0, geo.balance_r * 0.52, 1.8, pal.gear_primary_subtle, 64);
            append_jewel(mesh, 3.5, 1.8, pal.jewel_stroke, pal.jewel_fill, 1.0, 0.7);
        },
        fixed_origin(geo.balance_cx, geo.balance_cy),
        fixed_rotation(0.0)
    );

    let hairspring_stroke = rgba(accent, 0.30 * m);
    push_part!(
        "hairspring",
        |mesh: &mut MeshBuilder| {
            append_hairspring(mesh, geo.balance_r * 0.56, geo.balance_r * 0.88, 3.5, hairspring_stroke, 0.8);
        },
        fixed_origin(geo.balance_cx, geo.balance_cy),
        std::sync::Arc::new(|motion: &MotionSample| motion.bass_oscillation * 0.6 + motion.phase * 0.1 * 0.3)
    );

    push_part!(
        "trans-spin",
        |mesh: &mut MeshBuilder| {
            append_gear(mesh, geo.trans_r, 24, 7.0, pal.gear_primary, 1.8, None);
            append_spoked_wheel(mesh, geo.trans_r * 0.25, geo.trans_r * 0.85, 5, pal.gear_primary_subtle, 1.5);
            let geneva_span = geo.trans_r * 1.6;
            let geneva_step = geneva_span / 10.0;
            let clip_r = geo.trans_r * 0.80;
            for i in 1..=9u32 {
                let y_off = -geneva_span * 0.5 + i as f32 * geneva_step;
                let half_chord = (clip_r * clip_r - y_off * y_off).max(0.0).sqrt();
                if half_chord < 0.5 {
                    continue;
                }
                mesh.line(
                    -half_chord,
                    y_off,
                    half_chord,
                    y_off,
                    0.7,
                    if i % 2 == 0 { pal.primary10 } else { pal.geneva_alt },
                    0.0,
                );
            }
        },
        fixed_origin(geo.trans_cx, geo.trans_cy),
        std::sync::Arc::new(|motion: &MotionSample| -motion.escapement_angle * 1.4 + motion.trans_beat_angle)
    );

    push_part!(
        "trans-jewel",
        |mesh: &mut MeshBuilder| {
            append_jewel(mesh, 3.5, 1.8, pal.jewel_stroke, pal.jewel_fill, 1.0, 0.7);
        },
        fixed_origin(geo.trans_cx, geo.trans_cy),
        fixed_rotation(0.0)
    );

    push_part!(
        "second-spin",
        |mesh: &mut MeshBuilder| {
            append_gear(mesh, geo.second_r, 15, 5.0, pal.gear_accent, 1.8, Some(pal.second_gear_fill));
        },
        fixed_origin(geo.second_cx, geo.second_cy),
        std::sync::Arc::new(|motion: &MotionSample| motion.second_gear_angle)
    );

    push_part!(
        "second-spoke",
        |mesh: &mut MeshBuilder| {
            append_spoked_wheel(mesh, geo.second_r * 0.28, geo.second_r * 0.76, 4, pal.gear_primary_subtle, 1.3);
        },
        fixed_origin(geo.second_cx, geo.second_cy),
        std::sync::Arc::new(|motion: &MotionSample| -motion.second_gear_angle)
    );

    push_part!(
        "second-jewel",
        |mesh: &mut MeshBuilder| {
            append_jewel(mesh, 2.8, 1.5, pal.jewel_stroke, pal.jewel_fill, 0.8, 0.6);
        },
        fixed_origin(geo.second_cx, geo.second_cy),
        fixed_rotation(0.0)
    );

    push_part!(
        "idler-spin",
        |mesh: &mut MeshBuilder| {
            append_gear(mesh, geo.idler_r, 10, 3.5, pal.idler_stroke, 1.3, None);
        },
        fixed_origin(geo.idler_cx, geo.idler_cy),
        std::sync::Arc::new(|motion: &MotionSample| motion.escapement_angle * 2.2)
    );

    push_part!(
        "idler-static",
        |mesh: &mut MeshBuilder| {
            mesh.circle_stroke(0.0, 0.0, geo.idler_r * 0.45, 0.8, pal.idler_inner, 64);
            append_jewel(mesh, 2.2, 1.2, pal.jewel_stroke, pal.jewel_fill, 0.7, 0.5);
        },
        fixed_origin(geo.idler_cx, geo.idler_cy),
        fixed_rotation(0.0)
    );

    let focal_end = geo.focal_axis_end_radius;
    push_part!(
        "axis",
        |mesh: &mut MeshBuilder| {
            let axis = pal.gear_accent_strong;
            mesh.line(center_x + base_radius * 0.8, center_y, center_x + focal_end, center_y, 2.0, axis, 0.0);
            mesh.arrow_head(center_x + focal_end, center_y, axis);
        },
        fixed_origin(0.0, 0.0),
        fixed_rotation(0.0)
    );

    if !parallax || mesh.gear_outlines.is_empty() {
        let vertex_count = mesh.vertex_count();
        return CachedScene { data: mesh.data, parts, vertex_count, face_data: Vec::new(), faces: Vec::new() };
    }

    // The base lines draw first, covered by the gears above (and their fills); they follow their
    // gear's origin and rotation one thickness lower.
    let mut base = MeshBuilder::default();
    let mut base_ids: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let outlines = std::mem::take(&mut mesh.gear_outlines);
    for outline in &outlines {
        let key = outline.part_key().to_owned();
        let Some(&source_id) = part_keys.get(&key) else { continue };
        let base_id = match base_ids.get(&key) {
            Some(id) => *id,
            None => {
                if parts.len() >= MAX_PARTS {
                    continue;
                }
                let id = parts.len() as u32;
                base_ids.insert(key.clone(), id);
                let suffix_key = format!("{key}#base");
                let height = part_height(&suffix_key);
                parts.push(Part {
                    origin: std::sync::Arc::clone(&parts[source_id as usize].origin),
                    rotation: std::sync::Arc::clone(&parts[source_id as usize].rotation),
                    height,
                });
                id
            }
        };
        match outline {
            Outline::Polyline { pts, width, rgba: stroke, .. } => {
                // A full teeth loop: wall between the high and the low line, so the gear reads as
                // a solid piece standing on the layer below.
                let mut wall_rgba = *stroke;
                wall_rgba[3] *= GEAR_WALL_ALPHA;
                base.wall(pts, source_id, base_id, wall_rgba);
                base.active_part = base_id;
                base.polyline(pts, *width, *stroke, true);
            }
            Outline::Circle { cx, cy, radius, segments, width, rgba: stroke, .. } => {
                base.active_part = base_id;
                base.circle_stroke(*cx, *cy, *radius, *width, *stroke, *segments);
            }
        }
    }
    let vertex_count = base.vertex_count() + mesh.vertex_count();
    let mut data = base.data;
    data.extend_from_slice(&mesh.data);

    // The occluder faces: each gear's teeth outline fans into a solid face from its centre, holes
    // punched as discs. Faces of unfilled gears (planet, transmission) get a faint fill instead of
    // punching black holes into the layers below.
    let unfilled = pal.second_gear_fill;
    let mut out = MeshBuilder::default();
    let mut faces = Vec::new();
    let hole_rgba = [0.0, 0.0, 0.0, 0.0];
    for face in &mesh.face_outlines {
        let Some(&part_id) = part_keys.get(&face.part_key) else { continue };
        let fan_start = out.vertex_count();
        out.active_part = part_id;
        out.filled_polygon_from_center(0.0, 0.0, &face.pts, if face.filled { hole_rgba } else { unfilled });
        let fan_count = out.vertex_count() - fan_start;
        let hole_start = out.vertex_count();
        for hole in &mesh.face_holes {
            if hole_face_part(&hole.part_key) != face.part_key {
                continue;
            }
            let Some(&hole_part) = part_keys.get(&hole.part_key) else { continue };
            out.active_part = hole_part;
            let pts: Vec<(f32, f32)> = (0..24)
                .map(|i| {
                    let a = (i as f32) * std::f32::consts::TAU / 24.0;
                    (hole.cx + hole.radius * a.cos(), hole.cy + hole.radius * a.sin())
                })
                .collect();
            out.filled_polygon_from_center(hole.cx, hole.cy, &pts, hole_rgba);
        }
        faces.push(OccluderFace { fan_start, fan_count, hole_start, hole_count: out.vertex_count() - hole_start });
    }

    CachedScene { data, parts, vertex_count, face_data: out.data, faces }
}

impl Outline {
    fn part_key(&self) -> &str {
        match self {
            Outline::Polyline { part_key, .. } => part_key,
            Outline::Circle { part_key, .. } => part_key,
        }
    }
}

/// Fills parallel origin/rotation tables for the single-draw uniform path.
pub fn fill_transform_tables(parts: &[Part], motion: &MotionSample, origins: &mut [f32], rotations: &mut [f32]) {
    for (i, part) in parts.iter().enumerate() {
        let origin = (part.origin)(motion);
        origins[i * 2] = origin.0;
        origins[i * 2 + 1] = origin.1;
        rotations[i] = (part.rotation)(motion);
    }
}
