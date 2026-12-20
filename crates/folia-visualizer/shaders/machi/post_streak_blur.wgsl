// Horizontal streak blur; the weights intentionally sum to 1.04 exactly as the original.

@group(0) @binding(0) var t_diffuse: texture_2d<f32>;
@group(0) @binding(1) var tex_sampler: sampler;

struct StreakBlurUniform {
    step: vec4f, // xy uv step
}
@group(0) @binding(2) var<uniform> uniforms: StreakBlurUniform;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    var sum = textureSampleLevel(t_diffuse, tex_sampler, in.uv, 0.0).rgb * 0.2;
    var weights = array<f32, 4>(0.17, 0.13, 0.08, 0.04);
    for (var i = 0u; i < 4u; i = i + 1u) {
        let offset = uniforms.step.xy * f32(i + 1u);
        sum = sum + (textureSampleLevel(t_diffuse, tex_sampler, in.uv + offset, 0.0).rgb
            + textureSampleLevel(t_diffuse, tex_sampler, in.uv - offset, 0.0).rgb) * weights[i];
    }
    return vec4f(sum, 1.0);
}
