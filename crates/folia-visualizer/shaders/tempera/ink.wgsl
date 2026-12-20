// Tempera's 墨染奥行 ink layer: one fullscreen pass compositing the resting grey stain and
// the newest two drum-hit flashes. The noise texture stores a 16-bit tileable field in R/G
// and mottle in B; the ink edge is resolved per screen pixel with fwidth, so enlarging the
// small field never softens the blot contour.

struct Uniforms {
    rows: array<vec4f, 3>,
    offsets: array<vec4f, 3>,
    alphas: vec4f,
    ink: vec4f,
    // xy: viewport px, z: ink threshold, w: unused
    params: vec4f,
    // x/y/z: stain, older flash, newer flash texture layers
    textures: vec4f,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var fields: texture_2d_array<f32>;
@group(0) @binding(2) var fields_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    out.position = vec4f(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2f(x, y);
    return out;
}

fn ink_density(layer: i32, texture_index: i32, position: vec2f) -> f32 {
    let row = uniforms.rows[layer];
    let uv = vec2f(dot(row.xy, position), dot(row.zw, position)) + uniforms.offsets[layer].xy;
    let texel = textureSampleLevel(fields, fields_sampler, uv, texture_index, 0.0).rgb;
    let n = texel.r * (65280.0 / 65535.0) + texel.g * (255.0 / 65535.0);
    let edge = max(fwidth(n) * 0.75, 1e-5);
    let threshold = uniforms.params.z;
    let body = smoothstep(threshold - edge, threshold + edge, n);
    let rim = body * (1.0 - smoothstep(threshold + 0.01, threshold + 0.07, n));
    return clamp(body * (0.88 + 0.12 * texel.b) + rim * 0.3, 0.0, 1.0);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let position = in.uv * uniforms.params.xy;
    // Premultiplied "over", bottom to top: the black stain, then the older flash, then the
    // newer. The pipeline uses premultiplied-alpha blending, matching pixi's mesh output.
    var alpha = ink_density(0, i32(uniforms.textures.x + 0.5), position) * uniforms.alphas.x;
    var color = vec3f(0.0);
    var a = ink_density(1, i32(uniforms.textures.y + 0.5), position) * uniforms.alphas.y;
    color = uniforms.ink.rgb * a + color * (1.0 - a);
    alpha = a + alpha * (1.0 - a);
    a = ink_density(2, i32(uniforms.textures.z + 0.5), position) * uniforms.alphas.z;
    color = uniforms.ink.rgb * a + color * (1.0 - a);
    alpha = a + alpha * (1.0 - a);
    return vec4f(color, alpha);
}
