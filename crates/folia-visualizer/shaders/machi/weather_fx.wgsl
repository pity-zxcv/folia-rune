// machi weather particles: rain line segments, ground splash rings, eaves drips and snow billboards.
// This is a WGSL translation of machi/engine/fx/weather.ts. All particle motion is stateless:
// per-instance seeds plus uTime reproduce the original GPU-side lifecycle exactly.

struct WeatherUniforms {
    view_proj: mat4x4f,
    view: mat4x4f,
    time_wind: vec4f,       // x time, yz wind xz
    ground_density: vec4f,  // x ground y, y half extent, z rain density, w splash density
    rain_params: vec4f,     // x length, y speed, z opacity, w snow density
    splash_params: vec4f,   // x rate, y pixels per unit, z drip amount
    rain_color: vec4f,
    rain_glint_color: vec4f,
    splash_color: vec4f,
    drip_color: vec4f,
    snow_color: vec4f,
    snow_glint_color: vec4f,
    glints: array<vec4f, 3>,
    roofs: array<vec4f, 4>, // x0,z0,x1,z1
    roof_y: vec4f,
}

@group(0) @binding(0) var<uniform> weather: WeatherUniforms;

const RAIN_TOP: f32 = 9.5;

// GLSL mod() is floor-based, unlike WGSL's truncating % operator.
fn mod_gl(x: f32, y: f32) -> f32 {
    return x - y * floor(x / y);
}

fn k_hash1(n: f32) -> f32 {
    return fract(sin(n) * 43758.5453123);
}

fn k_ground(p: vec2f) -> f32 {
    var ground = weather.ground_density.x;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let r = weather.roofs[i];
        if p.x > r.x && p.x < r.z && p.y > r.y && p.y < r.w {
            ground = max(ground, weather.roof_y[i]);
        }
    }
    return ground;
}

fn inside_half(x: f32, z: f32) -> f32 {
    return step(abs(x), weather.ground_density.y + 0.1) * step(abs(z), weather.ground_density.y + 0.1);
}

fn glint_at(point: vec3f) -> f32 {
    var glint = 0.0;
    for (var i = 0u; i < 3u; i = i + 1u) {
        let d = point - weather.glints[i].xyz;
        let radius = weather.glints[i].w;
        glint = glint + exp(-dot(d, d) / (radius * radius));
    }
    return glint;
}

// ——— Rain streaks ————————————————————————————————————————————————————————

struct RainVertexInput {
    @location(0) seed: vec4f,
    @location(1) end_factor: f32,
}

struct RainVertexOutput {
    @builtin(position) clip: vec4f,
    @location(0) alpha: f32,
    @location(1) glint: f32,
}

@vertex
fn vs_rain(input: RainVertexInput) -> RainVertexOutput {
    let base = input.seed.xy;
    let ground = k_ground(base);
    let fall = RAIN_TOP - ground;
    let speed = weather.rain_params.y * (0.85 + 0.3 * input.seed.w);
    let y = RAIN_TOP - mod_gl(weather.time_wind.x * speed + input.seed.z * fall, fall);
    let drop = RAIN_TOP - y;
    let wind = weather.time_wind.yz;
    let head = vec3f(base.x + wind.x * drop, y, base.y + wind.y * drop);
    let direction = normalize(vec3f(-wind.x, 1.0, -wind.y));
    var position = head + direction * weather.rain_params.x * input.end_factor * (0.75 + 0.5 * input.seed.w);
    position.y = max(position.y, ground);
    let inside = inside_half(head.x, head.z);
    let visible = step(input.seed.w, weather.ground_density.z);

    var out: RainVertexOutput;
    out.clip = weather.view_proj * vec4f(position, 1.0);
    out.alpha = (1.0 - input.end_factor * 0.85) * inside * visible * smoothstep(0.0, 0.6, y - ground);
    out.glint = glint_at(head);
    return out;
}

@fragment
fn fs_rain(input: RainVertexOutput) -> @location(0) vec4f {
    let glint = min(1.0, input.glint);
    let color = mix(weather.rain_color.rgb, weather.rain_glint_color.rgb, glint) * (1.0 + 2.2 * glint);
    // Additive pipeline blending: the original writes alpha-premultiplied rgb with alpha=1.
    return vec4f(color * input.alpha * weather.rain_params.z, 1.0);
}

// ——— Ground splash rings ————————————————————————————————————————————————

struct SplashVertexInput {
    @location(0) quad: vec2f,
    @location(1) uv: vec2f,
    @location(2) seed: vec4f,
}

struct SplashVertexOutput {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) life: f32,
}

@vertex
fn vs_splash(input: SplashVertexInput) -> SplashVertexOutput {
    let cycle = weather.time_wind.x * weather.splash_params.x * (0.8 + 0.4 * input.seed.w) + input.seed.z;
    let index = floor(cycle);
    let life = fract(cycle);
    var p = vec2f(
        k_hash1(index * 12.9898 + input.seed.x * 78.233),
        k_hash1(index * 39.346 + input.seed.y * 11.135),
    ) * 2.0 - vec2f(1.0, 1.0);
    p = p * (weather.ground_density.y - 0.05);
    let ground = k_ground(p);
    let visible = step(input.seed.w, weather.ground_density.w);
    let size = (0.06 + 0.24 * life) * visible;
    let world = vec3f(p.x + input.quad.x * size, ground + 0.012, p.y + input.quad.y * size);

    var out: SplashVertexOutput;
    out.clip = weather.view_proj * vec4f(world, 1.0);
    out.uv = input.uv;
    out.life = life;
    return out;
}

@fragment
fn fs_splash(input: SplashVertexOutput) -> @location(0) vec4f {
    let d = length(input.uv - vec2f(0.5, 0.5)) * 2.0;
    let ring = smoothstep(0.62, 0.86, d) * (1.0 - smoothstep(0.86, 1.0, d));
    let alpha = ring * (1.0 - input.life) * 1.1;
    return vec4f(weather.splash_color.rgb * alpha, 1.0);
}

// ——— Eaves drips ————————————————————————————————————————————————————————

struct DripVertexInput {
    @location(0) quad: vec2f,
    @location(1) uv: vec2f,
    @location(2) drip: vec4f,  // x,z,from,to
    @location(3) timing: vec2f, // period,phase
}

struct DripVertexOutput {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) mode: f32,
    @location(2) fade: f32,
}

@vertex
fn vs_drip(input: DripVertexInput) -> DripVertexOutput {
    let height = input.drip.z - input.drip.w;
    let fall_time = sqrt(2.0 * height / 9.8);
    let splash_time = 0.28;
    let period = max(input.timing.x, 0.001);
    let t = mod_gl(weather.time_wind.x + input.timing.y * period, period);
    // Row zero of the view matrix is camera right in world space (the same GLSL matrix indexing
    // expression as the original). Falling drops intentionally use world-up, not camera-up.
    let right = vec3f(weather.view[0][0], weather.view[1][0], weather.view[2][0]);
    var world: vec3f;
    var mode = 0.0;
    var fade = 1.0;
    if t < fall_time {
        let y = input.drip.z - 0.5 * 9.8 * t * t;
        let stretch = 0.03 + 0.05 * (t / fall_time);
        world = vec3f(input.drip.x, y, input.drip.y) + right * input.quad.x * 0.026 + vec3f(0.0, 1.0, 0.0) * input.quad.y * stretch;
    } else if t < fall_time + splash_time {
        let s = (t - fall_time) / splash_time;
        world = vec3f(
            input.drip.x + input.quad.x * (0.05 + 0.16 * s),
            input.drip.w + 0.014,
            input.drip.y + input.quad.y * (0.05 + 0.16 * s),
        );
        mode = 1.0;
        fade = 1.0 - s;
    } else {
        world = vec3f(0.0, -50.0, 0.0);
        fade = 0.0;
    }

    var out: DripVertexOutput;
    out.clip = weather.view_proj * vec4f(world, 1.0);
    out.uv = input.uv;
    out.mode = mode;
    out.fade = fade;
    return out;
}

@fragment
fn fs_drip(input: DripVertexOutput) -> @location(0) vec4f {
    let c = input.uv - vec2f(0.5, 0.5);
    var alpha = 0.0;
    if input.mode < 0.5 {
        alpha = 1.0 - smoothstep(0.3, 0.5, length(c * vec2f(1.0, 0.55)));
    } else {
        let d = length(c) * 2.0;
        alpha = smoothstep(0.6, 0.85, d) * (1.0 - smoothstep(0.85, 1.0, d)) * 0.8;
    }
    return vec4f(weather.drip_color.rgb * alpha * input.fade * 1.3 * weather.splash_params.z, 1.0);
}

// ——— Snow billboards ————————————————————————————————————————————————————

struct SnowVertexInput {
    @location(0) quad: vec2f,
    @location(1) uv: vec2f,
    @location(2) seed: vec4f,
}

struct SnowVertexOutput {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) alpha: f32,
    @location(2) glint: f32,
}

@vertex
fn vs_snow(input: SnowVertexInput) -> SnowVertexOutput {
    let base = input.seed.xy;
    let ground = k_ground(base);
    let fall = RAIN_TOP - ground;
    let speed = 0.75 + 0.45 * input.seed.w;
    let y = RAIN_TOP - mod_gl(weather.time_wind.x * speed + input.seed.z * fall, fall);
    let drop = RAIN_TOP - y;
    let sway = sin(weather.time_wind.x * 1.1 + input.seed.z * 40.0) * 0.22
        + sin(weather.time_wind.x * 2.3 + input.seed.w * 23.0) * 0.08;
    let wind = weather.time_wind.yz;
    let center = vec3f(base.x + wind.x * drop * 0.6 + sway, y, base.y + wind.y * drop * 0.6 + sway * 0.6);
    let inside = inside_half(center.x, center.z);
    let visible = step(input.seed.w, weather.rain_params.w);
    // The original used gl_PointSize: size-world-units × pixelsPerUnit pixels. wgpu has no
    // point-size vertex output, so these are camera-facing quads whose world size is the same
    // coefficient; under machi's orthographic camera that produces the same pixel size.
    let size = (0.05 + 0.06 * input.seed.w) * visible;
    let right = vec3f(weather.view[0][0], weather.view[1][0], weather.view[2][0]);
    let up = vec3f(weather.view[0][1], weather.view[1][1], weather.view[2][1]);
    let world = center + (right * input.quad.x + up * input.quad.y) * size;

    var out: SnowVertexOutput;
    out.clip = weather.view_proj * vec4f(world, 1.0);
    out.uv = input.uv;
    out.alpha = inside * visible * smoothstep(0.0, 0.35, y - ground);
    out.glint = glint_at(center);
    return out;
}

@fragment
fn fs_snow(input: SnowVertexOutput) -> @location(0) vec4f {
    let d = length(input.uv - vec2f(0.5, 0.5)) * 2.0;
    let alpha = (1.0 - smoothstep(0.35, 1.0, d)) * input.alpha;
    if alpha < 0.01 {
        discard;
    }
    let color = mix(weather.snow_color.rgb, weather.snow_glint_color.rgb, min(1.0, input.glint) * 0.6);
    return vec4f(color, alpha * 0.9);
}
