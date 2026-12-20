//! Shared mesh-tree comparator: an upstream three.js scene tree (vitest dump
//! with bakeStatic neutralized) against the port's mesh_ir tree. Positions,
//! sizes, hierarchy, orientation, materials and instanced content are the
//! semantic content of the scene-construction code; parametric primitives
//! align type-by-type.

use serde_json::{Value, json};
use folia_visualizer::styles::machi::mesh_ir::{Node, Primitive, MaterialRef, Placement};


pub fn round9(v: f64) -> f64 {
    if v.abs() < 1e-12 { 0.0 } else { (v * 1e9).round() / 1e9 }
}

pub fn primitive_json(p: &Primitive) -> Value {
    match p {
        Primitive::RoundedBox { width, height, depth, radius, segments } => json!({
            "type": "RoundedBoxGeometry",
            "parameters": { "width": round9(*width), "height": round9(*height), "depth": round9(*depth), "segments": segments, "radius": round9(*radius) },
        }),
        Primitive::Cylinder { radius_top, radius_bottom, height, segments } => json!({
            "type": "CylinderGeometry",
            "parameters": { "radiusTop": round9(*radius_top), "radiusBottom": round9(*radius_bottom), "height": round9(*height), "radialSegments": segments },
        }),
        Primitive::Plane { width, depth } => json!({
            "type": "PlaneGeometry",
            "parameters": { "width": round9(*width), "height": round9(*depth) },
        }),
        Primitive::Panel { width, height } => json!({
            "type": "PlaneGeometry",
            "parameters": { "width": round9(*width), "height": round9(*height) },
        }),
        Primitive::Sphere { radius, segments } => json!({
            "type": "SphereGeometry",
            "parameters": { "radius": round9(*radius), "widthSegments": segments },
        }),
        Primitive::Cone { radius, height, segments, open: _ } => json!({
            "type": "ConeGeometry",
            "parameters": { "radius": round9(*radius), "height": round9(*height), "radialSegments": segments },
        }),
        Primitive::Torus { radius, tube, radial_segments, tubular_segments } => json!({
            "type": "TorusGeometry",
            "parameters": { "radius": round9(*radius), "tube": round9(*tube), "radialSegments": radial_segments, "tubularSegments": tubular_segments },
        }),
        Primitive::Disc { radius, segments } => json!({
            "type": "CircleGeometry",
            "parameters": { "radius": round9(*radius), "segments": segments },
        }),
        Primitive::Extrude { shape, depth } => json!({
            "type": "ExtrudeGeometry",
            "parameters": { "depth": round9(*depth), "shapePoints": shape.len() },
        }),
        Primitive::Prism { shape, depth } => json!({
            "type": "PrismGeometry",
            "parameters": { "depth": round9(*depth), "shapePoints": shape.len() },
        }),
        Primitive::Tube { radius, radial_segments, path } => json!({
            "type": "TubeGeometry",
            "parameters": { "radius": round9(*radius), "radialSegments": radial_segments, "pathPoints": path.len() },
        }),
        Primitive::SphereCap { radius, segments, theta_start, theta_length } => json!({
            "type": "SphereGeometry",
            "parameters": { "radius": round9(*radius), "widthSegments": segments, "thetaStart": round9(*theta_start), "thetaLength": round9(*theta_length) },
        }),
        other => json!({ "type": format!("{:?}", std::mem::discriminant(other)), "parameters": null }),
    }
}

pub fn material_json(m: &MaterialRef) -> String {
    match m {
        MaterialRef::Toon(key) => format!("toon:{key}"),
        MaterialRef::Glow(role) => format!("glow:{role}"),
        MaterialRef::ToonId(id) => format!("toon:id{id}"),
        MaterialRef::GlowId(id) => format!("glow:id{id}"),
        MaterialRef::Glass => "glass".to_string(),
        MaterialRef::Product => "product".to_string(),
        MaterialRef::Shadow => "shadow".to_string(),
    }
}

/// Normalize an upstream fixture material (bare string or object) to the same
/// shape, stripping the runtime-injected `machi:`/scene prefix.
fn material_name(un: &Value) -> String {
    let raw = match &un["material"] {
        Value::String(st) => st.clone(),
        Value::Object(o) => o.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
        _ => return String::new(),
    };
    if raw.is_empty() { return raw; }
    let key = raw.splitn(2, ':').nth(1).unwrap_or(&raw);
    if raw.contains(":glow:") {
        let g = raw.split(":glow:").nth(1).unwrap_or(key);
        format!("glow:{g}")
    } else if key == "glass" || key == "product" {
        key.to_string()
    } else {
        format!("toon:{key}")
    }
}

pub fn walk(node: &Node, path: &str, out: &mut Vec<Value>) {
    let node_path = if path.is_empty() { node.name().to_string() } else { format!("{path}/{}", node.name()) };
    match node {
        Node::Group { children, placement, .. } => {
            out.push(json!({
                "path": node_path,
                "type": "Group",
                "position": placement.position.iter().map(|v| round9(*v)).collect::<Vec<_>>(),
                "rotationY": round9(placement.rotation_y),
                "quaternion": placement.quaternion.map(|q| q.iter().map(|v| round9(*v)).collect::<Vec<_>>()),
            }));
            for child in children {
                walk(child, &node_path, out);
            }
        }
        Node::Mesh { primitive, material, placement, scale, cast_shadow, receive_shadow, .. } => {
            out.push(json!({
                "path": node_path,
                "type": "Mesh",
                "position": placement.position.iter().map(|v| round9(*v)).collect::<Vec<_>>(),
                "rotationY": round9(placement.rotation_y),
                "hasQuaternion": placement.quaternion.is_some(),
                "quaternion": placement.quaternion.map(|q| q.iter().map(|v| round9(*v)).collect::<Vec<_>>()),
                "scale": scale.iter().map(|v| round9(*v)).collect::<Vec<_>>(),
                "material": material_json(material),
                "castShadow": cast_shadow,
                "receiveShadow": receive_shadow,
                "geometry": primitive_json(primitive),
            }));
        }
        Node::Instanced { primitive, material, instances, cast_shadow, receive_shadow, .. } => {
            out.push(json!({
                "path": node_path,
                "type": "InstancedMesh",
                "count": instances.len(),
                "material": material_json(material),
                "castShadow": cast_shadow,
                "receiveShadow": receive_shadow,
                "geometry": primitive_json(primitive),
                "instances": instances.iter().map(|i| json!({
                    "position": i.placement.position.iter().map(|v| round9(*v)).collect::<Vec<_>>(),
                    "rotationY": round9(i.placement.rotation_y),
                    "scale": i.scale.iter().map(|v| round9(*v)).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            }));
        }
    }}

pub struct CompareOptions {
    /// Upstream root wrapper prefix to strip ("Konbini" strips 'Konbini/' from dump paths).
    pub strip_prefix: &'static str,
    pub exemptions: &'static [&'static str],
    pub min_matched: usize,
    /// Collapse `{unit}/{unit}/Fan` to `{unit}/Fan` (konbini fan lookup-by-name adaptation).
    pub collapse_fan_naming: bool,
    /// Report diffs without asserting (initial audit of a new scene).
    pub report_only: bool,
    /// Konbini utility-pole wires: upstream leaves the sagWire tubes unnamed so
    /// path matching cannot align them — compare midpoint position multisets.
    pub wire_check: bool,
}

pub fn compare(fixture_file: &str, rust_root: &Node, opts: &CompareOptions) {
    let mut rust_nodes_raw = Vec::new();
    walk(rust_root, "", &mut rust_nodes_raw);

    let fixture_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(fixture_file);
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(&fixture_path).unwrap()).unwrap();
    let upstream_nodes = fixture["nodes"].as_array().unwrap();

    // Names repeat under the same parent (Insulator ×5, Crossarm ×2) — key by
    // path plus occurrence index in walk order, which aligns when child order matches.
    let key_nodes = |nodes: &[Value]| -> std::collections::HashMap<String, usize> {
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut keys = std::collections::HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            let path = n["path"].as_str().unwrap().to_string();
            let count = counts.entry(path.clone()).or_insert(0);
            keys.insert(format!("{path}#{count}", ), i);
            *count += 1;
        }
        keys
    };
    // The port names fan groups `{unit}/Fan` for its lookup-by-name animation
    // where upstream uses object identity with a plain 'Fan' — collapse the
    // doubled path segment so the subtrees align.
    let rust_nodes: Vec<Value> = if opts.collapse_fan_naming {
        rust_nodes_raw.iter().map(|n| {
        let mut n2 = n.clone();
        let path = n2["path"].as_str().unwrap().to_string();
        // Only the fan-group naming adaptation: the port embeds the unit name in
        // the fan group ('GroundAc0/GroundAc0/Fan') where upstream has 'GroundAc0/Fan'.
        // Legitimately doubled segments elsewhere (Base/Base, Plinth/Plinth) exist
        // in both trees and must not collapse.
        let mut parts: Vec<&str> = path.split('/').collect();
        let mut i = 1;
        while i + 1 < parts.len() {
            if parts[i] == parts[i - 1] && parts[i + 1] == "Fan" {
                parts.remove(i);
            } else {
                i += 1;
            }
        }
        n2["path"] = serde_json::Value::String(parts.join("/"));
        n2
        }).collect()
    } else {
        rust_nodes_raw
    };
    let rust_keys = key_nodes(&rust_nodes);
    let rust_by_path: std::collections::HashMap<String, &Value> = rust_keys.iter().map(|(k, i)| (k.clone(), &rust_nodes[*i])).collect();
    // The upstream scene.root is itself a group named 'Konbini' wrapping the
    // world group; the rust tree starts at the world group. Strip the wrapper.
    let strip = format!("{}/", opts.strip_prefix);
    let stripped_upstream: Vec<Value> = upstream_nodes.iter().map(|n| {
        let mut n2 = (*n).clone();
        let p = n2["path"].as_str().unwrap();
        let stripped = p.strip_prefix(&strip).unwrap_or(p).to_string();
        n2["path"] = serde_json::Value::String(stripped);
        n2
    }).collect();
    let upstream_keys = key_nodes(&stripped_upstream);
    let upstream_by_path: std::collections::HashMap<String, &Value> = upstream_keys.iter().map(|(k, i)| (k.clone(), &stripped_upstream[*i])).collect();

    let mut matched = 0;
    let mut only_upstream = 0;
    let mut only_rust = 0;
    let mut value_diffs: Vec<String> = Vec::new();
    for (path, un) in &upstream_by_path {
        match rust_by_path.get(path) {
            Some(rn) => {
                matched += 1;
                // Compare position.
                let up = un["position"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>());
                let rp = rn["position"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>());
                if let (Some(up), Some(rp)) = (up, rp) {
                    let max_d = up.iter().zip(rp.iter()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                    if max_d > 1e-6 {
                        value_diffs.push(format!("{path}: position upstream {up:?} vs rust {rp:?}"));
                    }
                }
                // Geometry parameter comparison for parametric types.
                if let (Some(ug), Some(rg)) = (un.get("geometry"), rn.get("geometry")) {
                    let ut = ug["type"].as_str().unwrap_or("");
                    let rt = rg["type"].as_str().unwrap_or("");
                    // Upstream roundedBox degenerates to plain BoxGeometry at radius <= 0.004.
                    let rust_is_sharp_box = rt == "RoundedBoxGeometry" && rg["parameters"]["radius"].as_f64().unwrap_or(1.0) <= 0.004;
                    let box_equiv = ut == "BoxGeometry" && rust_is_sharp_box;
                    if ut != rt && !box_equiv {
                        value_diffs.push(format!("{path}: geometry type upstream {ut} vs rust {rt}"));
                    } else if let (Some(uparams), Some(rparams)) = (ug.get("parameters").and_then(|p| p.as_object()), rg.get("parameters").and_then(|p| p.as_object())) {
                        for (key, uv) in uparams {
                            if let Some(rv) = rparams.get(key) {
                                let du = uv.as_f64().unwrap_or(f64::NAN);
                                let dr = rv.as_f64().unwrap_or(f64::NAN);
                                if du.is_finite() && dr.is_finite() && (du - dr).abs() > 1e-6 {
                                    value_diffs.push(format!("{path}: param {key} upstream {du} vs rust {dr}"));
                                }
                            }
                        }
                    }
                }
                // Rotation comparison: both sides express y-rotation in the
                // node's euler/rotationY; quaternion placements (tubes, slants)
                // are exempt here — their positions already constrain them.
                let rust_quat = rn.get("quaternion").and_then(|v| v.as_array());
                let ueuler = un.get("rotation").and_then(|r| r.as_array()).map(|a| (0..3).map(|i| a.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0)).collect::<Vec<_>>());
                if let (Some(rq), Some(ue)) = (rust_quat, ueuler.clone()) {
                    // Full-orientation comparison: convert upstream's euler with
                    // the same three.js XYZ formula the port uses (verified line
                    // by line against Quaternion.js), compare up to sign.
                    let (x, y, z) = (ue[0] / 2.0, ue[1] / 2.0, ue[2] / 2.0);
                    let (sx, cx) = x.sin_cos(); let (sy, cy) = y.sin_cos(); let (sz, cz) = z.sin_cos();
                    let uq = [sx * cy * cz + cx * sy * sz, cx * sy * cz - sx * cy * sz, cx * cy * sz + sx * sy * cz, cx * cy * cz - sx * sy * sz];
                    let dot: f64 = uq.iter().zip(rq.iter()).map(|(a, b)| a * b.as_f64().unwrap()).sum();
                    if dot.abs() < 1.0 - 1e-6 {
                        // Cylinder spokes aim along +Y: when tubeBetween meets an
                        // exactly antiparallel direction, three.js and the port pick
                        // different fallback axes for the same axial alignment — the
                        // residual spin about the cylinder's own axis is invisible.
                        // Exempt only when both quaternions map +Y to the same vector.
                        let apply = |q: &[f64]| -> [f64; 3] {
                            let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
                            // rotate (0,1,0) by q
                            let (vx, vy, vz) = (0.0, 1.0, 0.0);
                            let tx = 2.0 * (qy * vz - qz * vy);
                            let ty = 2.0 * (qz * vx - qx * vz);
                            let tz = 2.0 * (qx * vy - qy * vx);
                            [vx + qw * tx + qy * tz - qz * ty, vy + qw * ty + qz * tx - qx * tz, vz + qw * tz + qx * ty - qy * tx]
                        };
                        let rqv: Vec<f64> = rq.iter().map(|v| v.as_f64().unwrap()).collect();
                        let (ua, ra) = (apply(&uq), apply(&rqv));
                        let axis_diff: f64 = ua.iter().zip(ra.iter()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                        if axis_diff > 1e-6 {
                            value_diffs.push(format!("{path}: quaternion upstream {uq:?} vs rust {rq:?} (dot {dot}, axis diff {axis_diff})"));
                        }
                    }
                } else if let (Some(ur), Some(rr)) = (un.get("rotation").and_then(|r| r.as_array()).and_then(|a| a.get(1)).and_then(|v| v.as_f64()), rn.get("rotationY").and_then(|v| v.as_f64())) {
                    let diff = (ur - rr).abs();
                    if diff > 1e-6 {
                        value_diffs.push(format!("{path}: rotationY upstream {ur} vs rust {rr}"));
                    }
                }
                // Scale comparison.
                if let (Some(us), Some(rs)) = (un.get("scale").and_then(|a| a.as_array()), rn.get("scale").and_then(|a| a.as_array())) {
                    let max_d = us.iter().zip(rs.iter()).map(|(a, b)| (a.as_f64().unwrap_or(1.0) - b.as_f64().unwrap_or(1.0)).abs()).fold(0.0, f64::max);
                    if max_d > 1e-6 {
                        value_diffs.push(format!("{path}: scale upstream {us:?} vs rust {rs:?}"));
                    }
                }
                // Instanced content: count + per-instance translation.
                if let (Some(umats), Some(rinsts)) = (un.get("instanceMatrices").and_then(|m| m.as_array()), rn.get("instances").and_then(|m| m.as_array())) {
                    if umats.len() != rinsts.len() {
                        value_diffs.push(format!("{path}: instance count upstream {} vs rust {}", umats.len(), rinsts.len()));
                    } else {
                        for (i, (um, ri)) in umats.iter().zip(rinsts.iter()).enumerate() {
                            let upos: Vec<f64> = [12, 13, 14].iter().map(|k| um[*k].as_f64().unwrap_or(f64::NAN)).collect();
                            let rpos: Vec<f64> = ri["position"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
                            let max_d = upos.iter().zip(rpos.iter()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                            if max_d > 1e-6 {
                                value_diffs.push(format!("{path} instance {i}: position upstream {upos:?} vs rust {rpos:?}"));
                            }
                        }
                    }
                }
                // Material comparison.
                let um = material_name(un);
                if let Some(rm) = rn.get("material").and_then(|m| m.as_str()) {
                    if !um.is_empty() && um != rm {
                        value_diffs.push(format!("{path}: material upstream {um} vs rust {rm}"));
                    }
                }
            }
            None => only_upstream += 1,
        }
    }
    for path in rust_by_path.keys() {
        if !upstream_by_path.contains_key(path) {
            only_rust += 1;
        }
    }
    for n in rust_nodes.iter().take(8) {
        eprintln!("RS: {}", n["path"].as_str().unwrap());
    }
    eprintln!("upstream nodes: {}, rust nodes: {}, matched paths: {}, only-upstream: {}, only-rust: {}", upstream_nodes.len(), rust_nodes.len(), matched, only_upstream, only_rust);
    // Documented geometric equivalences (verified by reading both sources):
    // - BoardTower/Lid: upstream's extrude anchoring spans the same world volume
    //   as the port's vertically-centred prism + its depth/2 compensation; the
    //   z-negation in upstream's footprint mirrors a rotationally-symmetric
    //   triangle. Upstream adds a 0.03 bevel the port does not model.
    // - StopSign/Face: upstream is a flat ShapeGeometry scaled 0.86 on the node;
    //   the port pre-scales the shape and extrudes 5mm — same silhouette.
    let unexpected: Vec<&String> = value_diffs.iter().filter(|d| !opts.exemptions.iter().any(|e| d.contains(e))).collect();
    eprintln!("position diffs: {} ({} unexpected)", value_diffs.len(), unexpected.len());
    for d in unexpected.iter().take(10) {
        eprintln!("  UNEXPECTED: {d}");
    }
    // Wire check: upstream's sagWire tubes are unnamed children of UtilityPole
    // while the port names them Wire/{back,front,store}; path matching cannot
    // align them, so compare the unordered multiset of tube midpoint positions.
    if opts.wire_check {
    let up_wires: Vec<Vec<f64>> = upstream_by_path.iter().filter(|(k, _)| k.starts_with("Konbini/world/Props/UtilityPole/#"))
        .map(|(_, n)| n["position"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()).collect();
    let rs_wires: Vec<Vec<f64>> = rust_by_path.iter().filter(|(k, _)| k.contains("/Wire/"))
        .map(|(_, n)| n["position"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()).collect();
    assert_eq!(up_wires.len(), rs_wires.len(), "wire count upstream {} vs rust {}", up_wires.len(), rs_wires.len());
    let mut unmatched_rs: Vec<&Vec<f64>> = rs_wires.iter().collect();
    for uw in &up_wires {
        let idx = unmatched_rs.iter().position(|rw| uw.iter().zip(rw.iter()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max) < 1e-6);
        assert!(idx.is_some(), "upstream wire at {uw:?} has no rust counterpart");
        unmatched_rs.remove(idx.unwrap());
    }
    eprintln!("wire multiset: {} wires position-identical", up_wires.len());
    }

    if !opts.report_only {
        assert!(unexpected.is_empty(), "{} unexpected mesh diffs — see output", unexpected.len());
        assert!(matched >= opts.min_matched, "matched-path regression: {matched} < {}", opts.min_matched);
    }
    // Categorize unmatched paths for iterative mapping work.
    let mut up_only_list: Vec<&str> = upstream_by_path.keys().filter(|p| !rust_by_path.contains_key(p.as_str())).map(|p| p.as_str()).collect();
    up_only_list.sort();
    eprintln!("--- upstream-only ({}):", up_only_list.len());
    for p in up_only_list.iter().take(60) {
        eprintln!("  U: {p}");
    }
    let mut rust_only_list: Vec<&String> = rust_by_path.keys().filter(|p| !upstream_by_path.contains_key(p.as_str())).collect();
    rust_only_list.sort();
    eprintln!("--- rust-only ({}):", rust_only_list.len());
    for p in rust_only_list.iter().take(30) {
        eprintln!("  R: {p}");
    }
    // Report-only for now — the mapping is being built iteratively.
}
// ---------------------------------------------------------------------------
// World-space comparison mode: hierarchy-independent. The port flattens
// wrapper groups upstream keeps (Street, Base/Base), so path matching cannot
// align those trees; what matters semantically is where each mesh lands in
// the world. Compose TRS down both trees, match meshes greedily by world
// position within a geometry class, compare orientation/scale/params/material
// on the matches.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Quat {
    x: f64,
    y: f64,
    z: f64,
    w: f64,
}

impl Quat {
    fn identity() -> Self {
        Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }
    }
    fn mul(self, o: Quat) -> Quat {
        Quat {
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        }
    }
    fn rotate(self, v: [f64; 3]) -> [f64; 3] {
        let (qx, qy, qz, qw) = (self.x, self.y, self.z, self.w);
        let (vx, vy, vz) = (v[0], v[1], v[2]);
        let tx = 2.0 * (qy * vz - qz * vy);
        let ty = 2.0 * (qz * vx - qx * vz);
        let tz = 2.0 * (qx * vy - qy * vx);
        [vx + qw * tx + qy * tz - qz * ty, vy + qw * ty + qz * tx - qx * tz, vz + qw * tz + qx * ty - qy * tx]
    }
    fn from_euler_xyz(x: f64, y: f64, z: f64) -> Quat {
        let (sx, cx) = (x / 2.0).sin_cos();
        let (sy, cy) = (y / 2.0).sin_cos();
        let (sz, cz) = (z / 2.0).sin_cos();
        Quat {
            x: sx * cy * cz + cx * sy * sz,
            y: cx * sy * cz - sx * cy * sz,
            z: cx * cy * sz + sx * sy * cz,
            w: cx * cy * cz - sx * sy * sz,
        }
    }
    fn from_y(angle: f64) -> Quat {
        Quat { x: 0.0, y: (angle / 2.0).sin(), z: 0.0, w: (angle / 2.0).cos() }
    }
}

#[derive(Clone)]
struct WorldEntry {
    path: String,
    geom_type: String,
    world_pos: [f64; 3],
    world_rot: Quat,
    world_scale: [f64; 3],
    node: Value,
}

fn compose(parent_pos: [f64; 3], parent_rot: Quat, parent_scale: [f64; 3], local_pos: [f64; 3], local_rot: Quat, local_scale: [f64; 3]) -> ([f64; 3], Quat, [f64; 3]) {
    let scaled = [local_pos[0] * parent_scale[0], local_pos[1] * parent_scale[1], local_pos[2] * parent_scale[2]];
    let rotated = parent_rot.rotate(scaled);
    let pos = [parent_pos[0] + rotated[0], parent_pos[1] + rotated[1], parent_pos[2] + rotated[2]];
    (pos, parent_rot.mul(local_rot), [parent_scale[0] * local_scale[0], parent_scale[1] * local_scale[1], parent_scale[2] * local_scale[2]])
}

fn vec3(json: &Value) -> [f64; 3] {
    let a = json.as_array();
    match a {
        Some(arr) => [arr.first().and_then(|v| v.as_f64()).unwrap_or(0.0), arr.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0), arr.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0)],
        None => [0.0, 0.0, 0.0],
    }
}

/// Compose world transforms over the upstream flat pre-order dump. Paths encode
/// hierarchy; parents always appear before children in the dump.
fn upstream_world_entries(nodes: &[Value], strip: &str) -> Vec<WorldEntry> {
    let mut transforms: std::collections::HashMap<String, ([f64; 3], Quat, [f64; 3])> = std::collections::HashMap::new();
    let mut out = Vec::new();
    for n in nodes {
        let full_path = n["path"].as_str().unwrap().to_string();
        let path = full_path.strip_prefix(&format!("{strip}/")).unwrap_or(&full_path).to_string();
        // Mesh names contain slashes upstream ('Bumper/front'), which read as
        // phantom hierarchy levels — walk up to the nearest real ancestor.
        let mut parent_path = path.rsplit_once('/').map(|(p, _)| p).unwrap_or("").to_string();
        while !parent_path.is_empty() && !transforms.contains_key(&parent_path) {
            parent_path = parent_path.rsplit_once('/').map(|(p, _)| p).unwrap_or("").to_string();
        }
        let (pp, pr, ps) = transforms.get(&parent_path).copied().unwrap_or(([0.0; 3], Quat::identity(), [1.0; 3]));
        let lp = vec3(&n["position"]);
        let rot_arr = n["rotation"].as_array();
        let lq = match rot_arr {
            Some(a) => Quat::from_euler_xyz(
                a.first().and_then(|v| v.as_f64()).unwrap_or(0.0),
                a.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0),
                a.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0),
            ),
            None => Quat::identity(),
        };
        let ls = {
            let s = vec3(&n["scale"]);
            if s == [0.0; 3] { [1.0; 3] } else { s }
        };
        let (wp, wr, ws) = compose(pp, pr, ps, lp, lq, ls);
        transforms.insert(path.clone(), (wp, wr, ws));
        let is_mesh = n.get("geometry").is_some();
        if is_mesh {
            out.push(WorldEntry {
                path,
                geom_type: n["geometry"]["type"].as_str().unwrap_or("").to_string(),
                world_pos: wp,
                world_rot: wr,
                world_scale: ws,
                node: (*n).clone(),
            });
        }
    }
    out
}

/// Compose world transforms over the rust mesh_ir tree recursively.
fn rust_world_entries(root: &Node) -> Vec<WorldEntry> {
    let mut out = Vec::new();
    fn rec(node: &Node, path: &str, pp: [f64; 3], pr: Quat, ps: [f64; 3], out: &mut Vec<WorldEntry>) {
        let node_path = if path.is_empty() { node.name().to_string() } else { format!("{path}/{}", node.name()) };
        let identity = Placement::default();
        let (placement, scale) = match node {
            Node::Group { placement, .. } => (placement, [1.0; 3]),
            Node::Mesh { placement, scale, .. } => (placement, *scale),
            // Instanced nodes carry no placement of their own — each instance does.
            Node::Instanced { .. } => (&identity, [1.0; 3]),
        };
        let lq = placement.quaternion.map(|q| Quat { x: q[0], y: q[1], z: q[2], w: q[3] }).unwrap_or_else(|| Quat::from_y(placement.rotation_y));
        let (wp, wr, ws) = compose(pp, pr, ps, placement.position, lq, scale);
        match node {
            Node::Group { children, .. } => {
                for child in children {
                    rec(child, &node_path, wp, wr, ws, out);
                }
            }
            Node::Mesh { primitive, material, .. } => {
                out.push(WorldEntry {
                    path: node_path,
                    geom_type: primitive_json_type(primitive),
                    world_pos: wp,
                    world_rot: wr,
                    world_scale: ws,
                    node: json!({
                        "geometry": primitive_json(primitive),
                        "material": material_json(material),
                    }),
                });
            }
            Node::Instanced { primitive, material, instances, .. } => {
                // Each instance becomes its own world entry positioned at the
                // composed instance transform; instancing is a batching detail,
                // the world result is what matters.
                for (i, inst) in instances.iter().enumerate() {
                    let iq = inst.placement.quaternion.map(|q| Quat { x: q[0], y: q[1], z: q[2], w: q[3] }).unwrap_or_else(|| Quat::from_y(inst.placement.rotation_y));
                    let (ip, ir, is) = compose(wp, wr, ws, inst.placement.position, iq, inst.scale);
                    out.push(WorldEntry {
                        path: format!("{node_path}#{i}"),
                        geom_type: primitive_json_type(primitive),
                        world_pos: ip,
                        world_rot: ir,
                        world_scale: is,
                        node: json!({
                            "geometry": primitive_json(primitive),
                            "material": material_json(material),
                        }),
                    });
                }
            }
        }
    }
    rec(root, "", [0.0; 3], Quat::identity(), [1.0; 3], &mut out);
    out
}

fn primitive_json_type(p: &Primitive) -> String {
    primitive_json(p)["type"].as_str().unwrap_or("").to_string()
}

fn geom_params(node: &Value) -> Option<&serde_json::Map<String, Value>> {
    let g = &node["geometry"];
    g.get("parameters").and_then(|p| p.as_object()).or_else(|| g.get("params").and_then(|p| p.as_object()))
}

fn geom_param(node: &Value, key: &str) -> Option<f64> {
    geom_params(node).and_then(|m| m.get(key)).and_then(|v| v.as_f64())
}

fn quat_from_mat3(m: &[f64]) -> Quat {
    // Column-major mat4 elements; rotation in the upper 3x3 (columns 0..2).
    // Normalise each column to strip scale before converting.
    let col = |c: usize| {
        let (x, y, z) = (m[c * 4], m[c * 4 + 1], m[c * 4 + 2]);
        let len = (x * x + y * y + z * z).sqrt().max(1e-12);
        (x / len, y / len, z / len)
    };
    let (m00, m10, m20) = col(0);
    let (m01, m11, m21) = col(1);
    let (m02, m12, m22) = col(2);
    let trace = m00 + m11 + m22;
    if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        Quat { x: (m21 - m12) / s, y: (m02 - m20) / s, z: (m10 - m01) / s, w: s / 4.0 }
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        Quat { x: s / 4.0, y: (m01 + m10) / s, z: (m02 + m20) / s, w: (m21 - m12) / s }
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        Quat { x: (m01 + m10) / s, y: s / 4.0, z: (m12 + m21) / s, w: (m02 - m20) / s }
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        Quat { x: (m02 + m20) / s, y: (m12 + m21) / s, z: s / 4.0, w: (m10 - m01) / s }
    }
}

pub struct WorldCompareOptions {
    pub strip_prefix: &'static str,
    pub exemptions: &'static [&'static str],
    pub report_only: bool,
    /// Position tolerance in world units for the greedy match.
    pub match_tolerance: f64,
}

/// Hierarchy-independent comparison: match meshes by world position inside a
/// geometry class, then compare orientation/scale/params/material.
pub fn compare_worldspace(fixture_file: &str, rust_root: &Node, opts: &WorldCompareOptions) {
    let fixture_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(fixture_file);
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(&fixture_path).unwrap()).unwrap();
    let upstream_nodes = fixture["nodes"].as_array().unwrap();

    let mut up_entries: Vec<WorldEntry> = upstream_world_entries(upstream_nodes, opts.strip_prefix)
        .into_iter()
        .filter(|e| e.path.starts_with(&format!("{}/world", opts.strip_prefix)))
        .collect();
    // Expand instanced meshes into per-instance entries.
    let mut expanded: Vec<WorldEntry> = Vec::new();
    for e in up_entries.drain(..) {
        if let Some(mats) = e.node.get("instanceMatrices").and_then(|m| m.as_array()) {
            for (i, um) in mats.iter().enumerate() {
                let m: Vec<f64> = um.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
                let lp = [m[12], m[13], m[14]];
                let lq = quat_from_mat3(&m);
                let ls = [
                    (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt(),
                    (m[4] * m[4] + m[5] * m[5] + m[6] * m[6]).sqrt(),
                    (m[8] * m[8] + m[9] * m[9] + m[10] * m[10]).sqrt(),
                ];
                let (wp, wr, ws) = compose(e.world_pos, e.world_rot, e.world_scale, lp, lq, ls);
                expanded.push(WorldEntry {
                    path: format!("{}#inst{i}", e.path),
                    geom_type: e.geom_type.clone(),
                    world_pos: wp,
                    world_rot: wr,
                    world_scale: ws,
                    node: e.node.clone(),
                });
            }
        } else {
            expanded.push(e);
        }
    }
    let up_entries = expanded;
    let rust_entries = rust_world_entries(rust_root);

    // Greedy nearest-neighbour matching inside each geometry class.
    let mut classes: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for (i, e) in up_entries.iter().enumerate() {
        // Upstream BoxGeometry matches the port's sharp-rounded-box fallback;
        // normalise the class key.
        let key = if e.geom_type == "BoxGeometry" { "RoundedBoxGeometry".to_string() } else { e.geom_type.clone() };
        classes.entry(key).or_default().push(i);
    }
    let mut rust_classes: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for (i, e) in rust_entries.iter().enumerate() {
        rust_classes.entry(e.geom_type.clone()).or_default().push(i);
    }

    let mut matched_pairs: Vec<(usize, usize)> = Vec::new();
    let mut unmatched_up: Vec<usize> = Vec::new();
    let mut used_rust: std::collections::HashSet<usize> = std::collections::HashSet::new();
    for (class, up_idx) in &classes {
        let rust_idx = rust_classes.get(class).cloned().unwrap_or_default();
        for &ui in up_idx {
            let up = &up_entries[ui];
            // Abutting blocks emit face pieces at nearly identical positions with
            // different yaws — among position candidates prefer orientation agreement.
            let mut best: Option<(usize, f64, f64)> = None;
            for &ri in &rust_idx {
                if used_rust.contains(&ri) { continue; }
                let re = &rust_entries[ri];
                let d = up.world_pos.iter().zip(re.world_pos.iter()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                if d < opts.match_tolerance {
                    let dot = (up.world_rot.x * re.world_rot.x + up.world_rot.y * re.world_rot.y + up.world_rot.z * re.world_rot.z + up.world_rot.w * re.world_rot.w).abs();
                    let better = match best {
                        None => true,
                        Some((_, bd, bdot)) => (dot - bdot).abs() > 1e-9 && dot > bdot || ((dot - bdot).abs() <= 1e-9 && d < bd),
                    };
                    if better {
                        best = Some((ri, d, dot));
                    }
                }
            }
            if let Some((ri, _, _)) = best {
                used_rust.insert(ri);
                matched_pairs.push((ui, ri));
            } else {
                unmatched_up.push(ui);
            }
        }
    }
    let unmatched_rust: Vec<usize> = (0..rust_entries.len()).filter(|i| !used_rust.contains(i)).collect();

    // Compare matched pairs.
    let mut value_diffs: Vec<String> = Vec::new();
    for (ui, ri) in &matched_pairs {
        let (up, re) = (&up_entries[*ui], &rust_entries[*ri]);
        let label = format!("{}~{}", up.path, re.path);
        // Orientation.
        let dot = up.world_rot.x * re.world_rot.x + up.world_rot.y * re.world_rot.y + up.world_rot.z * re.world_rot.z + up.world_rot.w * re.world_rot.w;
        if dot.abs() < 1.0 - 1e-5 {
            // Same cylinder-axis exemption as the path mode.
            let apply = |q: Quat| q.rotate([0.0, 1.0, 0.0]);
            let (ua, ra) = (apply(up.world_rot), apply(re.world_rot));
            let axis_diff: f64 = ua.iter().zip(ra.iter()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            let cylindric = matches!(up.geom_type.as_str(), "CylinderGeometry" | "ConeGeometry");
            if !cylindric || axis_diff > 1e-5 {
                value_diffs.push(format!("{label}: orientation dot {dot} axis diff {axis_diff}"));
            }
        }
        // Scale.
        let sd = up.world_scale.iter().zip(re.world_scale.iter()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        if sd > 1e-5 {
            value_diffs.push(format!("{label}: scale upstream {:?} vs rust {:?}", up.world_scale, re.world_scale));
        }
        // Geometry params.
        if let (Some(uparams), Some(rparams)) = (geom_params(&up.node), geom_params(&re.node)) {
            for (key, uv) in uparams {
                // Tubes all sit at the origin so pairing inside the class is
                // arbitrary; their radii are compared as sorted multisets below.
                if up.geom_type == "TubeGeometry" { break; }
                if let Some(rv) = rparams.get(key) {
                    let du = uv.as_f64().unwrap_or(f64::NAN);
                    let dr = rv.as_f64().unwrap_or(f64::NAN);
                    if du.is_finite() && dr.is_finite() && (du - dr).abs() > 1e-6 {
                        value_diffs.push(format!("{label}: param {key} upstream {du} vs rust {dr}"));
                    }
                }
            }
        }
        // Material.
        let um = material_name(&up.node);
        let rm = re.node["material"].as_str().unwrap_or("");
        if !um.is_empty() && um != rm {
            value_diffs.push(format!("{label}: material upstream {um} vs rust {rm}"));
        }
    }

    // Tube radii as sorted multisets — pairwise matching is meaningless at the origin.
    let tube_radii = |entries: &[WorldEntry]| -> Vec<f64> {
        let mut v: Vec<f64> = entries.iter().filter(|e| e.geom_type == "TubeGeometry")
            .map(|e| geom_param(&e.node, "radius").unwrap_or(f64::NAN)).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v
    };
    let (ut, rt) = (tube_radii(&up_entries), tube_radii(&rust_entries));
    if ut.len() != rt.len() {
        value_diffs.push(format!("tube count upstream {} vs rust {}", ut.len(), rt.len()));
    } else {
        for (i, (a, b)) in ut.iter().zip(rt.iter()).enumerate() {
            if (a - b).abs() > 1e-6 {
                value_diffs.push(format!("tube radius[{i}] upstream {a} vs rust {b}"));
            }
        }
    }

    let unexpected: Vec<&String> = value_diffs.iter().filter(|d| !opts.exemptions.iter().any(|e| d.contains(e))).collect();
    eprintln!("worldspace — upstream meshes: {}, rust meshes: {}, matched: {}, only-upstream: {}, only-rust: {}", up_entries.len(), rust_entries.len(), matched_pairs.len(), unmatched_up.len(), unmatched_rust.len());
    eprintln!("value diffs: {} ({} unexpected)", value_diffs.len(), unexpected.len());
    for d in unexpected.iter().take(200) {
        eprintln!("  UNEXPECTED: {d}");
    }
    // Aggregate by leaf-name + geometry type: the raw lists are long and
    // repetitive, the shape of what is missing is the actionable information.
    let categorize = |entries: &[WorldEntry], idx: &[usize]| -> Vec<(String, usize)> {
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut first: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        for i in idx {
            let e = &entries[*i];
            let leaf = e.path.split('/').last().unwrap_or("").trim_matches(|c: char| c.is_ascii_digit() || c == '#').trim_end_matches('#').to_string();
            let key = format!("{leaf}[{}]", e.geom_type);
            *counts.entry(key.clone()).or_insert(0) += 1;
            first.entry(key).or_insert_with(|| format!("{}@{:?}", e.path, e.world_pos));
        }
        let mut v: Vec<_> = counts.into_iter().map(|(k, c)| (format!("{k} eg {}", first[&k]), c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v
    };
    eprintln!("--- unmatched upstream ({}) by leaf/type:", unmatched_up.len());
    for (k, v) in categorize(&up_entries, &unmatched_up).iter().take(20) {
        eprintln!("  U: {v} {k}");
    }
    eprintln!("--- unmatched rust ({}) by leaf/type:", unmatched_rust.len());
    for (k, v) in categorize(&rust_entries, &unmatched_rust).iter().take(20) {
        eprintln!("  R: {v} {k}");
    }
    if !opts.report_only {
        assert!(unexpected.is_empty(), "{} unexpected worldspace diffs", unexpected.len());
    }
}
