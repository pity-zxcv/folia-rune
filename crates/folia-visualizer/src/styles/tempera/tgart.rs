// Tempera's mesh recorder: the counterpart of sonnet's mgart, but tessellated through lyon
// because the compositions cut holes through filled plates and lean on concave polygons a fan
// cannot do. Vertices carry the same six-float x,y,rgba format as the rest of the visualizer,
// so the scene meshes flow through the existing pipeline unchanged.
//
// Animation note: tempera animates at the node level — scales, translations, alphas resolved
// per frame in the view — rather than regrowing geometry, so unlike mgart this recorder keeps
// no command stream; meshes are built once per shot and posed by their transforms.
use lyon_path::Path;
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, StrokeOptions, StrokeTessellator, StrokeVertex,
    VertexBuffers,
};

/// One mesh: a triangle soup of interleaved x,y,r,g,b,a vertices in the shared format.
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub vertices: Vec<f32>,
    /// Where the block's drift/grow scale and rotation act, when the original pivots the
    /// node on itself — hatch fills and disc/ring fields only. Everything else keeps the
    /// original's zero pivot: those transforms act about the composition frame origin.
    pub pivot: Option<(f64, f64)>,
}

impl Mesh {
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len() / 6
    }

    pub fn extend(&mut self, other: &Mesh) {
        self.vertices.extend_from_slice(&other.vertices);
    }
}

/// Per-vertex color resolution: a solid color or a linear-gradient ramp in shape-local space.
pub enum Fill {
    Solid([f32; 4]),
    /// Four-colour ramp running along `angle` across the shape's normalised bounds; each stop
    /// is pulled halfway toward the tone the composition asked for, like the original's
    /// createGradientFill.
    Gradient {
        colors: Vec<[f32; 4]>,
        angle: f64,
        tone: [f32; 4],
    },
}

impl Fill {
    /// The color at one point of the shape, `bounds` the polygon's own normalising frame.
    fn color_at(&self, x: f32, y: f32, bounds: ((f32, f32), (f32, f32))) -> [f32; 4] {
        match self {
            Fill::Solid(color) => *color,
            Fill::Gradient { colors, angle, tone } => {
                if colors.len() < 2 {
                    return *tone;
                }
                let (min, max) = bounds;
                let span_x = (max.0 - min.0).max(1e-6);
                let span_y = (max.1 - min.1).max(1e-6);
                let nx = (x - min.0) / span_x - 0.5;
                let ny = (y - min.1) / span_y - 0.5;
                let projection = (nx * (*angle as f32).cos() + ny * (*angle as f32).sin() + 0.5).clamp(0.0, 1.0);
                let scaled = projection * (colors.len() - 1) as f32;
                let index = (scaled.floor() as usize).min(colors.len() - 2);
                let frac = scaled - index as f32;
                let a = colors[index];
                let b = colors[index + 1];
                let mut out = [0.0; 4];
                for channel in 0..4 {
                    let ramp = a[channel] + (b[channel] - a[channel]) * frac;
                    // Stops pulled halfway toward the requested tone.
                    out[channel] = ramp + (tone[channel] - ramp) * 0.5;
                }
                out
            }
        }
    }
}

fn bounds_of(polygon: &[(f32, f32)]) -> ((f32, f32), (f32, f32)) {
    let mut min = (f32::INFINITY, f32::INFINITY);
    let mut max = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for point in polygon {
        min.0 = min.0.min(point.0);
        min.1 = min.1.min(point.1);
        max.0 = max.0.max(point.0);
        max.1 = max.1.max(point.1);
    }
    (min, max)
}

fn emit(
    into: &mut Mesh,
    buffers: &VertexBuffers<lyon_tessellation::math::Point, u32>,
    color_of: impl Fn(f32, f32) -> [f32; 4],
) {
    let positions: Vec<[f32; 6]> = buffers
        .vertices
        .iter()
        .map(|point| {
            let color = color_of(point.x, point.y);
            [point.x, point.y, color[0], color[1], color[2], color[3]]
        })
        .collect();
    for tri in buffers.indices.chunks_exact(3) {
        for &vertex in tri {
            into.vertices.extend_from_slice(&positions[vertex as usize]);
        }
    }
}

/// A filled polygon, holes genuinely empty. Pixi cuts holes regardless of winding; lyon's
/// nonzero rule needs the hole rings reversed, which this does for the caller.
pub fn fill_polygon(into: &mut Mesh, polygon: &[(f32, f32)], holes: &[Vec<(f32, f32)>], fill: &Fill) {
    if polygon.len() < 3 {
        return;
    }
    let mut builder = Path::builder();
    builder.begin(lyon_path::math::point(polygon[0].0, polygon[0].1));
    for point in &polygon[1..] {
        builder.line_to(lyon_path::math::point(point.0, point.1));
    }
    builder.close();
    for hole in holes {
        if hole.len() < 3 {
            continue;
        }
        // Hole rings wind opposite the shell so nonzero treats them as cut, like Graphics.cut.
        builder.begin(lyon_path::math::point(hole[0].0, hole[0].1));
        for point in hole[1..].iter().rev() {
            builder.line_to(lyon_path::math::point(point.0, point.1));
        }
        builder.close();
    }
    let path = builder.build();
    let mut buffers: VertexBuffers<lyon_tessellation::math::Point, u32> = VertexBuffers::new();
    FillTessellator::new()
        .tessellate_path(
            &path,
            &FillOptions::default().with_fill_rule(FillRule::NonZero),
            &mut BuffersBuilder::new(&mut buffers, |vertex: FillVertex| vertex.position()),
        )
        .expect("fill tessellation is memory-safe");
    let bounds = bounds_of(polygon);
    emit(into, &buffers, |x, y| fill.color_at(x, y, bounds));
}

/// A stroked polyline through lyon: mitered joins and correct width, open or closed.
pub fn stroke_polyline(into: &mut Mesh, points: &[(f32, f32)], width: f32, color: [f32; 4], closed: bool) {
    if points.len() < 2 || width <= 0.0 {
        return;
    }
    let mut builder = Path::builder();
    builder.begin(lyon_path::math::point(points[0].0, points[0].1));
    for point in &points[1..] {
        builder.line_to(lyon_path::math::point(point.0, point.1));
    }
    if closed {
        builder.close();
    } else {
        builder.end(false);
    }
    let path = builder.build();
    let mut buffers: VertexBuffers<lyon_tessellation::math::Point, u32> = VertexBuffers::new();
    StrokeTessellator::new()
        .tessellate_path(
            &path,
            &StrokeOptions::default().with_line_width(width),
            &mut BuffersBuilder::new(&mut buffers, |vertex: StrokeVertex| vertex.position()),
        )
        .expect("stroke tessellation is memory-safe");
    emit(into, &buffers, |_, _| color);
}

/// Many independent strokes in one call — hatch lines, crossing rules.
pub fn stroke_segments(into: &mut Mesh, segments: &[((f32, f32), (f32, f32))], width: f32, color: [f32; 4]) {
    if segments.is_empty() || width <= 0.0 {
        return;
    }
    let mut builder = Path::builder();
    for &(a, b) in segments {
        builder.begin(lyon_path::math::point(a.0, a.1));
        builder.line_to(lyon_path::math::point(b.0, b.1));
        builder.end(false);
    }
    let path = builder.build();
    let mut buffers: VertexBuffers<lyon_tessellation::math::Point, u32> = VertexBuffers::new();
    StrokeTessellator::new()
        .tessellate_path(
            &path,
            &StrokeOptions::default().with_line_width(width),
            &mut BuffersBuilder::new(&mut buffers, |vertex: StrokeVertex| vertex.position()),
        )
        .expect("stroke tessellation is memory-safe");
    emit(into, &buffers, |_, _| color);
}

/// A filled disc through the polygon path — compositions use circlePolygon exactly this way
/// so hatch clipping treats it as convex.
pub fn fill_disc(into: &mut Mesh, cx: f32, cy: f32, radius: f32, fill: &Fill, segments: usize) {
    let count = segments.max(6);
    let polygon: Vec<(f32, f32)> = (0..count)
        .map(|index| {
            let angle = index as f32 / count as f32 * std::f32::consts::TAU;
            (cx + angle.cos() * radius, cy + angle.sin() * radius)
        })
        .collect();
    fill_polygon(into, &polygon, &[], fill);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid() -> Fill {
        Fill::Solid([1.0, 1.0, 1.0, 1.0])
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Vec<(f32, f32)> {
        vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
    }

    #[test]
    fn fill_covers_the_polygon() {
        let mut mesh = Mesh::default();
        fill_polygon(&mut mesh, &rect(0.0, 0.0, 10.0, 10.0), &[], &solid());
        assert!(mesh.vertex_count() >= 6, "a quad triangulates: {}", mesh.vertex_count());
    }

    #[test]
    fn holes_remove_interior_coverage() {
        // A plate with a central hole must have no vertices inside the hole region after
        // tessellation — triangles may straddle edges, but their centroid coverage must not
        // fill the hole. Crude check: fewer vertices than a much-holed plate, and every
        // triangle's centroid inside the hole is impossible geometry. Simply assert the mesh
        // differs from the uncut fill.
        let shell = rect(0.0, 0.0, 100.0, 100.0);
        let hole = rect(40.0, 40.0, 20.0, 20.0);
        let mut cut = Mesh::default();
        fill_polygon(&mut cut, &shell, &[hole], &solid());
        let mut plain = Mesh::default();
        fill_polygon(&mut plain, &shell, &[], &solid());
        assert!(
            cut.vertex_count() > plain.vertex_count(),
            "holes add ring vertices: {} vs {}",
            cut.vertex_count(),
            plain.vertex_count()
        );
        // No triangle centroid may sit deep inside the hole.
        let hole_center = (50.0, 50.0);
        let mut deep = 0;
        for tri in cut.vertices.chunks_exact(18) {
            let cx = (tri[0] + tri[6] + tri[12]) / 3.0;
            let cy = (tri[1] + tri[7] + tri[13]) / 3.0;
            if (cx - hole_center.0).abs() < 8.0 && (cy - hole_center.1).abs() < 8.0 {
                deep += 1;
            }
        }
        assert_eq!(deep, 0, "no triangle centroid inside the hole");
    }

    #[test]
    fn strokes_have_width() {
        let mut mesh = Mesh::default();
        stroke_polyline(&mut mesh, &[(0.0, 0.0), (100.0, 0.0)], 4.0, [1.0, 0.0, 0.0, 1.0], false);
        assert!(mesh.vertex_count() >= 6, "a line becomes a quad strip");
        let ys: Vec<f32> = mesh.vertices.chunks_exact(6).map(|v| v[1]).collect();
        let spread =
            ys.iter().copied().fold(f32::NEG_INFINITY, f32::max) - ys.iter().copied().fold(f32::INFINITY, f32::min);
        assert!((spread - 4.0).abs() < 0.5, "stroke width 4: {spread}");
    }

    #[test]
    fn gradient_varies_per_vertex() {
        let mut mesh = Mesh::default();
        let fill = Fill::Gradient {
            colors: vec![[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]],
            angle: 0.0,
            tone: [0.5, 0.5, 0.5, 1.0],
        };
        fill_polygon(&mut mesh, &rect(0.0, 0.0, 100.0, 20.0), &[], &fill);
        let reds: Vec<f32> = mesh.vertices.chunks_exact(6).map(|v| v[2]).collect();
        let spread =
            reds.iter().copied().fold(f32::NEG_INFINITY, f32::max) - reds.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(spread > 0.1, "gradient shifts color across the shape: {spread}");
    }
}
