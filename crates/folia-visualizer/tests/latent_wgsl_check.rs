#[test]
fn latent_wgsl_validates() {
    let source = include_str!("../shaders/backgrounds/latent.wgsl");
    let module = wgpu::naga::front::wgsl::parse_str(source).expect("latent WGSL parses");
    let mut validator = wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::all(),
    );
    validator.validate(&module).expect("latent WGSL validates");
}
