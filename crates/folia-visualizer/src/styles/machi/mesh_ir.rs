// The mesh intermediate representation: machi's scenes are built as a pure-data scene graph
// mirroring the original's three.js tree — named groups, parametric primitives, palette-keyed
// materials — so every scene builder ports 1:1 and tests verify structure without a GPU. The
// GPU layer (later) tessellates primitives and walks this tree; animation looks nodes up by
// their dotted name path exactly where the original calls getObjectByName.

use super::camera::Vec3;

/// Parametric geometry — tessellated at bake time, cached by parameter key on the GPU side.
#[derive(Debug, Clone, PartialEq)]
pub enum Primitive {
    /// Box with slightly rounded edges (the rounding kills the plastic look of stacked boxes).
    RoundedBox { width: f64, height: f64, depth: f64, radius: f64, segments: u32 },
    /// Vertical cylinder (possibly conical): radius_top/radius_bottom, height, radial segments.
    Cylinder { radius_top: f64, radius_bottom: f64, height: f64, segments: u32 },
    /// A partial cylinder shell (the jukebox arch): theta_start/theta_length in radians
    /// around y.
    CylinderArc { radius: f64, height: f64, segments: u32, theta_start: f64, theta_length: f64 },
    /// A tube swept along a path (catenary wires, curved railings).
    Tube { path: Vec<[f64; 3]>, radius: f64, radial_segments: u32 },
    /// Horizontal flat plane (road surfaces, road paint) facing +y.
    Plane { width: f64, depth: f64 },
    /// Vertical plane facing +z (sign boards, posters).
    Panel { width: f64, height: f64 },
    /// Sphere (lamp heads, mirror).
    Sphere { radius: f64, segments: u32 },
    /// A spherical cap band (woks, satellite dishes): theta_start/theta_length in radians
    /// measured from +y.
    SphereCap { radius: f64, segments: u32, theta_start: f64, theta_length: f64 },
    /// A polygon prism extruded vertically (the ad tower's triangular lid). Shape is the
    /// horizontal footprint in xz, depth the vertical thickness.
    Prism { shape: Vec<[f64; 2]>, depth: f64 },
    /// A polygon in the local xy plane extruded along z, centred on z=0 (the motel arrow).
    Extrude { shape: Vec<[f64; 2]>, depth: f64 },
    /// Torus in the xy plane (bicycle wheels, mirror rims).
    Torus { radius: f64, tube: f64, radial_segments: u32, tubular_segments: u32 },
    /// Cone (umbrella canopies, closed umbrellas).
    Cone { radius: f64, height: f64, segments: u32, open: bool },
    /// Flat disc facing +z (the curve mirror's glass).
    Disc { radius: f64, segments: u32 },
}

/// Materials resolve through the palette: toon keyed by palette color, glow keyed by role
/// (emissive, output above 1 for bloom), glass transparent, product white for instance colors.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MaterialRef {
    Toon(String),
    Glow(String),
    /// Numeric material keys compiled by MeshScene, so per-frame resolution does not hash or
    /// allocate the scene's repeated material-name strings.
    ToonId(u32),
    GlowId(u32),
    Glass,
    /// White toon — per-instance colors carry the variation.
    Product,
    /// The soft black contact-shadow decal under parked vehicles.
    Shadow,
}

/// Quaternion from euler angles in three.js's default XYZ order (radians).
pub fn quat_from_euler(x: f64, y: f64, z: f64) -> [f64; 4] {
    let (sx, cx) = (x / 2.0).sin_cos();
    let (sy, cy) = (y / 2.0).sin_cos();
    let (sz, cz) = (z / 2.0).sin_cos();
    // three.js Euler XYZ: q = qx * qy *qz applied as x then y then z in intrinsic order.
    [sx * cy * cz + cx * sy * sz, cx * sy * cz - sx * cy * sz, cx * cy * sz + sx * sy * cz, cx * cy * cz - sx * sy * sz]
}

/// Affine placement: position plus rotation about y, or a full quaternion for tubes and slants.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub position: [f64; 3],
    pub rotation_y: f64,
    /// When set, overrides rotation_y (tubeBetween's alignment, slanted signs).
    pub quaternion: Option<[f64; 4]>,
}

impl Default for Placement {
    fn default() -> Self {
        Placement { position: [0.0; 3], rotation_y: 0.0, quaternion: None }
    }
}

/// One placed primitive instance inside an InstancedMesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instance {
    pub placement: Placement,
    pub scale: [f64; 3],
    /// Optional per-instance color (products, bottles, car bodies) as linear rgb.
    pub color: Option<[f32; 3]>,
    /// Product-color instances resolve through the palette at upload time: the products array
    /// index and the shade multiplier. Kept symbolic so theme changes retarget the shelf.
    pub product_color: Option<(u8, f32)>,
}

/// A rain drip: water falls from  to  at (x, z), repeating every  seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drip {
    pub x: f64,
    pub z: f64,
    pub from: f64,
    pub to: f64,
    pub period: f64,
    pub phase: f64,
}

/// A node of the scene tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Mesh {
        primitive: Primitive,
        material: MaterialRef,
        placement: Placement,
        scale: [f64; 3],
        name: String,
        /// Animated or re-materialed pieces are skipped by static batching.
        dynamic: bool,
        cast_shadow: bool,
        receive_shadow: bool,
    },
    Instanced {
        primitive: Primitive,
        material: MaterialRef,
        instances: Vec<Instance>,
        name: String,
        cast_shadow: bool,
        receive_shadow: bool,
    },
    Group {
        name: String,
        children: Vec<Node>,
        placement: Placement,
    },
}

impl Node {
    pub fn name(&self) -> &str {
        match self {
            Node::Mesh { name, .. } => name,
            Node::Instanced { name, .. } => name,
            Node::Group { name, .. } => name,
        }
    }

    /// A mesh node with defaults matching the original's `mesh()` helper.
    pub fn mesh(primitive: Primitive, material: MaterialRef, name: &str) -> Node {
        Node::Mesh {
            primitive,
            material,
            placement: Placement::default(),
            scale: [1.0; 3],
            name: name.to_string(),
            dynamic: false,
            cast_shadow: true,
            receive_shadow: true,
        }
    }

    pub fn group(name: &str, children: Vec<Node>) -> Node {
        Node::Group { name: name.to_string(), children, placement: Placement::default() }
    }

    pub fn at(mut self, x: f64, y: f64, z: f64) -> Node {
        match &mut self {
            Node::Mesh { placement, .. } => placement.position = [x, y, z],
            Node::Instanced { .. } => {}
            Node::Group { placement, .. } => placement.position = [x, y, z],
        }
        self
    }

    pub fn rotated_euler(mut self, x: f64, y: f64, z: f64) -> Node {
        let q = quat_from_euler(x, y, z);
        match &mut self {
            Node::Mesh { placement, .. } => placement.quaternion = Some(q),
            Node::Group { placement, .. } => placement.quaternion = Some(q),
            Node::Instanced { .. } => {}
        }
        self
    }

    pub fn rotated_y(mut self, angle: f64) -> Node {
        match &mut self {
            Node::Mesh { placement, .. } => placement.rotation_y = angle,
            Node::Group { placement, .. } => placement.rotation_y = angle,
            Node::Instanced { .. } => {}
        }
        self
    }

    pub fn scaled(mut self, x: f64, y: f64, z: f64) -> Node {
        if let Node::Mesh { scale, .. } = &mut self {
            *scale = [x, y, z];
        }
        self
    }

    pub fn dynamic(mut self) -> Node {
        if let Node::Mesh { dynamic, .. } = &mut self {
            *dynamic = true;
        }
        self
    }

    pub fn no_shadows(mut self) -> Node {
        if let Node::Mesh { cast_shadow, receive_shadow, .. } = &mut self {
            *cast_shadow = false;
            *receive_shadow = false;
        }
        self
    }

    pub fn no_cast_shadow(mut self) -> Node {
        if let Node::Mesh { cast_shadow, .. } = &mut self {
            *cast_shadow = false;
        }
        self
    }

    /// Depth-first lookup by exact node name — the original's getObjectByName equivalent.
    pub fn find(&self, target: &str) -> Option<&Node> {
        if self.name() == target {
            return Some(self);
        }
        if let Node::Group { children, .. } = self {
            for child in children {
                if let Some(found) = child.find(target) {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Mutable lookup for animation (door panels slide, fans spin, signs flicker).
    pub fn find_mut(&mut self, target: &str) -> Option<&mut Node> {
        if self.name() == target {
            return Some(self);
        }
        if let Node::Group { children, .. } = self {
            for child in children {
                if let Some(found) = child.find_mut(target) {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Count meshes (instanced count as one node) — structural assertions in tests.
    pub fn mesh_count(&self) -> usize {
        match self {
            Node::Mesh { .. } | Node::Instanced { .. } => 1,
            Node::Group { children, .. } => children.iter().map(Node::mesh_count).sum(),
        }
    }
}

// ---- Constructor helpers mirroring geometry/shapes.ts ----

/// A rounded box placed by its bottom-center: x/z centre, y the bottom's height.
/// Upstream `roundedBox` clamps the corner radius to half the smallest
/// dimension (minus epsilon) and degenerates to a plain box at or below
/// 0.004 — every box in every scene goes through it, so the clamp is part of
/// the geometry semantics (the mesh fixture caught missing clamps).
pub fn rounded_box_primitive(width: f64, height: f64, depth: f64, radius: f64, segments: u32) -> Primitive {
    let radius = radius.min(width / 2.0 - 1e-3).min(height / 2.0 - 1e-3).min(depth / 2.0 - 1e-3);
    Primitive::RoundedBox { width, height, depth, radius, segments }
}

pub fn box_at(material: MaterialRef, size: [f64; 3], at: [f64; 3], radius: f64, name: &str) -> Node {
    let [width, height, depth] = size;
    Node::mesh(rounded_box_primitive(width, height, depth, radius, 2), material, name).at(
        at[0],
        at[1] + height / 2.0,
        at[2],
    )
}

/// A box spanning two corners (x0..x1, y0..y1, z0..z1).
pub fn box_span(
    material: MaterialRef,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    z0: f64,
    z1: f64,
    radius: f64,
    name: &str,
) -> Node {
    box_at(
        material,
        [(x1 - x0).abs(), (y1 - y0).abs(), (z1 - z0).abs()],
        [(x0 + x1) / 2.0, y0.min(y1), (z0 + z1) / 2.0],
        radius,
        name,
    )
}

/// A vertical cylinder, bottom at y.
pub fn cylinder_at(material: MaterialRef, radius: f64, height: f64, at: [f64; 3], segments: u32, name: &str) -> Node {
    Node::mesh(Primitive::Cylinder { radius_top: radius, radius_bottom: radius, height, segments }, material, name).at(
        at[0],
        at[1] + height / 2.0,
        at[2],
    )
}

/// A tube between two points — the original aligns a cylinder with a quaternion.
pub fn tube_between(material: MaterialRef, from: Vec3, to: Vec3, radius: f64, segments: u32, name: &str) -> Node {
    let delta = to.sub(from);
    let length = delta.length();
    let midpoint = from.add(to).scale(0.5);
    // Quaternion rotating +y onto the tube direction.
    let d = delta.normalized();
    let up = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
    let dot = up.dot(d).clamp(-1.0, 1.0);
    let quaternion = if (dot - 1.0).abs() < 1e-9 {
        [0.0, 0.0, 0.0, 1.0]
    } else if (dot + 1.0).abs() < 1e-9 {
        [1.0, 0.0, 0.0, 0.0]
    } else {
        let axis = up.cross(d).normalized();
        let angle = dot.acos();
        let half = angle / 2.0;
        [axis.x * half.sin(), axis.y * half.sin(), axis.z * half.sin(), half.cos()]
    };
    let mut node = Node::mesh(
        Primitive::Cylinder { radius_top: radius, radius_bottom: radius, height: length, segments },
        material,
        name,
    );
    if let Node::Mesh { placement, .. } = &mut node {
        placement.position = [midpoint.x, midpoint.y, midpoint.z];
        placement.quaternion = Some(quaternion);
    }
    node
}

/// A sagging wire: parabolic catenary approximation between two points, sag in metres.
pub fn sag_wire(material: MaterialRef, from: Vec3, to: Vec3, sag: f64, radius: f64, name: &str) -> Node {
    let steps = 16;
    let mut path = Vec::with_capacity(steps + 1);
    for index in 0..=steps {
        let t = index as f64 / steps as f64;
        let point = from.lerp(to, t);
        path.push([point.x, point.y - sag * 4.0 * t * (1.0 - t), point.z]);
    }
    Node::mesh(Primitive::Tube { path, radius, radial_segments: 4 }, material, name).no_shadows()
}

/// A horizontal plane spanning x0..x1, z0..z1 at height y — surfaces get re-materialed when
/// wet, so they are dynamic by construction.
pub fn surface(material: MaterialRef, x0: f64, x1: f64, z0: f64, z1: f64, y: f64, name: &str) -> Node {
    const SURFACE_LIFT: f64 = 0.002;
    Node::mesh(Primitive::Plane { width: x1 - x0, depth: z1 - z0 }, material, name)
        .at((x0 + x1) / 2.0, y + SURFACE_LIFT, (z0 + z1) / 2.0)
        .dynamic()
        .no_cast_shadow()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_span_centres_and_sizes() {
        let node = box_span(MaterialRef::Toon("concrete".into()), -1.0, 1.0, 0.0, 0.5, 2.0, 4.0, 0.01, "test");
        match node {
            Node::Mesh { primitive, placement, .. } => {
                assert_eq!(placement.position, [0.0, 0.25, 3.0]);
                match primitive {
                    Primitive::RoundedBox { width, height, depth, .. } => {
                        assert_eq!([width, height, depth], [2.0, 0.5, 2.0]);
                    }
                    _ => panic!("rounded box"),
                }
            }
            _ => panic!("mesh"),
        }
    }

    #[test]
    fn tube_between_aligns_along_the_span() {
        let node = tube_between(
            MaterialRef::Toon("metal".into()),
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 2.0, z: 0.0 },
            0.02,
            8,
            "tube",
        );
        match node {
            Node::Mesh { primitive, placement, .. } => {
                match primitive {
                    Primitive::Cylinder { height, .. } => assert!((height - 2.0).abs() < 1e-9),
                    _ => panic!("cylinder"),
                }
                // Straight up: identity quaternion.
                assert_eq!(placement.quaternion, Some([0.0, 0.0, 0.0, 1.0]));
            }
            _ => panic!("mesh"),
        }
    }

    #[test]
    fn sag_wire_dips_in_the_middle() {
        let node = sag_wire(
            MaterialRef::Toon("wire".into()),
            Vec3 { x: 0.0, y: 5.0, z: 0.0 },
            Vec3 { x: 4.0, y: 5.0, z: 0.0 },
            0.5,
            0.012,
            "wire",
        );
        match node {
            Node::Mesh { primitive: Primitive::Tube { path, .. }, .. } => {
                let mid = path[path.len() / 2];
                assert!(mid[1] < 4.6, "the middle sags: {}", mid[1]);
                assert!((path[0][1] - 5.0).abs() < 1e-9, "ends stay put");
                assert!((path[path.len() - 1][1] - 5.0).abs() < 1e-9);
            }
            _ => panic!("tube"),
        }
    }

    #[test]
    fn find_walks_the_tree() {
        let tree = Node::group(
            "root",
            vec![
                Node::group("a", vec![box_at(MaterialRef::Glass, [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], 0.01, "target")]),
                box_at(MaterialRef::Product, [1.0, 1.0, 1.0], [1.0, 0.0, 0.0], 0.01, "other"),
            ],
        );
        assert!(tree.find("target").is_some());
        assert!(tree.find("missing").is_none());
        assert_eq!(tree.mesh_count(), 2);
    }
}
