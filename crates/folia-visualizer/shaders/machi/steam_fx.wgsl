// machi steam: camera-facing noise-cut additive puffs, translated from machi/engine/fx/steam.ts.

struct SteamUniforms {
    view_proj: mat4x4f,
    view: mat4x4f,
    time_wind: vec4f, // x time, yz wind xz
    color: vec4f,
}

@group(0) @binding(0) var<uniform> steam: SteamUniforms;

struct SteamVertexInput {
    @location(0) quad: vec2f,
    @location(1) uv: vec2f,
    @location(2) source: vec4f, // xyz emitter, w period
    @location(3) seed: vec2f,   // phase,size
}

struct SteamVertexOutput {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) fade: f32,
    @location(2) noise_seed: f32,
}

@vertex
fn vs_steam(input: SteamVertexInput) -> SteamVertexOutput {
    let life = fract(steam.time_wind.x / input.source.w + input.seed.x);
    let rise = life * 1.6;
    let center = input.source.xyz + vec3f(
        steam.time_wind.y * life * 1.8 + sin(life * 6.0 + input.seed.x * 20.0) * 0.08,
        rise,
        steam.time_wind.z * life * 1.8,
    );
    let size = (0.25 + life * 0.9) * input.seed.y;
    let right = vec3f(steam.view[0][0], steam.view[1][0], steam.view[2][0]);
    let up = vec3f(steam.view[0][1], steam.view[1][1], steam.view[2][1]);
    let world = center + (right * input.quad.x + up * input.quad.y) * size;

    var out: SteamVertexOutput;
    out.clip = steam.view_proj * vec4f(world, 1.0);
    out.uv = input.uv;
    out.fade = smoothstep(0.0, 0.15, life) * (1.0 - smoothstep(0.55, 1.0, life));
    out.noise_seed = input.seed.x * 31.0;
    return out;
}

fn s_hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(12.7, 61.3))) * 43758.5453);
}

fn s_noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(s_hash(i), s_hash(i + vec2f(1.0, 0.0)), u.x),
        mix(s_hash(i + vec2f(0.0, 1.0)), s_hash(i + vec2f(1.0, 1.0)), u.x),
        u.y,
    );
}

@fragment
fn fs_steam(input: SteamVertexOutput) -> @location(0) vec4f {
    let c = input.uv - vec2f(0.5, 0.5);
    let shape = 1.0 - smoothstep(0.15, 0.5, length(c));
    let puff = s_noise(input.uv * 3.0 + vec2f(input.noise_seed, steam.time_wind.x * 0.2)) * 0.6
        + s_noise(input.uv * 6.5 - vec2f(steam.time_wind.x * 0.3, input.noise_seed)) * 0.4;
    let alpha = shape * smoothstep(0.25, 0.75, puff) * input.fade;
    // Additive pipeline blending; alpha is deliberately one as in the original ShaderMaterial.
    return vec4f(steam.color.rgb * alpha, 1.0);
}
