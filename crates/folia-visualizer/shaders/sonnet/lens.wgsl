// Original sonnet/sonnetLensFilter.ts: barrel/pincushion lens distortion with chromatic
// dispersion toward the edges. Full-screen post-process over the rendered scene texture.

struct Uniforms {
    // xy: texture size in pixels, zw: 1 / texture size (pixi's uInputSize).
    input_size: vec4f,
    // zw: output frame size in pixels (pixi's uOutputFrame); xy unused.
    output_frame: vec4f,
    distortion: f32,
    dispersion: f32,
    pad0: f32,
    pad1: f32,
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

fn screen_to_texture_uv(screen_uv: vec2f) -> vec2f {
    return screen_uv * uniforms.output_frame.zw * uniforms.input_size.zw;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let frame = max(uniforms.output_frame.zw, vec2f(1.0, 1.0));
    let screen_uv = in.uv * uniforms.input_size.xy / frame;
    var centered = screen_uv - 0.5;
    let aspect = uniforms.output_frame.z / max(uniforms.output_frame.w, 1.0);
    centered.x = centered.x * aspect;
    let radius_squared = dot(centered, centered);
    let curvature = uniforms.distortion * 0.32;
    let radial_scale = 1.0 - curvature * radius_squared + curvature * 0.16 * radius_squared * radius_squared;
    var lens_centered = centered * radial_scale;
    lens_centered.x = lens_centered.x / aspect;
    let lens_uv = lens_centered + 0.5;
    let radius = sqrt(radius_squared);
    var radial_direction = vec2f(0.0, 0.0);
    if radius > 0.0001 {
        radial_direction = centered / radius;
    }
    let edge_weight = smoothstep(0.12, 0.9, radius);
    var dispersion = radial_direction * uniforms.dispersion * 0.012 * edge_weight;
    dispersion.x = dispersion.x / aspect;
    let center = textureSample(scene_tex, scene_sampler, screen_to_texture_uv(lens_uv));
    let red_sample = textureSample(scene_tex, scene_sampler, screen_to_texture_uv(lens_uv + dispersion));
    let blue_sample = textureSample(scene_tex, scene_sampler, screen_to_texture_uv(lens_uv - dispersion));
    let alpha = max(center.a, max(red_sample.a, blue_sample.a));
    let core_weight = 0.84 - clamp(uniforms.dispersion, 0.0, 1.0) * 0.18;
    let core = center.rgb * core_weight;
    let separated = vec3f(red_sample.r, center.g, blue_sample.b);
    return vec4f(max(core, separated), alpha);
}
