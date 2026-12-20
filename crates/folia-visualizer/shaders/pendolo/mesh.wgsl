// Pendolo clockwork mesh pass, ported from pendoloClockworkWebGL.ts.
// One draw for the whole gear scene: vertices carry a part id, the per-part origin/rotation/height
// tables arrive as uniforms. The shockwave lens displaces and lights vertices it passes over.

struct Uniforms {
    resolution: vec2<f32>,
    dpr: f32,
    depth_bias: f32,
    wave_center: vec2<f32>,
    // crest radius, band width, push share, light share — all zero without a wave
    wave: vec4<f32>,
    proj_on: f32,
    _pad0: f32,
    hub: vec2<f32>,
    proj: mat3x3<f32>,
    _pad1: vec2<f32>,
    lift: vec3<f32>,
    inv_focal: f32,
    wave_color: vec3<f32>,
    wave_tint: f32,
    origins: array<vec2<f32>, 44>,
    rotations: array<f32, 44>,
    heights: array<f32, 44>,
};

// mat3x3 in a uniform buffer is three padded vec4 columns; vec2 arrays stride 16 bytes too.
// Lay the block out explicitly instead: origins/rotations/heights ride in their own storage buffer.

struct Frame {
    resolution: vec2<f32>,
    dpr: f32,
    depth_bias: f32,
    wave_center: vec2<f32>,
    // The drumhead's whole-face transform: shake/tilt translation and the kick breath's
    // scale about the hub (upstream applies one CSS transform to clockwork and lyrics alike).
    shift: vec2<f32>,
    wave: vec4<f32>,
    proj_on: f32,
    breath: f32,
    hub: vec2<f32>,
    lift: vec3<f32>,
    inv_focal: f32,
    wave_color: vec3<f32>,
    wave_tint: f32,
    // Row-major in the port: m[c*3+r] is column c row r as uploaded.
    proj: array<vec4<f32>, 3>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read> origins: array<vec2<f32>>;
@group(0) @binding(2) var<storage, read> rotations: array<f32>;
@group(0) @binding(3) var<storage, read> heights: array<f32>;

fn proj_at(col: u32, row: u32) -> f32 {
    return frame.proj[col][row];
}

fn project_dial(world: vec2<f32>, hgt: f32) -> vec3<f32> {
    let p = (world - frame.hub) * (1.0 - hgt * frame.inv_focal);
    let x = proj_at(0u, 0u) * p.x + proj_at(1u, 0u) * p.y + proj_at(2u, 0u);
    let y = proj_at(0u, 1u) * p.x + proj_at(1u, 1u) * p.y + proj_at(2u, 1u);
    let w = proj_at(0u, 2u) * p.x + proj_at(1u, 2u) * p.y + proj_at(2u, 2u);
    return vec3<f32>(x, y, w) + hgt * frame.lift;
}

const PROJECTION_NEAR: f32 = 0.02;

// Homogeneous clip straight to the GPU: the perspective division and the w <= 0 clip (behind the
// hub-view camera) are hardware. wgpu depth is 0..1: z/w = 1 - near/w is small near the camera.
fn projected_clip(h_in: vec3<f32>) -> vec4<f32> {
    let w = h_in.z;
    // Breath scales the projected offset about the hub; the shake translates in screen px.
    let h = vec3<f32>(h_in.xy * frame.breath, w);
    let px = (frame.hub * w + h.xy + frame.shift * w) * frame.dpr;
    return vec4<f32>(
        (px.x / frame.resolution.x) * 2.0 - w,
        w - (px.y / frame.resolution.y) * 2.0,
        w - PROJECTION_NEAR,
        w,
    );
}

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) light: f32,
};

@vertex
fn vs_main(
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) part: f32,
) -> VertexOut {
    var out: VertexOut;
    out.color = color;
    let id = u32(part + 0.5);
    let origin = origins[id];
    let rotation = rotations[id];
    let c = cos(rotation);
    let s = sin(rotation);
    var world = vec2<f32>(pos.x * c - pos.y * s, pos.x * s + pos.y * c) + origin;
    var light = 0.0;
    if frame.wave.y > 0.0 {
        let rel = world - frame.wave_center;
        let u = (length(rel) - (frame.wave.x - frame.wave.y)) / frame.wave.y;
        if u > 0.0 && u < 1.0 {
            var b = sin(3.14159265 * u);
            b = b * b;
            world = world + rel * (frame.wave.z * b);
            light = frame.wave.w * b;
        }
    }
    out.light = light;
    if frame.proj_on > 0.5 {
        out.position = projected_clip(project_dial(world, heights[id] - frame.depth_bias));
        return out;
    }
    let flat = frame.hub + (world - frame.hub) * frame.breath + frame.shift;
    let px = flat * frame.dpr;
    out.position = vec4<f32>(
        (px.x / frame.resolution.x) * 2.0 - 1.0,
        1.0 - (px.y / frame.resolution.y) * 2.0,
        0.0,
        1.0,
    );
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // The lens lights what it passes and tints it toward the effect colour; outside it light is 0
    // and both are exact no-ops.
    let a = min(1.0, in.color.a * (1.0 + in.light));
    let rgb = mix(in.color.rgb, frame.wave_color, min(1.0, frame.wave_tint * in.light));
    return vec4<f32>(rgb * a, a);
}
