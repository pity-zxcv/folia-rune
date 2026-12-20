// Separable Gaussian blur for machi's customized UnrealBloom mip chain.

@group(0) @binding(0) var color_texture: texture_2d<f32>;
@group(0) @binding(1) var tex_sampler: sampler;

struct BlurUniform {
    direction_invsize: vec4f, // xy direction, zw inverse target size
    params: vec4f,            // x center weight, y tap count
    taps: array<vec4f, 5>,    // x/y then z/w: offset,weight pairs, up to 10 taps
}
@group(0) @binding(2) var<uniform> uniforms: BlurUniform;

fn tap_pair(index: u32) -> vec2f {
    let packed = uniforms.taps[index / 2u];
    return select(packed.xy, packed.zw, (index % 2u) == 1u);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    var sum = textureSampleLevel(color_texture, tex_sampler, in.uv, 0.0).rgb * uniforms.params.x;
    let tap_count = u32(uniforms.params.y + 0.5);
    for (var i = 0u; i < 10u; i = i + 1u) {
        if i >= tap_count {
            break;
        }
        let tap = tap_pair(i);
        let offset = uniforms.direction_invsize.xy * uniforms.direction_invsize.zw * tap.x;
        sum = sum + (textureSampleLevel(color_texture, tex_sampler, in.uv + offset, 0.0).rgb
            + textureSampleLevel(color_texture, tex_sampler, in.uv - offset, 0.0).rgb) * tap.y;
    }
    return vec4f(sum, 1.0);
}
