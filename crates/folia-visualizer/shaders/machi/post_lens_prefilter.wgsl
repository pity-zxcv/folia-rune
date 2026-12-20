// Full-resolution to half-resolution DoF prefilter: 2x2 average colour while
// keeping the widest signed circle of confusion in alpha.

@group(0) @binding(0) var t_diffuse: texture_2d<f32>;
@group(0) @binding(1) var t_bloom: texture_2d<f32>;
@group(0) @binding(2) var t_streak: texture_2d<f32>;
@group(0) @binding(3) var t_depth: texture_depth_2d;
@group(0) @binding(4) var tex_sampler: sampler;

struct PrefilterUniform {
    coc0: vec4f,   // depth range, focus, focus band, focus falloff
    coc1: vec4f,   // depth CoC radius px, tilt radius px
    texel: vec4f,  // xy full-resolution texel
    streak: vec4f, // rgb tint, a strength
}
@group(0) @binding(5) var<uniform> uniforms: PrefilterUniform;

fn depth_at(uv: vec2f) -> f32 {
    let size = vec2i(textureDimensions(t_depth));
    let position = clamp(vec2i(uv * vec2f(size)), vec2i(0), size - vec2i(1));
    return textureLoad(t_depth, position, 0);
}

fn machi_coc(depth01: f32, uv_y: f32) -> f32 {
    let offset = depth01 * uniforms.coc0.x - uniforms.coc0.y;
    let coc = smoothstep_arithmetic(uniforms.coc0.z, uniforms.coc0.z + uniforms.coc0.w, abs(offset))
        * uniforms.coc1.x * select(1.0, -1.0, offset < 0.0);
    let tilt = smoothstep_arithmetic(0.2, 0.55, abs(uv_y - 0.5)) * uniforms.coc1.y;
    if abs(coc) >= tilt {
        return coc;
    }
    return tilt;
}

fn glowed(uv: vec2f) -> vec3f {
    return sanitize_hdr(textureSampleLevel(t_diffuse, tex_sampler, uv, 0.0).rgb)
        + textureSampleLevel(t_bloom, tex_sampler, uv, 0.0).rgb
        + textureSampleLevel(t_streak, tex_sampler, uv, 0.0).rgb * uniforms.streak.rgb * uniforms.streak.a;
}

fn coc_at(uv: vec2f) -> f32 {
    // Texture uv y is top-origin here while the original GLSL vUv was bottom-origin.
    // Tilt is symmetric about the centre line, so the flip changes nothing.
    return machi_coc(depth_at(uv), uv.y);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let o = uniforms.texel.xy * 0.5;
    let p0 = in.uv + vec2f(-o.x, -o.y);
    let p1 = in.uv + vec2f(o.x, -o.y);
    let p2 = in.uv + vec2f(-o.x, o.y);
    let p3 = in.uv + vec2f(o.x, o.y);
    let color = (glowed(p0) + glowed(p1) + glowed(p2) + glowed(p3)) * 0.25;
    let coc = widest_coc(
        widest_coc(coc_at(p0), coc_at(p1)),
        widest_coc(coc_at(p2), coc_at(p3))
    );
    return vec4f(color, coc);
}
