//! Every WGSL shader the rune producers load must parse and validate.

#[test]
fn lattice_lyric_sweep_validates() {
    let src = include_str!("../../folia-visualizer/shaders/lattice_lyric_sweep.wgsl");
    let module = naga::front::wgsl::parse_str(src).expect("sweep shader parses");
    let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
    validator.validate(&module).expect("sweep shader validates");
}

#[test]
fn lattice_lyric_edge_validates() {
    let src = include_str!("../../folia-visualizer/shaders/lattice_lyric_edge.wgsl");
    let module = naga::front::wgsl::parse_str(src).expect("edge shader parses");
    let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
    validator.validate(&module).expect("edge shader validates");
}

#[test]
fn lattice_lyric_glow_validates() {
    let src = include_str!("../../folia-visualizer/shaders/lattice_lyric_glow.wgsl");
    let module = naga::front::wgsl::parse_str(src).expect("glow shader parses");
    let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
    validator.validate(&module).expect("glow shader validates");
}

#[test]
fn lattice_lyric_blur_validates() {
    let src = include_str!("../../folia-visualizer/shaders/lattice_lyric_blur.wgsl");
    let module = naga::front::wgsl::parse_str(src).expect("blur shader parses");
    let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
    validator.validate(&module).expect("blur shader validates");
}

#[test]
fn lattice_lyric_composite_validates() {
    let src = include_str!("../../folia-visualizer/shaders/lattice_lyric_composite.wgsl");
    let module = naga::front::wgsl::parse_str(src).expect("composite shader parses");
    let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
    validator.validate(&module).expect("composite shader validates");
}
