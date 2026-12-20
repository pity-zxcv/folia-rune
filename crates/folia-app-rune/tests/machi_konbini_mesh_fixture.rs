//! Mesh-level fixture comparison: the konbini scene tree as built by upstream
//! (node/vitest dump with bakeStatic neutralized, konbini_tree_fixture.json)
//! against the rust mesh_ir tree. Positions, sizes, hierarchy, materials and
//! shadow flags are the semantic content of ~4k lines of scene construction;
//! parametric primitives align type-by-type.

use serde_json::{Value, json};
use folia_visualizer::styles::machi::konbini::scene::build_konbini;
use folia_visualizer::styles::machi::mesh_ir::{Node, Primitive, MaterialRef};

fn round9(v: f64) -> f64 {
    if v.abs() < 1e-12 { 0.0 } else { (v * 1e9).round() / 1e9 }
}

fn primitive_json(p: &Primitive) -> Value {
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
        other => json!({ "type": format!("{:?}", std::mem::discriminant(other)), "parameters": null }),
    }
}

fn material_json(m: &MaterialRef) -> String {
    match m {
        MaterialRef::Toon(key) => format!("konbini:{key}"),
        MaterialRef::Glow(role) => format!("machi:glow:{role}"),
        MaterialRef::ToonId(id) => format!("konbini:id{id}"),
        MaterialRef::GlowId(id) => format!("machi:glow:id{id}"),
        MaterialRef::Glass => "konbini:glass".to_string(),
        MaterialRef::Product => "konbini:product".to_string(),
        MaterialRef::Shadow => "shadow".to_string(),
    }
}

fn walk(node: &Node, path: &str, out: &mut Vec<Value>) {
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
    }
}

#[test]
fn dump_rust_tree_shape_report() {
    let assembly = build_konbini(&[], "fixture-song-seed-001");
    let mut rust_nodes = Vec::new();
    walk(&assembly.world, "", &mut rust_nodes);

    let fixture_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/machi_konbini_tree.json");
    if !fixture_path.exists() {
        eprintln!("fixture not yet generated — rust tree has {} nodes (report only)", rust_nodes.len());
        return;
    }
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
    let rust_nodes: Vec<Value> = rust_nodes.iter().map(|n| {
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
    }).collect();
    let rust_keys = key_nodes(&rust_nodes);
    let rust_by_path: std::collections::HashMap<String, &Value> = rust_keys.iter().map(|(k, i)| (k.clone(), &rust_nodes[*i])).collect();
    // The upstream scene.root is itself a group named 'Konbini' wrapping the
    // world group; the rust tree starts at the world group. Strip the wrapper.
    let stripped_upstream: Vec<Value> = upstream_nodes.iter().map(|n| {
        let mut n2 = (*n).clone();
        let p = n2["path"].as_str().unwrap();
        let stripped = p.strip_prefix("Konbini/").unwrap_or(p).to_string();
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
                if let (Some(um), Some(rm)) = (un.get("material").and_then(|m| m.as_str()), rn.get("material").and_then(|m| m.as_str())) {
                    if um != rm {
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
    let exemptions = [
        "BoardTower/Lid#0: position",
        "BoardTower/Lid#0: geometry type",
        "StopSign/Face#0: geometry type",
        "StopSign/Face#0: scale",
    ];
    let unexpected: Vec<&String> = value_diffs.iter().filter(|d| !exemptions.iter().any(|e| d.contains(e))).collect();
    eprintln!("position diffs: {} ({} unexpected)", value_diffs.len(), unexpected.len());
    for d in unexpected.iter().take(10) {
        eprintln!("  UNEXPECTED: {d}");
    }
    // Wire check: upstream's sagWire tubes are unnamed children of UtilityPole
    // while the port names them Wire/{back,front,store}; path matching cannot
    // align them, so compare the unordered multiset of tube midpoint positions.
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

    assert!(unexpected.is_empty(), "{} unexpected mesh diffs — see output", unexpected.len());
    assert!(matched >= 325, "matched-path regression: {matched} < 325");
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
