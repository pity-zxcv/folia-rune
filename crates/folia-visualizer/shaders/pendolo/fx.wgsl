// Pendolo beat-FX overlay: the additive pass for lit ticks, dial rings, jewel flares and
// spark trails, ported from pendoloClockworkWebGL.ts's FX program. uv.x < -1.5 is a solid
// quad; otherwise the vertex color is a radial glow falling off as (1-|uv])^2.

struct Frame {
    resolution: vec2<f32>,
    dpr: f32,
    fx_height: f32,
    proj_on: f32,
    breath: f32,
    hub: vec2<f32>,
    shift: vec2<f32>,
    lift: vec3<f32>,
    inv_focal: f32,
    proj: array<vec4<f32>, 3>,
};

@group(0) @binding(0) var<uniform> frame: Frame;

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

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_main(
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) height: f32,
) -> VertexOut {
    var out: VertexOut;
    out.color = color;
    out.uv = uv;
    if frame.proj_on > 0.5 {
        let h_in = project_dial(pos, height * frame.fx_height);
        let w = h_in.z;
        // The drumhead transform: breath scales about the hub, the shake translates.
        let h = vec3<f32>(h_in.xy * frame.breath, w);
        let px = (frame.hub * w + h.xy + frame.shift * w) * frame.dpr;
        out.position = vec4<f32>(
            (px.x / frame.resolution.x) * 2.0 - w,
            w - (px.y / frame.resolution.y) * 2.0,
            w - PROJECTION_NEAR * 2.0,
            w,
        );
        return out;
    }
    let flat = frame.hub + (pos - frame.hub) * frame.breath + frame.shift;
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
    var a = 1.0;
    if in.uv.x > -1.5 {
        a = clamp(1.0 - length(in.uv), 0.0, 1.0);
        a = a * a;
    }
    return in.color * a;
}
