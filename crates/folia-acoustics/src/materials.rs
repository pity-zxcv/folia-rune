//! `services/sceneSound/acousticMaterials.ts` and the pure half of `roomIr.ts` verbatim: the
//! built-in acoustic material table, the flattening of a scene's per-mesh material ids into the
//! one table a RoomRequest carries, and the request's cache key.

use std::collections::BTreeSet;

/// What a mesh gets when it names a material the table does not have. Steam Audio's own
/// "generic" preset.
pub const GENERIC_MATERIAL: &str = "generic";

/// `acousticsTypes.ts`: changing the IR's algorithm or format bumps this and old cache dies.
pub const ROOM_FORMAT: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AcousticMaterialRow {
    /// Absorbed energy at Steam Audio's three bands (about 400 Hz, 2.5 kHz, 15 kHz), 0..1.
    pub absorption: [f64; 3],
    pub scattering: f64,
    pub transmission: [f64; 3],
}

const fn material(row: [f64; 7]) -> AcousticMaterialRow {
    AcousticMaterialRow {
        absorption: [row[0], row[1], row[2]],
        scattering: row[3],
        transmission: [row[4], row[5], row[6]],
    }
}

/// The built-in acoustic material table (scene-engine-design.md 4.5). Values: published
/// octave-band absorption, 400 Hz interpolated on a log scale between 250 and 500 Hz, 2.5 kHz
/// between 2 and 4 kHz, 15 kHz taking the 4 kHz value; scattering and transmission from Steam
/// Audio's presets for similar surfaces.
pub fn acoustic_materials(id: &str) -> Option<AcousticMaterialRow> {
    Some(match id {
        GENERIC_MATERIAL => material([0.10, 0.20, 0.30, 0.05, 0.100, 0.050, 0.030]),
        // heavy carpet glued to concrete
        "carpet" => material([0.11, 0.62, 0.65, 0.05, 0.020, 0.005, 0.003]),
        // Steam Audio preset
        "plaster" => material([0.12, 0.06, 0.04, 0.05, 0.056, 0.056, 0.004]),
        // stage floor, two layers of 27 mm over air space
        "wood" => material([0.06, 0.06, 0.06, 0.05, 0.070, 0.014, 0.005]),
        // velour 610 g/m2 draped to half area
        "velvet-heavy" => material([0.49, 0.68, 0.65, 0.30, 0.100, 0.050, 0.030]),
        // heavily upholstered seats, empty, per m2 of seating
        "seat-upholstered" => material([0.79, 0.83, 0.81, 0.60, 0.050, 0.020, 0.010]),
        // Derived, not measured: a microperforated screen passes about 80/70/40 % of the energy
        // at these bands into the absorbent wall behind it.
        "perforated-screen" => material([0.64, 0.70, 0.38, 0.10, 0.900, 0.800, 0.600]),
        // 50 mm fabric-wrapped mineral wool (ASTM type A)
        "wall-absorber" => material([0.81, 0.99, 0.99, 0.10, 0.050, 0.020, 0.010]),
        // mineral fibre tile, NRC 0.80
        "ceiling-absorber" => material([0.66, 0.94, 0.95, 0.10, 0.050, 0.020, 0.010]),
        // smooth plaster on masonry, painted
        "ceiling-painted" => material([0.02, 0.04, 0.05, 0.05, 0.056, 0.056, 0.004]),
        _ => return None,
    })
}

/// A scene mesh as the scene hands it over: flat f32 positions, flat u32 indices, per-triangle
/// indices into this mesh's own material-name list.
#[derive(Debug, Clone)]
pub struct SceneMesh {
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
    pub triangle_materials: Vec<u16>,
    pub materials: Vec<String>,
}

/// A mesh flattened into the shared table: triangle materials point into the one request table.
#[derive(Debug, Clone)]
pub struct FlatMesh {
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
    pub triangle_materials: Vec<u16>,
}

#[derive(Debug, Clone)]
pub struct FlattenedAcoustics {
    pub meshes: Vec<FlatMesh>,
    pub materials: Vec<(&'static str, AcousticMaterialRow)>,
    /// Names that were replaced by `generic` because the table does not have them.
    pub unknown: Vec<String>,
}

/// `flattenAcoustics` verbatim: turns each mesh's own material list into one shared table. A
/// material id the table does not have, or a triangle pointing past its mesh's list, becomes
/// `generic`; `unknown` names what was replaced.
pub fn flatten_acoustics(meshes: &[SceneMesh]) -> FlattenedAcoustics {
    let mut ids: Vec<(&'static str, AcousticMaterialRow)> = Vec::new();
    let mut unknown = BTreeSet::new();
    // The ids are interned so the table can carry &'static str; only table names or "generic"
    // ever land here, all of which are static.
    let known_id = |id: &str| -> &'static str {
        for name in [
            GENERIC_MATERIAL,
            "carpet",
            "plaster",
            "wood",
            "velvet-heavy",
            "seat-upholstered",
            "perforated-screen",
            "wall-absorber",
            "ceiling-absorber",
            "ceiling-painted",
        ] {
            if name == id {
                return name;
            }
        }
        GENERIC_MATERIAL
    };
    let mut index_of = |id: &str, ids: &mut Vec<(&'static str, AcousticMaterialRow)>| -> usize {
        let known = if acoustic_materials(id).is_some() { known_id(id) } else { GENERIC_MATERIAL };
        if known != id {
            unknown.insert(id.to_owned());
        }
        if let Some(at) = ids.iter().position(|(existing, _)| *existing == known) {
            return at;
        }
        let row = acoustic_materials(known).unwrap_or(AcousticMaterialRow {
            absorption: [0.10, 0.20, 0.30],
            scattering: 0.05,
            transmission: [0.100, 0.050, 0.030],
        });
        ids.push((known, row));
        ids.len() - 1
    };
    let mut flat_meshes = Vec::with_capacity(meshes.len());
    for mesh in meshes {
        let local: Vec<usize> = mesh.materials.iter().map(|id| index_of(id, &mut ids)).collect();
        let triangle_materials = mesh
            .triangle_materials
            .iter()
            .map(|entry| local.get(*entry as usize).copied().unwrap_or_else(|| index_of(GENERIC_MATERIAL, &mut ids)) as u16)
            .collect();
        flat_meshes.push(FlatMesh {
            positions: mesh.positions.clone(),
            indices: mesh.indices.clone(),
            triangle_materials,
        });
    }
    FlattenedAcoustics {
        meshes: flat_meshes,
        materials: ids,
        unknown: unknown.into_iter().collect(),
    }
}

/// `roomIr.ts` `roomRequestKey`: SHA-256 over everything that shapes the IR, and ROOM_FORMAT.
/// The head is the JSON of the metadata; each mesh's raw little-endian bytes follow, so the
/// arrays cannot run into one another. Numbers are formatted as JavaScript's JSON does (shortest
/// round-trip, integers without a fraction, `-0` as `0`).
pub fn room_request_key(
    materials: &[(&str, AcousticMaterialRow)],
    meshes: &[FlatMesh],
    speakers: &[[f64; 3]; 2],
    listener_position: [f64; 3],
    listener_forward: [f64; 3],
    listener_up: [f64; 3],
    output: &str,
    sample_rate: u32,
) -> String {
    let vec3 = |v: [f64; 3]| -> String {
        format!("[{},{},{}]", js_number(v[0]), js_number(v[1]), js_number(v[2]))
    };
    let materials_json = materials
        .iter()
        .map(|(_, row)| {
            format!(
                "{{\"absorption\":{},\"scattering\":{},\"transmission\":{}}}",
                vec3(row.absorption),
                js_number(row.scattering),
                vec3(row.transmission)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let meshes_json = meshes
        .iter()
        .map(|mesh| format!("[{},{},{}]", mesh.positions.len(), mesh.indices.len(), mesh.triangle_materials.len()))
        .collect::<Vec<_>>()
        .join(",");
    let head = format!(
        "{{\"format\":{ROOM_FORMAT},\"materials\":[{materials_json}],\"speakers\":[{},{}],\"listener\":{{\"position\":{},\"forward\":{},\"up\":{}}},\"output\":\"{output}\",\"sampleRate\":{sample_rate},\"meshes\":[{meshes_json}]}}",
        vec3(speakers[0]),
        vec3(speakers[1]),
        vec3(listener_position),
        vec3(listener_forward),
        vec3(listener_up),
    );
    let mut all = head.into_bytes();
    for mesh in meshes {
        for value in &mesh.positions {
            all.extend_from_slice(&value.to_le_bytes());
        }
        for value in &mesh.indices {
            all.extend_from_slice(&value.to_le_bytes());
        }
        for value in &mesh.triangle_materials {
            all.extend_from_slice(&value.to_le_bytes());
        }
    }
    let digest = ring::digest::digest(&ring::digest::SHA256, &all);
    digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// JavaScript's JSON number formatting for the values this data takes: shortest round-trip,
/// integers without a fraction part, `-0` as `0`.
fn js_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    format!("{value}")
}
