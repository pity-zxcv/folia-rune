// Pendolo lyric rows: atlas-textured quads with the karaoke fill mask. Positions arrive in
// screen CSS pixels (the wheel transform chain is affine and baked on the CPU). The fill mask
// transcribes the original's linear-gradient: solid up to fill - soft, easing to 0.84 at fill
// and to 0 at fill + soft. The dim base pass passes a huge fill so its mask is always 1.

struct Frame {
    resolution: vec2<f32>,
    dpr: f32,
    proj_on: f32,
    // The lyric layer's height over the dial plane in px (0.1 * parallaxScalePx; upstream
    // PENDOLO_LYRIC_LAYER_HEIGHT) — the projection shrinks by 1 - h/f then adds h * lift.
    layer_height: f32,
    proj_pad: f32,
    hub: vec2<f32>,
    // The drumhead's whole-face transform, applied post-projection exactly as upstream's CSS
    // wrapper does (shake translates in screen px, breath scales about the hub first).
    shift: vec2<f32>,
    breath: f32,
    inv_focal: f32,
    lift: vec3<f32>,
    _pad2: f32,
    proj: array<vec4<f32>, 3>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) fill: vec3<f32>, // local texel x, fill edge, softness
};

@vertex
fn vs_main(
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) fill: vec3<f32>,
    // Height over the lyric layer in CSS px: 0 everywhere except hub-view stand-up lines,
    // whose vertices leave the dial plane when the line rotates up about its anchor edge.
    @location(4) height: f32,
) -> VertexOut {
    var out: VertexOut;
    out.uv = uv;
    out.color = color;
    out.fill = fill;
    if frame.proj_on > 0.5 {
        // The same homography as the mesh pass: the lyric layer is a plane at its height.
        let hgt = frame.layer_height + height;
        let p = (pos - frame.hub) * (1.0 - hgt * frame.inv_focal);
        let x = frame.proj[0][0] * p.x + frame.proj[1][0] * p.y + frame.proj[2][0] + hgt * frame.lift.x;
        let y = frame.proj[0][1] * p.x + frame.proj[1][1] * p.y + frame.proj[2][1] + hgt * frame.lift.y;
        let w = frame.proj[0][2] * p.x + frame.proj[1][2] * p.y + frame.proj[2][2] + hgt * frame.lift.z;
        let px = (frame.hub * w + vec2<f32>(x, y) * frame.breath + frame.shift * w) * frame.dpr;
        out.position = vec4<f32>(
            (px.x / frame.resolution.x) * 2.0 - w,
            w - (px.y / frame.resolution.y) * 2.0,
            w - 0.02,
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
    let tex_alpha = textureSample(atlas, atlas_sampler, in.uv).r;
    let x = in.fill.x;
    let fill = in.fill.y;
    let soft = max(in.fill.z, 0.001);
    var mask = 1.0;
    if x > fill - soft {
        if x < fill {
            mask = mix(1.0, 0.84, (x - (fill - soft)) / soft);
        } else if x < fill + soft {
            mask = mix(0.84, 0.0, (x - fill) / soft);
        } else {
            mask = 0.0;
        }
    }
    let a = in.color.a * tex_alpha * mask;
    return vec4<f32>(in.color.rgb * a, a);
}
