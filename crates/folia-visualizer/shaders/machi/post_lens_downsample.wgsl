// Downsample one bokeh-chain level: 2x2 colour average, widest signed CoC in alpha.

@group(0) @binding(0) var t_source: texture_2d<f32>;
@group(0) @binding(1) var tex_sampler: sampler;

struct DownsampleUniform {
    texel: vec4f, // xy source texel
}
@group(0) @binding(2) var<uniform> uniforms: DownsampleUniform;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let o = uniforms.texel.xy * 0.5;
    let s0 = textureSampleLevel(t_source, tex_sampler, in.uv + vec2f(-o.x, -o.y), 0.0);
    let s1 = textureSampleLevel(t_source, tex_sampler, in.uv + vec2f(o.x, -o.y), 0.0);
    let s2 = textureSampleLevel(t_source, tex_sampler, in.uv + vec2f(-o.x, o.y), 0.0);
    let s3 = textureSampleLevel(t_source, tex_sampler, in.uv + vec2f(o.x, o.y), 0.0);
    let coc = widest_coc(widest_coc(s0.a, s1.a), widest_coc(s2.a, s3.a));
    return vec4f((s0.rgb + s1.rgb + s2.rgb + s3.rgb) * 0.25, coc);
}
