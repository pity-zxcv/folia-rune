// Final display copy. When the surface is an sRGB format the display-encoded input
// is converted back to linear so the hardware encoder reproduces the same bytes.

@group(0) @binding(0) var t_diffuse: texture_2d<f32>;
@group(0) @binding(1) var tex_sampler: sampler;

struct OutputUniform {
    params: vec4f, // xy texel, z output target is hardware-sRGB
}
@group(0) @binding(2) var<uniform> uniforms: OutputUniform;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let c = textureSampleLevel(t_diffuse, tex_sampler, in.uv, 0.0);
    if uniforms.params.z > 0.5 {
        return vec4f(srgb_to_linear(c.rgb), c.a);
    }
    return c;
}
