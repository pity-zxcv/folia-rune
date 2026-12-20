// Metaphor glyph pass (port of METAPHOR_GLYPH_VERTEX/FRAGMENT). Glyphs condense out of their
// wide blur into the tight shape, melt apart at the cue's end, and write ink into the field's
// R (plain ink), G (halftone tone) and B (accent ink) channels, plus the per-tint MRT output.

struct Uniforms {
    view_proj: mat4x4f,
    // x time, y reveal, z melt, w pop
    timing: vec4f,
    // x shake time, y wobble
    shake: vec4f,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VertexIn {
    @location(0) center: vec3f,
    @location(1) offset: vec2f,
    @location(2) uv: vec2f,
    @location(3) time: vec2f,
    @location(4) meta_data: vec3f,
    @location(5) tint: vec3f,
};

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) time: vec2f,
    @location(2) meta_data: vec3f,
    @location(3) world: vec2f,
    @location(4) quad: vec2f,
    @location(5) tint: vec3f,
};

@vertex
fn vs_main(input: VertexIn) -> VertexOut {
    let dt = u.timing.x - input.time.x;
    let on = step(0.0, dt);
    // The onset swells and settles back; unsung glyphs sit slightly small.
    var scale = mix(0.94, 1.0 + u.timing.w * 0.18 * exp(-max(dt, 0.0) * 2.2), on);
    var p = input.center;
    // Melting: each glyph drifts off along its own direction instead of dripping down.
    let away = input.meta_data.x * 6.2832;
    p = vec3f(p.xy + vec2f(cos(away), sin(away)) * u.timing.z * u.timing.z * (0.4 + fract(input.meta_data.x * 7.31) * 0.9) * input.meta_data.z, p.z);
    scale *= 1.0 + u.timing.z * 0.25;
    p = vec3f(p.xy + input.offset * scale, p.z);
    var out: VertexOut;
    out.uv = input.uv;
    out.time = input.time;
    out.meta_data = input.meta_data;
    out.tint = input.tint;
    out.world = p.xy;
    // Corner order is left-bottom, right-bottom, right-top, left-top; the offset's signs carry it.
    out.quad = vec2f(sign(input.offset.x), sign(input.offset.y));
    out.clip = u.view_proj * vec4f(p, 1.0);
    return out;
}

struct FragmentOut {
    @location(0) field: vec4f,
    @location(1) tint: vec4f,
};

// Note glyphs are thinner than the strokes, so they shake a little less or their strokes break.
const NOTE_SHAKE: f32 = 0.6;
// How far the note's tone fringe reaches in world units.
const NOTE_FRINGE: f32 = 0.05;

@fragment
fn fs_main(input: VertexOut) -> FragmentOut {
    // Notes (their end time is a large negative) are written with the same pen as the line art:
    // they share the line art's world displacement field.
    let note = step(input.time.y, -10000.0);
    let w = input.world;
    var shake = vec2f(sin(w.y * 1.7 + u.shake.x * 0.35) + sin(w.x * 0.9 - u.shake.x * 0.2), sin(w.x * 1.3 - u.shake.x * 0.3) + sin(w.y * 1.1 + u.shake.x * 0.25)) * 0.5
        + 0.32 * vec2f(sin(w.y * 7.1 + w.x * 2.3 + u.shake.x * 0.6), sin(w.x * 6.3 - w.y * 1.9 - u.shake.x * 0.5))
        + 0.12 * vec2f(sin(w.y * 37.0 + w.x * 17.0) + sin(w.x * 53.0), sin(w.x * 41.0 - w.y * 13.0) + sin(w.y * 59.0));
    shake *= u.shake.y * NOTE_SHAKE * note;
    // World displacement into texture coordinate displacement, solving through neighboring pixels.
    let wx = dpdx(input.world);
    let wy = dpdy(input.world);
    let det = wx.x * wy.y - wx.y * wy.x;
    var inv = 0.0;
    if abs(det) > 1e-12 {
        inv = 1.0 / det;
    }
    let ux = dpdx(input.uv);
    let uy = dpdy(input.uv);
    let qx = dpdx(input.quad);
    let qy = dpdy(input.quad);
    let step2 = vec2f(shake.x * wy.y - shake.y * wy.x, shake.y * wx.x - shake.x * wx.y) * inv;
    let uv = input.uv + ux * step2.x + uy * step2.y;
    let s = textureSample(atlas, atlas_sampler, uv).rg;
    var fringe = 0.0;
    if note > 0.5 {
        // Six taps of the wide channel around the note, keeping the strongest: the same fringe
        // the strokes get. Taps outside the cell do not count (another glyph lives there).
        for (var i = 0; i < 6; i += 1) {
            let a = f32(i) * 1.0472 + 0.3;
            let o = vec2f(cos(a), sin(a)) * NOTE_FRINGE;
            let k = vec2f(o.x * wy.y - o.y * wy.x, o.y * wx.x - o.x * wx.y) * inv;
            let q = input.quad + qx * k.x + qy * k.y;
            let inside = step(max(abs(q.x), abs(q.y)), 1.0);
            fringe = max(fringe, textureSampleLevel(atlas, atlas_sampler, uv + ux * k.x + uy * k.y, 0.0).g * inside);
        }
    }
    let dt = u.timing.x - input.time.x;
    let on = step(0.0, dt);
    let age = max(dt, 0.0);
    // Ink condenses: the wide cloud first, tightening into the glyph shape.
    let condensed = on * (1.0 - exp(-age * 4.5));
    let bulge = on * exp(-age * 1.5);
    let keep = 1.0 - u.timing.z;
    var ink = s.r * condensed * keep * keep + s.g * (bulge * 1.25 + 0.3 * condensed + 0.9 * u.timing.z * condensed) * keep;
    // Unsung glyphs are a shadow of tone; sung ones keep a fringe of tone around them.
    var tone = (s.r * (1.0 - condensed) * 0.85 + s.g * (0.3 + 0.45 * condensed)) * u.timing.y * keep;
    // Notes appear outright: thin ink without the cloud, with a faint tone fringe.
    ink = mix(ink, s.r * on * keep * keep * 1.12, note);
    tone = mix(tone, min(0.55, max(s.g, fringe) * 1.6) * on * keep, note);
    var out: FragmentOut;
    out.field = vec4f(ink * (1.0 - input.meta_data.y), tone, ink * input.meta_data.y, 1.0);
    out.tint = vec4f(input.tint * (ink * input.meta_data.y), ink * input.meta_data.y);
    return out;
}
