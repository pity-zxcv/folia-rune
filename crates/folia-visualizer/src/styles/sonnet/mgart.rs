// A pixi-Graphics-shaped recorder that tessellates into sonnet's flat mesh format (pos2 + color4)
// in shot-local pixel space. The motion-graphics family of the original draws everything through
// moveTo/lineTo/stroke/fill/rect/circle chaining; this is that surface, with Canvas2D's stroke
// tessellation (miter joins bevelling past the limit, butt caps, shared join vertices) exactly as
// pendolo's mesh builder already does it.

/// Canvas2D's default miterLimit; sharper joins are bevelled, as Canvas2D does.
const MITER_LIMIT: f32 = 10.0;

/// One recorded path operation, preserving the control points the original's
/// AnimatedGraphics needs for exact length-parameterised clipping. Lengths are the original's
/// control-polygon estimates for Béziers and arc length for arcs, not tessellation chord length.
#[derive(Debug, Clone, Copy)]
pub enum PathOp {
    Move { x: f32, y: f32 },
    Line { x: f32, y: f32, last_x: f32, last_y: f32, len: f32 },
    Quadratic { cx: f32, cy: f32, x: f32, y: f32, last_x: f32, last_y: f32, len: f32 },
    Cubic { c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32, last_x: f32, last_y: f32, len: f32 },
    Arc { cx: f32, cy: f32, radius: f32, start: f32, end: f32, diff: f32, ccw: bool, len: f32 },
}

impl PathOp {
    fn len(self) -> f32 {
        match self {
            PathOp::Move { .. } => 0.0,
            PathOp::Line { len, .. }
            | PathOp::Quadratic { len, .. }
            | PathOp::Cubic { len, .. }
            | PathOp::Arc { len, .. } => len,
        }
    }
}

/// The high-level geometry of one stroke/fill command. `rect` marks the original's
/// `rect().fill()` fast path, whose growth is a left-to-right wipe rather than a mere fade.
#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub is_stroke: bool,
    pub color: [f32; 3],
    pub width: f32,
    pub path: Vec<PathOp>,
    pub length: f32,
    pub rect: Option<[f32; 4]>,
}

/// One recorded stroke/fill command's slice of the vertex buffer plus the path data needed
/// to re-tessellate its exact length-clipped growth. The baked slice remains useful as a
/// full-shape fallback and for non-growing layers; growth emission uses `spec`.
#[derive(Debug, Clone)]
pub struct CmdMeta {
    pub vertex_start: u32,
    pub vertex_count: u32,
    pub is_stroke: bool,
    pub alpha: f32,
    /// Golden-ratio stagger window, assigned per recorder exactly as the original schedules.
    pub delay: f32,
    pub span: f32,
    pub spec: CommandSpec,
    /// Static rotation some callers bake into a subset of the mesh after recording. Growth
    /// re-tessellation applies it after clipping so rect wipes clip in their unrotated frame.
    pub rotation: f32,
}

pub struct Graphics {
    /// pos2 + color4 per vertex, triangles.
    pub vertices: Vec<f32>,
    /// The commands in recording order, parallel slices of `vertices` (vertex units, not floats).
    pub commands: Vec<CmdMeta>,
    path: Vec<(f32, f32)>,
    ops: Vec<PathOp>,
    current_length: f32,
    last: Option<(f32, f32)>,
    pending: Option<CommandSpec>,
}

fn rgba(color: [f32; 3], alpha: f32) -> [f32; 4] {
    [color[0], color[1], color[2], alpha]
}

impl Graphics {
    pub fn new() -> Self {
        Graphics {
            vertices: Vec::new(),
            commands: Vec::new(),
            path: Vec::new(),
            ops: Vec::new(),
            current_length: 0.0,
            last: None,
            pending: None,
        }
    }

    /// Marks the vertices added since the last command as one growth-animatable command.
    fn record(&mut self, is_stroke: bool, alpha: f32) {
        let end = self.vertices.len() / 6;
        let start = self.commands.last().map_or(0, |c| (c.vertex_start + c.vertex_count) as usize);
        let count = end - start;
        if count == 0 {
            self.pending = None;
            return;
        }
        // Golden-ratio slots spread start times evenly; per-index jitter varies the spans.
        // Stroke and fill index separately, exactly as the original's scheduleStagger.
        let index = self.commands.iter().filter(|c| c.is_stroke == is_stroke).count() as u32;
        const GOLDEN: f32 = 0.6180339887498949;
        let slot = (index as f32 * GOLDEN) % 1.0;
        let jitter = index.wrapping_mul(2654435761) as f32 / 4294967296.0;
        let delay = slot * if is_stroke { 0.5 } else { 0.45 };
        let span = if is_stroke { 0.32 + jitter * 0.26 } else { 0.4 + jitter * 0.25 };
        let spec = self.pending.take().unwrap_or_else(|| CommandSpec {
            is_stroke,
            color: [1.0, 1.0, 1.0],
            width: 1.0,
            path: self.ops.clone(),
            length: self.current_length,
            rect: None,
        });
        self.commands.push(CmdMeta {
            vertex_start: start as u32,
            vertex_count: count as u32,
            is_stroke,
            alpha,
            delay,
            span: span.min(1.0 - delay),
            spec,
            rotation: 0.0,
        });
    }

    fn pending_path(&mut self, is_stroke: bool, color: [f32; 3], width: f32, rect: Option<[f32; 4]>) {
        self.pending =
            Some(CommandSpec { is_stroke, color, width, path: self.ops.clone(), length: self.current_length, rect });
    }

    fn pending_points(&mut self, points: &[(f32, f32)], is_stroke: bool, color: [f32; 3], width: f32, closed: bool) {
        if points.is_empty() {
            return;
        }
        let mut ops = Vec::with_capacity(points.len() + usize::from(closed));
        ops.push(PathOp::Move { x: points[0].0, y: points[0].1 });
        let mut length = 0.0;
        for index in 1..points.len() {
            let (last_x, last_y) = points[index - 1];
            let (x, y) = points[index];
            let len = (x - last_x).hypot(y - last_y);
            length += len;
            ops.push(PathOp::Line { x, y, last_x, last_y, len });
        }
        if closed && points.len() > 2 {
            let (last_x, last_y) = *points.last().unwrap();
            let (x, y) = points[0];
            let len = (x - last_x).hypot(y - last_y);
            // Point lists that already repeat the first point at the end (the original's
            // explicit `lineTo` back to the start) are closed rings: no extra closing op.
            if len > 1e-6 {
                length += len;
                ops.push(PathOp::Line { x, y, last_x, last_y, len });
            }
        }
        self.pending = Some(CommandSpec { is_stroke, color, width, path: ops, length, rect: None });
    }

    fn pending_circle(&mut self, cx: f32, cy: f32, radius: f32, is_stroke: bool, color: [f32; 3], width: f32) {
        // The original randomizes circle start/direction. Scene construction here is deterministic,
        // so the port uses the positive x axis clockwise; the completed shape and lengthwise reveal match.
        let start = 0.0;
        let diff = std::f32::consts::TAU;
        self.pending = Some(CommandSpec {
            is_stroke,
            color,
            width,
            path: vec![
                PathOp::Move { x: cx + radius, y: cy },
                PathOp::Arc { cx, cy, radius, start, end: start + diff, diff, ccw: false, len: diff * radius },
            ],
            length: diff * radius,
            rect: None,
        });
    }

    fn pending_rect(&mut self, x: f32, y: f32, w: f32, h: f32, is_stroke: bool, color: [f32; 3], width: f32) {
        let points = [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)];
        let mut ops = Vec::with_capacity(points.len());
        ops.push(PathOp::Move { x, y });
        let mut length = 0.0;
        for index in 1..points.len() {
            let (last_x, last_y) = points[index - 1];
            let (px, py) = points[index];
            let len = (px - last_x).hypot(py - last_y);
            length += len;
            ops.push(PathOp::Line { x: px, y: py, last_x, last_y, len });
        }
        self.pending = Some(CommandSpec {
            is_stroke,
            color,
            width,
            path: ops,
            length,
            rect: (!is_stroke).then_some([x, y, w, h]),
        });
    }

    /// Adds a flattened curve point without recording a straight path operation.
    fn plot(&mut self, x: f32, y: f32) {
        self.path.push((x, y));
        self.last = Some((x, y));
    }

    fn push_tri(&mut self, ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32, color: [f32; 4]) {
        for (x, y) in [(ax, ay), (bx, by), (cx, cy)] {
            self.vertices.push(x);
            self.vertices.push(y);
            self.vertices.extend_from_slice(&color);
        }
    }

    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        // A new shape command ends the pending shape, like pixi's path commands do.
        if !self.path.is_empty() {
            self.discard_path();
        }
        self.path.clear();
        self.ops.clear();
        self.current_length = 0.0;
        self.path.push((x, y));
        self.ops.push(PathOp::Move { x, y });
        self.last = Some((x, y));
        self
    }

    /// Drops a pending unfilled/unstroked path silently; explicit so the semantic shows in callers.
    pub fn discard_path(&mut self) -> &mut Self {
        self
    }

    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        let (last_x, last_y) = self.last.unwrap_or((0.0, 0.0));
        let len = (x - last_x).hypot(y - last_y);
        self.path.push((x, y));
        self.ops.push(PathOp::Line { x, y, last_x, last_y, len });
        self.current_length += len;
        self.last = Some((x, y));
        self
    }

    /// Strokes the current path, pixi's `.stroke({ color, width, alpha })`. The path survives
    /// the call — pixi chains `.fill(…).stroke(…)` onto one shape — and ends when the next
    /// shape command starts.
    pub fn stroke(&mut self, color: [f32; 3], width: f32, alpha: f32) -> &mut Self {
        if alpha > 0.0 && width > 0.0 && self.path.len() >= 2 {
            self.pending_path(true, color, width, None);
            self.polyline(&self.path.clone(), width, rgba(color, alpha), false);
            self.record(true, alpha);
        }
        // The original's recorder resets the path at every terminal, so a chained
        // `.fill().stroke()` never sees the shape twice — the second terminal is dropped.
        if !self.path.is_empty() {
            self.path.clear();
            self.ops.clear();
            self.current_length = 0.0;
        }
        self
    }

    /// Fills the current path as a fan from its centroid: exact for the convex and star-shaped
    /// polygons the motion graphics draw, and documented as approximate beyond those.
    pub fn fill(&mut self, color: [f32; 3], alpha: f32) -> &mut Self {
        if alpha > 0.0 && self.path.len() >= 3 {
            self.pending_path(false, color, 1.0, None);
            let pts = self.path.clone();
            self.fill_polygon(&pts, color, alpha);
            self.record(false, alpha);
        }
        if !self.path.is_empty() {
            self.path.clear();
            self.ops.clear();
            self.current_length = 0.0;
        }
        self
    }

    /// Appends a circular arc to the path, flattening to chords, pixi's `arc(cx, cy, r, a0, a1, ccw)`.
    pub fn arc(&mut self, cx: f32, cy: f32, radius: f32, a0: f32, a1: f32, ccw: bool) -> &mut Self {
        if radius <= 0.0 {
            return self;
        }
        let mut diff = a1 - a0;
        if ccw && diff > 0.0 {
            diff -= std::f32::consts::TAU;
        } else if !ccw && diff < 0.0 {
            diff += std::f32::consts::TAU;
        }
        let sweep = diff.abs();
        let steps = (sweep * radius / 6.0).ceil().max(4.0) as u32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let angle = a0 + diff * t;
            let x = cx + radius * angle.cos();
            let y = cy + radius * angle.sin();
            if self.path.is_empty() {
                self.path.push((x, y));
                self.last = Some((x, y));
            } else {
                self.plot(x, y);
            }
        }
        let len = sweep * radius;
        self.ops.push(PathOp::Arc { cx, cy, radius, start: a0, end: a1, diff, ccw, len });
        self.current_length += len;
        self
    }

    /// Appends a quadratic Bézier, flattened, pixi's `quadraticCurveTo(cx, cy, x, y)`.
    pub fn quadratic_curve_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        let Some(&(x0, y0)) = self.path.last() else { return self };
        let span = (x - x0).hypot(y - y0) + (cx - x0).hypot(cy - y0);
        let steps = (span / 8.0).ceil().clamp(4.0, 48.0) as u32;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let px = u * u * x0 + 2.0 * u * t * cx + t * t * x;
            let py = u * u * y0 + 2.0 * u * t * cy + t * t * y;
            self.plot(px, py);
        }
        self.ops.push(PathOp::Quadratic { cx, cy, x, y, last_x: x0, last_y: y0, len: span });
        self.current_length += span;
        self
    }

    /// Appends a cubic Bézier, flattened, pixi's `bezierCurveTo(cp1x, cp1y, cp2x, cp2y, x, y)`.
    pub fn bezier_curve_to(&mut self, cp1x: f32, cp1y: f32, cp2x: f32, cp2y: f32, x: f32, y: f32) -> &mut Self {
        let Some(&(x0, y0)) = self.path.last() else { return self };
        let span = (x - x0).hypot(y - y0) + (cp1x - x0).hypot(cp1y - y0) + (cp2x - x).hypot(cp2y - y);
        let steps = (span / 8.0).ceil().clamp(4.0, 64.0) as u32;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let px = u * u * u * x0 + 3.0 * u * u * t * cp1x + 3.0 * u * t * t * cp2x + t * t * t * x;
            let py = u * u * u * y0 + 3.0 * u * u * t * cp1y + 3.0 * u * t * t * cp2y + t * t * t * y;
            self.plot(px, py);
        }
        self.ops.push(PathOp::Cubic {
            c1x: cp1x,
            c1y: cp1y,
            c2x: cp2x,
            c2y: cp2y,
            x,
            y,
            last_x: x0,
            last_y: y0,
            len: span,
        });
        self.current_length += span;
        self
    }

    /// One straight segment — the common `moveTo(a).lineTo(b).stroke(…)` chain in one call.
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: [f32; 3], width: f32, alpha: f32) -> &mut Self {
        if alpha <= 0.0 || width <= 0.0 {
            return self;
        }
        let hw = width * 0.5;
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = dx.hypot(dy);
        if len < 1e-6 {
            return self;
        }
        let ux = dx / len;
        let uy = dy / len;
        let nx = -uy * hw;
        let ny = ux * hw;
        let rgba = rgba(color, alpha);
        self.pending_points(&[(x0, y0), (x1, y1)], true, color, width, false);
        self.push_tri(x0 + nx, y0 + ny, x0 - nx, y0 - ny, x1 + nx, y1 + ny, rgba);
        self.push_tri(x0 - nx, y0 - ny, x1 - nx, y1 - ny, x1 + nx, y1 + ny, rgba);
        self.record(true, alpha);
        self
    }

    /// Strokes a polyline the way Canvas2D does by default: miter joins (bevel past the limit)
    /// and butt caps. Neighbouring segments share their join vertices, so a translucent stroke
    /// covers every pixel once.
    pub fn polyline(&mut self, points: &[(f32, f32)], width: f32, color: [f32; 4], closed: bool) {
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
        if self.pending.is_none() {
            self.pending_points(&pts, true, [color[0], color[1], color[2]], width, closed);
        }
        let hw = width * 0.5;
        let segment_count = if closed { n } else { n - 1 };
        let mut normals = Vec::with_capacity(segment_count);
        for i in 0..segment_count {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            normals.push((-(b.1 - a.1) / len, (b.0 - a.0) / len));
        }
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
            self.push_tri(p0.0 + s0.0, p0.1 + s0.1, p0.0 - s0.0, p0.1 - s0.1, p1.0 + e0.0, p1.1 + e0.1, color);
            self.push_tri(p0.0 - s0.0, p0.1 - s0.1, p1.0 - e0.0, p1.1 - e0.1, p1.0 + e0.0, p1.1 + e0.1, color);
        }
        for (point, from, to) in bevels {
            self.push_tri(point.0, point.1, point.0 + from.0, point.1 + from.1, point.0 + to.0, point.1 + to.1, color);
        }
        // Idempotent: when invoked through stroke() this wins and stroke's own record no-ops.
        self.record(true, color[3]);
    }

    /// SVG/Lucide-style stroke geometry: lyon's round line joins and round caps, converted into
    /// the same pos2+rgba triangle soup as the Canvas2D tessellator above.
    pub fn polyline_round(&mut self, points: &[(f32, f32)], width: f32, color: [f32; 4], closed: bool) {
        use lyon_tessellation::{
            BuffersBuilder, LineCap, LineJoin, StrokeOptions, StrokeTessellator, StrokeVertex, VertexBuffers,
        };
        if points.len() < 2 || width <= 0.0 || color[3] <= 0.0 {
            return;
        }
        type Point = lyon_tessellation::math::Point;
        let mut builder = lyon_path::Path::builder();
        builder.begin(Point::new(points[0].0, points[0].1));
        for point in &points[1..] {
            builder.line_to(Point::new(point.0, point.1));
        }
        builder.end(closed);
        let path = builder.build();
        let mut buffers: VertexBuffers<Point, u32> = VertexBuffers::new();
        let options = StrokeOptions::default()
            .with_line_width(width)
            .with_line_cap(if closed { LineCap::Butt } else { LineCap::Round })
            .with_line_join(LineJoin::Round);
        if StrokeTessellator::new()
            .tessellate_path(
                &path,
                &options,
                &mut BuffersBuilder::new(&mut buffers, |vertex: StrokeVertex| vertex.position()),
            )
            .is_err()
        {
            return;
        }
        for index in &buffers.indices {
            let point = buffers.vertices[*index as usize];
            self.vertices.push(point.x);
            self.vertices.push(point.y);
            self.vertices.extend_from_slice(&color);
        }
    }

    /// A ring stroke, segmented finely enough for the radius.
    pub fn circle_stroke(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        color: [f32; 3],
        width: f32,
        alpha: f32,
    ) -> &mut Self {
        if radius <= 0.0 || width <= 0.0 || alpha <= 0.0 {
            return self;
        }
        self.pending_circle(cx, cy, radius, true, color, width);
        let hw = width * 0.5;
        let inner = (radius - hw).max(0.0);
        let outer = radius + hw;
        let segs = (radius * 1.25).ceil().max(24.0) as u32;
        let color = rgba(color, alpha);
        for i in 0..segs {
            let a0 = i as f32 * std::f32::consts::TAU / segs as f32;
            let a1 = (i + 1) as f32 * std::f32::consts::TAU / segs as f32;
            let (c0, s0) = (a0.cos(), a0.sin());
            let (c1, s1) = (a1.cos(), a1.sin());
            self.push_tri(
                cx + inner * c0,
                cy + inner * s0,
                cx + outer * c0,
                cy + outer * s0,
                cx + inner * c1,
                cy + inner * s1,
                color,
            );
            self.push_tri(
                cx + outer * c0,
                cy + outer * s0,
                cx + outer * c1,
                cy + outer * s1,
                cx + inner * c1,
                cy + inner * s1,
                color,
            );
        }
        self.record(true, alpha);
        self
    }

    /// A filled disc as a triangle fan.
    pub fn circle_fill(&mut self, cx: f32, cy: f32, radius: f32, color: [f32; 3], alpha: f32) -> &mut Self {
        if radius <= 0.0 || alpha <= 0.0 {
            return self;
        }
        self.pending_circle(cx, cy, radius, false, color, 1.0);
        let segs = (radius * 1.25).ceil().max(24.0) as u32;
        let color = rgba(color, alpha);
        for i in 0..segs {
            let a0 = i as f32 * std::f32::consts::TAU / segs as f32;
            let a1 = (i + 1) as f32 * std::f32::consts::TAU / segs as f32;
            self.push_tri(
                cx,
                cy,
                cx + radius * a0.cos(),
                cy + radius * a0.sin(),
                cx + radius * a1.cos(),
                cy + radius * a1.sin(),
                color,
            );
        }
        self.record(false, alpha);
        self
    }

    /// An axis-aligned rectangle, filled or stroked, pixi's `rect(…).fill/stroke(…)`.
    pub fn rect_fill(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 3], alpha: f32) -> &mut Self {
        if alpha <= 0.0 || w <= 0.0 || h <= 0.0 {
            return self;
        }
        self.pending_rect(x, y, w, h, false, color, 1.0);
        let color = rgba(color, alpha);
        self.push_tri(x, y, x + w, y, x + w, y + h, color);
        self.push_tri(x, y, x + w, y + h, x, y + h, color);
        self.record(false, alpha);
        self
    }

    pub fn rect_stroke(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 3],
        width: f32,
        alpha: f32,
    ) -> &mut Self {
        if alpha <= 0.0 || width <= 0.0 {
            return self;
        }
        let points = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        self.pending_rect(x, y, w, h, true, color, width);
        self.polyline(&points, width, rgba(color, alpha), true);
        self.record(true, alpha);
        self
    }

    /// A convex polygon fill as a fan from the centroid. Pixi fills through earcut, which agrees
    /// on the convex shapes the motion graphics draw; the few concave ones are documented in the
    /// porting notes.
    pub fn fill_polygon(&mut self, points: &[(f32, f32)], color: [f32; 3], alpha: f32) -> &mut Self {
        if points.len() < 3 || alpha <= 0.0 {
            return self;
        }
        // Keep a caller's richer spec (chained curve ops) when one is already pending, as
        // `polyline` does for strokes; direct callers get the polygon point chain.
        if self.pending.is_none() {
            self.pending_points(points, false, color, 1.0, true);
        }
        let color = rgba(color, alpha);
        let (mut cx, mut cy) = (0.0f32, 0.0f32);
        for point in points {
            cx += point.0;
            cy += point.1;
        }
        cx /= points.len() as f32;
        cy /= points.len() as f32;
        for i in 0..points.len() {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            self.push_tri(cx, cy, a.0, a.1, b.0, b.1, color);
        }
        self.record(false, alpha);
        self
    }

    /// A closed polygon outline — the original's strokePolygon helper.
    pub fn stroke_polygon(&mut self, points: &[(f32, f32)], color: [f32; 3], width: f32, alpha: f32) -> &mut Self {
        if points.len() < 2 || alpha <= 0.0 || width <= 0.0 {
            return self;
        }
        self.polyline(points, width, rgba(color, alpha), true);
        self
    }
}

fn quad_at(x0: f32, y0: f32, cx: f32, cy: f32, x1: f32, y1: f32, t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (u * u * x0 + 2.0 * u * t * cx + t * t * x1, u * u * y0 + 2.0 * u * t * cy + t * t * y1)
}

fn cubic_at(x0: f32, y0: f32, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x1: f32, y1: f32, t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (
        u * u * u * x0 + 3.0 * u * u * t * c1x + 3.0 * u * t * t * c2x + t * t * t * x1,
        u * u * u * y0 + 3.0 * u * u * t * c1y + 3.0 * u * t * t * c2y + t * t * t * y1,
    )
}

/// Replays one command up to `target_len`, using exactly the partial-segment subdivision rules of
/// the original AnimatedGraphics, then tessellates that clipped path fresh. Returns local pos2+rgba.
pub fn tessellate_growth_command(command: &CmdMeta, progress: f32) -> Vec<f32> {
    let spec = &command.spec;
    let mut out = Vec::new();
    if progress <= 0.0 {
        return out;
    }
    if !spec.is_stroke {
        if let Some([x, y, w, h]) = spec.rect {
            let width = w * progress;
            if width <= 0.0 {
                return out;
            }
            let color = rgba(spec.color, command.alpha);
            for (a, b, c) in [((x, y), (x + width, y), (x + width, y + h)), ((x, y), (x + width, y + h), (x, y + h))] {
                for (px, py) in [a, b, c] {
                    out.push(px);
                    out.push(py);
                    out.extend_from_slice(&color);
                }
            }
        } else {
            let mut replay = Graphics::new();
            replay_path(&mut replay, spec, f32::INFINITY);
            replay.fill(spec.color, command.alpha);
            out.extend_from_slice(&replay.vertices);
        }
    } else {
        let target_len = spec.length * progress;
        if target_len <= 0.0 {
            return out;
        }
        let mut replay = Graphics::new();
        replay_path(&mut replay, spec, target_len);
        replay.stroke(spec.color, spec.width, command.alpha);
        out.extend_from_slice(&replay.vertices);
    }
    if command.rotation != 0.0 {
        let (sin, cos) = command.rotation.sin_cos();
        for vertex in out.chunks_exact_mut(6) {
            let (x, y) = (vertex[0], vertex[1]);
            vertex[0] = x * cos - y * sin;
            vertex[1] = x * sin + y * cos;
        }
    }
    out
}

fn replay_path(replay: &mut Graphics, spec: &CommandSpec, target_len: f32) {
    let mut current_len = 0.0;
    for op in &spec.path {
        if matches!(op, PathOp::Move { .. }) {
            if let PathOp::Move { x, y } = *op {
                replay.move_to(x, y);
            }
            continue;
        }
        if current_len >= target_len {
            break;
        }
        let len = op.len();
        let full = current_len + len <= target_len;
        let ratio = if len > 0.0 { ((target_len - current_len) / len).clamp(0.0, 1.0) } else { 1.0 };
        match *op {
            PathOp::Move { .. } => {}
            PathOp::Line { x, y, last_x, last_y, .. } => {
                if full {
                    replay.line_to(x, y);
                } else {
                    replay.line_to(last_x + (x - last_x) * ratio, last_y + (y - last_y) * ratio);
                }
            }
            PathOp::Quadratic { cx, cy, x, y, last_x, last_y, .. } => {
                if full {
                    replay.quadratic_curve_to(cx, cy, x, y);
                } else {
                    let new_cp_x = last_x + (cx - last_x) * ratio;
                    let new_cp_y = last_y + (cy - last_y) * ratio;
                    let (tx, ty) = quad_at(last_x, last_y, cx, cy, x, y, ratio);
                    replay.quadratic_curve_to(new_cp_x, new_cp_y, tx, ty);
                }
            }
            PathOp::Cubic { c1x, c1y, c2x, c2y, x, y, last_x, last_y, .. } => {
                if full {
                    replay.bezier_curve_to(c1x, c1y, c2x, c2y, x, y);
                } else {
                    let q0x = last_x + (c1x - last_x) * ratio;
                    let q0y = last_y + (c1y - last_y) * ratio;
                    let q1x = c1x + (c2x - c1x) * ratio;
                    let q1y = c1y + (c2y - c1y) * ratio;
                    let q2x = c2x + (x - c2x) * ratio;
                    let q2y = c2y + (y - c2y) * ratio;
                    let r0x = q0x + (q1x - q0x) * ratio;
                    let r0y = q0y + (q1y - q0y) * ratio;
                    let r1x = q1x + (q2x - q1x) * ratio;
                    let r1y = q1y + (q2y - q1y) * ratio;
                    let (bx, by) = cubic_at(last_x, last_y, c1x, c1y, c2x, c2y, x, y, ratio);
                    let _ = (r1x, r1y);
                    replay.bezier_curve_to(q0x, q0y, r0x, r0y, bx, by);
                }
            }
            PathOp::Arc { cx, cy, radius, start, diff, ccw, .. } => {
                let end = if full { start + diff } else { start + diff * ratio };
                replay.arc(cx, cy, radius, start, end, ccw);
            }
        }
        current_len += len;
        if !full {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xs(mesh: &[f32]) -> impl Iterator<Item = f32> + '_ {
        mesh.chunks_exact(6).map(|vertex| vertex[0])
    }

    #[test]
    fn stroke_growth_clips_by_path_length() {
        let mut graphics = Graphics::new();
        graphics.line(0.0, 0.0, 100.0, 0.0, [1.0, 1.0, 1.0], 2.0, 1.0);
        let command = &graphics.commands[0];
        let half = tessellate_growth_command(command, 0.5);
        let full = tessellate_growth_command(command, 1.0);
        assert!(!half.is_empty());
        assert!(xs(&half).fold(f32::NEG_INFINITY, f32::max) <= 51.0);
        assert!(xs(&full).fold(f32::NEG_INFINITY, f32::max) >= 99.0);
    }

    #[test]
    fn rect_fill_growth_is_a_width_wipe() {
        let mut graphics = Graphics::new();
        graphics.rect_fill(10.0, 20.0, 80.0, 30.0, [1.0, 0.0, 0.0], 1.0);
        let command = &graphics.commands[0];
        let half = tessellate_growth_command(command, 0.5);
        assert_eq!(xs(&half).fold(f32::NEG_INFINITY, f32::max), 50.0);
    }

    #[test]
    fn round_stroke_extends_past_open_endpoints() {
        let mut graphics = Graphics::new();
        graphics.polyline_round(&[(0.0, 0.0), (100.0, 0.0)], 4.0, [1.0, 1.0, 1.0, 1.0], false);
        assert!(xs(&graphics.vertices).fold(f32::INFINITY, f32::min) < -1.9);
        assert!(xs(&graphics.vertices).fold(f32::NEG_INFINITY, f32::max) > 101.9);
    }
}
