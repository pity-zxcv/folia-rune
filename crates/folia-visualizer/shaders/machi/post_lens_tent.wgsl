// Four diagonal bilinear samples forming the small 3x3 tent that hides gather grain.

@group(0) @binding(0) var t_source: texture_2d<f32>;
@group(0) @binding(1) var tex_sampler: sampler;

struct TentUniform {
    texel: vec4f,
}
@group(0) @binding(2) var<uniform> uniforms: TentUniform;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let o = uniforms.texel.xy * 0.5;
    return (textureSampleLevel(t_source, tex_sampler, in.uv + vec2f(-o.x, -o.y), 0.0)
        + textureSampleLevel(t_source, tex_sampler, in.uv + vec2f(o.x, -o.y), 0.0)
        + textureSampleLevel(t_source, tex_sampler, in.uv + vec2f(-o.x, o.y), 0.0)
        + textureSampleLevel(t_source, tex_sampler, in.uv + vec2f(o.x, o.y), 0.0)) * 0.25;
}
