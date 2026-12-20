// Mesh compilation for the machi GPU foundation: tessellates the renderer-independent
// mesh_ir primitives once, resolves group/node transforms every frame, resolves palette and
// glow materials into per-instance colours, and packs instanced draw data for the WGSL pass.
// Static batching can later merge immutable single meshes; dynamic pieces already work
// because transforms are collected from the live tree rather than baked into vertices.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};

use crate::math3d::Mat4;

use super::materials::{ColorBlend, GlowLevels};
use super::mesh_ir::{Instance, MaterialRef, Node, Placement, Primitive, quat_from_euler};
use super::sheen::{GLOSS_GLASS, GLOSS_METAL, gloss_at, gloss_for};

/// Position + normal, the only vertex inputs the toon mesh shader needs. (Sign text and
/// weather add their own layers later; paint_ir rasterisation is deliberately not folded in.)
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

#[derive(Debug, Clone, Default)]
pub struct MeshGeometry {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

fn vertex(position: [f64; 3], normal: [f64; 3]) -> MeshVertex {
    MeshVertex {
        position: [position[0] as f32, position[1] as f32, position[2] as f32],
        normal: [normal[0] as f32, normal[1] as f32, normal[2] as f32],
    }
}

fn push_quad(vertices: &mut Vec<MeshVertex>, indices: &mut Vec<u32>, corners: [[f64; 3]; 4], normal: [f64; 3]) {
    let base = vertices.len() as u32;
    vertices.extend(corners.into_iter().map(|p| vertex(p, normal)));
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-12);
    [v[0] / len, v[1] / len, v[2] / len]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Tessellate one IR primitive. Winding is counter-clockwise as seen from outside in the
/// right-handed y-up world, matching wgpu's FrontFace::Ccw pipeline state.
pub fn tessellate(primitive: &Primitive) -> MeshGeometry {
    match primitive {
        Primitive::RoundedBox { width, height, depth, radius, segments } => {
            rounded_box(*width, *height, *depth, *radius, *segments)
        }
        Primitive::Cylinder { radius_top, radius_bottom, height, segments } => {
            cylinder(*radius_top, *radius_bottom, *height, *segments, 0.0, std::f64::consts::TAU, true)
        }
        Primitive::CylinderArc { radius, height, segments, theta_start, theta_length } => {
            cylinder(*radius, *radius, *height, *segments, *theta_start, *theta_length, true)
        }
        Primitive::Tube { path, radius, radial_segments } => tube(path, *radius, *radial_segments),
        Primitive::Plane { width, depth } => plane(*width, *depth),
        Primitive::Panel { width, height } => panel(*width, *height),
        Primitive::Sphere { radius, segments } => sphere(*radius, *segments, 0.0, std::f64::consts::PI),
        Primitive::SphereCap { radius, segments, theta_start, theta_length } => {
            sphere(*radius, *segments, *theta_start, *theta_length)
        }
        Primitive::Prism { shape, depth } => prism(shape, *depth),
        Primitive::Extrude { shape, depth } => extrude(shape, *depth),
        Primitive::Torus { radius, tube, radial_segments, tubular_segments } => {
            torus(*radius, *tube, *radial_segments, *tubular_segments)
        }
        Primitive::Cone { radius, height, segments, open } => cone(*radius, *height, *segments, *open),
        Primitive::Disc { radius, segments } => disc(*radius, *segments),
    }
}

fn plane(width: f64, depth: f64) -> MeshGeometry {
    let (w, d) = (width / 2.0, depth / 2.0);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    push_quad(&mut vertices, &mut indices, [[-w, 0.0, -d], [-w, 0.0, d], [w, 0.0, d], [w, 0.0, -d]], [0.0, 1.0, 0.0]);
    MeshGeometry { vertices, indices }
}

fn panel(width: f64, height: f64) -> MeshGeometry {
    let (w, h) = (width / 2.0, height / 2.0);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    push_quad(&mut vertices, &mut indices, [[-w, -h, 0.0], [w, -h, 0.0], [w, h, 0.0], [-w, h, 0.0]], [0.0, 0.0, 1.0]);
    MeshGeometry { vertices, indices }
}

fn disc(radius: f64, segments: u32) -> MeshGeometry {
    let n = segments.max(3);
    let mut vertices = vec![vertex([0.0, 0.0, 0.0], [0.0, 0.0, 1.0])];
    for i in 0..n {
        let a = i as f64 / n as f64 * std::f64::consts::TAU;
        vertices.push(vertex([a.cos() * radius, a.sin() * radius, 0.0], [0.0, 0.0, 1.0]));
    }
    let mut indices = Vec::new();
    for i in 0..n {
        indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % n]);
    }
    MeshGeometry { vertices, indices }
}

/// A rounded cuboid: each face is a grid in the sharp cube, then vertices are projected onto
/// the rounded box implicit surface. Interior face normals stay flat; edge/corner vertices
/// get smooth radial normals. This mirrors the visual role of three's RoundedBoxGeometry.
fn rounded_box(width: f64, height: f64, depth: f64, radius: f64, segments: u32) -> MeshGeometry {
    let half = [width / 2.0, height / 2.0, depth / 2.0];
    let radius = radius.max(0.0).min(half[0] - 1e-5).min(half[1] - 1e-5).min(half[2] - 1e-5);
    if radius <= 0.004 {
        return sharp_box(width, height, depth);
    }
    let inner = [half[0] - radius, half[1] - radius, half[2] - radius];
    let grid = (segments.max(1) * 3).max(3);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    // (normal axis/sign, u axis, v axis), with u × v = outward normal.
    let faces: [([f64; 3], [f64; 3], [f64; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    let axis_half = |axis: [f64; 3]| {
        half[if axis[0] != 0.0 {
            0
        } else if axis[1] != 0.0 {
            1
        } else {
            2
        }]
    };
    for (normal_axis, u_axis, v_axis) in faces {
        let base = vertices.len() as u32;
        let (hn, hu, hv) = (axis_half(normal_axis), axis_half(u_axis), axis_half(v_axis));
        for row in 0..=grid {
            for col in 0..=grid {
                let su = col as f64 / grid as f64 * 2.0 - 1.0;
                let sv = row as f64 / grid as f64 * 2.0 - 1.0;
                let mut p = [0.0; 3];
                for axis in 0..3 {
                    p[axis] = normal_axis[axis] * hn + u_axis[axis] * su * hu + v_axis[axis] * sv * hv;
                }
                let mut q = [0.0; 3];
                let mut delta = [0.0; 3];
                for axis in 0..3 {
                    q[axis] = p[axis].clamp(-inner[axis], inner[axis]);
                    delta[axis] = p[axis] - q[axis];
                }
                let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
                let normal = if len > 1e-9 { [delta[0] / len, delta[1] / len, delta[2] / len] } else { normal_axis };
                let rounded = [q[0] + normal[0] * radius, q[1] + normal[1] * radius, q[2] + normal[2] * radius];
                vertices.push(vertex(rounded, normal));
            }
        }
        for row in 0..grid {
            for col in 0..grid {
                let a = base + row * (grid + 1) + col;
                let b = a + 1;
                let d = a + grid + 1;
                let c = d + 1;
                indices.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
    }
    MeshGeometry { vertices, indices }
}

fn sharp_box(width: f64, height: f64, depth: f64) -> MeshGeometry {
    let (x, y, z) = (width / 2.0, height / 2.0, depth / 2.0);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    push_quad(&mut vertices, &mut indices, [[x, -y, z], [x, -y, -z], [x, y, -z], [x, y, z]], [1.0, 0.0, 0.0]);
    push_quad(&mut vertices, &mut indices, [[-x, -y, -z], [-x, -y, z], [-x, y, z], [-x, y, -z]], [-1.0, 0.0, 0.0]);
    push_quad(&mut vertices, &mut indices, [[-x, y, -z], [-x, y, z], [x, y, z], [x, y, -z]], [0.0, 1.0, 0.0]);
    push_quad(&mut vertices, &mut indices, [[-x, -y, z], [-x, -y, -z], [x, -y, -z], [x, -y, z]], [0.0, -1.0, 0.0]);
    push_quad(&mut vertices, &mut indices, [[-x, -y, z], [x, -y, z], [x, y, z], [-x, y, z]], [0.0, 0.0, 1.0]);
    push_quad(&mut vertices, &mut indices, [[x, -y, -z], [-x, -y, -z], [-x, y, -z], [x, y, -z]], [0.0, 0.0, -1.0]);
    MeshGeometry { vertices, indices }
}

fn cylinder(
    radius_top: f64,
    radius_bottom: f64,
    height: f64,
    segments: u32,
    theta_start: f64,
    theta_length: f64,
    capped: bool,
) -> MeshGeometry {
    let n = segments.max(3);
    let half = height / 2.0;
    let partial = (theta_length - std::f64::consts::TAU).abs() > 1e-6;
    let ring_count = if partial { n + 1 } else { n };
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for i in 0..ring_count {
        let a = theta_start + theta_length * i as f64 / n as f64;
        let (sin, cos) = a.sin_cos();
        let normal = normalize([sin * height, radius_bottom - radius_top, cos * height]);
        vertices.push(vertex([sin * radius_bottom, -half, cos * radius_bottom], normal));
        vertices.push(vertex([sin * radius_top, half, cos * radius_top], normal));
    }
    for i in 0..n {
        let a = (i * 2) as u32;
        // Full cylinders have no duplicated seam vertex, so the last quad wraps to the
        // first ring; partial arcs do have the extra end ring and step forward normally.
        let b = if partial { a + 2 } else { ((i + 1) % n * 2) as u32 };
        indices.extend_from_slice(&[a, b, b + 1, a, b + 1, a + 1]);
    }
    if capped {
        for (top, radius, y) in [(true, radius_top, half), (false, radius_bottom, -half)] {
            if radius <= 1e-8 {
                continue;
            }
            let normal = if top { [0.0, 1.0, 0.0] } else { [0.0, -1.0, 0.0] };
            let centre = vertices.len() as u32;
            vertices.push(vertex([0.0, y, 0.0], normal));
            let ring_start = vertices.len() as u32;
            for i in 0..ring_count {
                let a = theta_start + theta_length * i as f64 / n as f64;
                vertices.push(vertex([a.sin() * radius, y, a.cos() * radius], normal));
            }
            for i in 0..n {
                let cur = ring_start + i;
                let next = if partial { ring_start + i + 1 } else { ring_start + (i + 1) % n };
                if top {
                    indices.extend_from_slice(&[centre, cur, next]);
                } else {
                    indices.extend_from_slice(&[centre, next, cur]);
                }
            }
        }
    }
    MeshGeometry { vertices, indices }
}

fn cone(radius: f64, height: f64, segments: u32, open: bool) -> MeshGeometry {
    let n = segments.max(3);
    let half = height / 2.0;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let slope_normal = |angle: f64| normalize([angle.sin() * height, radius, angle.cos() * height]);
    for i in 0..n {
        let a = i as f64 / n as f64 * std::f64::consts::TAU;
        vertices.push(vertex([a.sin() * radius, -half, a.cos() * radius], slope_normal(a)));
    }
    let apex = vertices.len() as u32;
    // Apex normal is never used flatly; average upward gives stable lighting at the tip.
    vertices.push(vertex([0.0, half, 0.0], [0.0, 1.0, 0.0]));
    for i in 0..n {
        let cur = i as u32;
        let next = (i + 1) as u32 % n;
        indices.extend_from_slice(&[cur, next, apex]);
    }
    if !open {
        let centre = vertices.len() as u32;
        vertices.push(vertex([0.0, -half, 0.0], [0.0, -1.0, 0.0]));
        let ring_start = vertices.len() as u32;
        for i in 0..n {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            vertices.push(vertex([a.sin() * radius, -half, a.cos() * radius], [0.0, -1.0, 0.0]));
        }
        for i in 0..n {
            indices.extend_from_slice(&[centre, ring_start + (i + 1) as u32 % n, ring_start + i as u32]);
        }
    }
    MeshGeometry { vertices, indices }
}

fn sphere(radius: f64, segments: u32, theta_start: f64, theta_length: f64) -> MeshGeometry {
    let around = segments.max(4);
    let rings = (segments.max(4) / 2).max(3);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for ring in 0..=rings {
        let phi = theta_start + theta_length * ring as f64 / rings as f64;
        let (sp, cp) = phi.sin_cos();
        for col in 0..=around {
            let a = col as f64 / around as f64 * std::f64::consts::TAU;
            let p = [radius * sp * a.sin(), radius * cp, radius * sp * a.cos()];
            vertices.push(vertex(p, normalize(p)));
        }
    }
    let stride = around + 1;
    for ring in 0..rings {
        for col in 0..around {
            let a = ring * stride + col;
            let b = a + stride;
            indices.extend_from_slice(&[a, b, b + 1, a, b + 1, a + 1]);
        }
    }
    MeshGeometry { vertices, indices }
}

fn torus(radius: f64, tube_radius: f64, radial_segments: u32, tubular_segments: u32) -> MeshGeometry {
    let tube_steps = radial_segments.max(3);
    let ring_steps = tubular_segments.max(3);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for ring in 0..=ring_steps {
        let u = ring as f64 / ring_steps as f64 * std::f64::consts::TAU;
        let radial = [u.cos(), u.sin(), 0.0];
        for side in 0..=tube_steps {
            let v = side as f64 / tube_steps as f64 * std::f64::consts::TAU;
            let normal = [radial[0] * v.cos(), radial[1] * v.cos(), v.sin()];
            let p = [
                radial[0] * (radius + tube_radius * v.cos()),
                radial[1] * (radius + tube_radius * v.cos()),
                tube_radius * v.sin(),
            ];
            vertices.push(vertex(p, normal));
        }
    }
    let stride = tube_steps + 1;
    for ring in 0..ring_steps {
        for side in 0..tube_steps {
            let a = ring * stride + side;
            let b = a + stride;
            indices.extend_from_slice(&[a, b, b + 1, a, b + 1, a + 1]);
        }
    }
    MeshGeometry { vertices, indices }
}

/// A polygon in the local xy plane extruded along z, centred on z=0 (three.js ExtrudeGeometry
/// with bevels disabled). The outline is fan-triangulated — machi's use (the motel arrow) is
/// concave, so the fan is split at the polygon's own vertices, which remains exact for any
/// simple polygon only where the fan triangles stay inside; arrows are star-shaped about
/// their centroid, which is why the original's flat shading survives this simplification.
fn extrude(shape: &[[f64; 2]], depth: f64) -> MeshGeometry {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    if shape.len() < 3 {
        return MeshGeometry::default();
    }
    // Shape winding in xy: positive signed area is counter-clockwise, whose face normal is +z.
    let mut area = 0.0;
    for i in 0..shape.len() {
        let a = shape[i];
        let b = shape[(i + 1) % shape.len()];
        area += a[0] * b[1] - b[0] * a[1];
    }
    let mut order: Vec<usize> = (0..shape.len()).collect();
    if area < 0.0 {
        order.reverse();
    }
    let cx = shape.iter().map(|p| p[0]).sum::<f64>() / shape.len() as f64;
    let cy = shape.iter().map(|p| p[1]).sum::<f64>() / shape.len() as f64;
    let half = depth / 2.0;
    // Fan triangulation from the centroid is exact for star-shaped outlines (the motel arrow)
    // and a close approximation for convex ones; a full earcut port can replace it later.
    for (z, normal, flip) in [(half, [0.0, 0.0, 1.0], false), (-half, [0.0, 0.0, -1.0], true)] {
        let centre = vertices.len() as u32;
        vertices.push(vertex([cx, cy, z], normal));
        let ring = vertices.len() as u32;
        for &index in &order {
            vertices.push(vertex([shape[index][0], shape[index][1], z], normal));
        }
        for i in 0..order.len() as u32 {
            let cur = ring + i;
            let next = ring + (i + 1) % order.len() as u32;
            if flip {
                indices.extend_from_slice(&[centre, next, cur]);
            } else {
                indices.extend_from_slice(&[centre, cur, next]);
            }
        }
    }
    for i in 0..order.len() {
        let a = shape[order[i]];
        let b = shape[order[(i + 1) % order.len()]];
        let edge = [b[0] - a[0], b[1] - a[1], 0.0];
        let mid = [(a[0] + b[0]) / 2.0 - cx, (a[1] + b[1]) / 2.0 - cy, 0.0];
        let mut normal = normalize([edge[1], -edge[0], 0.0]);
        if normal[0] * mid[0] + normal[1] * mid[1] < 0.0 {
            normal = [-normal[0], -normal[1], 0.0];
        }
        push_quad(
            &mut vertices,
            &mut indices,
            [[a[0], a[1], -half], [b[0], b[1], -half], [b[0], b[1], half], [a[0], a[1], half]],
            normal,
        );
    }
    MeshGeometry { vertices, indices }
}

fn tube(path: &[[f64; 3]], radius: f64, radial_segments: u32) -> MeshGeometry {
    let steps = radial_segments.max(3);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    if path.len() < 2 {
        return MeshGeometry::default();
    }
    for (index, point) in path.iter().enumerate() {
        let previous = path[index.saturating_sub(1)];
        let next = path[(index + 1).min(path.len() - 1)];
        let tangent = normalize([next[0] - previous[0], next[1] - previous[1], next[2] - previous[2]]);
        let reference = if tangent[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let side = normalize(cross(tangent, reference));
        let up = normalize(cross(side, tangent));
        for step in 0..=steps {
            let a = step as f64 / steps as f64 * std::f64::consts::TAU;
            let normal = normalize([
                side[0] * a.cos() + up[0] * a.sin(),
                side[1] * a.cos() + up[1] * a.sin(),
                side[2] * a.cos() + up[2] * a.sin(),
            ]);
            vertices.push(vertex(
                [point[0] + normal[0] * radius, point[1] + normal[1] * radius, point[2] + normal[2] * radius],
                normal,
            ));
        }
    }
    let stride = steps + 1;
    for ring in 0..(path.len() as u32 - 1) {
        for step in 0..steps {
            let a = ring * stride + step;
            let b = a + stride;
            indices.extend_from_slice(&[a, b, b + 1, a, b + 1, a + 1]);
        }
    }
    MeshGeometry { vertices, indices }
}

fn prism(shape: &[[f64; 2]], depth: f64) -> MeshGeometry {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    if shape.len() < 3 {
        return MeshGeometry::default();
    }
    // Convex fan triangulation covers machi's triangular lids and regular stop-sign plates.
    // Negative x/z signed area is the order whose fan normals face +y.
    let mut area = 0.0;
    for i in 0..shape.len() {
        let a = shape[i];
        let b = shape[(i + 1) % shape.len()];
        area += a[0] * b[1] - b[0] * a[1];
    }
    let mut order: Vec<usize> = (0..shape.len()).collect();
    if area > 0.0 {
        order.reverse();
    }
    let top = depth / 2.0;
    let bottom = -depth / 2.0;
    for (y, normal, flip) in [(top, [0.0, 1.0, 0.0], false), (bottom, [0.0, -1.0, 0.0], true)] {
        let centre = vertices.len() as u32;
        let cx = shape.iter().map(|p| p[0]).sum::<f64>() / shape.len() as f64;
        let cz = shape.iter().map(|p| p[1]).sum::<f64>() / shape.len() as f64;
        vertices.push(vertex([cx, y, cz], normal));
        let ring = vertices.len() as u32;
        for &index in &order {
            vertices.push(vertex([shape[index][0], y, shape[index][1]], normal));
        }
        for i in 0..order.len() as u32 {
            let cur = ring + i;
            let next = ring + (i + 1) % order.len() as u32;
            if flip {
                indices.extend_from_slice(&[centre, next, cur]);
            } else {
                indices.extend_from_slice(&[centre, cur, next]);
            }
        }
    }
    for i in 0..order.len() {
        let a_index = order[i];
        let b_index = order[(i + 1) % order.len()];
        let a = shape[a_index];
        let b = shape[b_index];
        let edge = [b[0] - a[0], 0.0, b[1] - a[1]];
        // The outward side normal is edge × +y or its inverse depending on polygon winding;
        // point it away from the centroid rather than trusting input order.
        let cx = shape.iter().map(|p| p[0]).sum::<f64>() / shape.len() as f64;
        let cz = shape.iter().map(|p| p[1]).sum::<f64>() / shape.len() as f64;
        let mid = [(a[0] + b[0]) / 2.0 - cx, 0.0, (a[1] + b[1]) / 2.0 - cz];
        let mut normal = normalize([edge[2], 0.0, -edge[0]]);
        if normal[0] * mid[0] + normal[2] * mid[2] < 0.0 {
            normal = [-normal[0], 0.0, -normal[2]];
        }
        push_quad(
            &mut vertices,
            &mut indices,
            [[a[0], bottom, a[1]], [b[0], bottom, b[1]], [b[0], top, b[1]], [a[0], top, a[1]]],
            normal,
        );
    }
    MeshGeometry { vertices, indices }
}

/// Cache keyed by a numeric structural hash of the primitive's exact parameter tuple. The
/// original primitive is kept beside the geometry so a hash collision cannot alias geometry;
/// unlike the old Debug-string key this lookup allocates nothing on the per-frame walk.
#[derive(Default)]
pub struct PrimitiveCache {
    pub geometries: Vec<MeshGeometry>,
    primitives: Vec<Primitive>,
    keys: HashMap<u64, Vec<usize>>,
}

fn primitive_key(primitive: &Primitive) -> u64 {
    use std::hash::Hasher;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    let f = |hash: &mut std::collections::hash_map::DefaultHasher, value: f64| hash.write_u64(value.to_bits());
    match primitive {
        Primitive::RoundedBox { width, height, depth, radius, segments } => {
            hash.write_u8(1);
            for value in [*width, *height, *depth, *radius] {
                f(&mut hash, value);
            }
            hash.write_u32(*segments);
        }
        Primitive::Cylinder { radius_top, radius_bottom, height, segments } => {
            hash.write_u8(2);
            for value in [*radius_top, *radius_bottom, *height] {
                f(&mut hash, value);
            }
            hash.write_u32(*segments);
        }
        Primitive::CylinderArc { radius, height, segments, theta_start, theta_length } => {
            hash.write_u8(3);
            for value in [*radius, *height, *theta_start, *theta_length] {
                f(&mut hash, value);
            }
            hash.write_u32(*segments);
        }
        Primitive::Tube { path, radius, radial_segments } => {
            hash.write_u8(4);
            hash.write_usize(path.len());
            for point in path {
                for value in *point {
                    f(&mut hash, value);
                }
            }
            f(&mut hash, *radius);
            hash.write_u32(*radial_segments);
        }
        Primitive::Plane { width, depth } => {
            hash.write_u8(5);
            f(&mut hash, *width);
            f(&mut hash, *depth);
        }
        Primitive::Panel { width, height } => {
            hash.write_u8(6);
            f(&mut hash, *width);
            f(&mut hash, *height);
        }
        Primitive::Sphere { radius, segments } => {
            hash.write_u8(7);
            f(&mut hash, *radius);
            hash.write_u32(*segments);
        }
        Primitive::SphereCap { radius, segments, theta_start, theta_length } => {
            hash.write_u8(8);
            for value in [*radius, *theta_start, *theta_length] {
                f(&mut hash, value);
            }
            hash.write_u32(*segments);
        }
        Primitive::Prism { shape, depth } | Primitive::Extrude { shape, depth } => {
            hash.write_u8(if matches!(primitive, Primitive::Prism { .. }) { 9 } else { 10 });
            hash.write_usize(shape.len());
            for point in shape {
                f(&mut hash, point[0]);
                f(&mut hash, point[1]);
            }
            f(&mut hash, *depth);
        }
        Primitive::Torus { radius, tube, radial_segments, tubular_segments } => {
            hash.write_u8(11);
            f(&mut hash, *radius);
            f(&mut hash, *tube);
            hash.write_u32(*radial_segments);
            hash.write_u32(*tubular_segments);
        }
        Primitive::Cone { radius, height, segments, open } => {
            hash.write_u8(12);
            f(&mut hash, *radius);
            f(&mut hash, *height);
            hash.write_u32(*segments);
            hash.write_u8(u8::from(*open));
        }
        Primitive::Disc { radius, segments } => {
            hash.write_u8(13);
            f(&mut hash, *radius);
            hash.write_u32(*segments);
        }
    }
    hash.finish()
}

impl PrimitiveCache {
    pub fn geometry_index(&mut self, primitive: &Primitive) -> usize {
        let key = primitive_key(primitive);
        if let Some(candidates) = self.keys.get(&key) {
            if let Some(index) = candidates.iter().copied().find(|index| self.primitives[*index] == *primitive) {
                return index;
            }
        }
        let index = self.geometries.len();
        self.geometries.push(tessellate(primitive));
        self.primitives.push(primitive.clone());
        self.keys.entry(key).or_default().push(index);
        index
    }

    fn geometry_lookup(&self, primitive: &Primitive) -> Option<usize> {
        let key = primitive_key(primitive);
        self.keys.get(&key)?.iter().copied().find(|index| self.primitives[*index] == *primitive)
    }
}

pub type NodeId = u32;

/// One transform update addressed by a scene-compiled numeric node ID. Names are resolved once
/// when a scene is built; frame updates then carry small integers instead of formatted strings.
#[derive(Debug, Clone, Default)]
pub struct TransformUpdate {
    pub node: NodeId,
    pub position: Option<[f64; 3]>,
    pub add_position: Option<[f64; 3]>,
    pub rotation_y: Option<f64>,
    pub quaternion: Option<[f64; 4]>,
    pub scale: Option<[f64; 3]>,
}

impl TransformUpdate {
    pub fn rotation(node: NodeId, angle: f64) -> Self {
        TransformUpdate { node, rotation_y: Some(angle), ..Default::default() }
    }

    pub fn rotation_z(node: NodeId, angle: f64) -> Self {
        TransformUpdate { node, quaternion: Some(quat_from_euler(0.0, 0.0, angle)), ..Default::default() }
    }

    pub fn position(node: NodeId, position: [f64; 3]) -> Self {
        TransformUpdate { node, position: Some(position), ..Default::default() }
    }
}

/// Exact-name lookup table plus compact child-index paths. The paths let apply_transforms jump
/// directly to an animated node instead of scanning the IR tree and comparing strings per frame.
#[derive(Default)]
pub struct NodeIndex {
    ids: HashMap<String, NodeId>,
    paths: Vec<Vec<usize>>,
}

impl NodeIndex {
    fn build(&mut self, root: &Node) {
        fn walk(index: &mut NodeIndex, node: &Node, path: Vec<usize>) {
            let id = index.paths.len() as NodeId;
            index.ids.entry(node.name().to_string()).or_insert(id);
            index.paths.push(path.clone());
            if let Node::Group { children, .. } = node {
                for (child_index, child) in children.iter().enumerate() {
                    let mut child_path = path.clone();
                    child_path.push(child_index);
                    walk(index, child, child_path);
                }
            }
        }
        walk(self, root, Vec::new());
    }

    pub fn id(&self, name: &str) -> Option<NodeId> {
        self.ids.get(name).copied()
    }
}

fn node_at_path_mut<'a>(mut node: &'a mut Node, path: &[usize]) -> Option<&'a mut Node> {
    for &child_index in path {
        match node {
            Node::Group { children, .. } => node = children.get_mut(child_index)?,
            _ => return None,
        }
    }
    Some(node)
}

/// Assembly-time material interner. Each distinct key is stored once; tree nodes hold only the
/// numeric key after compilation.
#[derive(Default)]
struct MaterialInterner {
    toon_keys: Vec<String>,
    toon_ids: HashMap<String, u32>,
    glow_keys: Vec<String>,
    glow_ids: HashMap<String, u32>,
}

impl MaterialInterner {
    fn intern_key(keys: &mut Vec<String>, ids: &mut HashMap<String, u32>, key: &str) -> u32 {
        if let Some(id) = ids.get(key) {
            return *id;
        }
        let id = keys.len() as u32;
        keys.push(key.to_string());
        ids.insert(key.to_string(), id);
        id
    }

    fn intern_material(&mut self, material: &mut MaterialRef) {
        let replacement = match material {
            MaterialRef::Toon(key) => {
                MaterialRef::ToonId(Self::intern_key(&mut self.toon_keys, &mut self.toon_ids, key))
            }
            MaterialRef::Glow(key) => {
                MaterialRef::GlowId(Self::intern_key(&mut self.glow_keys, &mut self.glow_ids, key))
            }
            _ => return,
        };
        *material = replacement;
    }

    fn intern_tree(&mut self, node: &mut Node) {
        match node {
            Node::Mesh { material, .. } | Node::Instanced { material, .. } => self.intern_material(material),
            Node::Group { children, .. } => children.iter_mut().for_each(|child| self.intern_tree(child)),
        }
    }
}

/// The compiled scene: owns the live IR tree (so scene logic can animate it) and the shared
/// tessellated primitive geometry. Rebuilding per-frame instances never re-tessellates.
pub struct MeshScene {
    root: Node,
    cache: PrimitiveCache,
    materials: MaterialInterner,
    nodes: NodeIndex,
}

impl MeshScene {
    pub fn new(mut root: Node) -> Self {
        let mut cache = PrimitiveCache::default();
        fn warm(node: &Node, cache: &mut PrimitiveCache) {
            match node {
                Node::Mesh { primitive, .. } | Node::Instanced { primitive, .. } => {
                    cache.geometry_index(primitive);
                }
                Node::Group { children, .. } => children.iter().for_each(|child| warm(child, cache)),
            }
        }
        warm(&root, &mut cache);
        let mut materials = MaterialInterner::default();
        materials.intern_tree(&mut root);
        let mut nodes = NodeIndex::default();
        nodes.build(&root);
        MeshScene { root, cache, materials, nodes }
    }

    /// Compile-time lookup of an exact object name. Scene renderers call this once when the
    /// scene is built and then animate the numeric IDs every frame.
    pub fn node_id(&self, name: &str) -> Option<NodeId> {
        self.nodes.id(name)
    }

    pub fn root(&self) -> &Node {
        &self.root
    }

    pub fn root_mut(&mut self) -> &mut Node {
        &mut self.root
    }

    pub fn geometries(&self) -> &[MeshGeometry] {
        &self.cache.geometries
    }

    /// Apply numeric transform updates. Returns how many updates found a node; stale IDs are
    /// non-fatal because scenes may omit optional pieces by seed. Setting rotation_y clears an
    /// alignment quaternion; setting a quaternion overrides rotation_y as the IR documents.
    pub fn apply_transforms(&mut self, updates: &[TransformUpdate]) -> usize {
        let mut applied = 0;
        for update in updates {
            let Some(path) = self.nodes.paths.get(update.node as usize) else { continue };
            let Some(node) = node_at_path_mut(&mut self.root, path) else { continue };
            let placement = match node {
                Node::Mesh { placement, .. } | Node::Group { placement, .. } => placement,
                Node::Instanced { .. } => {
                    applied += 1;
                    continue;
                }
            };
            if let Some(position) = update.position {
                placement.position = position;
            }
            if let Some(delta) = update.add_position {
                placement.position[0] += delta[0];
                placement.position[1] += delta[1];
                placement.position[2] += delta[2];
            }
            if let Some(angle) = update.rotation_y {
                placement.rotation_y = angle;
                placement.quaternion = None;
            }
            if let Some(quaternion) = update.quaternion {
                placement.quaternion = Some(quaternion);
            }
            if let (Some(next), Node::Mesh { scale, .. }) = (update.scale, node) {
                *scale = next;
            }
            applied += 1;
        }
        applied
    }

    /// Collect this frame's instances and draw batches. Materials resolve at this point, so
    /// a direct_frame glow level changes brightness with only an instance-buffer upload.
    pub fn collect(&self, materials: &MaterialFrame<'_>) -> SceneInstances {
        let mut out = SceneInstances::default();
        let interned = FrameMaterials::new(materials, &self.materials);
        self.collect_node(&self.root, Mat4::identity(), materials, &interned, &mut out);
        out
    }

    fn collect_node(
        &self,
        node: &Node,
        parent: Mat4,
        materials: &MaterialFrame<'_>,
        interned: &FrameMaterials,
        out: &mut SceneInstances,
    ) {
        match node {
            Node::Group { children, placement, .. } => {
                let world = parent.multiply(&placement_matrix(placement, [1.0; 3]));
                for child in children {
                    self.collect_node(child, world, materials, interned, out);
                }
            }
            Node::Mesh { primitive, material, placement, scale, receive_shadow, cast_shadow, .. } => {
                let Some(mesh) = self.cache.geometry_lookup(primitive) else { return };
                let world = parent.multiply(&placement_matrix(placement, *scale));
                let start = out.instances.len() as u32;
                out.instances.push(pack_instance(
                    world,
                    resolve_material(material, materials, interned, None),
                    *receive_shadow,
                ));
                out.batches.push(DrawBatch {
                    mesh,
                    start,
                    count: 1,
                    transparent: is_transparent(material),
                    cast_shadow: *cast_shadow,
                });
            }
            Node::Instanced { primitive, material, instances, receive_shadow, cast_shadow, .. } => {
                let Some(mesh) = self.cache.geometry_lookup(primitive) else { return };
                let start = out.instances.len() as u32;
                for instance in instances {
                    let local = placement_matrix(&instance.placement, instance.scale);
                    let world = parent.multiply(&local);
                    out.instances.push(pack_instance(
                        world,
                        resolve_material(material, materials, interned, Some(*instance)),
                        *receive_shadow,
                    ));
                }
                if !instances.is_empty() {
                    out.batches.push(DrawBatch {
                        mesh,
                        start,
                        count: instances.len() as u32,
                        transparent: is_transparent(material),
                        cast_shadow: *cast_shadow,
                    });
                }
            }
        }
    }
}

/// Material inputs for one frame. `overrides` is intentionally small and flat: scene logic
/// can put direct_frame results here without constructing a GlowLevels object.
pub struct MaterialFrame<'a> {
    pub blend: &'a ColorBlend,
    pub glows: Option<&'a GlowLevels>,
    pub overrides: &'a [(String, [f32; 3])],
    pub wetness: f32,
}

impl<'a> MaterialFrame<'a> {
    pub fn new(blend: &'a ColorBlend, glows: Option<&'a GlowLevels>) -> Self {
        MaterialFrame { blend, glows, overrides: &[], wetness: 0.0 }
    }
}

#[derive(Debug, Clone, Copy)]
struct ResolvedMaterial {
    color: [f32; 3],
    alpha: f32,
    gloss: f32,
    emissive: f32,
}

struct FrameMaterials {
    toon: Vec<ResolvedMaterial>,
    glow: Vec<ResolvedMaterial>,
    glass: ResolvedMaterial,
    shadow: ResolvedMaterial,
}

impl FrameMaterials {
    fn new(frame: &MaterialFrame<'_>, interner: &MaterialInterner) -> Self {
        let toon = interner
            .toon_keys
            .iter()
            .map(|key| ResolvedMaterial {
                color: frame.blend.get(key),
                alpha: 1.0,
                gloss: gloss_at(gloss_for(key), frame.wetness as f64) as f32,
                emissive: 0.0,
            })
            .collect();
        let glow = interner
            .glow_keys
            .iter()
            .map(|role| {
                let override_color = frame.overrides.iter().find(|(key, _)| key == role).map(|(_, color)| *color);
                let color = override_color
                    .or_else(|| frame.glows.and_then(|glows| glows.resolve(role, frame.blend)))
                    .unwrap_or_else(|| frame.blend.get(role));
                ResolvedMaterial { color, alpha: 1.0, gloss: 0.0, emissive: 1.0 }
            })
            .collect();
        FrameMaterials {
            toon,
            glow,
            glass: ResolvedMaterial {
                color: frame.blend.get("glass"),
                alpha: 0.2,
                gloss: gloss_at(GLOSS_GLASS, frame.wetness as f64) as f32,
                emissive: 0.0,
            },
            shadow: ResolvedMaterial { color: [0.0, 0.0, 0.0], alpha: 0.45, gloss: 0.0, emissive: 1.0 },
        }
    }
}

fn resolve_material(
    material: &MaterialRef,
    frame: &MaterialFrame<'_>,
    interned: &FrameMaterials,
    instance: Option<Instance>,
) -> ResolvedMaterial {
    match material {
        MaterialRef::Toon(key) => ResolvedMaterial {
            color: frame.blend.get(key),
            alpha: 1.0,
            gloss: gloss_at(gloss_for(key), frame.wetness as f64) as f32,
            emissive: 0.0,
        },
        MaterialRef::Glow(role) => {
            let override_color = frame.overrides.iter().find(|(key, _)| key == role).map(|(_, color)| *color);
            let color = override_color
                .or_else(|| frame.glows.and_then(|glows| glows.resolve(role, frame.blend)))
                .unwrap_or_else(|| frame.blend.get(role));
            ResolvedMaterial { color, alpha: 1.0, gloss: 0.0, emissive: 1.0 }
        }
        MaterialRef::ToonId(id) => interned.toon.get(*id as usize).copied().unwrap_or(interned.glass),
        MaterialRef::GlowId(id) => interned.glow.get(*id as usize).copied().unwrap_or(interned.shadow),
        MaterialRef::Glass => interned.glass,
        MaterialRef::Product => {
            let mut color = [1.0, 1.0, 1.0];
            if let Some(instance) = instance {
                if let Some(direct) = instance.color {
                    color = direct;
                } else if let Some((index, shade)) = instance.product_color {
                    let base = frame.blend.product(index as usize);
                    color = [base[0] * shade, base[1] * shade, base[2] * shade];
                }
            }
            ResolvedMaterial {
                color,
                alpha: 1.0,
                gloss: gloss_at(GLOSS_METAL, frame.wetness as f64) as f32,
                emissive: 0.0,
            }
        }
        // The contact-shadow decal is an unlit dark patch. The original feathers it with a
        // radial-gradient texture; the foundation uses a flat alpha until the decal texture
        // milestone, which still grounds vehicles visually.
        MaterialRef::Shadow => interned.shadow,
    }
}

fn is_transparent(material: &MaterialRef) -> bool {
    matches!(material, MaterialRef::Glass | MaterialRef::Shadow)
}

/// GPU instance layout: model matrix (4 vec4s), inverse-transpose normal basis (3 vec4s,
/// fourth lane unused), rgba colour, then alpha/gloss/emissive/pad.
pub const INSTANCE_FLOATS: usize = 36;
pub const INSTANCE_STRIDE: u64 = (INSTANCE_FLOATS * 4) as u64;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GpuInstance {
    pub model: [f32; 16],
    pub normal: [f32; 12],
    pub color: [f32; 4],
    pub params: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
pub struct DrawBatch {
    pub mesh: usize,
    pub start: u32,
    pub count: u32,
    pub transparent: bool,
    pub cast_shadow: bool,
}

#[derive(Default)]
pub struct SceneInstances {
    pub instances: Vec<GpuInstance>,
    pub batches: Vec<DrawBatch>,
}

fn quat_mat3(q: [f64; 4]) -> [f64; 9] {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy, xz) = (x * x2, x * y2, x * z2);
    let (yy, yz, zz) = (y * y2, y * z2, z * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    [1.0 - (yy + zz), xy + wz, xz - wy, xy - wz, 1.0 - (xx + zz), yz + wx, xz + wy, yz - wx, 1.0 - (xx + yy)]
}

/// Local placement matrix: translate × rotation × scale. quaternion overrides rotation_y,
/// exactly as mesh_ir documents.
pub fn placement_matrix(placement: &Placement, scale: [f64; 3]) -> Mat4 {
    let rotation = if let Some(q) = placement.quaternion {
        quat_mat3(q)
    } else {
        let (s, c) = placement.rotation_y.sin_cos();
        [c, 0.0, -s, 0.0, 1.0, 0.0, s, 0.0, c]
    };
    Mat4([
        (rotation[0] * scale[0]) as f32,
        (rotation[1] * scale[0]) as f32,
        (rotation[2] * scale[0]) as f32,
        0.0,
        (rotation[3] * scale[1]) as f32,
        (rotation[4] * scale[1]) as f32,
        (rotation[5] * scale[1]) as f32,
        0.0,
        (rotation[6] * scale[2]) as f32,
        (rotation[7] * scale[2]) as f32,
        (rotation[8] * scale[2]) as f32,
        0.0,
        placement.position[0] as f32,
        placement.position[1] as f32,
        placement.position[2] as f32,
        1.0,
    ])
}

fn pack_instance(model: Mat4, material: ResolvedMaterial, receive_shadow: bool) -> GpuInstance {
    let mut normal = [0.0f32; 12];
    for column in 0..3 {
        let x = model.0[column * 4];
        let y = model.0[column * 4 + 1];
        let z = model.0[column * 4 + 2];
        let len2 = (x * x + y * y + z * z).max(1e-12);
        normal[column * 4] = x / len2;
        normal[column * 4 + 1] = y / len2;
        normal[column * 4 + 2] = z / len2;
    }
    GpuInstance {
        model: model.0,
        normal,
        color: [material.color[0], material.color[1], material.color[2], material.alpha],
        params: [material.alpha, material.gloss, material.emissive, if receive_shadow { 1.0 } else { 0.0 }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::mesh_ir::{Node, box_at};
    use crate::styles::machi::palette::{PaletteTheme, resolve_palette};

    fn indexed_normal(geometry: &MeshGeometry, triangle: usize) -> [f32; 3] {
        let i = triangle * 3;
        let a = geometry.vertices[geometry.indices[i] as usize].position;
        let b = geometry.vertices[geometry.indices[i + 1] as usize].position;
        let c = geometry.vertices[geometry.indices[i + 2] as usize].position;
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        [n[0] / len, n[1] / len, n[2] / len]
    }

    #[test]
    fn collect_preserves_shadow_cast_and_receive_flags() {
        let theme = PaletteTheme {
            background: "#09090b".into(),
            primary: "#f4f4f5".into(),
            accent: "#ff6600".into(),
            secondary: "#71717a".into(),
            word_colors: vec![],
        };
        let palette = resolve_palette(&theme, "1");
        let blend = ColorBlend::new(&palette, &[]);
        let materials = MaterialFrame { blend: &blend, glows: None, overrides: &[], wetness: 0.0 };
        let lit = box_at(MaterialRef::Toon("concrete".into()), [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], 0.0, "lit");
        let unlit =
            box_at(MaterialRef::Toon("concrete".into()), [1.0, 1.0, 1.0], [2.0, 0.0, 0.0], 0.0, "unlit").no_shadows();
        let scene = MeshScene::new(Node::group("flags", vec![lit, unlit]));
        let collected = scene.collect(&materials);
        assert_eq!(collected.instances.len(), 2);
        assert_eq!(collected.instances[0].params[3], 1.0, "default meshes receive shadows");
        assert_eq!(collected.instances[1].params[3], 0.0, "no_shadows disables receiving");
        assert!(collected.batches[0].cast_shadow, "default meshes cast");
        assert!(!collected.batches[1].cast_shadow, "no_shadows disables casting");
    }

    #[test]
    fn plane_and_panel_face_the_documented_direction() {
        let plane = tessellate(&Primitive::Plane { width: 2.0, depth: 2.0 });
        assert!(indexed_normal(&plane, 0)[1] > 0.99, "plane faces +y");
        let panel = tessellate(&Primitive::Panel { width: 2.0, height: 2.0 });
        assert!(indexed_normal(&panel, 0)[2] > 0.99, "panel faces +z");
    }

    #[test]
    fn curved_primitives_have_smooth_normals() {
        let cylinder =
            tessellate(&Primitive::Cylinder { radius_top: 1.0, radius_bottom: 1.0, height: 2.0, segments: 12 });
        assert!(
            cylinder.vertices.iter().any(|v| v.normal[0].abs() > 0.2 && v.normal[2].abs() > 0.2),
            "side normals radiate"
        );
        let sphere = tessellate(&Primitive::Sphere { radius: 1.0, segments: 12 });
        assert!(
            sphere.vertices.iter().all(|v| {
                let len = (v.normal[0] * v.normal[0] + v.normal[1] * v.normal[1] + v.normal[2] * v.normal[2]).sqrt();
                (len - 1.0).abs() < 1e-3
            }),
            "sphere normals unit length"
        );
    }

    #[test]
    fn full_cylinder_indices_wrap_inside_the_vertex_buffer() {
        let geometry =
            tessellate(&Primitive::Cylinder { radius_top: 1.0, radius_bottom: 1.0, height: 2.0, segments: 12 });
        let len = geometry.vertices.len() as u32;
        assert!(geometry.indices.iter().all(|index| *index < len), "every index resolves to a real vertex");
        let side_quads = 12 * 6;
        let seam = &geometry.indices[(side_quads - 6)..side_quads];
        assert!(seam.iter().any(|index| *index < 2), "the last side quad wraps back to the first ring");
    }

    #[test]
    fn partial_cylinder_arc_indices_stay_inside_the_vertex_buffer() {
        let geometry = tessellate(&Primitive::CylinderArc {
            radius: 1.0,
            height: 2.0,
            segments: 12,
            theta_start: 0.2,
            theta_length: 4.0,
        });
        let len = geometry.vertices.len() as u32;
        assert!(geometry.indices.iter().all(|index| *index < len), "every index resolves to a real vertex");
    }

    #[test]
    fn cache_reuses_identical_parameters() {
        let mut cache = PrimitiveCache::default();
        let a = cache.geometry_index(&Primitive::Sphere { radius: 1.0, segments: 8 });
        let b = cache.geometry_index(&Primitive::Sphere { radius: 1.0, segments: 8 });
        let c = cache.geometry_index(&Primitive::Sphere { radius: 1.0, segments: 9 });
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(cache.geometries.len(), 2);
    }

    #[test]
    fn transform_update_rotates_a_named_node() {
        let child = box_at(MaterialRef::Toon("concrete".into()), [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], 0.0, "fan/Fan");
        let mut scene = MeshScene::new(Node::group("root", vec![child]));
        let node = scene.node_id("fan/Fan").expect("fan node");
        let applied = scene.apply_transforms(&[TransformUpdate::rotation(node, 1.25)]);
        assert_eq!(applied, 1);
        match scene.root().find("fan/Fan") {
            Some(Node::Mesh { placement, .. }) => assert!((placement.rotation_y - 1.25).abs() < 1e-9),
            _ => panic!("mesh"),
        }
    }

    #[test]
    fn transform_update_rotation_z_uses_a_z_quaternion() {
        let child = box_at(MaterialRef::Toon("concrete".into()), [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], 0.0, "fan/Fan");
        let mut scene = MeshScene::new(Node::group("root", vec![child]));
        let node = scene.node_id("fan/Fan").expect("fan node");
        let applied = scene.apply_transforms(&[TransformUpdate::rotation_z(node, std::f64::consts::FRAC_PI_2)]);
        assert_eq!(applied, 1);
        match scene.root().find("fan/Fan") {
            Some(Node::Mesh { placement, .. }) => {
                let q = placement.quaternion.expect("z rotation is quaternion-backed");
                assert!(q[0].abs() < 1e-9 && q[1].abs() < 1e-9, "no x/y rotation: {q:?}");
                assert!((q[2] - std::f64::consts::FRAC_PI_4.sin()).abs() < 1e-9, "z half-angle sine");
            }
            _ => panic!("mesh"),
        }
    }

    #[test]
    fn material_frame_resolves_glow_overrides() {
        let theme = PaletteTheme {
            background: "#09090b".into(),
            primary: "#fff".into(),
            accent: "#ff6600".into(),
            secondary: "#777".into(),
            word_colors: vec![],
        };
        let palette = resolve_palette(&theme, "1");
        let blend = ColorBlend::new(&palette, &[]);
        let overrides = vec![("neonRim".to_string(), [3.0, 0.5, 1.0])];
        let frame = MaterialFrame { blend: &blend, glows: None, overrides: &overrides, wetness: 0.0 };
        let interner = MaterialInterner::default();
        let interned = FrameMaterials::new(&frame, &interner);
        let resolved = resolve_material(&MaterialRef::Glow("neonRim".into()), &frame, &interned, None);
        assert_eq!(resolved.color, [3.0, 0.5, 1.0]);
        assert_eq!(resolved.emissive, 1.0);
    }
}
