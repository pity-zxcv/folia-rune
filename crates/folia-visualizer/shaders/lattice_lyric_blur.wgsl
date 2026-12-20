// Separable 5-tap gaussian — pixi v8 BlurFilterPass semantics: kernelSize 5
// with GAUSSIAN_VALUES[5], sample spacing `strength` px in one direction,
// edge-clamped (uInputClamp). One pass per draw; the chain is driven
// producer-side (horizontal chain then vertical, halving schedule).

struct BlurUniforms {
    // xy = 1/texture-size, z = strength px, w = horizontal flag.
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: BlurUniforms;
@group(0) @binding(1) var input_texture: texture_2d<f32>;
@group(0) @binding(2) var input_sampler: sampler;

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
    out.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

// GAUSSIAN_VALUES[5]: center 0.250301, ±1 0.221461, ±2 0.153388.
@fragment
fn fs(in: VertexOut) -> @location(0) vec4<f32> {
    let step = vec2<f32>(u.params.z * u.params.x * u.params.w, u.params.z * u.params.y * (1.0 - u.params.w));
    var acc = textureSample(input_texture, input_sampler, in.uv) * 0.250301;
    acc += textureSample(input_texture, input_sampler, clamp(in.uv + step, vec2<f32>(0.0), vec2<f32>(1.0))) * 0.221461;
    acc += textureSample(input_texture, input_sampler, clamp(in.uv - step, vec2<f32>(0.0), vec2<f32>(1.0))) * 0.221461;
    acc += textureSample(input_texture, input_sampler, clamp(in.uv + step * 2.0, vec2<f32>(0.0), vec2<f32>(1.0))) * 0.153388;
    acc += textureSample(input_texture, input_sampler, clamp(in.uv - step * 2.0, vec2<f32>(0.0), vec2<f32>(1.0))) * 0.153388;
    return acc;
}
