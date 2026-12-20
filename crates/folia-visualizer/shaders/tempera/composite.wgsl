// Tempera's final paragraph composite: samples one finished paragraph post-chain texture,
// applies the paragraph container alpha outside the filter chain, and premultiplies it for
// ordered blending over earlier paragraph images.

struct Uniforms {
    input_size: vec4f,
    output_frame: vec4f,
    alpha: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var scene_tex: texture_2d<f32>;
@group(0) @binding(2) var scene_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    out.position = vec4f(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2f(x, y);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let color = textureSample(scene_tex, scene_sampler, in.uv);
    let alpha = clamp(uniforms.alpha, 0.0, 1.0);
    return vec4f(color.rgb * alpha, color.a * alpha);
}
