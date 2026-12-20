// Pendolo cover quad, ported from pendoloClockworkWebGL.ts's COVER_VERT/COVER_FRAG: the album
// art on the watch face, circular-cropped by discard, projected through the dial homography.

struct Frame {
    resolution: vec2<f32>,
    dpr: f32,
    proj_on: f32,
    opacity: f32,
    _pad: f32,
    hub: vec2<f32>,
    lift: vec3<f32>,
    inv_focal: f32,
    proj: array<vec4<f32>, 3>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var cover_tex: texture_2d<f32>;
@group(0) @binding(2) var cover_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

const PROJECTION_NEAR: f32 = 0.02;

@vertex
fn vs_main(
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
) -> VertexOut {
    var out: VertexOut;
    out.uv = uv;
    if frame.proj_on > 0.5 {
        // Height 0: the cover lies on the dial plane itself.
        let p = pos - frame.hub;
        let x = frame.proj[0][0] * p.x + frame.proj[1][0] * p.y + frame.proj[2][0];
        let y = frame.proj[0][1] * p.x + frame.proj[1][1] * p.y + frame.proj[2][1];
        let w = frame.proj[0][2] * p.x + frame.proj[1][2] * p.y + frame.proj[2][2];
        let px = (frame.hub * w + vec2<f32>(x, y)) * frame.dpr;
        out.position = vec4<f32>(
            (px.x / frame.resolution.x) * 2.0 - w,
            w - (px.y / frame.resolution.y) * 2.0,
            w - PROJECTION_NEAR,
            w,
        );
        return out;
    }
    let px = pos * frame.dpr;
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
    let c = in.uv * 2.0 - 1.0;
    if dot(c, c) > 1.0 {
        discard;
    }
    let tex = textureSample(cover_tex, cover_sampler, in.uv);
    let a = tex.a * frame.opacity;
    return vec4<f32>(tex.rgb * a, a);
}
