// Pendolo centre dark gradient: fullscreen pass matching the Canvas2D radial stops.
// Mirrored/tilted the screen pixel traces back onto the dial plane through the inverse projection
// and the gradient turns elliptical with the dial.

struct Frame {
    center: vec2<f32>,
    radius: f32,
    gdpr: f32,
    resolution: vec2<f32>,
    proj_on: f32,
    _pad: f32,
    bg: vec3<f32>,
    alpha: f32,
    proj_inv: array<vec4<f32>, 3>,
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

// Canvas2D stops: 0→0.72, 0.35→0.52, 0.7→0.20, 1→0.
fn radial_alpha(t: f32) -> f32 {
    if t <= 0.35 {
        return mix(0.72, 0.52, t / 0.35);
    }
    if t <= 0.7 {
        return mix(0.52, 0.20, (t - 0.35) / 0.35);
    }
    return mix(0.20, 0.0, (t - 0.7) / 0.3);
}

fn proj_at(col: u32, row: u32) -> f32 {
    return frame.proj_inv[col][row];
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // u_center is measured from the top like every CSS coordinate; uv.y runs bottom-up here.
    let px = vec2<f32>(in.uv.x, 1.0 - in.uv.y) * frame.resolution;
    var dist = distance(px, frame.center);
    if frame.proj_on > 0.5 {
        let rel = (px - frame.center) / frame.gdpr;
        let qx = proj_at(0u, 0u) * rel.x + proj_at(1u, 0u) * rel.y + proj_at(2u, 0u);
        let qy = proj_at(0u, 1u) * rel.x + proj_at(1u, 1u) * rel.y + proj_at(2u, 1u);
        let qw = proj_at(0u, 2u) * rel.x + proj_at(1u, 2u) * rel.y + proj_at(2u, 2u);
        if qw <= 0.0 {
            discard;
        }
        dist = length(vec2<f32>(qx / qw, qy / qw)) * frame.gdpr;
    }
    let t = clamp(dist / max(frame.radius, 1.0), 0.0, 1.0);
    let a = radial_alpha(t) * frame.alpha;
    return vec4<f32>(frame.bg * a, a);
}
