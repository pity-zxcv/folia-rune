// Lattice lyric glow copy — the blurred piece texture tinted with the
// glow color (upstream: plain sprites in the two blurred layers, tint set
// per frame). White coverage in .a; output is the premultiplied tint.

struct GlowUniforms {
    // x, y, w, h of the quad in surface physical px.
    piece: vec4<f32>,
    // surface width, height in physical px (z/w unused).
    surface: vec4<f32>,
    // glow tint rgb + alpha (already carries the track/container alpha).
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: GlowUniforms;
@group(0) @binding(1) var glyph_texture: texture_2d<f32>;
@group(0) @binding(2) var glyph_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) index: u32) -> VertexOut {
    var positions = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let uv = positions[index];
    var out: VertexOut;
    let px = u.piece.xy + uv * u.piece.zw;
    out.position = vec4<f32>(px.x / u.surface.x * 2.0 - 1.0, 1.0 - px.y / u.surface.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn fs(in: VertexOut) -> @location(0) vec4<f32> {
    let coverage = textureSample(glyph_texture, glyph_sampler, in.uv).a * u.color.a;
    return vec4<f32>(u.color.rgb * coverage, coverage);
}
