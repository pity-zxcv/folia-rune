// Quarter-resolution bright extraction for machi's horizontal anamorphic streaks.

@group(0) @binding(0) var t_diffuse: texture_2d<f32>;
@group(0) @binding(1) var t_bloom: texture_2d<f32>;
@group(0) @binding(2) var tex_sampler: sampler;

struct StreakBrightUniform {
    params: vec4f, // xy full-resolution texel, z threshold
}
@group(0) @binding(3) var<uniform> uniforms: StreakBrightUniform;

fn bloomed(uv: vec2f) -> vec3f {
    return sanitize_hdr(textureSampleLevel(t_diffuse, tex_sampler, uv, 0.0).rgb)
        + textureSampleLevel(t_bloom, tex_sampler, uv, 0.0).rgb;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let texel = uniforms.params.xy;
    var c = bloomed(in.uv + texel * vec2f(-1.0, -1.0))
        + bloomed(in.uv + texel * vec2f(1.0, -1.0))
        + bloomed(in.uv + texel * vec2f(-1.0, 1.0))
        + bloomed(in.uv + texel * vec2f(1.0, 1.0));
    c = c * 0.25;
    let gain = smoothstep_arithmetic(uniforms.params.z, uniforms.params.z + 0.5, luminance_rec709(c));
    return vec4f(c * gain, 1.0);
}
