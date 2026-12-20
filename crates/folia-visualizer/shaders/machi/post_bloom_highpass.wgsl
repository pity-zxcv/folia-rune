// Machi bloom bright pass: four spread samples are thresholded independently,
// matching the customized quarter-scale UnrealBloom chain.

@group(0) @binding(0) var t_diffuse: texture_2d<f32>;
@group(0) @binding(1) var tex_sampler: sampler;

struct HighPassUniform {
    params: vec4f, // x threshold, y smooth width, zw spread uv
}
@group(0) @binding(2) var<uniform> uniforms: HighPassUniform;

fn bright_at(uv: vec2f) -> vec3f {
    let texel = sanitize_hdr(textureSampleLevel(t_diffuse, tex_sampler, uv, 0.0).rgb);
    let gain = smoothstep_arithmetic(uniforms.params.x, uniforms.params.x + uniforms.params.y, luminance_rec709(texel));
    return texel * gain;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let spread = uniforms.params.zw;
    let c = (bright_at(in.uv - spread)
        + bright_at(in.uv + vec2f(spread.x, -spread.y))
        + bright_at(in.uv + vec2f(-spread.x, spread.y))
        + bright_at(in.uv + spread)) * 0.25;
    return vec4f(c, 1.0);
}
