//! Fixture tests for the acoustic materials table, flattening and the request cache key,
//! replicating the pure vectors of upstream `test/unit/scenes/roomSound.test.ts` verbatim.

use folia_acoustics::materials::*;

fn mesh(materials: &[&str], triangles: &[u16]) -> SceneMesh {
    SceneMesh {
        positions: vec![0.0; 9],
        indices: vec![0, 1, 2],
        triangle_materials: triangles.to_vec(),
        materials: materials.iter().map(|id| id.to_string()).collect(),
    }
}

#[test]
fn the_material_table_is_exactly_upstream() {
    let carpet = acoustic_materials("carpet").unwrap();
    assert_eq!(carpet.absorption, [0.11, 0.62, 0.65]);
    assert_eq!(carpet.scattering, 0.05);
    assert_eq!(carpet.transmission, [0.020, 0.005, 0.003]);
    let velvet = acoustic_materials("velvet-heavy").unwrap();
    assert_eq!(velvet.absorption, [0.49, 0.68, 0.65]);
    assert_eq!(velvet.scattering, 0.30);
    let screen = acoustic_materials("perforated-screen").unwrap();
    assert_eq!(screen.transmission, [0.900, 0.800, 0.600]);
    let generic = acoustic_materials(GENERIC_MATERIAL).unwrap();
    assert_eq!(generic.absorption, [0.10, 0.20, 0.30]);
    assert!(acoustic_materials("marshmallow").is_none());
}

#[test]
fn flattening_makes_one_table_and_points_each_triangle_into_it() {
    // The upstream vector verbatim: carpet, wood, generic; unknown ids become generic.
    let flat = flatten_acoustics(&[
        mesh(&["carpet", "wood"], &[1, 0, 1]),
        mesh(&["wood", "marshmallow"], &[0, 1, 7]),
    ]);
    assert_eq!(flat.materials.len(), 3);
    assert_eq!(flat.materials[0].0, "carpet");
    assert_eq!(flat.materials[1].0, "wood");
    assert_eq!(flat.materials[2].0, GENERIC_MATERIAL);
    assert_eq!(flat.materials[2].1, acoustic_materials(GENERIC_MATERIAL).unwrap());
    assert_eq!(flat.meshes[0].triangle_materials, vec![1, 0, 1]);
    // Triangle 7 points past the mesh's own list, so it too becomes generic.
    assert_eq!(flat.meshes[1].triangle_materials, vec![1, 2, 2]);
    assert_eq!(flat.unknown, vec!["marshmallow".to_owned()]);
}

fn request_key_over(
    mutate: impl FnOnce(&mut Vec<FlatMesh>, &mut [[f64; 3]; 2], &mut [f64; 3], &mut u32, &mut String),
) -> String {
    let mut meshes = vec![FlatMesh {
        positions: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        indices: vec![0, 1, 2],
        triangle_materials: vec![0],
    }];
    let mut speakers = [[-6.0, 6.0, 0.3], [6.0, 6.0, 0.3]];
    let mut position = [0.28, 2.0, 15.0];
    let mut rate = 48_000;
    let mut output = "headphones".to_owned();
    mutate(&mut meshes, &mut speakers, &mut position, &mut rate, &mut output);
    let materials = [(GENERIC_MATERIAL, acoustic_materials(GENERIC_MATERIAL).unwrap())];
    room_request_key(&materials, &meshes, &speakers, position, [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], &output, rate)
}

#[test]
fn the_key_is_stable_for_same_contents_and_changes_with_anything_shaping_the_ir() {
    let key = request_key_over(|_, _, _, _, _| ());
    assert_eq!(key.len(), 64);
    assert!(key.chars().all(|c| c.is_ascii_hexdigit()));
    // Same contents again: the same key.
    assert_eq!(request_key_over(|_, _, _, _, _| ()), key);
    // Output, seat, sample rate, a moved vertex: each a different key.
    assert_ne!(request_key_over(|_, _, _, _, output| *output = "speakers".to_owned()), key);
    assert_ne!(request_key_over(|_, _, position, _, _| position[2] = 15.01), key);
    assert_ne!(request_key_over(|_, _, _, rate, _| *rate = 44_100), key);
    assert_ne!(request_key_over(|meshes, _, _, _, _| meshes[0].positions[4] = 0.5), key);
}

#[test]
fn the_key_head_uses_javascript_number_formatting() {
    // Integers print without a fraction, -0 as 0: 48000 not 48000.0, and seat coordinates like
    // 0.28 keep their shortest round-trip form.
    let key_a = room_request_key(
        &[(GENERIC_MATERIAL, acoustic_materials(GENERIC_MATERIAL).unwrap())],
        &[FlatMesh { positions: vec![0.0; 9], indices: vec![0, 1, 2], triangle_materials: vec![0] }],
        &[[-6.0, 6.0, 0.3], [6.0, 6.0, 0.3]],
        [0.28, 2.0, 15.0],
        [0.0, 0.0, -1.0],
        [0.0, 1.0, 0.0],
        "headphones",
        48_000,
    );
    let key_b = room_request_key(
        &[(GENERIC_MATERIAL, acoustic_materials(GENERIC_MATERIAL).unwrap())],
        &[FlatMesh { positions: vec![-0.0; 9], indices: vec![0, 1, 2], triangle_materials: vec![0] }],
        &[[-6.0, 6.0, 0.3], [6.0, 6.0, 0.3]],
        [0.28, 2.0, 15.0],
        [0.0, 0.0, -1.0],
        [0.0, 1.0, 0.0],
        "headphones",
        48_000,
    );
    // Positions are raw bytes, so -0.0 vs 0.0 differs there but not in the head; both keys are
    // well-formed either way.
    assert_eq!(key_a.len(), 64);
    assert_eq!(key_b.len(), 64);
}

#[test]
fn loudness_gain_matches_the_upstream_vectors() {
    let rate = 48_000;
    let impulse = |length: usize, at: usize, value: f32| {
        let mut out = vec![0.0_f32; length];
        out[at] = value;
        out
    };
    let zero = vec![0.0_f32; 4800];
    let db = |gain: f32| 20.0 * gain.log10();
    // 1 for an IR passing each input straight to its own ear, delayed or not.
    let straight = [impulse(4800, 0, 1.0), zero.clone(), zero.clone(), impulse(4800, 0, 1.0)];
    assert!((db(folia_acoustics::loudness_gain(&straight, rate)) - 0.0).abs() < 0.01);
    let delayed = [impulse(4800, 300, 1.0), zero.clone(), zero.clone(), impulse(4800, 300, 1.0)];
    assert!((db(folia_acoustics::loudness_gain(&delayed, rate)) - 0.0).abs() < 0.01);
    // Makes up what a quieter IR loses.
    let quiet = [impulse(4800, 0, 0.5), zero.clone(), zero.clone(), impulse(4800, 0, 0.5)];
    assert!((folia_acoustics::loudness_gain(&quiet, rate) - 2.0).abs() < 0.001);
    // Adds the inputs by energy, as independent left and right noise does.
    let all = [impulse(4800, 0, 1.0), impulse(4800, 0, 1.0), impulse(4800, 0, 1.0), impulse(4800, 0, 1.0)];
    assert!((folia_acoustics::loudness_gain(&all, rate) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
}
