//! WGSL validation of the lattice lyric scene shaders (sweep + edge fade).

fn validate(name: &str, source: &str) {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{name} parse error:\n{}", e.emit_to_string(source)));
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    validator
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name} validation error: {e:?}"));
}

#[test]
fn sweep_shader_validates() {
    validate("lattice_lyric_sweep", include_str!("../../folia-visualizer/shaders/lattice_lyric_sweep.wgsl"));
}

#[test]
fn edge_shader_validates() {
    validate("lattice_lyric_edge", include_str!("../../folia-visualizer/shaders/lattice_lyric_edge.wgsl"));
}
