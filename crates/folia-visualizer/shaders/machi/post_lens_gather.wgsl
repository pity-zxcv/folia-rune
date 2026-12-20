// Golden-angle disc gather for machi's tilt-shift bokeh. Far taps only count when
// their own circle covers this pixel and is not sharper than the centre; near taps
// count whenever their circle covers the pixel, accumulating foreground coverage.

@group(0) @binding(0) var t_source: texture_2d<f32>;
@group(0) @binding(1) var tex_sampler: sampler;

struct GatherUniform {
    texel_max: vec4f, // xy texel, z max CoC in this mip's pixels, w level scale
    params: vec4f,    // x tap count
}
@group(0) @binding(2) var<uniform> uniforms: GatherUniform;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let center = textureSampleLevel(t_source, tex_sampler, in.uv, 0.0);
    let center_coc = center.a / uniforms.texel_max.w;
    var far = vec4f(0.0);
    var near = vec4f(0.0);
    var direction = vec2f(1.0, 0.0);
    let taps = u32(uniforms.params.x + 0.5);
    let margin = 1.2;
    for (var i = 0u; i < 48u; i = i + 1u) {
        if i >= taps {
            break;
        }
        let radius = sqrt((f32(i) + 0.5) / uniforms.params.x) * uniforms.texel_max.z;
        let tap = textureSampleLevel(t_source, tex_sampler, in.uv + direction * radius * uniforms.texel_max.xy, 0.0);
        // mat2(-0.73736888, 0.67549029, -0.67549029, -0.73736888) * direction, column-major like GLSL.
        direction = vec2f(
            -0.73736888 * direction.x + -0.67549029 * direction.y,
            0.67549029 * direction.x + -0.73736888 * direction.y
        );
        let tap_coc = tap.a / uniforms.texel_max.w;
        // Background: accept only taps whose circle reaches here and are not sharper than centre.
        let far_coc = max(min(center_coc, tap_coc), 0.0);
        let far_weight = clamp((far_coc - radius + margin) / margin, 0.0, 1.0);
        // Foreground: accept all covering taps; sharp taps do not count as foreground.
        let near_weight = clamp((-tap_coc - radius + margin) / margin, 0.0, 1.0) * step(1.0, -tap_coc);
        far = far + vec4f(tap.rgb, 1.0) * far_weight;
        near = near + vec4f(tap.rgb, 1.0) * near_weight;
    }
    let far_color = select(center.rgb, far.rgb / far.a, far.a > 0.0);
    let near_color = select(center.rgb, near.rgb / near.a, near.a > 0.0);
    // Foreground coverage: a third of the disc's samples being foreground counts as full coverage.
    let near_alpha = clamp(near.a * 3.14159 / uniforms.params.x, 0.0, 1.0);
    return vec4f(mix(far_color, near_color, near_alpha), near_alpha);
}
