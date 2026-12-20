// Pendolo drumhead halo: the additive soft glow that grows out of the hub on each hit,
// ported from VisualizerPendolo's radial-gradient overlay. Clear inside, a soft band at
// the front, nothing at the rim — the screen it has passed is clean again at once.

struct Frame {
    center: vec2<f32>,
    radius: f32,
    opacity: f32,
    resolution: vec2<f32>,
    color: vec3<f32>,
    _pad: f32,
};

@group(0) @binding(0) var<uniform> frame: Frame;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    var pos = array<vec2<f32>, 4>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, 1.0),
    );
    var out: VertexOut;
    let p = pos[index];
    out.uv = p * 0.5 + 0.5;
    out.position = vec4<f32>(p, 0.0, 1.0);
    return out;
}

// The original's closest-side radial stops: transparent to 45%, a whisper at 65%,
// the 0.45 front at 88%, nothing at the rim — the band has no visible edge.
fn band_alpha(t: f32) -> f32 {
    if t <= 0.45 {
        return 0.0;
    }
    if t <= 0.65 {
        return mix(0.0, 0.45 * 0.15, (t - 0.45) / 0.2);
    }
    if t <= 0.88 {
        return mix(0.45 * 0.15, 0.45, (t - 0.65) / 0.23);
    }
    return mix(0.45, 0.0, (t - 0.88) / 0.12);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let px = in.uv * frame.resolution;
    let dist = distance(px, frame.center);
    if frame.radius <= 0.0 {
        return vec4<f32>(0.0);
    }
    let t = dist / frame.radius;
    let alpha = band_alpha(t) * frame.opacity;
    // Premultiplied-alpha blending with output alpha 0 is exactly additive: src.rgb + dst.rgb.
    return vec4<f32>(frame.color * alpha, 0.0);
}
