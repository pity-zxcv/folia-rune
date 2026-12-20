// Tempera's lyric colour filter, ported from temperaDifferenceFilter.ts: single-pass
// threshold inversion for the lyric layer. It samples the already-rendered artwork
// underneath and paints each text pixel in whichever of ink/paper contrasts more.
//
// It is also the only thing that colours the lyric in gradient mode — the ramp rides along as
// a tint. The tint-only form keeps the ramp when the user switches the inversion off.

struct Uniforms {
    // xy: output frame size in pixels; zw: 1 / input texture size (texel step)
    frame: vec4f,
    ink: vec4f,
    paper: vec4f,
    // x: ink luminance, y: paper luminance, z: bias (threshold - 0.5), w: tint amount
    decision: vec4f,
    tint_a: vec4f,
    tint_b: vec4f,
    tint_c: vec4f,
    tint_d: vec4f,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var front_tex: texture_2d<f32>;
@group(0) @binding(2) var back_tex: texture_2d<f32>;
@group(0) @binding(3) var tex_sampler: sampler;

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

// Four-stop ramp sampled across the filter's own bounds, so the colour sweeps the whole line
// rather than repeating inside every glyph.
fn sample_tint(position: f32) -> vec3f {
    let scaled = clamp(position, 0.0, 1.0) * 3.0;
    if scaled < 1.0 {
        return mix(uniforms.tint_a.rgb, uniforms.tint_b.rgb, scaled);
    }
    if scaled < 2.0 {
        return mix(uniforms.tint_b.rgb, uniforms.tint_c.rgb, scaled - 1.0);
    }
    return mix(uniforms.tint_c.rgb, uniforms.tint_d.rgb, scaled - 2.0);
}

fn back_luminance(uv: vec2f) -> f32 {
    let back = textureSample(back_tex, tex_sampler, uv);
    // Render targets are premultiplied; undo it before reading brightness.
    let straight = back.rgb / max(back.a, 1e-4);
    let lum = dot(straight, vec3f(0.2126, 0.7152, 0.0722));
    // Where nothing has been drawn, the shell background shows through, which is paper.
    return mix(uniforms.decision.y, lum, clamp(back.a * 3.0, 0.0, 1.0));
}

@fragment
fn fs_inversion(in: VertexOutput) -> @location(0) vec4f {
    let front = textureSample(front_tex, tex_sampler, in.uv);
    // A 5-tap average keeps fine hatch from flickering the inversion decision per pixel.
    let texel = uniforms.frame.zw * 1.5;
    let lum = back_luminance(in.uv) * 0.4
        + (back_luminance(in.uv + texel)
            + back_luminance(in.uv - texel)
            + back_luminance(in.uv + vec2f(texel.x, -texel.y))
            + back_luminance(in.uv + vec2f(-texel.x, texel.y))) * 0.15;

    let distance_to_paper = abs(lum - uniforms.decision.y);
    let distance_to_ink = abs(lum - uniforms.decision.x);
    // Pick the colour that sits further from the backdrop so contrast never collapses.
    var tone = mix(uniforms.ink.rgb, uniforms.paper.rgb, step(distance_to_ink + uniforms.decision.z, distance_to_paper));

    // Colour modes tint that choice instead of replacing it: the hue comes from the ramp, the
    // luminance stays the one the inversion just picked.
    if uniforms.decision.w > 0.0 {
        let tint = sample_tint(clamp(in.uv.x, 0.0, 1.0));
        let tint_luminance = max(dot(tint, vec3f(0.2126, 0.7152, 0.0722)), 1e-3);
        let tone_luminance = dot(tone, vec3f(0.2126, 0.7152, 0.0722));
        let matched = clamp(tint * (tone_luminance / tint_luminance), vec3f(0.0), vec3f(1.0));
        tone = mix(tone, matched, uniforms.decision.w);
    }
    return vec4f(tone * front.a, front.a);
}

// The inversion switched off. No backdrop is copied, so the ramp *is* the colour.
@fragment
fn fs_tint_only(in: VertexOutput) -> @location(0) vec4f {
    let front = textureSample(front_tex, tex_sampler, in.uv);
    var tone = uniforms.ink.rgb;
    if uniforms.decision.w > 0.0 {
        tone = sample_tint(clamp(in.uv.x, 0.0, 1.0));
    }
    return vec4f(tone * front.a, front.a);
}

// Both forms above output the filtered text in isolation; the frame is finished by
// alpha-compositing that text over the artwork in the same pass — exactly what pixi's layer
// stack does when the filtered text layer sits above the unfiltered artwork.

fn filtered_tone(uv: vec2f) -> vec4f {
    let front = textureSample(front_tex, tex_sampler, uv);
    let texel = uniforms.frame.zw * 1.5;
    let lum = back_luminance(uv) * 0.4
        + (back_luminance(uv + texel)
            + back_luminance(uv - texel)
            + back_luminance(uv + vec2f(texel.x, -texel.y))
            + back_luminance(uv + vec2f(-texel.x, texel.y))) * 0.15;

    let distance_to_paper = abs(lum - uniforms.decision.y);
    let distance_to_ink = abs(lum - uniforms.decision.x);
    var tone = mix(uniforms.ink.rgb, uniforms.paper.rgb, step(distance_to_ink + uniforms.decision.z, distance_to_paper));

    if uniforms.decision.w > 0.0 {
        let tint = sample_tint(clamp(uv.x, 0.0, 1.0));
        let tint_luminance = max(dot(tint, vec3f(0.2126, 0.7152, 0.0722)), 1e-3);
        let tone_luminance = dot(tone, vec3f(0.2126, 0.7152, 0.0722));
        let matched = clamp(tint * (tone_luminance / tint_luminance), vec3f(0.0), vec3f(1.0));
        tone = mix(tone, matched, uniforms.decision.w);
    }
    return vec4f(tone * front.a, front.a);
}

@fragment
fn fs_inversion_composite(in: VertexOutput) -> @location(0) vec4f {
    let text = filtered_tone(in.uv);
    let back = textureSample(back_tex, tex_sampler, in.uv);
    return text + back * (1.0 - text.a);
}

@fragment
fn fs_tint_only_composite(in: VertexOutput) -> @location(0) vec4f {
    let front = textureSample(front_tex, tex_sampler, in.uv);
    var tone = uniforms.ink.rgb;
    if uniforms.decision.w > 0.0 {
        tone = sample_tint(clamp(in.uv.x, 0.0, 1.0));
    }
    let text = vec4f(tone * front.a, front.a);
    let back = textureSample(back_tex, tex_sampler, in.uv);
    return text + back * (1.0 - text.a);
}

// No filter at all: plain copy of the artwork, for when the text layer is empty.
@fragment
fn fs_copy(in: VertexOutput) -> @location(0) vec4f {
    return textureSample(back_tex, tex_sampler, in.uv);
}
