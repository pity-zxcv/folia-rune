struct Uniforms {
    resolution: vec2<f32>,
    time: f32,
    daylight: f32,
    primary: vec4<f32>,
    accent: vec4<f32>,
}

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color_type: f32,
    @location(1) intensity: f32,
    @location(2) point: vec2<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453123);
}

@vertex
fn vs(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
    );
    let corner = corners[vertex];
    let seed = f32(instance) * 123.456;
    let speed_rand = hash2(vec2<f32>(seed, 1.1));
    let size_rand = hash2(vec2<f32>(seed, 2.2));
    let y_rand = hash2(vec2<f32>(seed, 3.3));
    let x_rand = hash2(vec2<f32>(seed, 4.4));
    let blink_rand = hash2(vec2<f32>(seed, 5.5));
    let color_type = hash2(vec2<f32>(seed, 6.6));
    let aspect = uniforms.resolution.x / max(uniforms.resolution.y, 1.0);
    let speed = 0.008 + speed_rand * 0.024;
    let size = 0.0006 + 0.0032 * pow(size_rand, 3.8);
    let y = -0.45 + y_rand * 0.9;
    let margin = 0.05;
    let width = aspect + margin * 2.0;
    var x = fract(x_rand + uniforms.time * speed);
    x = x * width - (aspect * 0.5 + margin);
    let wave = sin(uniforms.time * 0.3 + y_rand * 6.283) * 0.005;
    let ndc = vec2<f32>(x / (aspect * 0.5), (y + wave) / 0.5);
    let point_size = max(2.0, size * uniforms.resolution.y * 3.5);
    let offset = corner * point_size / uniforms.resolution;
    var out: VsOut;
    out.pos = vec4<f32>(ndc + offset, 0.0, 1.0);
    out.color_type = color_type;
    out.intensity = 0.3 + 0.7 * sin(uniforms.time * (1.0 + blink_rand * 2.5) + x_rand * 6.283);
    out.point = corner * 0.5 + vec2<f32>(0.5);
    return out;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let dist = length(in.point - vec2<f32>(0.5));
    let alpha = smoothstep(0.5, 0.1, dist) * in.intensity;
    if (alpha < 0.01) {
        discard;
    }
    let base = select(uniforms.primary.rgb, uniforms.accent.rgb, in.color_type > 0.90);
    return vec4<f32>(base * alpha, alpha);
}
