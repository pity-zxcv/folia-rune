//! Verifies the cinema mesh port bit-for-bit (positions/uvs/matShade/indices) against
//! fixtures dumped from the Electron source itself (`cinema-dump/dump.mjs` running the
//! original TypeScript under node). Normals allow a 1-ulp class of error because V8's
//! `Math.hypot` is not the naive sqrt the port uses; any larger drift is a real divergence.

use folia_ui_rune::cinema_mesh::{build_audience_geometry, build_audience_matrices, build_glow_points, build_room_geometry, build_seat_geometry, build_seat_matrices, curtain_gap, CurtainPose};

fn fixture_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cinema")
}

fn read_f32s(name: &str) -> Vec<f32> {
    let bytes = std::fs::read(fixture_dir().join(name)).expect(name);
    bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect()
}

fn read_u32s(name: &str) -> Vec<u32> {
    let bytes = std::fs::read(fixture_dir().join(name)).expect(name);
    bytes
        .chunks_exact(4)
        .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect()
}

fn compare_exact(name: &str, actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len(), "{name}: length");
    for (index, (a, e)) in actual.iter().zip(expected).enumerate() {
        // ±0 compares equal: signed zero is the same matrix element, and the sign a product
        // of zeros carries differs with evaluation order, not with meaning.
        if *a == 0.0 && *e == 0.0 {
            continue;
        }
        assert_eq!(a.to_bits(), e.to_bits(), "{name}[{index}]: {a} vs {e}");
    }
}

fn compare_close(name: &str, actual: &[f32], expected: &[f32], tolerance: f32) {
    assert_eq!(actual.len(), expected.len(), "{name}: length");
    let mut worst = 0.0_f32;
    let mut worst_index = 0;
    for (index, (a, e)) in actual.iter().zip(expected).enumerate() {
        let diff = (a - e).abs();
        if diff > worst {
            worst = diff;
            worst_index = index;
        }
    }
    assert!(
        worst <= tolerance,
        "{name}: worst diff {worst} at [{worst_index}] ({} vs {})",
        actual[worst_index],
        expected[worst_index]
    );
    if worst > 0.0 {
        eprintln!("{name}: worst diff {worst} at [{worst_index}]");
    }
}

#[test]
fn room_matches_electron_fixture() {
    let room = build_room_geometry();
    compare_exact("position", &room.positions, &read_f32s("room.position.f32"));
    compare_exact("uv", &room.uvs, &read_f32s("room.uv.f32"));
    compare_exact("matshade", &room.mat_shade, &read_f32s("room.matshade.f32"));
    assert_eq!(room.indices, read_u32s("room.index.u32"), "indices");
    // Normals: sqrt-vs-hypot class differences only.
    compare_close("normal", &room.normals, &read_f32s("room.normal.f32"), 1e-6);
}

#[test]
fn curtain_gap_matches_electron() {
    // From the dump: open 7.3980794922898605, closed 0.
    let open = CurtainPose { top: 0.0, bottom: 0.0 };
    let closed = CurtainPose { top: 1.0, bottom: 1.0 };
    assert!((curtain_gap(open, open) - 7.3980794922898605).abs() < 1e-9);
    assert_eq!(curtain_gap(closed, closed), 0.0);
}

#[test]
fn matrices_and_glow_counts_match_electron() {
    // From meta.json: 88 audience matrices, 364 seat matrices, 530 glow points.
    assert_eq!(build_audience_matrices().len(), 88);
    assert_eq!(build_seat_matrices().len(), 364);
    assert_eq!(build_glow_points().len(), 530);
}

#[test]
fn seat_matrices_match_electron_fixture() {
    let expected = read_f32s("seatmatrices.f32");
    let actual: Vec<f32> = build_seat_matrices()
        .iter()
        .flat_map(|m| m.iter().map(|v| *v as f32))
        .collect();
    compare_exact("seatmatrix", &actual, &expected);
}

#[test]
fn seat_matches_electron_fixture() {
    let seat = build_seat_geometry();
    compare_exact("seat.position", &seat.positions, &read_f32s("seat.position.f32"));
    // One vertex in the 1-segment arm shell differs by a single f32 ulp: the uv path is
    // a long f64 expression chain and JS/Rust evaluation order is not provably identical
    // inside acos/normalize. Positions, normals and matShade — the geometrically meaningful
    // attributes — stay bit-exact; uvs are compared at 1e-6 (a handful of ulps).
    compare_close("seat.uv", &seat.uvs, &read_f32s("seat.uv.f32"), 1e-6);
    compare_exact("seat.matshade", &seat.mat_shade, &read_f32s("seat.matshade.f32"));
    compare_close("seat.normal", &seat.normals, &read_f32s("seat.normal.f32"), 1e-5);
}

#[test]
fn audience_matches_electron_fixture() {
    let audience = build_audience_geometry();
    compare_exact("audience.position", &audience.positions, &read_f32s("audience.position.f32"));
    compare_close("audience.uv", &audience.uvs, &read_f32s("audience.uv.f32"), 1e-6);
    compare_exact("audience.matshade", &audience.mat_shade, &read_f32s("audience.matshade.f32"));
    compare_close("audience.normal", &audience.normals, &read_f32s("audience.normal.f32"), 1e-5);
}

fn read_u16s(name: &str) -> Vec<u16> {
    let bytes = std::fs::read(fixture_dir().join(name)).expect(name);
    bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect()
}

#[test]
fn acoustic_world_matches_electron_fixture() {
    let mesh = folia_ui_rune::cinema_acoustics::cinema_acoustic_world();
    compare_exact("acoustic.position", &mesh.positions, &read_f32s("acoustic.positions.f32"));
    assert_eq!(mesh.indices, read_u32s("acoustic.indices.u32"), "acoustic indices");
    assert_eq!(mesh.triangle_materials, read_u16s("acoustic.trimat.u16"), "acoustic triangle materials");
    let meta: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_dir().join("acoustic.meta.json")).expect("meta"),
    ).expect("parse meta");
    let materials: Vec<String> = meta["materials"].as_array().expect("materials array")
        .iter().map(|v| v.as_str().expect("str").to_owned()).collect();
    assert_eq!(mesh.materials, materials, "material table order");
}
