// The automix transition progress border on the now-playing toast card —
// WGSL port of `pulsingBorderProgressShader.ts` (itself adapted from Paper
// Shaders' pulsing-border, Apache-2.0), line for line including the Folia
// modifications: arc-length perimeter parametrization, progress mask with
// world-distance feathered head, track/base undercoat, head hotspot.
//
// Vertex inputs simplify exactly as upstream's uniforms do: worldWidth/
// worldHeight are 0, fit is contain, scale 1, rotation 0, offsets 0 and
// origin centered, which makes v_responsiveUV = position.xy * 0.5 and
// v_responsiveBoxGivenSize = resolution (verified against vertex-shader.js).

struct Uniforms {
    // x: canvas width px, y: canvas height px, z: time seconds, w: pixel ratio
    resolution_time: vec4f,
    color_back: vec4f,
    color_track: vec4f,
    color_base: vec4f,
    colors: array<vec4f, 5>,
    // x: colors count, y: roundness, z: thickness, w: softness
    shape0: vec4f,
    // x: intensity, y: bloom, z: spot size, w: spots
    shape1: vec4f,
    // x: pulse, y: smoke, z: smoke size, w: progress
    shape2: vec4f,
    // x: progress fade, y: progress head, z: margin x, w: margin y
    shape3: vec4f,
    // Vertex side: frame size physical px in xy (z: opacity), then the slot rect
    // [x, y, w, h] in physical px — neither is read by the fragment pass.
    rect_frame: vec4f,
    rect_slot: vec4f,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var noise_tex: texture_2d<f32>;
@group(0) @binding(2) var noise_sampler: sampler;

const TWO_PI: f32 = 6.28318530718;
const PI: f32 = 3.14159265358979323846;
const MAX_COLORS: i32 = 5;
const MAX_SPOTS: i32 = 4;

fn beat(time: f32) -> f32 {
    let first = pow(abs(sin(time * TWO_PI)), 10.0);
    let second = pow(abs(sin((time - 0.15) * TWO_PI)), 10.0);
    return clamp(first + 0.6 * second, 0.0, 1.0);
}

fn sst(edge0: f32, edge1: f32, x: f32) -> f32 {
    return smoothstep(edge0, edge1, x);
}

fn rounded_box(uv: vec2f, half_size: vec2f, distance: f32, corner_distance: f32, thickness: f32, softness: f32) -> f32 {
    let border_distance = abs(distance);
    var aa = 2.0 * fwidth(distance);
    var border = 1.0 - sst(min(mix(thickness, -thickness, softness), thickness + aa), max(mix(thickness, -thickness, softness), thickness + aa), border_distance);
    var corner_fade_circles = 0.0;
    corner_fade_circles = mix(1.0, corner_fade_circles, sst(0.0, 1.0, length((uv + half_size) / thickness)));
    corner_fade_circles = mix(1.0, corner_fade_circles, sst(0.0, 1.0, length((uv - vec2f(-half_size.x, half_size.y)) / thickness)));
    corner_fade_circles = mix(1.0, corner_fade_circles, sst(0.0, 1.0, length((uv - vec2f(half_size.x, -half_size.y)) / thickness)));
    corner_fade_circles = mix(1.0, corner_fade_circles, sst(0.0, 1.0, length((uv - half_size) / thickness)));
    aa = fwidth(corner_distance);
    var corner_fade = sst(0.0, mix(aa, thickness, softness), corner_distance);
    corner_fade *= corner_fade_circles;
    border += corner_fade;
    return border;
}

// Arc length from 12 o'clock clockwise; out perimeter via pointer-free
// return pair (wgpu has no out params — returns vec2(travelled, perimeter)).
fn perimeter_coord(p: vec2f, half_size: vec2f, radius: f32) -> vec2f {
    let rx = max(half_size.x - radius, 0.0);
    let ry = max(half_size.y - radius, 0.0);
    let arc = 0.5 * PI * radius;
    let edge_x = 2.0 * rx;
    let edge_y = 2.0 * ry;
    let perimeter = 2.0 * (edge_x + edge_y) + 4.0 * arc;

    let c0 = rx;
    let c1 = c0 + arc;
    let c2 = c1 + edge_y;
    let c3 = c2 + arc;
    let c4 = c3 + edge_x;
    let c5 = c4 + arc;
    let c6 = c5 + edge_y;
    let c7 = c6 + arc;

    let q = abs(p) - vec2f(rx, ry);

    if q.x > 0.0 && q.y > 0.0 {
        if p.x >= 0.0 && p.y >= 0.0 {
            return vec2f(c0 + radius * atan2(q.x, q.y), perimeter);
        }
        if p.x >= 0.0 {
            return vec2f(c2 + radius * atan2(q.y, q.x), perimeter);
        }
        if p.y < 0.0 {
            return vec2f(c4 + radius * atan2(q.x, q.y), perimeter);
        }
        return vec2f(c6 + radius * atan2(q.y, q.x), perimeter);
    }
    if q.x > q.y {
        if p.x >= 0.0 {
            return vec2f(c1 + (ry - p.y), perimeter);
        }
        return vec2f(c5 + (p.y + ry), perimeter);
    }
    if p.y < 0.0 {
        return vec2f(c3 + (rx - p.x), perimeter);
    }
    if p.x >= 0.0 {
        return vec2f(p.x, perimeter);
    }
    return vec2f(c7 + (p.x + rx), perimeter);
}

fn random_gb(p: vec2f) -> vec2f {
    let uv = floor(p) / 100.0 + 0.5;
    return textureSample(noise_tex, noise_sampler, fract(uv)).gb;
}

fn random_g(p: vec2f) -> f32 {
    let uv = floor(p) / 100.0 + 0.5;
    return textureSample(noise_tex, noise_sampler, fract(uv)).g;
}

fn value_noise(st: vec2f) -> f32 {
    let i = floor(st);
    let f = fract(st);
    let a = random_g(i);
    let b = random_g(i + vec2f(1.0, 0.0));
    let c = random_g(i + vec2f(0.0, 1.0));
    let d = random_g(i + vec2f(1.0, 1.0));
    let uu = f * f * (3.0 - 2.0 * f);
    let x1 = mix(a, b, uu.x);
    let x2 = mix(c, d, uu.x);
    return mix(x1, x2, uu.y);
}

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs(@builtin(vertex_index) index: u32) -> VertexOut {
    // A triangle covering the effect-slot rect: slot-local clip coordinates
    // ±1 (upstream's full-canvas a_position) mapped through the rect, so
    // v_responsiveUV is exactly upstream's position.xy * 0.5 in slot space.
    var pos = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    let p = pos[index];
    let frame_size = u.rect_frame.xy;
    let rect = u.rect_slot;
    // rect is [x, y, w, h] in physical px, y-down; clip space is y-up.
    let clip_x = (rect.x + (p.x * 0.5 + 0.5) * rect.z) / frame_size.x * 2.0 - 1.0;
    let clip_y = 1.0 - (rect.y + (p.y * 0.5 + 0.5) * rect.w) / frame_size.y * 2.0;
    var out: VertexOut;
    out.position = vec4f(clip_x, clip_y, 0.0, 1.0);
    out.uv = p * 0.5;
    return out;
}

@fragment
fn fs(in: VertexOut) -> @location(0) vec4f {
    let u_time = u.resolution_time.z;
    let first_frame_offset = 109.0;
    let t = 1.2 * (u_time + first_frame_offset);

    var border_uv = in.uv;
    let pulse = u.shape2.x * beat(0.18 * u_time);

    let given_size = u.resolution_time.xy;
    let canvas_ratio = given_size.x / given_size.y;
    var half_size = vec2f(0.5, 0.5);
    border_uv.x *= max(canvas_ratio, 1.0);
    border_uv.y /= min(canvas_ratio, 1.0);
    half_size.x *= max(canvas_ratio, 1.0);
    half_size.y /= min(canvas_ratio, 1.0);

    let m_l = u.shape3.z;
    let m_r = u.shape3.z;
    let m_t = u.shape3.w;
    let m_b = u.shape3.w;
    let m_x = m_l + m_r;
    let m_y = m_t + m_b;

    let thickness = 0.5 * u.shape0.z * min(half_size.x, half_size.y);

    half_size.x *= (1.0 - m_x);
    half_size.y *= (1.0 - m_y);

    let center_shift = vec2f(
        (m_l - m_r) * max(canvas_ratio, 1.0) * 0.5,
        (m_b - m_t) / min(canvas_ratio, 1.0) * 0.5,
    );

    border_uv -= center_shift;
    half_size -= mix(thickness, 0.0, u.shape0.w);

    let radius = mix(0.0, min(half_size.x, half_size.y), u.shape0.y);
    let d = abs(border_uv) - half_size + radius;
    let outside_distance = length(max(d, vec2f(0.0001, 0.0001))) - radius;
    let inside_distance = min(max(d.x, d.y), 0.0001);
    let corner_distance = abs(min(max(d.x, d.y) - 0.45 * radius, 0.0));
    let distance = outside_distance + inside_distance;

    let border_thickness = mix(thickness, 3.0 * thickness, u.shape0.w);
    var border = rounded_box(border_uv, half_size, distance, corner_distance, border_thickness, u.shape0.w);
    border = pow(border, 1.0 + u.shape0.w);

    // v_patternUV with zero offsets/scale collapses to uv * resolution /
    // pixelRatio * 0.01; upstream feeds smokeSize 0 here, which pins the
    // smoke noise to the origin — ported as-is (dead code is truth).
    let pattern_uv = in.uv * u.resolution_time.xy / u.resolution_time.w * 0.01;
    let smoke_uv = 0.3 * u.shape2.z * pattern_uv;
    var smoke = clamp(3.0 * value_noise(2.7 * smoke_uv + 0.5 * t), 0.0, 1.0);
    smoke -= value_noise(3.4 * smoke_uv - 0.5 * t);
    var smoke_thickness = thickness + 0.2;
    smoke_thickness = min(0.4, max(smoke_thickness, 0.1));
    smoke *= rounded_box(border_uv, half_size, distance, corner_distance, smoke_thickness, 1.0);
    smoke = 30.0 * smoke * smoke;
    smoke *= mix(0.0, 0.5, pow(u.shape2.y, 2.0));
    smoke *= mix(1.0, pulse, u.shape2.x);
    smoke = clamp(smoke, 0.0, 1.0);
    border += smoke;

    border = clamp(border, 0.0, 1.0);

    let pc = perimeter_coord(border_uv, half_size, radius);
    let travelled = pc.x;
    let perimeter = max(pc.y, 1e-6);
    let angle = travelled / perimeter;

    let progress = clamp(u.shape2.w, 0.0, 1.0);
    let head_position = progress * perimeter;
    var outside_arc = 0.0;
    if travelled > head_position {
        outside_arc = min(travelled - head_position, perimeter - travelled);
    }
    let fade_distance = max(u.shape3.x * perimeter, 1e-5);
    var progress_mask = 1.0 - sst(0.0, fade_distance, outside_arc);
    progress_mask = mix(progress_mask, 1.0, step(1.0, progress));
    progress_mask *= sst(0.0, 0.004, progress);

    let shape = border;
    border *= progress_mask;

    let solid_stroke = rounded_box(border_uv, half_size, distance, corner_distance, max(thickness, 0.002), 0.0);

    let track_premul = u.color_track.rgb * u.color_track.a * solid_stroke;
    let track_alpha = u.color_track.a * solid_stroke;
    let base_premul = u.color_base.rgb * u.color_base.a * solid_stroke * progress_mask;
    let base_alpha = u.color_base.a * solid_stroke * progress_mask;

    var blend_color = track_premul + (1.0 - track_alpha) * base_premul;
    var blend_alpha = track_alpha + (1.0 - track_alpha) * base_alpha;
    var add_color = blend_color;
    var add_alpha = blend_alpha;

    let bloom = 4.0 * u.shape1.y;
    let intensity = 1.0 + (1.0 + 4.0 * u.shape0.w) * u.shape1.x;

    let colors_count = i32(u.shape0.x); // placeholder — replaced below
    for (var color_idx = 0; color_idx < MAX_COLORS; color_idx++) {
        if color_idx >= i32(u.shape0.x + 0.5) {
            break;
        }
        // u.shape0.x holds the count (see uniform layout comment)
        let color_idx_f = f32(color_idx);

        let c = u.colors[color_idx].rgb * u.colors[color_idx].a;
        let a = u.colors[color_idx].a;

        for (var spot_idx = 0; spot_idx < MAX_SPOTS; spot_idx++) {
            if spot_idx >= i32(u.shape1.w + 0.5) {
                break;
            }
            let spot_idx_f = f32(spot_idx);

            let rand_val = random_gb(vec2f(spot_idx_f * 10.0 + 2.0, 40.0 + color_idx_f));

            var time = (0.1 + 0.15 * abs(sin(spot_idx_f * (2.0 + color_idx_f)) * cos(spot_idx_f * (2.0 + 2.5 * color_idx_f)))) * t + rand_val.x * 3.0;
            time *= mix(1.0, -1.0, step(0.5, rand_val.y));

            var mask = 0.5 + 0.5 * mix(
                sin(t + spot_idx_f * (5.0 - 1.5 * color_idx_f)),
                cos(t + spot_idx_f * (3.0 + 1.3 * color_idx_f)),
                step(color_idx_f - 2.0 * floor(color_idx_f / 2.0), 0.5),
            );

            let p = clamp(2.0 * u.shape2.x - rand_val.x, 0.0, 1.0);
            mask = mix(mask, pulse, p);

            let atg1 = fract(angle + time);
            var spot_size = 0.05 + 0.6 * pow(u.shape1.z, 2.0) + 0.05 * rand_val.x;
            spot_size = mix(spot_size, 0.1, p);
            var sector = sst(0.5 - spot_size, 0.5, atg1) * (1.0 - sst(0.5, 0.5 + spot_size, atg1));

            sector *= mask;
            sector *= border;
            sector *= intensity;
            sector = clamp(sector, 0.0, 1.0);

            let src_color = c * sector;
            let src_alpha = a * sector;

            blend_color += (1.0 - blend_alpha) * src_color;
            blend_alpha = blend_alpha + (1.0 - blend_alpha) * src_alpha;
            add_color += src_color;
            add_alpha += src_alpha;
        }
    }

    var accum_color = mix(blend_color, add_color, bloom);
    var accum_alpha = mix(blend_alpha, add_alpha, bloom);
    accum_alpha = clamp(accum_alpha, 0.0, 1.0);

    let bg_color = u.color_back.rgb * u.color_back.a;
    var color = accum_color + (1.0 - accum_alpha) * bg_color;
    var opacity = accum_alpha + (1.0 - accum_alpha) * u.color_back.a;

    var head_distance = abs(travelled - head_position);
    head_distance = min(head_distance, perimeter - head_distance);
    var head = u.shape3.y * shape * (1.0 - sst(0.0, 2.0 * border_thickness, head_distance));
    head *= sst(0.0, 0.01, progress) * (1.0 - step(0.999, progress));
    color += vec3f(head, head, head);
    opacity = clamp(opacity + head, 0.0, 1.0);

    let dither = fract(sin(dot(0.014 * in.position.xy, vec2f(12.9898, 78.233))) * 43758.5453123) - 0.5;
    color += vec3f(1.0 / 256.0 * dither, 1.0 / 256.0 * dither, 1.0 / 256.0 * dither);

    return vec4f(color, opacity);
}
