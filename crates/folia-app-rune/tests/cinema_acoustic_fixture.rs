//! Golden test: the cinema acoustic world (the hall as the sound hears it) baked into
//! assets/cinema/acoustics.bin, compared against the Electron original's cinemaAcousticWorld()
//! run under node. Positions exact at f32/f64 tolerance; indices/materials exact.

use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    materials: Vec<String>,
    positions: Vec<f64>,
    indices: Vec<u32>,
    #[serde(rename = "triangleMaterials")]
    triangle_materials: Vec<u16>,
    speakers: serde_json::Value,
}

#[test]
fn cinema_acoustic_world_matches_electron() {
    let fixture: Fixture =
        serde_json::from_str(include_str!("fixtures/cinema_acoustic_world.json")).expect("fixture parses");
    let world = folia_visualizer::cinema::acoustic_world().expect("world decodes");
    let mesh = &world.meshes[0];
    let mut errors = Vec::new();
    if mesh.positions.len() * 3 != fixture.positions.len() {
        errors.push(format!("positions {} vs {}", mesh.positions.len() * 3, fixture.positions.len()));
    } else {
        for (i, p) in mesh.positions.iter().enumerate() {
            for ch in 0..3 {
                let want = fixture.positions[i * 3 + ch];
                let got = p[ch] as f64;
                if (got - want).abs() > 1e-4 * want.abs().max(1.0) {
                    errors.push(format!("v{i}c{ch}: {got} vs {want}"));
                    break;
                }
            }
            if errors.len() > 20 {
                break;
            }
        }
    }
    let tri_count = mesh.triangles.len() * 3;
    if tri_count != fixture.indices.len() {
        errors.push(format!("indices {tri_count} vs {}", fixture.indices.len()));
    } else {
        for (t, tri) in mesh.triangles.iter().enumerate() {
            for ch in 0..3 {
                if tri[ch] != fixture.indices[t * 3 + ch] {
                    errors.push(format!("tri{t}c{ch}: {} vs {}", tri[ch], fixture.indices[t * 3 + ch]));
                    break;
                }
            }
            if errors.len() > 20 {
                break;
            }
        }
    }
    if mesh.triangle_materials != fixture.triangle_materials {
        errors.push(format!(
            "triangle materials differ (len {} vs {})",
            mesh.triangle_materials.len(),
            fixture.triangle_materials.len()
        ));
    }
    if !errors.is_empty() {
        panic!("{} divergences:\n{}", errors.len(), errors.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
    }
}
