// Sonnet's scene composite: the scene texture meets the output. Applies the transition frame —
// container transform about the viewport centre, alpha, fast-blur and the monochrome band
// tearing of sonnetGlitchFilter.ts — plus the opt-in lens distortion in one pass.

struct Uniforms {
    // xy: output size in physical pixels; zw: 1 / output size
    output: vec4f,
    // x: alpha, y: blur radius in pixels, z: glitch amount, w: glitch seed
    effects: vec4f,
    // x: scale, y: translate x (uv), z: translate y (uv), w: unused
    transform: vec4f,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var scene_tex: texture_2d<f32>;
@group(0) @binding(2) var scene_sampler: sampler;
@group(0) @binding(3) var glow_tex: texture_2d<f32>;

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

fn hash(value: vec2f) -> f32 {
    return fract(sin(dot(value, vec2f(12.9898, 78.233))) * 43758.5453);
}

// The monochrome band tearing, faithful to sonnetGlitchFilter.ts: coarse rows shear strongly,
// sparse fine rows shiver, torn bands brighten.
fn glitch_shift(uv: vec2f, amount: f32, seed: f32, frame: vec2f) -> vec2f {
    let screen_y = uv.y * frame.y;
    let coarse_band = floor(screen_y / frame.y * 14.0);
    let fine_band = floor(screen_y / frame.y * 58.0);
    let coarse_noise = hash(vec2f(coarse_band, seed));
    let fine_noise = hash(vec2f(fine_band + 41.0, seed * 1.37));
    let coarse_gate = step(0.58, coarse_noise);
    let fine_gate = step(0.88, fine_noise);
    let coarse_shift = (coarse_noise * 2.0 - 1.0) * coarse_gate * amount * 0.11;
    let fine_shift = (fine_noise * 2.0 - 1.0) * fine_gate * amount * 0.018;
    return vec2f(coarse_shift + fine_shift, 0.0);
}

fn glitch_brighten(uv: vec2f, amount: f32, seed: f32, frame: vec2f) -> f32 {
    let screen_y = uv.y * frame.y;
    let coarse_band = floor(screen_y / frame.y * 14.0);
    let coarse_noise = hash(vec2f(coarse_band, seed));
    let coarse_gate = step(0.58, coarse_noise);
    return coarse_gate * amount * 0.24;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let frame = max(uniforms.output.xy, vec2f(1.0, 1.0));
    let texel = uniforms.output.zw;

    // The container transform about the centre, inverted into source space.
    var uv = (in.uv - vec2f(0.5, 0.5)) / max(uniforms.transform.x, 0.001) + vec2f(0.5, 0.5) - uniforms.transform.yz;

    // Glitch shears whole bands sideways before anything else samples.
    var brighten = 0.0;
    if uniforms.effects.z > 0.001 {
        uv += glitch_shift(uv, uniforms.effects.z, uniforms.effects.w, frame) * vec2f(frame.x * texel.x, 1.0);
        brighten = glitch_brighten(uv, uniforms.effects.z, uniforms.effects.w, frame);
    }

    var color: vec4f;
    let blur = uniforms.effects.y;
    if blur > 0.05 {
        // Small-kernel gaussian approximation; transitions only blur for a fifth of a second.
        let radius = blur * texel * 0.5;
        var acc = vec4f(0.0);
        var weight_sum = 0.0;
        for (var iy = -2; iy <= 2; iy += 1) {
            for (var ix = -2; ix <= 2; ix += 1) {
                let offset = vec2f(f32(ix), f32(iy)) * radius;
                let weight = exp(-(f32(ix * ix + iy * iy)) * 0.5);
                acc += textureSampleLevel(scene_tex, scene_sampler, uv + offset, 0.0) * weight;
                weight_sum += weight;
            }
        }
        color = acc / weight_sum;
    } else {
        color = textureSampleLevel(scene_tex, scene_sampler, uv, 0.0);
    }

    // Out-of-range samples during scaling read as transparent black, like the original's exposed bounds.
    color = vec4f(color.rgb + vec3f(brighten * color.a), color.a);
    // The drop-shadow glow: screen blending — 1 - (1 - a)(1 - b) — so the glow lifts the dark
    // surround without ever dimming the ink. The glow texture is premultiplied; un-premultiply
    // for the screen math, then use its alpha as the coverage of the effect.
    let glow = textureSampleLevel(glow_tex, scene_sampler, in.uv, 0.0);
    if glow.a > 0.001 {
        let glow_rgb = glow.rgb / max(glow.a, 0.001);
        let scene_rgb = color.rgb / max(color.a, 0.001);
        let screened = vec3f(1.0) - (vec3f(1.0) - scene_rgb) * (vec3f(1.0) - glow_rgb);
        let mixed = mix(scene_rgb, screened, min(glow.a, 1.0));
        color = vec4f(mixed * color.a, color.a);
    }
    let alpha = uniforms.effects.x;
    return vec4f(color.rgb * alpha, color.a * alpha);
}
