// Original sonnet/sonnetPostProcess.ts: the grain (pixi NoiseFilter) and contrast (pixi
// ColorMatrixFilter) steps of the opt-in post-process chain, merged into one pass because
// they are adjacent pointwise operations. Runs after the lens warp, before the print passes.

struct Uniforms {
    // xy: texture size in pixels, zw: 1 / texture size.
    input_size: vec4f,
    // zw: output frame size in pixels; xy unused.
    output_frame: vec4f,
    grain: f32,
    contrast: f32,
    seed: f32,
    pad0: f32,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var scene_tex: texture_2d<f32>;
@group(0) @binding(2) var scene_sampler: sampler;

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

// Pixi's noise filter randomness: a hash of the pixel position and the seed, stable per frame.
fn noise_hash(pixel: vec2f, seed: f32) -> f32 {
    let p = pixel + vec2f(seed * 127.1, seed * 311.7);
    return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.5453);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    var color = textureSample(scene_tex, scene_sampler, in.uv);
    if color.a > 0.0 {
        color = vec4f(color.rgb / color.a, color.a);
    }
    var rgb = color.rgb;
    if uniforms.grain > 0.0 {
        let pixel = in.uv * uniforms.input_size.xy;
        let n = noise_hash(pixel, uniforms.seed) * 2.0 - 1.0;
        rgb = clamp(rgb + vec3f(n * uniforms.grain), vec3f(0.0), vec3f(1.0));
    }
    if uniforms.contrast > 0.0 {
        // Pixi's contrast(amount, false) is a multiply around the midpoint: amount 0.5 of the
        // slider-scaled profile produces the 1.5x matrix multiplier of the original comment.
        let factor = 1.0 + uniforms.contrast;
        rgb = clamp((rgb - vec3f(0.5)) * factor + vec3f(0.5), vec3f(0.0), vec3f(1.0));
    }
    return vec4f(rgb * color.a, color.a);
}

// --- copy: plain sampling blit, the chain finale when post passes ran into a ping-pong texture ---
@fragment
fn fs_copy(in: VertexOutput) -> @location(0) vec4f {
    return textureSample(scene_tex, scene_sampler, in.uv);
}
