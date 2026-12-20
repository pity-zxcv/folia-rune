//! WGSL validation: every assembled cinema shader must parse and type-check in naga.
//! Pure validation, no GPU — runs anywhere, unlike the render tests.

use folia_ui_rune::cinema_post::*;
use folia_ui_rune::cinema_shaders::*;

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
fn room_shader_validates() {
    validate("room", &room_shader());
}

#[test]
fn screen_shader_validates() {
    validate("screen", &screen_shader());
}

#[test]
fn beam_shader_validates() {
    validate("beam", &beam_shader());
}

#[test]
fn dust_shader_validates() {
    validate("dust", &dust_shader());
}

#[test]
fn glow_shader_validates() {
    validate("glow", &glow_shader());
}

#[test]
fn down_shader_validates() {
    validate("down", &down_shader());
}

#[test]
fn blur_shader_validates() {
    validate("blur", &blur_shader());
}

#[test]
fn composite_shader_validates() {
    validate("composite", &composite_shader());
}
