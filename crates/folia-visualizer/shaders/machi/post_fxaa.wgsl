// FXAA in display-encoded sRGB space, ported from three.js r185's FXAAShader
// (NVIDIA FXAA, Jasper Flick's C# implementation, Dave Hoskins' GLSL port).

@group(0) @binding(0) var t_diffuse: texture_2d<f32>;
@group(0) @binding(1) var tex_sampler: sampler;

struct OutputUniform {
    params: vec4f, // xy texel (the original's "resolution" uniform), z output target is hardware-sRGB
}
@group(0) @binding(2) var<uniform> uniforms: OutputUniform;

fn sample_color(uv: vec2f) -> vec4f {
    return textureSampleLevel(t_diffuse, tex_sampler, uv, 0.0);
}

fn sample_luminance(uv: vec2f) -> f32 {
    return dot(sample_color(uv).rgb, vec3f(0.3, 0.59, 0.11));
}

fn sample_luminance_offset(uv: vec2f, offset: vec2f) -> f32 {
    return sample_luminance(uv + uniforms.params.xy * offset);
}

struct LuminanceData {
    m: f32,
    n: f32,
    e: f32,
    s: f32,
    w: f32,
    ne: f32,
    nw: f32,
    se: f32,
    sw: f32,
    highest: f32,
    lowest: f32,
    contrast: f32,
}

fn sample_neighborhood(uv: vec2f) -> LuminanceData {
    var l: LuminanceData;
    l.m = sample_luminance(uv);
    l.n = sample_luminance_offset(uv, vec2f(0.0, 1.0));
    l.e = sample_luminance_offset(uv, vec2f(1.0, 0.0));
    l.s = sample_luminance_offset(uv, vec2f(0.0, -1.0));
    l.w = sample_luminance_offset(uv, vec2f(-1.0, 0.0));
    l.ne = sample_luminance_offset(uv, vec2f(1.0, 1.0));
    l.nw = sample_luminance_offset(uv, vec2f(-1.0, 1.0));
    l.se = sample_luminance_offset(uv, vec2f(1.0, -1.0));
    l.sw = sample_luminance_offset(uv, vec2f(-1.0, -1.0));
    l.highest = max(max(max(max(l.n, l.e), l.s), l.w), l.m);
    l.lowest = min(min(min(min(l.n, l.e), l.s), l.w), l.m);
    l.contrast = l.highest - l.lowest;
    return l;
}

fn pixel_blend_factor(l: LuminanceData) -> f32 {
    var f = 2.0 * (l.n + l.e + l.s + l.w);
    f = f + l.ne + l.nw + l.se + l.sw;
    f = f * (1.0 / 12.0);
    f = abs(f - l.m);
    f = clamp(f / l.contrast, 0.0, 1.0);
    let blend = smoothstep_arithmetic(0.0, 1.0, f);
    return blend * blend;
}

struct EdgeData {
    horizontal: bool,
    pixel_step: f32,
    opposite_luminance: f32,
    gradient: f32,
}

fn determine_edge(l: LuminanceData) -> EdgeData {
    var edge: EdgeData;
    let horizontal = abs(l.n + l.s - 2.0 * l.m) * 2.0
        + abs(l.ne + l.se - 2.0 * l.e)
        + abs(l.nw + l.sw - 2.0 * l.w);
    let vertical = abs(l.e + l.w - 2.0 * l.m) * 2.0
        + abs(l.ne + l.nw - 2.0 * l.n)
        + abs(l.se + l.sw - 2.0 * l.s);
    edge.horizontal = horizontal >= vertical;
    let p_luminance = select(l.e, l.n, edge.horizontal);
    let n_luminance = select(l.w, l.s, edge.horizontal);
    let p_gradient = abs(p_luminance - l.m);
    let n_gradient = abs(n_luminance - l.m);
    edge.pixel_step = select(uniforms.params.x, uniforms.params.y, edge.horizontal);
    if p_gradient < n_gradient {
        edge.pixel_step = -edge.pixel_step;
        edge.opposite_luminance = n_luminance;
        edge.gradient = n_gradient;
    } else {
        edge.opposite_luminance = p_luminance;
        edge.gradient = p_gradient;
    }
    return edge;
}

fn edge_blend_factor(l: LuminanceData, edge: EdgeData, uv: vec2f) -> f32 {
    var uv_edge = uv;
    var edge_step = vec2f(0.0);
    if edge.horizontal {
        uv_edge.y = uv_edge.y + edge.pixel_step * 0.5;
        edge_step = vec2f(uniforms.params.x, 0.0);
    } else {
        uv_edge.x = uv_edge.x + edge.pixel_step * 0.5;
        edge_step = vec2f(0.0, uniforms.params.y);
    }
    let edge_luminance = (l.m + edge.opposite_luminance) * 0.5;
    let gradient_threshold = edge.gradient * 0.25;
    var steps = array<f32, 6>(1.0, 1.5, 2.0, 2.0, 2.0, 4.0);

    var puv = uv_edge + edge_step * steps[0];
    var p_delta = sample_luminance(puv) - edge_luminance;
    var p_end = abs(p_delta) >= gradient_threshold;
    for (var i = 1u; i < 6u; i = i + 1u) {
        if p_end {
            break;
        }
        puv = puv + edge_step * steps[i];
        p_delta = sample_luminance(puv) - edge_luminance;
        p_end = abs(p_delta) >= gradient_threshold;
    }
    if !p_end {
        puv = puv + edge_step * 8.0;
    }

    var nuv = uv_edge - edge_step * steps[0];
    var n_delta = sample_luminance(nuv) - edge_luminance;
    var n_end = abs(n_delta) >= gradient_threshold;
    for (var i = 1u; i < 6u; i = i + 1u) {
        if n_end {
            break;
        }
        nuv = nuv - edge_step * steps[i];
        n_delta = sample_luminance(nuv) - edge_luminance;
        n_end = abs(n_delta) >= gradient_threshold;
    }
    if !n_end {
        nuv = nuv - edge_step * 8.0;
    }

    var p_distance = 0.0;
    var n_distance = 0.0;
    if edge.horizontal {
        p_distance = puv.x - uv.x;
        n_distance = uv.x - nuv.x;
    } else {
        p_distance = puv.y - uv.y;
        n_distance = uv.y - nuv.y;
    }
    var shortest = 0.0;
    var delta_sign = false;
    if p_distance <= n_distance {
        shortest = p_distance;
        delta_sign = p_delta >= 0.0;
    } else {
        shortest = n_distance;
        delta_sign = n_delta >= 0.0;
    }
    if delta_sign == (l.m - edge_luminance >= 0.0) {
        return 0.0;
    }
    return 0.5 - shortest / (p_distance + n_distance);
}

fn apply_fxaa(uv: vec2f) -> vec4f {
    let l = sample_neighborhood(uv);
    let threshold = max(0.0312, 0.063 * l.highest);
    if l.contrast < threshold {
        return sample_color(uv);
    }
    let pixel_blend = pixel_blend_factor(l);
    let edge = determine_edge(l);
    let edge_blend = edge_blend_factor(l, edge, uv);
    let final_blend = max(pixel_blend, edge_blend);
    var out_uv = uv;
    if edge.horizontal {
        out_uv.y = out_uv.y + edge.pixel_step * final_blend;
    } else {
        out_uv.x = out_uv.x + edge.pixel_step * final_blend;
    }
    return sample_color(out_uv);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let c = apply_fxaa(in.uv);
    if uniforms.params.z > 0.5 {
        return vec4f(srgb_to_linear(c.rgb), c.a);
    }
    return c;
}
