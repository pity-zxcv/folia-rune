// Original sonnet/sonnetPrintFilters.ts: the three print passes, merged into one file as three
// entry points — rgb-shift separation, halftone dot screening per channel, edge vignette.
// Each is its own render pass sharing the same uniform layout.

struct Uniforms {
    input_size: vec4f,
    output_frame: vec4f,
    amount: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var scene_tex: texture_2d<f32>;
@group(0) @binding(2) var scene_sampler: sampler;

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

// --- rgb shift: red and blue channels pulled apart diagonally ---
@fragment
fn fs_rgb_shift(in: VertexOutput) -> @location(0) vec4f {
    let offset = vec2f(0.9063, 0.4226) * uniforms.amount * 3.0 * uniforms.input_size.zw;
    let red_sample = textureSample(scene_tex, scene_sampler, in.uv + offset);
    let center = textureSample(scene_tex, scene_sampler, in.uv);
    let blue_sample = textureSample(scene_tex, scene_sampler, in.uv - offset);
    let alpha = max(center.a, max(red_sample.a, blue_sample.a));
    let core_weight = 0.84 - clamp(uniforms.amount, 0.0, 1.0) * 0.18;
    let core = center.rgb * core_weight;
    let separated = vec3f(red_sample.r, center.g, blue_sample.b);
    return vec4f(max(core, separated), alpha);
}

// --- halftone: each channel screened at its own angle, AM-printing style ---
fn dot_screen(frag_coord: vec2f, angle: f32, value: f32, cell_size: f32, edge: f32) -> f32 {
    let c = cos(angle);
    let s = sin(angle);
    let rotated = mat2x2f(c, s, -s, c) * frag_coord;
    let dist = length(fract(rotated / cell_size) - 0.5) * cell_size;
    let radius = sqrt(clamp(value, 0.0, 1.0)) * cell_size * 0.62;
    return 1.0 - smoothstep(radius - edge, radius + edge, dist);
}

@fragment
fn fs_halftone(in: VertexOutput) -> @location(0) vec4f {
    var color = textureSample(scene_tex, scene_sampler, in.uv);
    if color.a > 0.0 {
        color = vec4f(color.rgb / color.a, color.a);
    }
    // The original divides gl_FragCoord by the pixel density; our render target is 1:1 with
    // the frame, so cssCoord is just the fragment position in pixels.
    let css_coord = in.uv * uniforms.input_size.xy;
    let edge = 1.2;
    let cell_size = 5.0;
    let screened = vec3f(
        dot_screen(css_coord, radians(15.0), color.r, cell_size, edge),
        dot_screen(css_coord, radians(75.0), color.g, cell_size, edge),
        dot_screen(css_coord, radians(0.0), color.b, cell_size, edge),
    );
    var rgb = mix(color.rgb, screened, uniforms.amount);
    rgb = rgb * color.a;
    return vec4f(rgb, color.a);
}

// --- vignette: darken toward the corners ---
@fragment
fn fs_vignette(in: VertexOutput) -> @location(0) vec4f {
    let color = textureSample(scene_tex, scene_sampler, in.uv);
    let frame = max(uniforms.output_frame.zw, vec2f(1.0, 1.0));
    let screen_uv = in.uv * uniforms.input_size.xy / frame;
    var centered = screen_uv - 0.5;
    centered.x = centered.x * uniforms.output_frame.z / max(uniforms.output_frame.w, 1.0);
    let vignette = clamp(smoothstep(0.52, 1.08, length(centered)) * uniforms.amount * 0.6, 0.0, 1.0);
    return mix(color, vec4f(0.0, 0.0, 0.0, 1.0), vignette);
}
