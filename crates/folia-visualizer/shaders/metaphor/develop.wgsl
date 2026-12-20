// Metaphor develop pass (port of METAPHOR_DEVELOP_VERTEX/FRAGMENT): the fullscreen develop.
// The flow field warps the sample position (quantized to 8 frames a second, like drawn
// animation), ink is thresholded through noise (sandpaper edges), subthreshold tone becomes
// halftone dots, then grain, mottling, speckles, vignette and crop marks. Inversion, flood
// transitions and the transparent see-through mode all live here.

struct Uniforms {
    // x pixel width, y pixel height, z pixel ratio, w time
    resolution: vec4f,
    // x flow, y grain, z dot size, w angle
    texture_controls: vec4f,
    // x flood, y invert, z seed, w see-through
    mode: vec4f,
    paper: vec4f,
    ink: vec4f,
    accent: vec4f,
    tone: vec4f,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var field: texture_2d<f32>;
@group(0) @binding(2) var field_sampler: sampler;
@group(0) @binding(3) var tint: texture_2d<f32>;

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_main(@location(0) position: vec2f) -> VertexOut {
    var out: VertexOut;
    // wgpu framebuffer memory is top-down (ndc +y lands in row v=0): flip the sample v.
    out.uv = vec2f(position.x * 0.5 + 0.5, 0.5 - position.y * 0.5);
    out.clip = vec4f(position, 0.0, 1.0);
    return out;
}

// Coordinates are large whole pixels: this sine-free hash avoids the column artifacts cheap
// hashes show there.
fn hash(p: vec2f) -> f32 {
    var q = fract(vec3f(p.xyx) * 0.1031);
    q += vec3f(dot(q, q.yzx + vec3f(33.33)));
    return fract((q.x + q.y) * q.z);
}

fn vnoise(p: vec2f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (vec2f(3.0) - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2f(1.0, 0.0)), f.x), mix(hash(i + vec2f(0.0, 1.0)), hash(i + vec2f(1.0, 1.0)), f.x), f.y);
}

@fragment
fn fs_main(input: VertexOut) -> @location(0) vec4f {
    let res = u.resolution.xy;
    let pixel_ratio = u.resolution.z;
    let time = u.resolution.w;
    // CSS pixels: dot and grain sizes do not follow the screen's pixel density.
    let frag = input.uv * res / pixel_ratio;
    let aspect = res.x / res.y;
    let p = vec2f(input.uv.x * aspect, input.uv.y);
    // The flow field steps at 8 fps, the grain at 6.
    let tq = floor(time * 8.0) / 8.0;
    let beat = floor(time * 6.0);

    // Flow field: a large slow push and a small tremble.
    var warp = (vec2f(vnoise(p * 3.2 + vec2f(0.0, tq * 0.16)), vnoise(p * 3.2 + vec2f(17.3, -tq * 0.13))) - 0.5) * 0.024
        + (vec2f(vnoise(p * 9.0 + vec2f(tq * 0.3, 3.0)), vnoise(p * 9.0 + vec2f(31.7, -tq * 0.27))) - 0.5) * 0.007;
    warp *= u.texture_controls.x;
    warp.x /= aspect;
    let uv = input.uv + warp;
    let f = textureSample(field, field_sampler, uv);
    // The accent ink's color here (keywords have their own); where there is no ink, the theme accent.
    let t = textureSample(tint, field_sampler, uv);
    var accent_color = u.accent.rgb;
    if t.a > 0.002 {
        accent_color = clamp(t.rgb / vec3f(t.a), vec3f(0.0), vec3f(1.0));
    }

    // The threshold is stirred by noise: ink edges look rubbed into sandpaper.
    let rough = (vnoise(frag * 0.45 + vec2f(u.mode.z * 91.0)) - 0.5) * 0.16 + (hash(floor(frag * 0.9) + vec2f(u.mode.z * 13.0)) - 0.5) * 0.08;
    let threshold = 0.5 + rough * u.texture_controls.y;
    let ink_field = f.r + u.mode.x;
    let ink_edge = max(fwidth(ink_field), 0.0001) * 0.75;
    let ink = smoothstep(threshold - ink_edge, threshold + ink_edge, ink_field);
    let accent_edge = max(fwidth(f.b), 0.0001) * 0.75;
    let accent = smoothstep(threshold - accent_edge, threshold + accent_edge, f.b);

    // Halftone: subthreshold cloud, unsung glyphs, tone clouds and the vignette's darkening all
    // become dots of varying size.
    let centered = input.uv - vec2f(0.5);
    let vignette = smoothstep(0.42, 1.0, length(centered) * 1.3);
    let tone = clamp(f.g * 0.9 + (f.r + f.b) * 0.5 + vignette * 0.3, 0.0, 1.0);
    let ca = cos(u.texture_controls.w);
    let sa = sin(u.texture_controls.w);
    let grid = vec2f(frag.x * ca - frag.y * sa, frag.x * sa + frag.y * ca) / vec2f(u.texture_controls.z);
    // At the darkest the dots only just touch, leaving paper between them.
    let radius = sqrt(tone) * 0.58;
    let soft = 0.9 / u.texture_controls.z;
    let dots = (1.0 - smoothstep(radius - soft, radius + soft, length(fract(grid) - vec2f(0.5)))) * step(0.015, tone);

    let paper = mix(u.paper.rgb, u.ink.rgb, u.mode.y);
    let ink_color = mix(u.ink.rgb, u.paper.rgb, u.mode.y);
    var color = mix(paper, mix(paper, u.tone.rgb, 0.82), dots);
    color = mix(color, accent_color, accent);
    // Accent metaballs over unsung glyphs: the glyphs' tone shadow prints over them.
    color = mix(color, mix(accent_color, ink_color, 0.4), dots * accent * smoothstep(0.85, 1.0, f.g));
    // Ink draws last: text stays readable when an accent metaball drifts over it.
    color = mix(color, ink_color, ink);

    // Crop marks pinned to the screen corners, not travelling with the camera.
    let edge = min(frag, res / pixel_ratio - frag);
    let mark = max(
        step(abs(edge.x - 18.0), 0.75) * step(18.0, edge.y) * step(edge.y, 34.0),
        step(abs(edge.y - 18.0), 0.75) * step(18.0, edge.x) * step(edge.x, 34.0));
    color = mix(color, ink_color, mark * 0.85);

    // Sandpaper: fine grain changes every frame-step, the mottling never moves, plus speckles
    // (ink-colored on the paper, paper-colored in the ink).
    let fine = hash(floor(frag / vec2f(1.4)) + vec2f(beat * 7.13 + u.mode.z * 3.0));
    let mottle = vnoise(frag * 0.12 + vec2f(u.mode.z * 50.0));
    let speck = step(0.988, hash(floor(frag / vec2f(2.2)) + vec2f(beat * 3.7 + 0.5)));
    color *= 1.0 + ((fine - 0.5) * 0.22 + (mottle - 0.5) * 0.1) * u.texture_controls.y;
    color = mix(color, mix(ink_color, paper, ink), speck * 0.55 * min(u.texture_controls.y, 1.5));

    // See-through mode: the paper is not painted, only ink, accent and dots survive
    // (inverted shots stay fully opaque).
    let alpha = mix(1.0, max(max(ink, accent), max(max(dots * 0.82, mark), u.mode.y)), u.mode.w);
    return vec4f(clamp(color, vec3f(0.0), vec3f(1.0)) * alpha, alpha);
}
