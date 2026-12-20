// Original sonnet/sonnetGlitchFilter.ts: monochrome band tearing — coarse rows shear strongly,
// sparse fine rows shiver, torn bands brighten. Used by the mono-glitch transition and the
// 推镜裂光 beat effect.

struct Uniforms {
    input_size: vec4f,
    output_frame: vec4f,
    amount: f32,
    seed: f32,
    pad0: f32,
    pad1: f32,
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

fn hash(value: vec2f) -> f32 {
    return fract(sin(dot(value, vec2f(12.9898, 78.233))) * 43758.5453);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let frame_size = max(uniforms.output_frame.zw, vec2f(1.0, 1.0));
    let screen_y = in.uv.y * uniforms.input_size.y / frame_size.y;
    let shift_to_uv = frame_size.x * uniforms.input_size.z;
    let coarse_band = floor(screen_y * 14.0);
    let fine_band = floor(screen_y * 58.0);
    let coarse_noise = hash(vec2f(coarse_band, uniforms.seed));
    let fine_noise = hash(vec2f(fine_band + 41.0, uniforms.seed * 1.37));
    let coarse_gate = step(0.58, coarse_noise);
    let fine_gate = step(0.88, fine_noise);
    let coarse_shift = (hash(vec2f(coarse_band + 17.0, uniforms.seed)) * 2.0 - 1.0) * coarse_gate * uniforms.amount * 0.1 * shift_to_uv;
    let fine_shift = (hash(vec2f(fine_band + 73.0, uniforms.seed)) * 2.0 - 1.0) * fine_gate * uniforms.amount * 0.037 * shift_to_uv;
    let sample_uv = vec2f(clamp(in.uv.x + coarse_shift + fine_shift, 0.0, 1.0), in.uv.y);
    var color = textureSample(scene_tex, scene_sampler, sample_uv);
    let tear = (coarse_gate * (coarse_noise - 0.58) + fine_gate * 0.12) * uniforms.amount;
    color = vec4f(color.rgb * (1.0 + tear * 0.42), color.a);
    return color;
}
