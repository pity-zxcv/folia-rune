// Separable gaussian blur for sonnet's glow layer — one pass per direction, nine taps with
// weights from the radius, matching the soft falloff of pixi's drop shadows.

struct Uniforms {
    // xy: 1 / texture size; z: blur radius in pixels; w: 1 for horizontal, 0 for vertical
    params: vec4f,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var input_tex: texture_2d<f32>;
@group(0) @binding(2) var input_sampler: sampler;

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
    let radius = uniforms.params.z;
    if radius < 0.5 {
        return textureSampleLevel(input_tex, input_sampler, in.uv, 0.0);
    }
    // A gaussian's sigma reads as roughly a third of the visual radius.
    let sigma = max(radius / 3.0, 0.8);
    let direction = vec2f(uniforms.params.w, 1.0 - uniforms.params.w);
    var acc = textureSampleLevel(input_tex, input_sampler, in.uv, 0.0);
    var weight_sum = 1.0;
    for (var tap = 1; tap <= 4; tap += 1) {
        let offset = f32(tap) * radius / 4.0;
        let weight = exp(-offset * offset / (2.0 * sigma * sigma));
        let step = direction * uniforms.params.xy * offset;
        acc += textureSampleLevel(input_tex, input_sampler, in.uv + step, 0.0) * weight;
        acc += textureSampleLevel(input_tex, input_sampler, in.uv - step, 0.0) * weight;
        weight_sum += weight * 2.0;
    }
    return acc / weight_sum;
}
