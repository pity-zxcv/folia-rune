// CPU rasterizer for machi's paint-op IR. The IR mirrors Canvas 2D sign painting; this module
// renders it without a browser canvas so sign textures can be baked anywhere. Geometry is drawn
// into a small supersampled straight-alpha framebuffer (2× by default) and box-filtered back to
// RGBA8. Shadows/glows are separable triple-box approximations of canvas `shadowBlur`; see the
// notes on `box_blur_triple` and `draw_shape_with_shadow` for the exact approximation.

use folia_render_text::glyphs::{rasterize_text, shape};
use folia_visualizer_core::core::Font;
use folia_visualizer_core::core::font::Weight;
use lyon_path::math::point;
use lyon_tessellation::geometry_builder::{VertexBuffers, simple_builder};
use lyon_tessellation::{StrokeOptions, StrokeTessellator};

use crate::theme_icons;

use super::paint_ir::{PaintOp, Painter, REFERENCE_PX, Transform};
use super::sign_raster::{ICON_FALLBACK_CIRCLE_RADIUS, ICON_REFERENCE_SPACE, neon_stroke, resolve_icon_choice};

/// Default rasterization oversampling. Two high-resolution samples per output axis give the
/// shape edges four coverage buckets per output pixel while keeping large sign atlases cheap.
pub const DEFAULT_SUPERSAMPLE: u32 = 2;

/// CPU rasterizer knobs. There are deliberately few: the IR carries the paint semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaintOptions {
    /// Integer supersampling factor per axis. Values below 1 are treated as 1.
    pub supersample: u32,
}

impl Default for PaintOptions {
    fn default() -> Self {
        PaintOptions { supersample: DEFAULT_SUPERSAMPLE }
    }
}

/// Rasterize paint ops into RGBA8, row-major, straight (not premultiplied) alpha.
pub fn paint(ops: &[PaintOp], width: u32, height: u32) -> Vec<u8> {
    paint_with_options(ops, width, height, PaintOptions::default())
}

/// Rasterize a painter's accumulated ops into RGBA8, row-major, straight alpha.
pub fn paint_painter(painter: &Painter, width: u32, height: u32) -> Vec<u8> {
    paint(&painter.ops, width, height)
}

/// Rasterize a painter with explicit supersampling.
pub fn paint_painter_with_options(painter: &Painter, width: u32, height: u32, options: PaintOptions) -> Vec<u8> {
    paint_with_options(&painter.ops, width, height, options)
}

/// Measure text with the same cosmic-text shaping pipeline the rasterizer draws with. Sign
/// painters inject this through `paint_ir::Measure` at `REFERENCE_PX`; keeping measurement and
/// painting in one font pipeline avoids the classic canvas mismatch where fitted text is
/// narrower or wider than the glyphs actually rendered.
pub fn measure_text(text: &str, px: f64, weight: u32) -> f64 {
    let font = Font { weight: font_weight(weight), ..Font::DEFAULT };
    f64::from(shape(text, px.max(1.0) as f32, font).width)
}

/// Reference-size measurement for `paint_ir::Measure` callers.
pub fn measure_reference(text: &str, weight: u32) -> f64 {
    measure_text(text, REFERENCE_PX, weight)
}

/// Rasterize paint ops with explicit supersampling. Empty input is valid and returns a
/// transparent buffer of the requested size; zero-sized input returns an empty buffer.
pub fn paint_with_options(ops: &[PaintOp], width: u32, height: u32, options: PaintOptions) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let scale = options.supersample.max(1);
    let mut framebuffer = Framebuffer::new(width as usize, height as usize, scale);
    let mut clip = None;
    for op in ops {
        paint_op(&mut framebuffer, op, &mut clip);
    }
    framebuffer.finish()
}

fn paint_op(framebuffer: &mut Framebuffer, op: &PaintOp, clip: &mut Option<Rect>) {
    match op {
        PaintOp::ClipRect { x, y, w, h } => {
            let rect = normalized_rect(*x, *y, *w, *h);
            *clip = Some(clip.map_or(rect, |old| intersect_rect(old, rect)));
        }
        PaintOp::FillRect { x, y, w, h, color } => {
            let Some(color) = parse_color(color) else { return };
            let rect = normalized_rect(*x, *y, *w, *h);
            let bounds = rect_bounds(rect);
            draw_shape(framebuffer, bounds, Transform::IDENTITY, 0.0, color, 1.0, *clip, &move |x, y, scale| {
                axis_rect_coverage(x, y, rect, scale)
            });
        }
        PaintOp::StrokeRect { x, y, w, h, color, line_width, alpha } => {
            let Some(color) = parse_color(color) else { return };
            let rect = normalized_rect(*x, *y, *w, *h);
            let stroke_width = line_width.max(0.0);
            let half = stroke_width * 0.5;
            let outer = normalized_rect(rect.x - half, rect.y - half, rect.w + half * 2.0, rect.h + half * 2.0);
            let inner = (rect.w > stroke_width && rect.h > stroke_width)
                .then(|| normalized_rect(rect.x + half, rect.y + half, rect.w - half * 2.0, rect.h - half * 2.0));
            let bounds = rect_bounds(outer);
            draw_shape(
                framebuffer,
                bounds,
                Transform::IDENTITY,
                0.0,
                color,
                *alpha as f32,
                *clip,
                &move |x, y, scale| {
                    let inner_coverage = inner.map_or(0.0, |inner| axis_rect_coverage(x, y, inner, scale));
                    (axis_rect_coverage(x, y, outer, scale) - inner_coverage).clamp(0.0, 1.0)
                },
            );
        }
        PaintOp::FillRoundRect { x, y, w, h, radius, color, transform } => {
            let Some(color) = parse_color(color) else { return };
            let rect = normalized_rect(*x, *y, *w, *h);
            let radius = radius.max(0.0).min(rect.w * 0.5).min(rect.h * 0.5);
            let bounds = transformed_bounds(rect_bounds(rect), *transform);
            draw_shape(
                framebuffer,
                bounds,
                *transform,
                1.0 / framebuffer.scalef(),
                color,
                1.0,
                *clip,
                &move |x, y, scale| {
                    let distance = round_rect_sdf(x, y, rect, radius);
                    edge_coverage(-distance, scale)
                },
            );
        }
        PaintOp::FillCircle { x, y, radius, color } => {
            let Some(color) = parse_color(color) else { return };
            let radius = radius.max(0.0);
            let bounds = Bounds::new(*x - radius, *y - radius, *x + radius, *y + radius);
            let (cx, cy) = (*x, *y);
            draw_shape(
                framebuffer,
                bounds,
                Transform::IDENTITY,
                1.0 / framebuffer.scalef(),
                color,
                1.0,
                *clip,
                &move |x, y, scale| {
                    let distance = (x - cx).hypot(y - cy) - radius;
                    edge_coverage(-distance, scale)
                },
            );
        }
        PaintOp::FillPath { points, color } => {
            let Some(color) = parse_color(color) else { return };
            let Some(bounds) = points_bounds(points) else { return };
            draw_shape(
                framebuffer,
                bounds,
                Transform::IDENTITY,
                1.0 / framebuffer.scalef(),
                color,
                1.0,
                *clip,
                &move |x, y, scale| {
                    let distance = polygon_signed_distance(x, y, points);
                    if distance.is_finite() { edge_coverage(-distance, scale) } else { 0.0 }
                },
            );
        }
        PaintOp::StrokePath { points, color, line_width, closed } => {
            let Some(color) = parse_color(color) else { return };
            let closed = *closed;
            let width = line_width.max(0.0);
            let triangles = tessellate_stroke_path(points, closed, width);
            if triangles.is_empty() {
                // Degenerate or over-large tessellation fallback: capsule distance. This is also
                // the exact round-join stroke model used by the neon paths below.
                let Some(bounds) = points_bounds(points) else { return };
                let half = width * 0.5;
                draw_shape(
                    framebuffer,
                    bounds,
                    Transform::IDENTITY,
                    half + 1.0 / framebuffer.scalef(),
                    color,
                    1.0,
                    *clip,
                    &move |x, y, scale| {
                        let distance = polyline_distance(x, y, points, closed);
                        stroke_coverage(distance, half, scale)
                    },
                );
            } else {
                let Some(bounds) = triangles_bounds(&triangles) else { return };
                draw_shape(
                    framebuffer,
                    bounds,
                    Transform::IDENTITY,
                    1.0 / framebuffer.scalef(),
                    color,
                    1.0,
                    *clip,
                    &move |x, y, scale| triangle_mesh_coverage(x, y, &triangles, scale),
                );
            }
        }
        PaintOp::StrokeRoundRect { x, y, w, h, radius, color, line_width, alpha, glow, transform } => {
            let Some(color) = parse_color(color) else { return };
            let rect = normalized_rect(*x, *y, *w, *h);
            let radius = radius.max(0.0).min(rect.w * 0.5).min(rect.h * 0.5);
            let half = line_width.max(0.0) * 0.5;
            let bounds = transformed_bounds(rect_bounds(rect), *transform);
            draw_shape_with_shadow(
                framebuffer,
                bounds,
                *transform,
                half,
                color,
                *alpha as f32,
                *clip,
                *glow,
                &move |x, y, scale| {
                    let distance = round_rect_sdf(x, y, rect, radius).abs();
                    stroke_coverage(distance, half, scale)
                },
            );
        }
        PaintOp::NeonStrokePath { points, color, line_width, closed, glow, transform } => {
            let Some(color) = parse_color(color) else { return };
            let Some(local_bounds) = points_bounds(points) else { return };
            let half = line_width.max(0.0) * 0.5;
            let bounds = transformed_bounds(local_bounds, *transform);
            let closed = *closed;
            draw_shape_with_shadow(
                framebuffer,
                bounds,
                *transform,
                half,
                color,
                1.0,
                *clip,
                *glow,
                &move |x, y, scale| {
                    let distance = polyline_distance(x, y, points, closed);
                    stroke_coverage(distance, half, scale)
                },
            );
        }
        PaintOp::NeonFillCircle { x, y, radius, color, glow, transform } => {
            let Some(color) = parse_color(color) else { return };
            let radius = radius.max(0.0);
            let local = Bounds::new(*x - radius, *y - radius, *x + radius, *y + radius);
            let bounds = transformed_bounds(local, *transform);
            let (cx, cy) = (*x, *y);
            draw_shape_with_shadow(
                framebuffer,
                bounds,
                *transform,
                0.0,
                color,
                1.0,
                *clip,
                *glow,
                &move |x, y, scale| {
                    let distance = (x - cx).hypot(y - cy) - radius;
                    edge_coverage(-distance, scale)
                },
            );
        }
        PaintOp::Text { text, x, y, px, weight, color, align, alpha, transform } => {
            draw_filled_text(
                framebuffer,
                text,
                *x,
                *y,
                *px,
                *weight,
                color,
                *align,
                *alpha as f32,
                *transform,
                *clip,
                0.0,
            );
        }
        PaintOp::GlowText { text, x, y, px, weight, color, align, alpha, transform, glow } => {
            draw_filled_text(
                framebuffer,
                text,
                *x,
                *y,
                *px,
                *weight,
                color,
                *align,
                *alpha as f32,
                *transform,
                *clip,
                *glow,
            );
        }
        PaintOp::NeonText { text, x, y, px, weight, color, align, alpha, transform, fill_glow, tube_glow, glow } => {
            draw_neon_text(
                framebuffer,
                text,
                *x,
                *y,
                *px,
                *weight,
                color,
                *align,
                *alpha as f32,
                *transform,
                *clip,
                *fill_glow,
                *tube_glow,
                *glow,
            );
        }
        PaintOp::Icon { name, fallbacks, x, y, size, color, line_width, glow, transform } => {
            draw_icon(framebuffer, name, fallbacks, *x, *y, *size, color, *line_width, *glow, *transform, *clip);
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Pixel {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

#[derive(Debug, Clone, Copy)]
struct Rgba {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

struct Framebuffer {
    output_width: usize,
    output_height: usize,
    width: usize,
    height: usize,
    scale: u32,
    pixels: Vec<Pixel>,
}

impl Framebuffer {
    fn new(output_width: usize, output_height: usize, scale: u32) -> Self {
        let width = output_width * scale as usize;
        let height = output_height * scale as usize;
        Framebuffer {
            output_width,
            output_height,
            width,
            height,
            scale,
            pixels: vec![Pixel::default(); width * height],
        }
    }

    fn scalef(&self) -> f64 {
        self.scale as f64
    }

    /// Canvas-style source-over. The framebuffer stores straight alpha; multiplication by
    /// coverage happens at the source alpha exactly as Canvas multiplies fill alpha.
    fn composite(&mut self, x: usize, y: usize, color: Rgba, coverage: f32) {
        let source_alpha = (color.a * coverage).clamp(0.0, 1.0);
        if source_alpha <= 0.0 || x >= self.width || y >= self.height {
            return;
        }
        let pixel = &mut self.pixels[y * self.width + x];
        let destination_alpha = pixel.a;
        let out_alpha = source_alpha + destination_alpha * (1.0 - source_alpha);
        if out_alpha <= 0.0 {
            *pixel = Pixel::default();
            return;
        }
        pixel.r = (color.r * source_alpha + pixel.r * destination_alpha * (1.0 - source_alpha)) / out_alpha;
        pixel.g = (color.g * source_alpha + pixel.g * destination_alpha * (1.0 - source_alpha)) / out_alpha;
        pixel.b = (color.b * source_alpha + pixel.b * destination_alpha * (1.0 - source_alpha)) / out_alpha;
        pixel.a = out_alpha;
    }

    /// Downsample the straight-alpha high-resolution buffer. Colour is averaged in
    /// premultiplied form and then un-premultiplied, so transparent pixels do not bleed black.
    fn finish(self) -> Vec<u8> {
        let scale = self.scale as usize;
        let mut out = vec![0u8; self.output_width * self.output_height * 4];
        for y in 0..self.output_height {
            for x in 0..self.output_width {
                let mut r = 0.0;
                let mut g = 0.0;
                let mut b = 0.0;
                let mut a = 0.0;
                for dy in 0..scale {
                    for dx in 0..scale {
                        let pixel = self.pixels[(y * scale + dy) * self.width + x * scale + dx];
                        r += pixel.r * pixel.a;
                        g += pixel.g * pixel.a;
                        b += pixel.b * pixel.a;
                        a += pixel.a;
                    }
                }
                let samples = (scale * scale) as f32;
                let alpha = a / samples;
                let index = (y * self.output_width + x) * 4;
                if alpha > 0.0 {
                    out[index] = ((r / samples / alpha).clamp(0.0, 1.0) * 255.0).round() as u8;
                    out[index + 1] = ((g / samples / alpha).clamp(0.0, 1.0) * 255.0).round() as u8;
                    out[index + 2] = ((b / samples / alpha).clamp(0.0, 1.0) * 255.0).round() as u8;
                    out[index + 3] = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn right(self) -> f64 {
        self.x + self.w
    }

    fn bottom(self) -> f64 {
        self.y + self.h
    }
}

#[derive(Debug, Clone, Copy)]
struct Bounds {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

impl Bounds {
    fn new(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Self {
        Bounds { min_x, min_y, max_x, max_y }
    }
}

fn normalized_rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    let (x, w) = if w < 0.0 { (x + w, -w) } else { (x, w) };
    let (y, h) = if h < 0.0 { (y + h, -h) } else { (y, h) };
    Rect { x, y, w, h }
}

fn rect_bounds(rect: Rect) -> Bounds {
    Bounds::new(rect.x, rect.y, rect.right(), rect.bottom())
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = a.right().min(b.right());
    let bottom = a.bottom().min(b.bottom());
    Rect { x, y, w: (right - x).max(0.0), h: (bottom - y).max(0.0) }
}

fn inside_clip(clip: Option<Rect>, x: f64, y: f64) -> bool {
    clip.is_none_or(|rect| {
        rect.w > 0.0 && rect.h > 0.0 && x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom()
    })
}

fn apply_transform(transform: Transform, x: f64, y: f64) -> (f64, f64) {
    let (sin, cos) = transform.rotate.sin_cos();
    (transform.translate[0] + cos * x - sin * y, transform.translate[1] + sin * x + cos * y)
}

fn invert_transform(transform: Transform, x: f64, y: f64) -> (f64, f64) {
    let dx = x - transform.translate[0];
    let dy = y - transform.translate[1];
    let (sin, cos) = transform.rotate.sin_cos();
    (cos * dx + sin * dy, -sin * dx + cos * dy)
}

fn transformed_bounds(bounds: Bounds, transform: Transform) -> Bounds {
    let corners = [
        apply_transform(transform, bounds.min_x, bounds.min_y),
        apply_transform(transform, bounds.max_x, bounds.min_y),
        apply_transform(transform, bounds.max_x, bounds.max_y),
        apply_transform(transform, bounds.min_x, bounds.max_y),
    ];
    let mut out = Bounds::new(f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for (x, y) in corners {
        out.min_x = out.min_x.min(x);
        out.min_y = out.min_y.min(y);
        out.max_x = out.max_x.max(x);
        out.max_y = out.max_y.max(y);
    }
    out
}

fn points_bounds(points: &[[f64; 2]]) -> Option<Bounds> {
    let mut iter = points.iter();
    let first = iter.next()?;
    let mut bounds = Bounds::new(first[0], first[1], first[0], first[1]);
    for point in iter {
        bounds.min_x = bounds.min_x.min(point[0]);
        bounds.min_y = bounds.min_y.min(point[1]);
        bounds.max_x = bounds.max_x.max(point[0]);
        bounds.max_y = bounds.max_y.max(point[1]);
    }
    Some(bounds)
}

fn canvas_loop_bounds(framebuffer: &Framebuffer, bounds: Bounds, padding: f64) -> Option<(usize, usize, usize, usize)> {
    let scale = framebuffer.scalef();
    let x0 = ((bounds.min_x - padding) * scale).floor() as i64;
    let y0 = ((bounds.min_y - padding) * scale).floor() as i64;
    let x1 = ((bounds.max_x + padding) * scale).ceil() as i64;
    let y1 = ((bounds.max_y + padding) * scale).ceil() as i64;
    let x0 = x0.clamp(0, framebuffer.width as i64);
    let y0 = y0.clamp(0, framebuffer.height as i64);
    let x1 = x1.clamp(0, framebuffer.width as i64);
    let y1 = y1.clamp(0, framebuffer.height as i64);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((x0 as usize, y0 as usize, x1 as usize, y1 as usize))
}

/// Draw one crisp geometry coverage function. Coordinates passed to `coverage` are in the op's
/// local (pre-transform) user units; `scale` converts user units to high-resolution pixels.
fn draw_shape(
    framebuffer: &mut Framebuffer,
    bounds: Bounds,
    transform: Transform,
    padding: f64,
    color: Rgba,
    alpha: f32,
    clip: Option<Rect>,
    coverage: &dyn Fn(f64, f64, f64) -> f32,
) {
    let Some((x0, y0, x1, y1)) = canvas_loop_bounds(framebuffer, bounds, padding) else { return };
    let scale = framebuffer.scalef();
    for py in y0..y1 {
        for px in x0..x1 {
            let canvas_x = (px as f64 + 0.5) / scale;
            let canvas_y = (py as f64 + 0.5) / scale;
            if !inside_clip(clip, canvas_x, canvas_y) {
                continue;
            }
            let (local_x, local_y) = invert_transform(transform, canvas_x, canvas_y);
            let amount = coverage(local_x, local_y, scale);
            if amount > 0.0 {
                framebuffer.composite(px, py, color, amount * alpha);
            }
        }
    }
}

struct Patch {
    x0: i32,
    y0: i32,
    width: usize,
    height: usize,
    data: Vec<f32>,
}

fn render_shape_patch(
    framebuffer: &Framebuffer,
    bounds: Bounds,
    padding: f64,
    transform: Transform,
    coverage: &dyn Fn(f64, f64, f64) -> f32,
) -> Option<Patch> {
    let scale = framebuffer.scalef();
    let x0 = ((bounds.min_x - padding) * scale).floor() as i32;
    let y0 = ((bounds.min_y - padding) * scale).floor() as i32;
    let x1 = ((bounds.max_x + padding) * scale).ceil() as i32;
    let y1 = ((bounds.max_y + padding) * scale).ceil() as i32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let width = (x1 - x0) as usize;
    let height = (y1 - y0) as usize;
    // Absurdly distant/offscreen geometry can never contribute inside a finite blur support;
    // the padding already includes that support, so an empty intersection means no work.
    if x1 < 0 || y1 < 0 || x0 > framebuffer.width as i32 || y0 > framebuffer.height as i32 {
        return None;
    }
    let mut data = vec![0.0; width * height];
    for py in 0..height {
        let canvas_py = y0 + py as i32;
        let canvas_y = (canvas_py as f64 + 0.5) / scale;
        for px in 0..width {
            let canvas_px = x0 + px as i32;
            let canvas_x = (canvas_px as f64 + 0.5) / scale;
            let (local_x, local_y) = invert_transform(transform, canvas_x, canvas_y);
            data[py * width + px] = coverage(local_x, local_y, scale).clamp(0.0, 1.0);
        }
    }
    Some(Patch { x0, y0, width, height, data })
}

fn composite_patch(framebuffer: &mut Framebuffer, patch: &Patch, color: Rgba, alpha: f32, clip: Option<Rect>) {
    let scale = framebuffer.scalef();
    for y in 0..patch.height {
        let py = patch.y0 + y as i32;
        if py < 0 || py >= framebuffer.height as i32 {
            continue;
        }
        let canvas_y = (py as f64 + 0.5) / scale;
        for x in 0..patch.width {
            let amount = patch.data[y * patch.width + x];
            if amount <= 0.0 {
                continue;
            }
            let px = patch.x0 + x as i32;
            if px < 0 || px >= framebuffer.width as i32 {
                continue;
            }
            let canvas_x = (px as f64 + 0.5) / scale;
            if inside_clip(clip, canvas_x, canvas_y) {
                framebuffer.composite(px as usize, py as usize, color, amount * alpha);
            }
        }
    }
}

/// Canvas-shadow approximation used by glowing shapes and icons: first a same-colour blurred
/// copy of the shape, then the crisp shape itself. Canvas `shadowBlur` is browser-dependent but
/// close to a Gaussian whose standard deviation is roughly half the nominal radius; the blur is
/// a deterministic triple box filter with that sigma and finite 3σ support.
fn draw_shape_with_shadow(
    framebuffer: &mut Framebuffer,
    bounds: Bounds,
    transform: Transform,
    stroke_padding: f64,
    color: Rgba,
    alpha: f32,
    clip: Option<Rect>,
    glow: f64,
    coverage: &dyn Fn(f64, f64, f64) -> f32,
) {
    if glow > 0.0 {
        let sigma = glow * 0.5;
        let radius = (sigma * framebuffer.scalef()).round().max(1.0) as usize;
        let support = (radius * 3 + 2) as f64 / framebuffer.scalef();
        if let Some(mut patch) = render_shape_patch(framebuffer, bounds, stroke_padding + support, transform, coverage)
        {
            patch.data = box_blur_triple(&patch.data, patch.width, patch.height, radius);
            composite_patch(framebuffer, &patch, color, alpha, clip);
        }
    }
    draw_shape(
        framebuffer,
        bounds,
        transform,
        stroke_padding + 1.0 / framebuffer.scalef(),
        color,
        alpha,
        clip,
        coverage,
    );
}

/// Triple separable box blur. Three box convolutions approximate a Gaussian closely while
/// preserving deterministic integer sliding-window arithmetic; alpha outside the patch is zero.
fn box_blur_triple(source: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    if radius == 0 || width == 0 || height == 0 {
        return source.to_vec();
    }
    let mut current = source.to_vec();
    let mut scratch = vec![0.0; current.len()];
    let denominator = (radius * 2 + 1) as f32;
    for _ in 0..3 {
        // Horizontal pass.
        for y in 0..height {
            let row = y * width;
            let mut acc = 0.0;
            for x in 0..=radius.min(width.saturating_sub(1)) {
                acc += current[row + x];
            }
            for x in 0..width {
                scratch[row + x] = acc / denominator;
                let leaving = x as isize - radius as isize;
                let entering = x + radius + 1;
                if leaving >= 0 {
                    acc -= current[row + leaving as usize];
                }
                if entering < width {
                    acc += current[row + entering];
                }
            }
        }
        // Vertical pass.
        for x in 0..width {
            let mut acc = 0.0;
            for y in 0..=radius.min(height.saturating_sub(1)) {
                acc += scratch[y * width + x];
            }
            for y in 0..height {
                current[y * width + x] = acc / denominator;
                let leaving = y as isize - radius as isize;
                let entering = y + radius + 1;
                if leaving >= 0 {
                    acc -= scratch[leaving as usize * width + x];
                }
                if entering < height {
                    acc += scratch[entering * width + x];
                }
            }
        }
    }
    current
}

fn edge_coverage(signed_inside_distance: f64, scale: f64) -> f32 {
    (signed_inside_distance * scale + 0.5).clamp(0.0, 1.0) as f32
}

fn stroke_coverage(distance: f64, half_width: f64, scale: f64) -> f32 {
    if !distance.is_finite() || half_width <= 0.0 {
        return 0.0;
    }
    ((half_width - distance) * scale + 0.5).clamp(0.0, 1.0) as f32
}

fn axis_rect_coverage(x: f64, y: f64, rect: Rect, scale: f64) -> f32 {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return 0.0;
    }
    let pixel = 1.0 / scale;
    let half = pixel * 0.5;
    let overlap_x = (rect.right().min(x + half) - rect.x.max(x - half)).max(0.0);
    let overlap_y = (rect.bottom().min(y + half) - rect.y.max(y - half)).max(0.0);
    (overlap_x * overlap_y / (pixel * pixel)).clamp(0.0, 1.0) as f32
}

fn round_rect_sdf(x: f64, y: f64, rect: Rect, radius: f64) -> f64 {
    let center_x = rect.x + rect.w * 0.5;
    let center_y = rect.y + rect.h * 0.5;
    let inner_x = rect.w * 0.5 - radius;
    let inner_y = rect.h * 0.5 - radius;
    let qx = (x - center_x).abs() - inner_x;
    let qy = (y - center_y).abs() - inner_y;
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    let inside = qx.max(qy).min(0.0);
    outside + inside - radius
}

fn polygon_signed_distance(x: f64, y: f64, points: &[[f64; 2]]) -> f64 {
    if points.len() < 3 {
        return f64::INFINITY;
    }
    let mut inside = false;
    let mut nearest = f64::INFINITY;
    for index in 0..points.len() {
        let a = points[index];
        let b = points[(index + 1) % points.len()];
        nearest = nearest.min(segment_distance(x, y, a, b));
        if (a[1] > y) != (b[1] > y) {
            let crossing = a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if x < crossing {
                inside = !inside;
            }
        }
    }
    if inside { -nearest } else { nearest }
}

fn polyline_distance(x: f64, y: f64, points: &[[f64; 2]], closed: bool) -> f64 {
    if points.len() < 2 {
        return f64::INFINITY;
    }
    let mut nearest = f64::INFINITY;
    let segments = if closed { points.len() } else { points.len() - 1 };
    for index in 0..segments {
        let a = points[index];
        let b = points[(index + 1) % points.len()];
        nearest = nearest.min(segment_distance(x, y, a, b));
    }
    nearest
}

fn segment_distance(x: f64, y: f64, a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let length2 = dx * dx + dy * dy;
    let t = if length2 > 0.0 { (((x - a[0]) * dx + (y - a[1]) * dy) / length2).clamp(0.0, 1.0) } else { 0.0 };
    let ex = x - (a[0] + dx * t);
    let ey = y - (a[1] + dy * t);
    ex.hypot(ey)
}

/// Tessellate a plain Canvas-style stroke (miter joins, butt caps — both lyon defaults) into
/// triangles. Plain `StrokePath` is the only place the IR wants those joins; neon paths and
/// icons use the exact capsule/round-join distance model instead.
fn tessellate_stroke_path(points: &[[f64; 2]], closed: bool, line_width: f64) -> Vec<[[f64; 2]; 3]> {
    if points.len() < 2 || line_width <= 0.0 {
        return Vec::new();
    }
    let mut builder = lyon_path::Path::builder();
    builder.begin(point(points[0][0] as f32, points[0][1] as f32));
    for point_xy in &points[1..] {
        builder.line_to(point(point_xy[0] as f32, point_xy[1] as f32));
    }
    builder.end(closed);
    let path = builder.build();
    let options = StrokeOptions::DEFAULT.with_line_width(line_width as f32).with_tolerance(0.05);
    let mut mesh: VertexBuffers<lyon_path::math::Point, u16> = VertexBuffers::new();
    let result = {
        let mut output = simple_builder(&mut mesh);
        StrokeTessellator::new().tessellate_path(&path, &options, &mut output)
    };
    if result.is_err() {
        return Vec::new();
    }
    mesh.indices
        .chunks_exact(3)
        .filter_map(|triangle| {
            let [a, b, c] = [triangle[0] as usize, triangle[1] as usize, triangle[2] as usize];
            if a >= mesh.vertices.len() || b >= mesh.vertices.len() || c >= mesh.vertices.len() {
                return None;
            }
            let vertex = |index: usize| [f64::from(mesh.vertices[index].x), f64::from(mesh.vertices[index].y)];
            Some([vertex(a), vertex(b), vertex(c)])
        })
        .collect()
}

fn triangles_bounds(triangles: &[[[f64; 2]; 3]]) -> Option<Bounds> {
    let first = *triangles.first()?.first()?;
    let mut bounds = Bounds::new(first[0], first[1], first[0], first[1]);
    for triangle in triangles {
        for point in triangle {
            bounds.min_x = bounds.min_x.min(point[0]);
            bounds.min_y = bounds.min_y.min(point[1]);
            bounds.max_x = bounds.max_x.max(point[0]);
            bounds.max_y = bounds.max_y.max(point[1]);
        }
    }
    Some(bounds)
}

fn cross2(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

fn triangle_coverage(x: f64, y: f64, triangle: &[[f64; 2]; 3], scale: f64) -> f32 {
    let [a, b, c] = *triangle;
    let orientation = cross2(a, b, c);
    if orientation.abs() < 1e-12 {
        return 0.0;
    }
    let inside_side = orientation.signum();
    let p = [x, y];
    let edge = |a: [f64; 2], b: [f64; 2]| {
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length <= 0.0 { f64::NEG_INFINITY } else { cross2(a, b, p) / length * inside_side }
    };
    let inside_distance = edge(a, b).min(edge(b, c)).min(edge(c, a));
    // Triangles in one mesh share internal edges. Treat coverage as binary at the
    // high-resolution sample and let the outer supersampling filter antialias the silhouette;
    // analytic per-triangle edge falloff would incorrectly darken those internal seams.
    let _ = scale;
    if inside_distance >= 0.0 { 1.0 } else { 0.0 }
}

fn triangle_mesh_coverage(x: f64, y: f64, triangles: &[[[f64; 2]; 3]], scale: f64) -> f32 {
    triangles.iter().fold(0.0f32, |best, triangle| best.max(triangle_coverage(x, y, triangle, scale)))
}

fn hex_nibble(byte: u8) -> Option<f32> {
    match byte {
        b'0'..=b'9' => Some((byte - b'0') as f32),
        b'a'..=b'f' => Some((byte - b'a' + 10) as f32),
        b'A'..=b'F' => Some((byte - b'A' + 10) as f32),
        _ => None,
    }
}

fn hex_pair(high: u8, low: u8) -> Option<f32> {
    Some((hex_nibble(high)? * 16.0 + hex_nibble(low)?) / 255.0)
}

/// Parse the small CSS colour subset the machi IR emits: hex RGB/RGBA plus rgb()/rgba().
/// Invalid colours are skipped by the caller rather than guessed, keeping IR mistakes visible
/// as missing paint in tests instead of silently becoming another colour.
fn parse_color(input: &str) -> Option<Rgba> {
    let text = input.trim();
    if let Some(hex) = text.strip_prefix('#') {
        let bytes = hex.as_bytes();
        let (r, g, b, a) = match bytes.len() {
            3 => (hex_nibble(bytes[0])? / 15.0, hex_nibble(bytes[1])? / 15.0, hex_nibble(bytes[2])? / 15.0, 1.0),
            4 => (
                hex_nibble(bytes[0])? / 15.0,
                hex_nibble(bytes[1])? / 15.0,
                hex_nibble(bytes[2])? / 15.0,
                hex_nibble(bytes[3])? / 15.0,
            ),
            6 => (hex_pair(bytes[0], bytes[1])?, hex_pair(bytes[2], bytes[3])?, hex_pair(bytes[4], bytes[5])?, 1.0),
            8 => (
                hex_pair(bytes[0], bytes[1])?,
                hex_pair(bytes[2], bytes[3])?,
                hex_pair(bytes[4], bytes[5])?,
                hex_pair(bytes[6], bytes[7])?,
            ),
            _ => return None,
        };
        return Some(Rgba { r, g, b, a });
    }
    let lower = text.to_ascii_lowercase();
    let (body, alpha_default) = if let Some(body) = lower.strip_prefix("rgba(").and_then(|s| s.strip_suffix(')')) {
        (body, None)
    } else if let Some(body) = lower.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        (body, Some(1.0))
    } else {
        return None;
    };
    let parts: Vec<&str> = body.split(',').map(str::trim).collect();
    if parts.len() < 3 || parts.len() > 4 {
        return None;
    }
    let channel = |part: &str| -> Option<f32> {
        let value: f32 = part.parse().ok()?;
        Some((value / 255.0).clamp(0.0, 1.0))
    };
    let alpha = if parts.len() == 4 {
        let value: f32 = parts[3].parse().ok()?;
        value.clamp(0.0, 1.0)
    } else {
        alpha_default?
    };
    Some(Rgba { r: channel(parts[0])?, g: channel(parts[1])?, b: channel(parts[2])?, a: alpha })
}

fn font_weight(weight: u32) -> Weight {
    match weight {
        0..=150 => Weight::Thin,
        151..=250 => Weight::ExtraLight,
        251..=350 => Weight::Light,
        351..=450 => Weight::Normal,
        451..=550 => Weight::Medium,
        551..=650 => Weight::Semibold,
        651..=750 => Weight::Bold,
        751..=850 => Weight::ExtraBold,
        _ => Weight::Black,
    }
}

struct TextRaster {
    width: usize,
    height: usize,
    coverage: Vec<f32>,
    /// Bitmap left/top in the op's local user coordinates.
    left: f64,
    top: f64,
    scale: f64,
}

fn make_text_raster(
    text: &str,
    x: f64,
    y: f64,
    px: f64,
    weight: u32,
    align: f64,
    scale: u32,
    pad_em: f32,
) -> TextRaster {
    let font = Font { weight: font_weight(weight), ..Font::DEFAULT };
    let high_px = (px * scale as f64) as f32;
    let raster = rasterize_text(text, high_px.max(1.0), font, pad_em, 1.4);
    let scalef = scale as f64;
    let advance = f64::from(raster.advance) / scalef;
    let pad = f64::from(raster.pad) / scalef;
    // Canvas align: left x is the pen start, centre x is the advance centre, right x is the end.
    // The IR's numeric align is linearly -1/0/+1, which gives exactly those three positions.
    let align_fraction = ((align + 1.0) * 0.5).clamp(0.0, 1.0);
    let content_left = x - advance * align_fraction;
    let left = content_left - pad;
    let top = y - raster.height as f64 / scalef * 0.5;
    TextRaster {
        width: raster.width as usize,
        height: raster.height as usize,
        coverage: raster.coverage.iter().map(|c| f32::from(*c) / 255.0).collect(),
        left,
        top,
        scale: scalef,
    }
}

fn text_raster_bounds(raster: &TextRaster, transform: Transform) -> Bounds {
    let width = raster.width as f64 / raster.scale;
    let height = raster.height as f64 / raster.scale;
    transformed_bounds(Bounds::new(raster.left, raster.top, raster.left + width, raster.top + height), transform)
}

fn sample_bilinear(coverage: &[f32], width: usize, height: usize, x: f64, y: f64) -> f32 {
    if width == 0 || height == 0 || x < -1.0 || y < -1.0 || x > width as f64 || y > height as f64 {
        return 0.0;
    }
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = (x - x0 as f64) as f32;
    let fy = (y - y0 as f64) as f32;
    let sample = |sx: i32, sy: i32| -> f32 {
        if sx < 0 || sy < 0 || sx >= width as i32 || sy >= height as i32 {
            0.0
        } else {
            coverage[sy as usize * width + sx as usize]
        }
    };
    let a = sample(x0, y0);
    let b = sample(x0 + 1, y0);
    let c = sample(x0, y0 + 1);
    let d = sample(x0 + 1, y0 + 1);
    a * (1.0 - fx) * (1.0 - fy) + b * fx * (1.0 - fy) + c * (1.0 - fx) * fy + d * fx * fy
}

fn composite_text_coverage(
    framebuffer: &mut Framebuffer,
    raster: &TextRaster,
    coverage: &[f32],
    transform: Transform,
    color: Rgba,
    alpha: f32,
    clip: Option<Rect>,
) {
    let bounds = text_raster_bounds(raster, transform);
    let Some((x0, y0, x1, y1)) = canvas_loop_bounds(framebuffer, bounds, 1.0 / framebuffer.scalef()) else { return };
    let scale = framebuffer.scalef();
    for py in y0..y1 {
        for px in x0..x1 {
            let canvas_x = (px as f64 + 0.5) / scale;
            let canvas_y = (py as f64 + 0.5) / scale;
            if !inside_clip(clip, canvas_x, canvas_y) {
                continue;
            }
            let (local_x, local_y) = invert_transform(transform, canvas_x, canvas_y);
            let bitmap_x = (local_x - raster.left) * raster.scale;
            let bitmap_y = (local_y - raster.top) * raster.scale;
            let amount = sample_bilinear(coverage, raster.width, raster.height, bitmap_x, bitmap_y);
            if amount > 0.0 {
                framebuffer.composite(px, py, color, amount * alpha);
            }
        }
    }
}

fn blurred_text(coverage: &[f32], width: usize, height: usize, blur: f64, scale: f64) -> Vec<f32> {
    if blur <= 0.0 {
        return coverage.to_vec();
    }
    let radius = (blur * 0.5 * scale).round().max(1.0) as usize;
    box_blur_triple(coverage, width, height, radius)
}

/// Filled text, optionally with the canvas-style coloured shadow underneath. `x/y` is the
/// middle-baseline pen position; this matches the original painters, which all set
/// `textBaseline='middle'` before emitting text.
fn draw_filled_text(
    framebuffer: &mut Framebuffer,
    text: &str,
    x: f64,
    y: f64,
    px: f64,
    weight: u32,
    color: &str,
    align: f64,
    alpha: f32,
    transform: Transform,
    clip: Option<Rect>,
    glow: f64,
) {
    let Some(color) = parse_color(color) else { return };
    if text.is_empty() || px <= 0.0 {
        return;
    }
    let pad_em = if glow > 0.0 { (2.4 * glow / px + 0.3) as f32 } else { 0.2 };
    let raster = make_text_raster(text, x, y, px, weight, align, framebuffer.scale, pad_em);
    if glow > 0.0 {
        let blurred = blurred_text(&raster.coverage, raster.width, raster.height, glow, raster.scale);
        composite_text_coverage(framebuffer, &raster, &blurred, transform, color, alpha, clip);
    }
    composite_text_coverage(framebuffer, &raster, &raster.coverage, transform, color, alpha, clip);
}

/// Approximate `strokeText` coverage from the filled glyph mask. The signed distance is
/// estimated locally around the fill/empty boundary, then thresholded by the stroke half width.
/// This is a raster approximation (swash outline strokes would be exact), but neon tube widths
/// in machi are only a few pixels, where the estimate is visually stable and testable.
fn stroke_text_mask(fill: &[f32], width: usize, height: usize, half_width: f64) -> Vec<f32> {
    let mut out = vec![0.0; fill.len()];
    if half_width <= 0.0 || width == 0 || height == 0 {
        return out;
    }
    let ink: Vec<bool> = fill.iter().map(|c| *c > 0.04).collect();
    let search = (half_width + 1.5).ceil().max(1.0) as i32;
    let mut offsets = Vec::new();
    for dy in -search..=search {
        for dx in -search..=search {
            offsets.push((dx, dy, (dx as f64).hypot(dy as f64)));
        }
    }
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            let inside = ink[index];
            let mut nearest_opposite = f64::INFINITY;
            for &(dx, dy, distance) in &offsets {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= width as i32 || ny >= height as i32 {
                    continue;
                }
                if ink[ny as usize * width + nx as usize] != inside {
                    nearest_opposite = nearest_opposite.min(distance);
                }
            }
            if nearest_opposite.is_finite() {
                // Adjacent opposite-state pixel centres are one pixel apart; the boundary lies
                // about half way between them. The residual is the distance from this centre
                // to the glyph boundary, and the linear falloff gives sub-pixel stroke widths.
                let boundary_distance = (nearest_opposite - 0.5).max(0.0);
                out[index] = (half_width + 0.5 - boundary_distance).clamp(0.0, 1.0) as f32;
            }
        }
    }
    out
}

fn composite_blurred_then_crisp_text(
    framebuffer: &mut Framebuffer,
    raster: &TextRaster,
    mask: &[f32],
    blur: f64,
    transform: Transform,
    color: Rgba,
    alpha: f32,
    clip: Option<Rect>,
) {
    if blur > 0.0 {
        let blurred = blurred_text(mask, raster.width, raster.height, blur, raster.scale);
        composite_text_coverage(framebuffer, raster, &blurred, transform, color, alpha, clip);
    }
    composite_text_coverage(framebuffer, raster, mask, transform, color, alpha, clip);
}

/// Neon tube text, following sign_raster's strokeNeonText recipe: coloured halo stroke at
/// `glow*0.45` blurred by `glow`, then a white core stroke at `glow*0.14` blurred by `glow*0.4`.
/// Both passes include their crisp stroke as Canvas does when shadowBlur is enabled. If
/// `fill_glow` is nonzero, the colour-filled soft pass is painted underneath first.
fn draw_neon_text(
    framebuffer: &mut Framebuffer,
    text: &str,
    x: f64,
    y: f64,
    px: f64,
    weight: u32,
    color: &str,
    align: f64,
    alpha: f32,
    transform: Transform,
    clip: Option<Rect>,
    fill_glow: f64,
    tube_glow: f64,
    glow: f64,
) {
    let Some(color) = parse_color(color) else { return };
    if text.is_empty() || px <= 0.0 {
        return;
    }
    let tube_input = if tube_glow > 0.0 { tube_glow } else { glow };
    let widest_glow = fill_glow.max(tube_input);
    let pad_em = (2.5 * widest_glow / px + tube_input * 0.45 / px + 0.35) as f32;
    let raster = make_text_raster(text, x, y, px, weight, align, framebuffer.scale, pad_em);
    if fill_glow > 0.0 {
        composite_blurred_then_crisp_text(
            framebuffer,
            &raster,
            &raster.coverage,
            fill_glow,
            transform,
            color,
            alpha,
            clip,
        );
    }
    if tube_input <= 0.0 {
        return;
    }
    let recipe = neon_stroke(tube_input);
    let scale = raster.scale;
    let halo = stroke_text_mask(&raster.coverage, raster.width, raster.height, recipe.halo_width * 0.5 * scale);
    composite_blurred_then_crisp_text(framebuffer, &raster, &halo, recipe.halo_blur, transform, color, alpha, clip);
    let core = stroke_text_mask(&raster.coverage, raster.width, raster.height, recipe.core_width * 0.5 * scale);
    let white = Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    composite_blurred_then_crisp_text(framebuffer, &raster, &core, recipe.core_blur, transform, white, alpha, clip);
}

fn draw_icon(
    framebuffer: &mut Framebuffer,
    name: &str,
    fallbacks: &[String],
    x: f64,
    y: f64,
    size: f64,
    color: &str,
    line_width: f64,
    glow: f64,
    transform: Transform,
    clip: Option<Rect>,
) {
    let Some(color) = parse_color(color) else { return };
    if size <= 0.0 {
        return;
    }
    let icon_scale = size / ICON_REFERENCE_SPACE;
    let stroke_width = line_width.max(0.0) * icon_scale;
    let half = stroke_width * 0.5;
    let local_bounds = Bounds::new(x, y, x + size, y + size);
    let bounds = transformed_bounds(local_bounds, transform);
    let fallback_refs: Vec<&str> = fallbacks.iter().map(String::as_str).collect();
    let resolved =
        resolve_icon_choice(Some(name), &fallback_refs, |candidate| theme_icons::outline(candidate).is_some());
    if let Some(outline) = resolved.and_then(theme_icons::outline) {
        let paths: Vec<Vec<[f64; 2]>> = outline
            .iter()
            .map(|path| {
                path.iter()
                    .map(|point| [x + f64::from(point[0]) * icon_scale, y + f64::from(point[1]) * icon_scale])
                    .collect()
            })
            .collect();
        draw_shape_with_shadow(framebuffer, bounds, transform, half, color, 1.0, clip, glow, &move |px, py, scale| {
            let mut nearest = f64::INFINITY;
            for path in &paths {
                nearest = nearest.min(polyline_distance(px, py, path, false));
            }
            stroke_coverage(nearest, half, scale)
        });
    } else {
        // signRaster's documented fallback: a radius-8 circle centred in the 24-unit square.
        let radius = ICON_FALLBACK_CIRCLE_RADIUS * icon_scale;
        let center_x = x + size * 0.5;
        let center_y = y + size * 0.5;
        draw_shape_with_shadow(framebuffer, bounds, transform, half, color, 1.0, clip, glow, &move |px, py, scale| {
            let distance = ((px - center_x).hypot(py - center_y) - radius).abs();
            stroke_coverage(distance, half, scale)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::konbini::sign_paint::{FasciaPaint, paint_fascia};
    use crate::styles::machi::paint_ir::{MachiFont, Painter as IrPainter, REFERENCE_PX, is_cjk};

    fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let index = (y * width + x) as usize * 4;
        [rgba[index], rgba[index + 1], rgba[index + 2], rgba[index + 3]]
    }

    fn alpha(rgba: &[u8], width: u32, x: u32, y: u32) -> u8 {
        pixel(rgba, width, x, y)[3]
    }

    fn fake_measure(text: &str) -> f64 {
        text.chars()
            .map(|c| {
                if is_cjk(c) {
                    REFERENCE_PX
                } else if c.is_whitespace() {
                    REFERENCE_PX * 0.3
                } else {
                    REFERENCE_PX * 0.5
                }
            })
            .sum()
    }

    #[test]
    fn filled_rect_covers_interior_and_antialiases_fractional_edges() {
        let ops = [PaintOp::FillRect { x: 4.25, y: 4.25, w: 7.5, h: 7.5, color: "#ff0000".to_string() }];
        let rgba = paint(&ops, 16, 16);
        assert_eq!(rgba.len(), 16 * 16 * 4);
        assert_eq!(pixel(&rgba, 16, 8, 8), [255, 0, 0, 255], "solid red interior");
        let edge = alpha(&rgba, 16, 4, 8);
        assert!(edge > 0 && edge < 255, "fractional left edge is partially covered: {edge}");
        assert_eq!(alpha(&rgba, 16, 2, 8), 0, "outside stays empty");
    }

    #[test]
    fn round_rect_corners_are_actually_round() {
        let ops = [PaintOp::FillRoundRect {
            x: 2.0,
            y: 2.0,
            w: 12.0,
            h: 12.0,
            radius: 6.0,
            color: "#00ff00".to_string(),
            transform: Transform::IDENTITY,
        }];
        let rgba = paint(&ops, 16, 16);
        assert_eq!(alpha(&rgba, 16, 2, 2), 0, "the square corner lies outside the radius");
        assert!(alpha(&rgba, 16, 8, 2) > 200, "the top edge centre is filled");
        assert!(alpha(&rgba, 16, 8, 8) == 255, "the middle is solid");
    }

    #[test]
    fn stroke_path_has_expected_width() {
        let ops = [PaintOp::StrokePath {
            points: vec![[2.0, 8.0], [14.0, 8.0]],
            color: "#ffffff".to_string(),
            line_width: 4.0,
            closed: false,
        }];
        let rgba = paint(&ops, 16, 16);
        let strong_rows: Vec<u32> = (0..16).filter(|y| alpha(&rgba, 16, 8, *y) > 100).collect();
        assert!((3..=5).contains(&strong_rows.len()), "four-pixel stroke within tolerance: {strong_rows:?}");
        assert!(alpha(&rgba, 16, 8, 8) > 220, "centre is strong");
        assert_eq!(alpha(&rgba, 16, 8, 2), 0, "far outside is empty");
    }

    #[test]
    fn stroke_path_uses_canvas_miter_joins() {
        let ops = [PaintOp::StrokePath {
            points: vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]],
            color: "#ffffff".to_string(),
            line_width: 4.0,
            closed: true,
        }];
        let rgba = paint(&ops, 40, 40);
        // At a right-angled corner a miter reaches the diagonal outer point (8, 8) for a
        // four-pixel stroke; a round join would already be empty at this pixel centre.
        assert!(alpha(&rgba, 40, 8, 8) > 0, "mitered corner reaches the diagonal: {}", alpha(&rgba, 40, 8, 8));
        assert_eq!(alpha(&rgba, 40, 7, 7), 0, "but it does not become a larger round cap");
    }

    #[test]
    fn measure_reference_uses_real_shaping() {
        let width = measure_reference("夜の歌", 700);
        assert!(width > 100.0 && width < 500.0, "three shaped glyphs at reference size: {width}");
    }

    #[test]
    fn text_paints_inside_expected_region_only() {
        let ops = [PaintOp::Text {
            text: "A".to_string(),
            x: 16.0,
            y: 16.0,
            px: 20.0,
            weight: 700,
            color: "#ffffff".to_string(),
            align: 0.0,
            alpha: 1.0,
            transform: Transform::IDENTITY,
        }];
        let rgba = paint(&ops, 32, 32);
        let mut inked = 0usize;
        for y in 7..26 {
            for x in 7..26 {
                if alpha(&rgba, 32, x, y) > 30 {
                    inked += 1;
                }
            }
        }
        assert!(inked > 15, "a capital A paints real ink: {inked}");
        assert_eq!(alpha(&rgba, 32, 0, 0), 0);
        assert_eq!(alpha(&rgba, 32, 31, 31), 0);
    }

    #[test]
    fn neon_text_has_colored_halo_and_white_core() {
        let ops = [PaintOp::NeonText {
            text: "A".to_string(),
            x: 24.0,
            y: 24.0,
            px: 28.0,
            weight: 800,
            color: "#ff2020".to_string(),
            align: 0.0,
            alpha: 1.0,
            transform: Transform::IDENTITY,
            fill_glow: 0.0,
            tube_glow: 5.0,
            glow: 5.0,
        }];
        let rgba = paint(&ops, 48, 48);
        let mut white_core = 0usize;
        let mut red_halo = 0usize;
        for y in 0..48 {
            for x in 0..48 {
                let p = pixel(&rgba, 48, x, y);
                if p[3] > 80 && p[0] > 180 && p[1] > 150 && p[2] > 150 {
                    white_core += 1;
                }
                if p[3] > 20 && p[0] > 80 && p[1] < 140 && p[2] < 140 {
                    red_halo += 1;
                }
            }
        }
        assert!(white_core > 2, "near-white tube core pixels exist: {white_core}");
        assert!(
            red_halo > white_core,
            "coloured halo covers more area than the core: halo {red_halo}, core {white_core}"
        );
    }

    #[test]
    fn rotated_round_rect_changes_orientation() {
        let make = |rotate: f64| {
            vec![PaintOp::FillRoundRect {
                x: -12.0,
                y: -3.0,
                w: 24.0,
                h: 6.0,
                radius: 3.0,
                color: "#ffffff".to_string(),
                transform: Transform { translate: [24.0, 24.0], rotate },
            }]
        };
        let horizontal = paint(&make(0.0), 48, 48);
        let vertical = paint(&make(std::f64::consts::FRAC_PI_2), 48, 48);
        let spread = |rgba: &[u8]| {
            let mut mass = 0.0;
            let mut cx = 0.0;
            let mut cy = 0.0;
            for y in 0..48 {
                for x in 0..48 {
                    let a = f64::from(alpha(rgba, 48, x, y)) / 255.0;
                    mass += a;
                    cx += x as f64 * a;
                    cy += y as f64 * a;
                }
            }
            cx /= mass;
            cy /= mass;
            let mut sx = 0.0;
            let mut sy = 0.0;
            for y in 0..48 {
                for x in 0..48 {
                    let a = f64::from(alpha(rgba, 48, x, y)) / 255.0;
                    sx += (x as f64 - cx).powi(2) * a;
                    sy += (y as f64 - cy).powi(2) * a;
                }
            }
            (sx / mass, sy / mass)
        };
        let (hx, hy) = spread(&horizontal);
        let (vx, vy) = spread(&vertical);
        assert!(hx > hy * 2.0, "unrotated capsule spreads horizontally: {hx} vs {hy}");
        assert!(vy > vx * 2.0, "rotated capsule spreads vertically: {vx} vs {vy}");
    }

    #[test]
    fn clip_rect_limits_following_ops() {
        let ops = [
            PaintOp::ClipRect { x: 4.0, y: 4.0, w: 8.0, h: 8.0 },
            PaintOp::FillRect { x: 0.0, y: 0.0, w: 16.0, h: 16.0, color: "#ffffff".to_string() },
        ];
        let rgba = paint(&ops, 16, 16);
        assert_eq!(alpha(&rgba, 16, 2, 8), 0, "outside the clip");
        assert_eq!(alpha(&rgba, 16, 8, 8), 255, "inside the clip");
    }

    #[test]
    fn glowing_round_rect_halo_extends_beyond_crisp_stroke() {
        let ops = [PaintOp::StrokeRoundRect {
            x: 16.0,
            y: 8.0,
            w: 24.0,
            h: 16.0,
            radius: 4.0,
            color: "#ff40a0".to_string(),
            line_width: 2.0,
            alpha: 1.0,
            glow: 5.0,
            transform: Transform::IDENTITY,
        }];
        let rgba = paint(&ops, 64, 32);
        assert!(alpha(&rgba, 64, 16, 16) > 100, "crisp tube on the rectangle edge");
        assert!(alpha(&rgba, 64, 14, 16) > 0, "blurred halo reaches beyond the crisp stroke");
        assert_eq!(alpha(&rgba, 64, 0, 16), 0, "the finite halo does not fill the canvas");
    }

    #[test]
    fn glow_text_covers_more_pixels_than_plain_text() {
        let base = PaintOp::Text {
            text: "A".to_string(),
            x: 20.0,
            y: 20.0,
            px: 20.0,
            weight: 700,
            color: "#50c8ff".to_string(),
            align: 0.0,
            alpha: 1.0,
            transform: Transform::IDENTITY,
        };
        let glow = PaintOp::GlowText {
            text: "A".to_string(),
            x: 20.0,
            y: 20.0,
            px: 20.0,
            weight: 700,
            color: "#50c8ff".to_string(),
            align: 0.0,
            alpha: 1.0,
            transform: Transform::IDENTITY,
            glow: 4.0,
        };
        let count = |rgba: &[u8]| rgba.chunks_exact(4).filter(|pixel| pixel[3] > 0).count();
        let plain = count(&paint(&[base], 40, 40));
        let glowing = count(&paint(&[glow], 40, 40));
        assert!(glowing > plain + 10, "shadow blur spreads outside the crisp glyph: plain {plain}, glow {glowing}");
    }

    #[test]
    fn neon_stroke_path_has_crisp_tube_and_outer_halo() {
        let ops = [PaintOp::NeonStrokePath {
            points: vec![[8.0, 16.0], [32.0, 16.0]],
            color: "#30e0ff".to_string(),
            line_width: 2.0,
            closed: false,
            glow: 4.0,
            transform: Transform::IDENTITY,
        }];
        let rgba = paint(&ops, 40, 32);
        assert!(alpha(&rgba, 40, 20, 16) > 150, "crisp neon tube centre");
        assert!(alpha(&rgba, 40, 20, 12) > 0, "halo above the tube");
        assert_eq!(alpha(&rgba, 40, 20, 4), 0, "far field stays dark");
    }

    #[test]
    fn missing_icon_uses_fallback_circle() {
        let ops = [PaintOp::Icon {
            name: "definitely-not-a-lucide-icon".to_string(),
            fallbacks: Vec::new(),
            x: 4.0,
            y: 4.0,
            size: 24.0,
            color: "#ffffff".to_string(),
            line_width: 2.0,
            glow: 0.0,
            transform: Transform::IDENTITY,
        }];
        let rgba = paint(&ops, 32, 32);
        assert!(alpha(&rgba, 32, 16, 8) > 80, "fallback ring top");
        assert_eq!(alpha(&rgba, 32, 16, 16), 0, "fallback ring is hollow");
    }

    #[test]
    fn icon_fallback_chain_resolves_before_the_circle() {
        let op = |name: &str, fallbacks: Vec<String>| PaintOp::Icon {
            name: name.to_string(),
            fallbacks,
            x: 4.0,
            y: 4.0,
            size: 24.0,
            color: "#ffffff".to_string(),
            line_width: 2.0,
            glow: 0.0,
            transform: Transform::IDENTITY,
        };
        let direct = paint(&[op("moon", Vec::new())], 32, 32);
        let chained =
            paint(&[op("definitely-not-a-lucide-icon", vec!["also-missing".to_string(), "moon".to_string()])], 32, 32);
        let circled = paint(&[op("definitely-not-a-lucide-icon", Vec::new())], 32, 32);
        assert_eq!(direct, chained, "the first resolvable fallback draws exactly like the direct icon");
        assert!(chained != circled, "the fallback chain wins before signRaster's circle");
    }

    #[test]
    fn konbini_fascia_end_to_end_and_empty_input() {
        let input = FasciaPaint {
            font: MachiFont { weight: 700 },
            title: "夜の歌",
            icon: "moon",
            fallbacks: &[],
            base: "#111318",
            text: "#f2f4f8",
            brand: ["#e5484d", "#f4f1ea", "#2563eb"],
        };
        let painter = paint_fascia(256.0, 64.0, &input, &fake_measure);
        let rgba = paint_painter(&painter, 256, 64);
        assert_eq!(rgba.len(), 256 * 64 * 4);
        let lit = rgba
            .chunks_exact(4)
            .filter(|p| p[3] > 0 && u32::from(p[0]).max(u32::from(p[1])).max(u32::from(p[2])) > 80)
            .count();
        assert!(lit > 250 && lit < 12_000, "lit pixel count is sane: {lit}");
        let empty = paint(&[], 32, 32);
        assert_eq!(empty.len(), 32 * 32 * 4, "empty input still returns the requested transparent buffer");
        assert!(empty.iter().all(|byte| *byte == 0), "the empty buffer is transparent");
    }

    #[test]
    fn rgba_color_and_source_over_composite() {
        let ops = [
            PaintOp::FillRect { x: 0.0, y: 0.0, w: 8.0, h: 8.0, color: "#ff0000".to_string() },
            PaintOp::FillRect { x: 0.0, y: 0.0, w: 8.0, h: 8.0, color: "rgba(0, 0, 255, 0.5)".to_string() },
        ];
        let rgba = paint(&ops, 8, 8);
        let p = pixel(&rgba, 8, 4, 4);
        assert_eq!(p[3], 255);
        assert!(p[0] > 100 && p[2] > 100, "half blue over red is purple: {p:?}");
    }

    #[test]
    fn debug_snapshots_write_pngs() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace = manifest.parent().and_then(std::path::Path::parent).unwrap_or(manifest);
        let dir = workspace.join("target/paint-raster");
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let input = FasciaPaint {
            font: MachiFont { weight: 700 },
            title: "夜の歌",
            icon: "moon",
            fallbacks: &[],
            base: "#111318",
            text: "#f2f4f8",
            brand: ["#e5484d", "#f4f1ea", "#2563eb"],
        };
        let fascia = paint_fascia(256.0, 64.0, &input, &fake_measure);
        let fascia_rgba = paint_painter(&fascia, 256, 64);
        assert!(image::save_buffer(dir.join("fascia.png"), &fascia_rgba, 256, 64, image::ColorType::Rgba8).is_ok());

        let mut neon = IrPainter::new();
        neon.fill_rect(0.0, 0.0, 160.0, 96.0, "#08070c");
        neon.neon_text("夜の歌", 80.0, 48.0, 34.0, 800, "#28d8ff", 0.0, 3.2);
        neon.neon_icon("moon", 8.0, 20.0, 48.0, "#ff4fb0", 1.8, 6.0);
        let neon_rgba = paint_painter(&neon, 160, 96);
        assert!(image::save_buffer(dir.join("neon.png"), &neon_rgba, 160, 96, image::ColorType::Rgba8).is_ok());
    }
}
