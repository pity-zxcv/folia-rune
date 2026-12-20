//! Fume's geometric paper-halo layer, ported from `FumeBackground.ts` in shape and timing.
//! Canvas gradients are approximated by two translucent strokes; placement, parallax, rotation,
//! audio response and the opacity multiplier follow the original scene model.

use folia_visualizer_core::canvas::{Frame, Path, Stroke};
use folia_visualizer_core::core::{Point, Size};

use crate::Scene;

use super::article::Article;
use super::math::{clamp, mix, seeded};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ring,
    Square,
    Cross,
    Spark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Band {
    LowMid,
    Mid,
    Vocal,
    Treble,
}

#[derive(Debug, Clone)]
struct Shape {
    kind: Kind,
    x: f64,
    y: f64,
    width: f64,
    rotation: f64,
    rotation_speed: f64,
    stroke_width: f64,
    opacity: f64,
    accent: bool,
    depth: f64,
    ring_gap_start: f64,
    ring_gap_size: f64,
    band: Option<Band>,
}

#[derive(Debug, Clone, Default)]
pub struct BackgroundScene {
    pub width: f32,
    pub height: f32,
    shapes: Vec<Shape>,
}

fn anchor(bounds: (f32, f32, f32, f32), world_w: f64, world_h: f64, width: f64, height: f64, seed: &str) -> (f64, f64) {
    let (left, top, right, bottom) =
        (f64::from(bounds.0), f64::from(bounds.1), f64::from(bounds.2), f64::from(bounds.3));
    if seeded(&format!("{seed}:inside-chance")) < 0.22 {
        return (
            clamp(mix(left + width * 0.12, right - width * 0.12, seeded(&format!("{seed}:inside-x"))), 0.0, world_w),
            clamp(mix(top + height * 0.12, bottom - height * 0.12, seeded(&format!("{seed}:inside-y"))), 0.0, world_h),
        );
    }
    let side = (seeded(&format!("{seed}:side")) * 4.0).floor() as i32 % 4;
    let overflow_x = width * mix(0.16, 0.24, seeded(&format!("{seed}:overflow-x")));
    let overflow_y = height * mix(0.16, 0.24, seeded(&format!("{seed}:overflow-y")));
    let jitter_x = width * mix(-0.18, 0.18, seeded(&format!("{seed}:span-jitter-x")));
    let jitter_y = height * mix(-0.18, 0.18, seeded(&format!("{seed}:span-jitter-y")));
    match side {
        0 => (
            clamp(left - overflow_x, 0.0, world_w),
            clamp(
                mix(top - height * 0.12, bottom + height * 0.12, seeded(&format!("{seed}:y"))) + jitter_y,
                0.0,
                world_h,
            ),
        ),
        1 => (
            clamp(right + overflow_x, 0.0, world_w),
            clamp(
                mix(top - height * 0.12, bottom + height * 0.12, seeded(&format!("{seed}:y"))) + jitter_y,
                0.0,
                world_h,
            ),
        ),
        2 => (
            clamp(
                mix(left - width * 0.12, right + width * 0.12, seeded(&format!("{seed}:x"))) + jitter_x,
                0.0,
                world_w,
            ),
            clamp(top - overflow_y, 0.0, world_h),
        ),
        _ => (
            clamp(
                mix(left - width * 0.12, right + width * 0.12, seeded(&format!("{seed}:x"))) + jitter_x,
                0.0,
                world_w,
            ),
            clamp(bottom + overflow_y, 0.0, world_h),
        ),
    }
}

/// `buildFumeBackgroundScene`: deterministic large halo shapes plus the smaller audio-reactive sparks.
pub fn build(article: &Article, viewport: Size, seed: &str) -> BackgroundScene {
    let world_w = f64::from(article.width.max(viewport.width * 1.2));
    let world_h = f64::from(article.height.max(viewport.height * 1.2));
    if world_w <= 0.0 || world_h <= 0.0 {
        return BackgroundScene::default();
    }
    let base_unit = clamp(f64::from(viewport.width.min(viewport.height)) * 0.72, 320.0, 760.0);
    let kinds = [Kind::Ring, Kind::Square, Kind::Cross, Kind::Ring, Kind::Square, Kind::Cross];
    let shape_count = if world_w > world_h { 8 } else { 7 };
    let mut shapes = Vec::new();
    for index in 0..shape_count {
        let local = format!("{seed}:{world_w}:{world_h}:{index}");
        let kind = kinds[index % kinds.len()];
        let width = base_unit * mix(0.82, 1.36, seeded(&format!("{local}:size")));
        let (x, y) = anchor(article.paper_bounds, world_w, world_h, width, width, &local);
        shapes.push(Shape {
            kind,
            x,
            y,
            width,
            rotation: mix(
                -std::f64::consts::PI * 0.2,
                std::f64::consts::PI * 0.2,
                seeded(&format!("{local}:rotation")),
            ),
            rotation_speed: mix(-0.045, 0.045, seeded(&format!("{local}:rotation-speed"))),
            stroke_width: mix(0.25, 2.1, seeded(&format!("{local}:stroke-width"))),
            opacity: mix(0.01, 0.16, seeded(&format!("{local}:opacity"))),
            accent: seeded(&format!("{local}:color")) > 0.5,
            depth: seeded(&format!("{local}:depth")),
            ring_gap_start: if kind == Kind::Ring {
                mix(-std::f64::consts::PI, std::f64::consts::PI, seeded(&format!("{local}:gap-start")))
            } else {
                0.0
            },
            ring_gap_size: if kind == Kind::Ring {
                mix(std::f64::consts::PI * 0.12, std::f64::consts::PI * 0.24, seeded(&format!("{local}:gap-size")))
            } else {
                0.0
            },
            band: None,
        });
    }

    let spark_bands = [Band::Treble, Band::Vocal, Band::Mid, Band::Treble, Band::LowMid];
    let spark_count: usize = if world_w > world_h { 12 } else { 9 };
    let area_left = world_w * 0.2;
    let area_right = world_w * 0.8;
    let area_top = world_h * 0.18;
    let area_bottom = world_h * 0.82;
    let columns = ((spark_count as f64 * (world_w / world_h.max(1.0))).sqrt()).ceil().max(1.0) as usize;
    let rows = spark_count.div_ceil(columns);
    let cell_w = (area_right - area_left) / columns as f64;
    let cell_h = (area_bottom - area_top) / rows as f64;
    for index in 0..spark_count {
        let local = format!("{seed}:{world_w}:{world_h}:spark:{index}");
        let width = base_unit * mix(0.1, 0.24, seeded(&format!("{local}:size")));
        let column = index % columns;
        let row = index / columns;
        let jitter_x = mix(-0.32, 0.32, seeded(&format!("{local}:jitter-x"))) * cell_w;
        let jitter_y = mix(-0.32, 0.32, seeded(&format!("{local}:jitter-y"))) * cell_h;
        shapes.push(Shape {
            kind: Kind::Spark,
            x: clamp(area_left + (column as f64 + 0.5) * cell_w + jitter_x, area_left, area_right),
            y: clamp(area_top + (row as f64 + 0.5) * cell_h + jitter_y, area_top, area_bottom),
            width,
            rotation: mix(-std::f64::consts::PI, std::f64::consts::PI, seeded(&format!("{local}:rotation"))),
            rotation_speed: mix(-0.18, 0.18, seeded(&format!("{local}:rotation-speed"))),
            stroke_width: mix(0.75, 1.7, seeded(&format!("{local}:stroke-width"))),
            opacity: mix(0.08, 0.22, seeded(&format!("{local}:opacity"))),
            accent: seeded(&format!("{local}:color")) > 0.5,
            depth: seeded(&format!("{local}:depth")),
            ring_gap_start: 0.0,
            ring_gap_size: 0.0,
            band: Some(spark_bands[index % spark_bands.len()]),
        });
    }
    shapes.sort_by(|left, right| left.depth.total_cmp(&right.depth));
    BackgroundScene { width: world_w as f32, height: world_h as f32, shapes }
}

fn path(shape: &Shape, x: f64, y: f64, width: f64, rotation: f64) -> Path {
    let transform = |px: f64, py: f64| {
        let (sin, cos) = rotation.sin_cos();
        Point::new((x + px * cos - py * sin) as f32, (y + px * sin + py * cos) as f32)
    };
    match shape.kind {
        Kind::Ring => Path::new(|path| {
            let start = shape.ring_gap_start + shape.ring_gap_size.clamp(0.18, std::f64::consts::PI * 0.6);
            let end = shape.ring_gap_start + std::f64::consts::PI * 2.0;
            let radius = width * 0.5;
            for step in 0..=48 {
                let angle = start + (end - start) * step as f64 / 48.0;
                let point = transform(angle.cos() * radius, angle.sin() * radius);
                if step == 0 { path.move_to(point) } else { path.line_to(point) }
            }
        }),
        Kind::Square => {
            let half = width * 0.5;
            Path::new(|path| {
                path.move_to(transform(-half, -half));
                path.line_to(transform(half, -half));
                path.line_to(transform(half, half));
                path.line_to(transform(-half, half));
                path.close();
            })
        }
        Kind::Cross => {
            let size = width;
            let arm = size * 0.3;
            let half = size * 0.5;
            let points = [
                (-arm, -half),
                (arm, -half),
                (arm, -arm),
                (half, -arm),
                (half, arm),
                (arm, arm),
                (arm, half),
                (-arm, half),
                (-arm, arm),
                (-half, arm),
                (-half, -arm),
                (-arm, -arm),
            ];
            Path::new(|path| {
                for (index, (px, py)) in points.iter().enumerate() {
                    let point = transform(*px, *py);
                    if index == 0 { path.move_to(point) } else { path.line_to(point) }
                }
                path.close();
            })
        }
        Kind::Spark => {
            let outer = width * 0.5;
            let inner = width * 0.13;
            let points = [
                (0.0, -outer),
                (inner, -inner),
                (outer, 0.0),
                (inner, inner),
                (0.0, outer),
                (-inner, inner),
                (-outer, 0.0),
                (-inner, -inner),
            ];
            Path::new(|path| {
                for (index, (px, py)) in points.iter().enumerate() {
                    let point = transform(*px, *py);
                    if index == 0 { path.move_to(point) } else { path.line_to(point) }
                }
                path.close();
            })
        }
    }
}

/// The background layer's own view, trailing the main camera — `resolveFumeBackgroundView`.
/// The layer zooms less and sits a little lower; inside it the shapes parallax at strength 0.72.
pub const PARALLAX_X: f64 = 0.9;
pub const PARALLAX_Y: f64 = 0.74;
pub const SCALE_FACTOR: f64 = 0.94;
pub const VERTICAL_OFFSET_RATIO: f64 = 0.22;
pub const SHAPE_PARALLAX_STRENGTH: f64 = 0.72;
pub const CAMERA_SCALE_MIN: f64 = 0.22;
pub const CAMERA_SCALE_MAX: f64 = 2.24;

pub struct BackgroundView {
    pub center_x: f64,
    pub center_y: f64,
    pub camera_x: f64,
    pub camera_y: f64,
    pub scale: f64,
}

/// `resolveFumeBackgroundView` verbatim.
pub fn resolve_view(scene_width: f64, scene_height: f64, camera: (f64, f64, f64), viewport: Size) -> BackgroundView {
    let center_x = scene_width * 0.5;
    let center_y = scene_height * 0.5;
    let vertical_offset = clamp(
        f64::from(viewport.height) * VERTICAL_OFFSET_RATIO / camera.2.max(0.001),
        48.0,
        180.0,
    );
    BackgroundView {
        center_x,
        center_y,
        camera_x: mix(center_x, camera.0, PARALLAX_X),
        camera_y: mix(center_y, camera.1, PARALLAX_Y) - vertical_offset,
        scale: clamp(camera.2 * SCALE_FACTOR, CAMERA_SCALE_MIN, CAMERA_SCALE_MAX),
    }
}

/// `drawFumeBackground`. `object_opacity` is the tuning's `backgroundObjectOpacity` mapped
/// exactly as the original (`0..1` becomes a `0..2` multiplier at the call site). The
/// parallax inputs are the background view's own camera and centre, strength 0.72.
pub fn draw(
    frame: &mut Frame,
    scene: &Scene<'_>,
    background: &BackgroundScene,
    view: &BackgroundView,
    object_opacity: f64,
) {
    let multiplier = clamp(object_opacity * 2.0, 0.0, 2.0);
    if multiplier <= 0.001 {
        return;
    }
    for shape in &background.shapes {
        let band = shape.band.map(|band| match band {
            Band::LowMid => scene.audio.low_mid,
            Band::Mid => scene.audio.mid,
            Band::Vocal => scene.audio.vocal,
            Band::Treble => scene.audio.treble,
        });
        let response = band.map_or(0.0, |value| clamp((f64::from(value) - 10.0) / 190.0, 0.0, 1.0));
        let scale = if band.is_some() { mix(0.95, 1.45, response) } else { 1.0 };
        let opacity_boost = if band.is_some() { mix(0.85, 1.55, response) } else { 1.0 };
        let layer_response = mix(0.58, 1.16, shape.depth);
        let x = shape.x + (view.camera_x - view.center_x) * (1.0 - layer_response) * SHAPE_PARALLAX_STRENGTH;
        let y = shape.y + (view.camera_y - view.center_y) * (1.0 - layer_response) * SHAPE_PARALLAX_STRENGTH;
        let width = shape.width * scale;
        let rotation = shape.rotation + scene.time * shape.rotation_speed;
        let rgb = if shape.accent { scene.theme.accent } else { scene.theme.secondary };
        let alpha = clamp(shape.opacity * opacity_boost * multiplier, 0.0, 0.42) as f32;
        if alpha <= 0.002 {
            continue;
        }
        let color = crate::color(rgb, alpha);
        let path = path(shape, x, y, width, rotation);
        frame.stroke(
            &path,
            Stroke::default()
                .with_color(crate::color(rgb, alpha * 0.45))
                .with_width((shape.stroke_width * 0.28).max(0.14) as f32),
        );
        frame.stroke(
            &path,
            Stroke::default().with_color(color).with_width((shape.stroke_width * 0.92).max(0.78) as f32),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_is_deterministic() {
        let article = Article {
            width: 1800.0,
            height: 2400.0,
            viewport_height: 720.0,
            columns: 2,
            gap: 48.0,
            paper_bounds: (300.0, 200.0, 1500.0, 2200.0),
            blocks: Vec::new(),
            chronological: Vec::new(),
        };
        let one = build(&article, Size::new(1280.0, 720.0), "song");
        let two = build(&article, Size::new(1280.0, 720.0), "song");
        assert_eq!(one.shapes.len(), two.shapes.len());
        assert_eq!(one.shapes[0].x, two.shapes[0].x);
        assert!(one.shapes.len() >= 16);
        assert!(one.shapes.iter().any(|shape| shape.band.is_some()));
    }
}
