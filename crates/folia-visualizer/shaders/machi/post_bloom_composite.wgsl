// Weighted composite of machi's five blurred bloom mips, exactly the UnrealBloomPass
// composite: strength times the radius-mirrored factor weights, all tints white.

@group(0) @binding(0) var blur0: texture_2d<f32>;
@group(0) @binding(1) var blur1: texture_2d<f32>;
@group(0) @binding(2) var blur2: texture_2d<f32>;
@group(0) @binding(3) var blur3: texture_2d<f32>;
@group(0) @binding(4) var blur4: texture_2d<f32>;
@group(0) @binding(5) var tex_sampler: sampler;

struct CompositeUniform {
    params: vec4f, // x strength, y radius
}
@group(0) @binding(6) var<uniform> uniforms: CompositeUniform;

fn lerp_bloom_factor(factor: f32) -> f32 {
    return mix(factor, 1.2 - factor, uniforms.params.y);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let bloom = uniforms.params.x * (
        lerp_bloom_factor(1.0) * textureSampleLevel(blur0, tex_sampler, in.uv, 0.0).rgb +
        lerp_bloom_factor(0.8) * textureSampleLevel(blur1, tex_sampler, in.uv, 0.0).rgb +
        lerp_bloom_factor(0.6) * textureSampleLevel(blur2, tex_sampler, in.uv, 0.0).rgb +
        lerp_bloom_factor(0.4) * textureSampleLevel(blur3, tex_sampler, in.uv, 0.0).rgb +
        lerp_bloom_factor(0.2) * textureSampleLevel(blur4, tex_sampler, in.uv, 0.0).rgb
    );
    return vec4f(bloom, max(bloom.r, max(bloom.g, bloom.b)));
}
