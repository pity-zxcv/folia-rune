// Cross-checks Rust `#[repr(C)]` uniform struct layouts against the WGSL structs
// that read them. The green-sentinel incident (VISUAL-PARITY-GAP.md section 16)
// happened because the Rust `Uniforms` carried a member the WGSL struct omitted:
// byte offsets computed by the two layout rule sets diverged silently and the
// shader interpreted animated position data as colors. Rust-side offset asserts
// alone cannot catch that — they only pin the Rust layout. This test computes
// the WGSL-side offsets with naga's own layouter (the same rules wgpu applies)
// and compares them member-by-member against `std::mem::offset_of!` on the real
// Rust structs.
//
// Convention: when you add or reorder a member in a uniform struct shared with
// a WGSL shader, extend the matching table below in the same commit.

use naga::front::wgsl;
use naga::proc::Layouter;
use std::collections::HashMap;

/// Parse one WGSL source and return `(member name, byte offset)` for every
/// member of the named struct, using naga's layouter with wgpu's address-space
/// rules.
fn wgsl_member_offsets(source: &str, struct_name: &str) -> Vec<(String, u32)> {
    let module = wgsl::parse_str(source).expect("WGSL parses");
    let mut layouter = Layouter::default();
    layouter.update(module.to_ctx()).expect("layouter resolves");
    for (handle, ty) in module.types.iter() {
        if ty.name.as_deref() != Some(struct_name) {
            continue;
        }
        if let naga::TypeInner::Struct { members, .. } = &ty.inner {
            let _ = layouter[handle];
            return members
                .iter()
                .map(|member| {
                    (
                        member.name.clone().unwrap_or_default(),
                        member.offset,
                    )
                })
                .collect();
        }
    }
    panic!("struct {struct_name} not found in WGSL source");
}

fn assert_parity(
    shader: &str,
    struct_name: &str,
    rust_members: &[(&str, u32)],
    wgsl: &str,
) {
    let wgsl_members = wgsl_member_offsets(wgsl, struct_name);
    let wgsl_map: HashMap<&str, u32> = wgsl_members
        .iter()
        .map(|(name, offset)| (name.as_str(), *offset))
        .collect();
    let mut failures = Vec::new();
    for (name, rust_offset) in rust_members {
        if name.starts_with("_pad") {
            continue;
        }
        match wgsl_map.get(name) {
            None => failures.push(format!("member `{name}` missing from WGSL struct")),
            Some(wgsl_offset) if wgsl_offset != rust_offset => failures.push(format!(
                "member `{name}` at byte {wgsl_offset} in WGSL but byte {rust_offset} in Rust"
            )),
            _ => {}
        }
    }
    let rust_names: Vec<&str> = rust_members
        .iter()
        .map(|(n, _)| *n)
        .filter(|n| !n.starts_with("_pad"))
        .collect();
    for (name, _) in &wgsl_members {
        if name.starts_with("_pad") || name.starts_with("pad") {
            continue;
        }
        if !rust_names.contains(&name.as_str()) {
            failures.push(format!("member `{name}` missing from Rust struct"));
        }
    }
    assert!(
        failures.is_empty(),
        "uniform layout mismatch in {shader}::{struct_name}:\n  {}",
        failures.join("\n  ")
    );
}

#[test]
fn latent_uniforms_match_wgsl() {
    use folia_visualizer::LatentUniforms as U;
    assert_parity(
        "latent.wgsl",
        "Uniforms",
        &[
            ("resolution", std::mem::offset_of!(U, resolution) as u32),
            ("pixel_ratio", std::mem::offset_of!(U, pixel_ratio) as u32),
            ("mesh_time", std::mem::offset_of!(U, mesh_time) as u32),
            ("dither_time", std::mem::offset_of!(U, dither_time) as u32),
            ("distortion", std::mem::offset_of!(U, distortion) as u32),
            ("swirl", std::mem::offset_of!(U, swirl) as u32),
            ("dither_size", std::mem::offset_of!(U, dither_size) as u32),
            ("dither_opacity", std::mem::offset_of!(U, dither_opacity) as u32),
            ("show_mesh", std::mem::offset_of!(U, show_mesh) as u32),
            ("show_dither", std::mem::offset_of!(U, show_dither) as u32),
            ("overlay", std::mem::offset_of!(U, overlay) as u32),
            ("mesh_scale", std::mem::offset_of!(U, mesh_scale) as u32),
            ("dither_scale", std::mem::offset_of!(U, dither_scale) as u32),
            ("saturate", std::mem::offset_of!(U, saturate) as u32),
            ("brightness", std::mem::offset_of!(U, brightness) as u32),
            ("mesh_spots", std::mem::offset_of!(U, mesh_spots) as u32),
            ("dither_back", std::mem::offset_of!(U, dither_back) as u32),
            ("dither_front", std::mem::offset_of!(U, dither_front) as u32),
            ("overlay_color", std::mem::offset_of!(U, overlay_color) as u32),
            ("mesh", std::mem::offset_of!(U, mesh) as u32),
        ],
        include_str!("../shaders/backgrounds/latent.wgsl"),
    );
}

#[test]
fn monet_uniforms_match_wgsl() {
    // monet is vec4-only on both sides; the Rust struct is private to
    // image_background.rs, so the check is expressed as the layout the struct
    // must have (six consecutive vec4 slots). The sequence equality is the
    // contract; any member addition must update both sides together.
    let wgsl_members = wgsl_member_offsets(
        include_str!("../shaders/backgrounds/monet.wgsl"),
        "Uniforms",
    );
    let names: Vec<&str> = wgsl_members.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        ["size", "drift", "background", "primary", "accent", "placement"],
        "monet WGSL member order changed — update the Rust struct in image_background.rs to match"
    );
    for (index, (_, offset)) in wgsl_members.iter().enumerate() {
        assert_eq!(*offset, (index * 16) as u32, "monet WGSL members must stay packed vec4 slots");
    }
}

#[test]
fn sora_stars_uniforms_match_wgsl() {
    // sora mixes vec2/scalars before the vec4s — the exact class of layout
    // where Rust and WGSL padding rules can diverge. Offsets must be
    // resolution=0, time=8, daylight=12, primary=16, accent=32.
    let wgsl_members = wgsl_member_offsets(
        include_str!("../shaders/backgrounds/sora-stars.wgsl"),
        "Uniforms",
    );
    let expected: HashMap<&str, u32> = [
        ("resolution", 0),
        ("time", 8),
        ("daylight", 12),
        ("primary", 16),
        ("accent", 32),
    ]
    .into_iter()
    .collect();
    for (name, offset) in &wgsl_members {
        assert_eq!(
            Some(offset),
            expected.get(name.as_str()),
            "sora-stars member `{name}` WGSL offset diverges from the Rust layout in sora_producer.rs"
        );
    }
}

#[test]
fn cinema_uniforms_match_wgsl() {
    // Cinema is vec4-only plus vec4 arrays — inherently robust, but member
    // order is still the contract with cinema/frame.rs.
    let wgsl_members = wgsl_member_offsets(
        include_str!("../shaders/cinema/uniforms.wgsl"),
        "Cinema",
    );
    let names: Vec<&str> = wgsl_members.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "eye_time", "right_tan", "up_tan", "forward_near", "render", "lamp", "atmosphere",
            "cove", "motion", "curtains", "post", "light_cover", "reel", "output",
            "reel_light_a", "reel_light_b",
        ],
        "cinema WGSL member order changed — update cinema/frame.rs to match"
    );
}
