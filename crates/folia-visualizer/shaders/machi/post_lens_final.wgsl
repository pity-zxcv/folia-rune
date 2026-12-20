// Final machi lens pass: bloom/streak sampling, bokeh blend by own CoC and foreground
// coverage, chromatic aberration, stars, vignette, grain, fade, Neutral tone mapping
// and the sRGB OETF — the output is display-ready sRGB-encoded colour.

@group(0) @binding(0) var t_diffuse: texture_2d<f32>;
@group(0) @binding(1) var t_bloom: texture_2d<f32>;
@group(0) @binding(2) var t_streak: texture_2d<f32>;
@group(0) @binding(3) var t_bokeh: texture_2d<f32>;
@group(0) @binding(4) var t_depth: texture_depth_2d;
@group(0) @binding(5) var tex_sampler: sampler;

struct LensUniform {
    coc0: vec4f,    // depth range, focus, focus band, focus falloff
    coc1: vec4f,    // depth CoC radius px, tilt radius px, dof mix
    blend: vec4f,   // xy blend window, z aberration, w vignette
    grade0: vec4f,  // grain, stars, fade, time
    grade1: vec4f,  // aspect
    streak: vec4f,  // rgb tint, a strength
}
@group(0) @binding(6) var<uniform> uniforms: LensUniform;

fn depth_at(uv: vec2f) -> f32 {
    let size = vec2i(textureDimensions(t_depth));
    let position = clamp(vec2i(uv * vec2f(size)), vec2i(0), size - vec2i(1));
    return textureLoad(t_depth, position, 0);
}

fn machi_coc(depth01: f32, uv_y: f32) -> f32 {
    let offset = depth01 * uniforms.coc0.x - uniforms.coc0.y;
    let coc = smoothstep_arithmetic(uniforms.coc0.z, uniforms.coc0.z + uniforms.coc0.w, abs(offset))
        * uniforms.coc1.x * select(1.0, -1.0, offset < 0.0);
    let tilt = smoothstep_arithmetic(0.2, 0.55, abs(uv_y - 0.5)) * uniforms.coc1.y;
    if abs(coc) >= tilt {
        return coc;
    }
    return tilt;
}

fn glowed(uv: vec2f) -> vec3f {
    return sanitize_hdr(textureSampleLevel(t_diffuse, tex_sampler, uv, 0.0).rgb)
        + textureSampleLevel(t_bloom, tex_sampler, uv, 0.0).rgb
        + textureSampleLevel(t_streak, tex_sampler, uv, 0.0).rgb * uniforms.streak.rgb * uniforms.streak.a;
}

// three.js r185 NeutralToneMapping (tone mapping is applied in linear space before encode).
fn neutral_tone_mapping(input: vec3f) -> vec3f {
    let start_compression = 0.8 - 0.04;
    let desaturation = 0.15;
    var color = input;
    let x = min(color.r, min(color.g, color.b));
    var offset = 0.04;
    if x < 0.08 {
        offset = x - 6.25 * x * x;
    }
    color = color - vec3f(offset);
    let peak = max(color.r, max(color.g, color.b));
    if peak < start_compression {
        return color;
    }
    let d = 1.0 - start_compression;
    let new_peak = 1.0 - d * d / (peak + d - start_compression);
    color = color * (new_peak / peak);
    let g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
    return mix(color, vec3f(new_peak), vec3f(g));
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    // Texture uv y is top-origin; scene_y restores the original bottom-origin vUv semantics
    // for the stars. Aberration and vignette use texture-space centred coordinates: the y
    // flip in both shift and sampling cancels out, so this matches the original exactly.
    let scene_y = 1.0 - in.uv.y;
    let centered = in.uv - vec2f(0.5);
    let edge = dot(centered, centered);
    // Chromatic aberration: red/blue shift radially apart, centre untouched.
    let shift = centered * edge * uniforms.blend.z;
    let sharp = vec3f(
        glowed(in.uv + shift).r,
        glowed(in.uv).g,
        glowed(in.uv - shift).b
    );
    // Depth of field: this pixel's own CoC past half a bokeh-layer pixel blends to bokeh;
    // blurred foreground covering this pixel blends in too.
    let bokeh = textureSampleLevel(t_bokeh, tex_sampler, in.uv, 0.0);
    let depth01 = depth_at(in.uv);
    let own = smoothstep_arithmetic(uniforms.blend.x, uniforms.blend.y, abs(machi_coc(depth01, scene_y)));
    let amount = (own + bokeh.a - own * bokeh.a) * uniforms.coc1.z;
    var color = mix(sharp, bokeh.rgb, clamp(amount, 0.0, 1.0));

    // Sparse twinkling stars on sky pixels, drawn after the DoF so they stay crisp.
    if uniforms.grade0.y > 0.001 && depth01 > 0.9999 {
        let sp = vec2f(in.uv.x * uniforms.grade1.x, scene_y) * 140.0;
        let cell = floor(sp);
        let star_seed = g_hash(cell);
        let star_at = vec2f(g_hash(cell + vec2f(3.7)), g_hash(cell + vec2f(9.1))) * 0.6 + vec2f(0.2);
        let star = step(0.984, star_seed)
            * smoothstep_arithmetic(0.24, 0.0, length(fract(sp) - star_at))
            * (0.55 + 0.45 * sin(uniforms.grade0.w * (0.8 + star_seed * 3.0) + star_seed * 60.0));
        color = color + vec3f(0.85, 0.9, 1.0) * star * uniforms.grade0.y * 1.3 * smoothstep_arithmetic(0.1, 0.55, scene_y);
    }

    // Vignette.
    let v = centered * vec2f(uniforms.grade1.x, 1.0);
    let vignette = smoothstep_arithmetic(1.15, 0.35, length(v) * 1.15);
    color = color * mix(1.0, vignette, uniforms.blend.w);
    // Film grain, luminance-scaled.
    let grain = g_hash(in.uv * vec2f(1733.0, 977.0) + vec2f(fract(uniforms.grade0.w * 7.31))) - 0.5;
    color = color + grain * uniforms.grade0.x * (0.25 + dot(color, vec3f(0.3333)));
    color = max(color, vec3f(0.0)) * uniforms.grade0.z;
    return vec4f(linear_to_srgb(neutral_tone_mapping(color)), 1.0);
}
