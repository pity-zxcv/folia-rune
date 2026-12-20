// Port of machi/engine/fx/weather.ts — rain streaks, ground splashes, eaves drips and
// falling snow as deterministic data plus CPU mirrors of their per-particle shader math.
// The original animates all four systems entirely in GPU shaders from `uTime`; this module
// preserves that math as pure functions so layout, lifecycle, density and uniform behaviour
// are testable before the WGSL/wgpu milestone. It intentionally does not create GPU objects.

use super::math::{
    Color, Vec2, Vec3, add3, fract_gl, hash_sin1, hex_to_linear, mix_color, scale_color, scale3, smoothstep, step, sub3,
};
use crate::seed_hash::Rng;

pub const RAIN_TOP: f64 = 9.5;
pub const MAX_ROOFS: usize = 4;
pub const MAX_GLINTS: usize = 3;
pub const RAIN_LENGTH: f64 = 0.42;
pub const RAIN_SPEED: f64 = 11.0;
pub const RAIN_OPACITY: f64 = 0.3;
pub const SPLASH_RATE: f64 = 1.6;
pub const DRIP_SPLASH_SECONDS: f64 = 0.28;
pub const DRIP_GRAVITY: f64 = 9.8;
pub const SNOW_BASE_SIZE: f64 = 0.05;
pub const SNOW_SIZE_JITTER: f64 = 0.06;

/// One roof rectangle in scene coordinates. Rain and snow land on its top; the same table is
/// shared with the snow-cover injection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roof {
    pub x0: f64,
    pub z0: f64,
    pub x1: f64,
    pub z1: f64,
    pub y: f64,
}

/// One drip emitter: horizontal position, fall span, period and phase 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drip {
    pub x: f64,
    pub z: f64,
    pub from: f64,
    pub to: f64,
    pub period: f64,
    pub phase: f64,
}

/// A light volume that makes raindrops or snowflakes glint: xyz position and radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glint {
    pub position: Vec3,
    pub radius: f64,
}

/// The scene-owned weather layout. `half` bounds precipitation to the plinth; `wind_yaw` is
/// around +y and `wind_slant` is horizontal metres per metre fallen.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherLayout {
    pub half: f64,
    pub ground_y: f64,
    pub roofs: Vec<Roof>,
    pub drips: Vec<Drip>,
    pub glints: Vec<Glint>,
    pub wind_yaw: f64,
    pub wind_slant: f64,
}

/// The four roof slots exactly as packed into the original shader uniforms: rectangles are
/// `(x0, z0, x1, z1)`; absent rectangles are zero and absent heights are -100.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SharedGround {
    pub roofs: [[f64; 4]; MAX_ROOFS],
    pub roof_y: [f64; MAX_ROOFS],
    pub ground_y: f64,
    pub half: f64,
}

pub fn pack_shared_ground(layout: &WeatherLayout) -> SharedGround {
    let mut roofs = [[0.0; 4]; MAX_ROOFS];
    let mut roof_y = [-100.0; MAX_ROOFS];
    for (index, roof) in layout.roofs.iter().take(MAX_ROOFS).enumerate() {
        roofs[index] = [roof.x0, roof.z0, roof.x1, roof.z1];
        roof_y[index] = roof.y;
    }
    SharedGround { roofs, roof_y, ground_y: layout.ground_y, half: layout.half }
}

/// CPU mirror of the shader's `kGround`: inside a roof rectangle the landing height is the
/// higher of the ground and that roof. Roof tests are strict exactly as in GLSL.
pub fn ground_height(shared: &SharedGround, x: f64, z: f64) -> f64 {
    let mut ground = shared.ground_y;
    for index in 0..MAX_ROOFS {
        let roof = shared.roofs[index];
        if x > roof[0] && x < roof[2] && z > roof[1] && z < roof[3] {
            ground = ground.max(shared.roof_y[index]);
        }
    }
    ground
}

/// Scene wind yaw/slant to the shader's xz wind vector.
pub fn wind_vector(wind_yaw: f64, wind_slant: f64) -> Vec2 {
    [wind_yaw.sin() * wind_slant, wind_yaw.cos() * wind_slant]
}

/// Pack up to three glint volumes. Missing lights are moved to y=-100 with a tiny radius,
/// matching the original's harmless but non-zero divisor.
pub fn pack_glints(glints: &[Glint]) -> [[f64; 4]; MAX_GLINTS] {
    let mut packed = [[0.0, -100.0, 0.0, 0.001]; MAX_GLINTS];
    for (index, glint) in glints.iter().take(MAX_GLINTS).enumerate() {
        packed[index] = [glint.position[0], glint.position[1], glint.position[2], glint.radius];
    }
    packed
}

/// The immutable per-light radii retained by the original object; per-frame glint strength
/// scales these radii rather than changing positions.
pub fn glint_radii(glints: &[Glint]) -> [f64; MAX_GLINTS] {
    let mut radii = [0.001; MAX_GLINTS];
    for (index, glint) in glints.iter().take(MAX_GLINTS).enumerate() {
        radii[index] = glint.radius;
    }
    radii
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeatherCounts {
    pub rain: usize,
    pub splash: usize,
    pub snow: usize,
}

pub const FULL_QUALITY_COUNTS: WeatherCounts = WeatherCounts { rain: 2000, splash: 560, snow: 1400 };
pub const PREVIEW_COUNTS: WeatherCounts = WeatherCounts { rain: 800, splash: 160, snow: 500 };

/// Deterministic replacement for the original constructor's `Math.random` streams. The draw
/// order follows the original exactly: all rain streak seeds, then all splash seeds, then all
/// snowflake seeds; each seed consumes four stream values.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherGeometryData {
    /// One seed per logical rain streak.
    pub rain_seeds: Vec<[f64; 4]>,
    /// Two vertices per streak; both copies of the seed are identical, as in `aSeed`.
    pub rain_vertex_seeds: Vec<[f64; 4]>,
    /// 0 for the falling head vertex, 1 for the trailing vertex.
    pub rain_ends: Vec<f64>,
    pub splash_seeds: Vec<[f64; 4]>,
    pub snow_seeds: Vec<[f64; 4]>,
    /// Drip instances as `(x, z, from, to)`.
    pub drip_instances: Vec<[f64; 4]>,
    /// Drip timing as `(period, phase)`.
    pub drip_timings: Vec<[f64; 2]>,
}

pub fn generate_weather_geometry(layout: &WeatherLayout, counts: WeatherCounts, rng: &mut Rng) -> WeatherGeometryData {
    let scatter = layout.half + 0.6;
    let mut rain_seeds = Vec::with_capacity(counts.rain);
    for _ in 0..counts.rain {
        rain_seeds.push([
            (rng.next() * 2.0 - 1.0) * scatter,
            (rng.next() * 2.0 - 1.0) * scatter,
            rng.next(),
            rng.next(),
        ]);
    }
    let mut rain_vertex_seeds = Vec::with_capacity(counts.rain * 2);
    let mut rain_ends = Vec::with_capacity(counts.rain * 2);
    for seed in &rain_seeds {
        for end in 0..2 {
            rain_vertex_seeds.push(*seed);
            rain_ends.push(end as f64);
        }
    }
    let mut splash_seeds = Vec::with_capacity(counts.splash);
    for _ in 0..counts.splash {
        splash_seeds.push([rng.next(), rng.next(), rng.next() * 10.0, rng.next()]);
    }
    let mut snow_seeds = Vec::with_capacity(counts.snow);
    for _ in 0..counts.snow {
        snow_seeds.push([
            (rng.next() * 2.0 - 1.0) * scatter,
            (rng.next() * 2.0 - 1.0) * scatter,
            rng.next(),
            rng.next(),
        ]);
    }
    WeatherGeometryData {
        rain_seeds,
        rain_vertex_seeds,
        rain_ends,
        splash_seeds,
        snow_seeds,
        drip_instances: layout.drips.iter().map(|d| [d.x, d.z, d.from, d.to]).collect(),
        drip_timings: layout.drips.iter().map(|d| [d.period, d.phase]).collect(),
    }
}

/// Rain line-segment uniforms. Shader behaviour: the vertex shader wraps each streak from
/// `RAIN_TOP` to its roof/ground height, slants both endpoints by `uWind`, fades the trailing
/// end to 15%, hides seeds above `uDensity`, clips just outside `uHalf`, and accumulates
/// Gaussian light glints. The fragment additively writes `mix(uColor,uGlintColor,glint)`
/// boosted by `1+2.2*glint`, premultiplied by alpha and opacity, with no depth write.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RainUniforms {
    pub time: f64,
    pub wind: Vec2,
    pub length: f64,
    pub speed: f64,
    pub density: f64,
    pub color: Color,
    pub glint_color: Color,
    pub glints: [[f64; 4]; MAX_GLINTS],
    pub opacity: f64,
}

/// Splash uniforms. Shader behaviour: every instance repeatedly chooses a hashed cell position
/// per integer cycle, expands a flat ring from 0.06 to 0.30 world units, fades as
/// `ring*(1-life)*1.1`, and is additive/no-depth like the rain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplashUniforms {
    pub time: f64,
    pub rate: f64,
    pub density: f64,
    pub color: Color,
}

/// Drip uniforms. Shader behaviour: a billboarded droplet falls with `0.5*9.8*t²` while
/// stretching vertically, then becomes a ground ring expanding from 0.05 to 0.21 for 0.28 s;
/// time outside those phases is parked at y=-50. The droplet pass is additive and double-sided.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DripUniforms {
    pub time: f64,
    pub color: Color,
    pub amount: f64,
}

/// Snow point uniforms. Shader behaviour: flakes wrap downward more slowly than rain, sway in
/// two sine frequencies plus 60% wind slant, fade near their landing height, use a soft
/// `gl_PointCoord` disc (discarding alpha below 0.01), and are transparent rather than additive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnowUniforms {
    pub time: f64,
    pub wind: Vec2,
    pub density: f64,
    pub pixels_per_unit: f64,
    pub color: Color,
    pub glint_color: Color,
    pub glints: [[f64; 4]; MAX_GLINTS],
}

/// Per-frame input supplied by the runtime.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherFrame {
    pub time: f64,
    /// Environment rain already scaled by audio, theme motion intensity and chorus.
    pub rain: f64,
    /// Environment snow scaled by theme motion intensity.
    pub snow: f64,
    /// Road wetness; eaves keep dripping after rain stops.
    pub wetness: f64,
    /// Light-glint strength, nearly zero in daylight.
    pub glint: f64,
    pub pixels_per_unit: f64,
}

/// The exact uniform/visibility result of `MachiWeather.update`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherUpdate {
    pub rain_visible: bool,
    pub splash_visible: bool,
    pub rain_density: f64,
    pub splash_density: f64,
    pub drips_visible: bool,
    pub drip_amount: f64,
    pub snow_visible: bool,
    pub snow_density: f64,
    pub glint_radii: [f64; MAX_GLINTS],
    pub time: f64,
    pub pixels_per_unit: f64,
}

pub fn update_weather(frame: WeatherFrame, base_glint_radii: [f64; MAX_GLINTS]) -> WeatherUpdate {
    let rain = frame.rain.min(1.0);
    let density = rain.max(0.15);
    let snow = frame.snow.min(1.0);
    let mut glint_radii = [0.001; MAX_GLINTS];
    for (index, radius) in base_glint_radii.iter().enumerate() {
        glint_radii[index] = (radius * frame.glint).max(0.001);
    }
    WeatherUpdate {
        rain_visible: rain > 0.01,
        splash_visible: rain > 0.01,
        rain_density: (rain * 4.0).min(1.0) * (0.35 + 0.65 * density),
        splash_density: (rain * 4.0).min(1.0) * (0.3 + 0.7 * density),
        drips_visible: frame.wetness > 0.05,
        drip_amount: (frame.wetness * 1.2).min(1.0),
        snow_visible: snow > 0.01,
        snow_density: snow * 0.85,
        glint_radii,
        time: frame.time,
        pixels_per_unit: frame.pixels_per_unit,
    }
}

/// Palette inputs needed for `syncColors`, all linear rgb.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherPalette {
    pub sky_bottom: Color,
    pub street_light: Color,
    pub interior_light: Color,
    pub hemi_sky: Color,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherColors {
    pub rain: Color,
    pub rain_glint: Color,
    pub splash: Color,
    pub drip: Color,
    pub snow: Color,
    pub snow_glint: Color,
}

/// Colour relationships from the original: rain is sky-bottom pulled 72% toward pale blue;
/// splashes are 80% of it; drips pick up 25% interior warmth; snow is near-white with 18% sky.
pub fn sync_weather_colors(palette: WeatherPalette) -> WeatherColors {
    let rain = mix_color(palette.sky_bottom, hex_to_linear(0xdfe9ff), 0.72);
    WeatherColors {
        rain,
        rain_glint: mix_color(palette.street_light, palette.interior_light, 0.4),
        splash: scale_color(rain, 0.8),
        drip: mix_color(rain, palette.interior_light, 0.25),
        snow: mix_color(hex_to_linear(0xf4f7fc), palette.hemi_sky, 0.18),
        snow_glint: palette.street_light,
    }
}

fn inside_half(x: f64, z: f64, half: f64) -> f64 {
    step(x.abs(), half + 0.1) * step(z.abs(), half + 0.1)
}

fn glint_at(point: Vec3, glints: [[f64; 4]; MAX_GLINTS]) -> f64 {
    let mut glint = 0.0;
    for light in glints {
        let d = sub3(point, [light[0], light[1], light[2]]);
        glint += (-(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) / (light[3] * light[3])).exp();
    }
    glint
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RainVertexFrame {
    pub head: Vec3,
    pub position: Vec3,
    pub ground: f64,
    pub alpha: f64,
    pub glint: f64,
}

/// CPU mirror of one rain vertex. `end` is 0 at the descending head and 1 at the trailing end.
pub fn rain_vertex_frame(
    seed: [f64; 4],
    end: f64,
    time: f64,
    shared: &SharedGround,
    wind: Vec2,
    length: f64,
    speed: f64,
    density: f64,
    glints: [[f64; 4]; MAX_GLINTS],
) -> RainVertexFrame {
    let base = [seed[0], seed[1]];
    let ground = ground_height(shared, base[0], base[1]);
    let fall = RAIN_TOP - ground;
    let local_speed = speed * (0.85 + 0.3 * seed[3]);
    let y = RAIN_TOP - (time * local_speed + seed[2] * fall).rem_euclid(fall);
    let drop = RAIN_TOP - y;
    let head = [base[0] + wind[0] * drop, y, base[1] + wind[1] * drop];
    let direction = {
        let raw = [-wind[0], 1.0, -wind[1]];
        let len = (raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2]).sqrt().max(1e-12);
        scale3(raw, 1.0 / len)
    };
    let mut position = add3(head, scale3(direction, length * end * (0.75 + 0.5 * seed[3])));
    position[1] = position[1].max(ground);
    let inside = inside_half(head[0], head[2], shared.half);
    let visible = step(seed[3], density);
    RainVertexFrame {
        head,
        position,
        ground,
        alpha: (1.0 - end * 0.85) * inside * visible * smoothstep(0.0, 0.6, y - ground),
        glint: glint_at(head, glints),
    }
}

/// Splash position/lifecycle for one instance at one time. Positions rehash every integer
/// cycle, so a ring does not jump back to its previous cell when its life wraps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplashFrame {
    pub position_xz: Vec2,
    pub ground: f64,
    pub cycle_index: f64,
    pub life: f64,
    pub size: f64,
    pub visible: bool,
}

pub fn splash_frame(seed: [f64; 4], time: f64, rate: f64, density: f64, shared: &SharedGround) -> SplashFrame {
    let cycle = time * rate * (0.8 + 0.4 * seed[3]) + seed[2];
    let index = cycle.floor();
    let life = fract_gl(cycle);
    let h = |n| hash_sin1(n, 43758.5453123);
    let mut p = [h(index * 12.9898 + seed[0] * 78.233) * 2.0 - 1.0, h(index * 39.346 + seed[1] * 11.135) * 2.0 - 1.0];
    p[0] *= shared.half - 0.05;
    p[1] *= shared.half - 0.05;
    let ground = ground_height(shared, p[0], p[1]);
    let visible = step(seed[3], density) != 0.0;
    SplashFrame {
        position_xz: p,
        ground,
        cycle_index: index,
        life,
        size: (0.06 + 0.24 * life) * if visible { 1.0 } else { 0.0 },
        visible,
    }
}

/// The splash fragment's annulus: uv is the quad coordinate 0..1.
pub fn splash_alpha(uv: Vec2, life: f64) -> f64 {
    let dx = uv[0] - 0.5;
    let dy = uv[1] - 0.5;
    let d = (dx * dx + dy * dy).sqrt() * 2.0;
    let ring = smoothstep(0.62, 0.86, d) * (1.0 - smoothstep(0.86, 1.0, d));
    ring * (1.0 - life) * 1.1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DripMode {
    Falling,
    Splashing,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DripFrame {
    pub mode: DripMode,
    /// Phase time inside the emitter's period.
    pub t: f64,
    pub fall_time: f64,
    pub center: Vec3,
    /// Vertical extent multiplier applied to the unit quad while falling.
    pub stretch: f64,
    /// Horizontal/vertical ground-ring radius multiplier while splashing.
    pub spread: f64,
    pub fade: f64,
}

/// The drip lifecycle is a small state machine: falling for the ballistic fall time, splashing
/// for 0.28 seconds, then hidden for the remainder of the emitter's period.
pub fn drip_frame(drip: Drip, time: f64) -> DripFrame {
    let height = drip.from - drip.to;
    let fall_time = (2.0 * height / DRIP_GRAVITY).sqrt();
    if drip.period <= 0.0 {
        return DripFrame {
            mode: DripMode::Hidden,
            t: 0.0,
            fall_time,
            center: [0.0, -50.0, 0.0],
            stretch: 0.0,
            spread: 0.0,
            fade: 0.0,
        };
    }
    let t = (time + drip.phase * drip.period).rem_euclid(drip.period);
    if t < fall_time {
        let y = drip.from - 0.5 * DRIP_GRAVITY * t * t;
        DripFrame {
            mode: DripMode::Falling,
            t,
            fall_time,
            center: [drip.x, y, drip.z],
            stretch: 0.03 + 0.05 * (t / fall_time),
            spread: 0.0,
            fade: 1.0,
        }
    } else if t < fall_time + DRIP_SPLASH_SECONDS {
        let s = (t - fall_time) / DRIP_SPLASH_SECONDS;
        DripFrame {
            mode: DripMode::Splashing,
            t,
            fall_time,
            center: [drip.x, drip.to + 0.014, drip.z],
            stretch: 0.0,
            spread: 0.05 + 0.16 * s,
            fade: 1.0 - s,
        }
    } else {
        DripFrame {
            mode: DripMode::Hidden,
            t,
            fall_time,
            center: [0.0, -50.0, 0.0],
            stretch: 0.0,
            spread: 0.0,
            fade: 0.0,
        }
    }
}

/// Fragment alpha shared by drips and their splash rings; mode false is falling, true splashing.
pub fn drip_alpha(uv: Vec2, splashing: bool) -> f64 {
    let c = [uv[0] - 0.5, uv[1] - 0.5];
    if !splashing {
        let d = (c[0] * c[0] + (c[1] * 0.55) * (c[1] * 0.55)).sqrt();
        1.0 - smoothstep(0.3, 0.5, d)
    } else {
        let d = (c[0] * c[0] + c[1] * c[1]).sqrt() * 2.0;
        smoothstep(0.6, 0.85, d) * (1.0 - smoothstep(0.85, 1.0, d)) * 0.8
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnowVertexFrame {
    pub position: Vec3,
    pub ground: f64,
    pub alpha: f64,
    pub glint: f64,
    pub point_size: f64,
}

/// CPU mirror of one snowflake vertex.
pub fn snow_vertex_frame(
    seed: [f64; 4],
    time: f64,
    shared: &SharedGround,
    wind: Vec2,
    density: f64,
    pixels_per_unit: f64,
    glints: [[f64; 4]; MAX_GLINTS],
) -> SnowVertexFrame {
    let base = [seed[0], seed[1]];
    let ground = ground_height(shared, base[0], base[1]);
    let fall = RAIN_TOP - ground;
    let speed = 0.75 + 0.45 * seed[3];
    let y = RAIN_TOP - (time * speed + seed[2] * fall).rem_euclid(fall);
    let drop = RAIN_TOP - y;
    let sway = (time * 1.1 + seed[2] * 40.0).sin() * 0.22 + (time * 2.3 + seed[3] * 23.0).sin() * 0.08;
    let position = [base[0] + wind[0] * drop * 0.6 + sway, y, base[1] + wind[1] * drop * 0.6 + sway * 0.6];
    let inside = inside_half(position[0], position[2], shared.half);
    let visible = step(seed[3], density);
    SnowVertexFrame {
        position,
        ground,
        alpha: inside * visible * smoothstep(0.0, 0.35, y - ground),
        glint: glint_at(position, glints),
        point_size: (SNOW_BASE_SIZE + SNOW_SIZE_JITTER * seed[3]) * pixels_per_unit * visible,
    }
}

/// Soft point-disc alpha from the snow fragment shader.
pub fn snow_disc_alpha(point_coord: Vec2, vertex_alpha: f64) -> f64 {
    let dx = point_coord[0] - 0.5;
    let dy = point_coord[1] - 0.5;
    let d = (dx * dx + dy * dy).sqrt() * 2.0;
    (1.0 - smoothstep(0.35, 1.0, d)) * vertex_alpha
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> WeatherLayout {
        WeatherLayout {
            half: 6.0,
            ground_y: 0.1,
            roofs: vec![
                Roof { x0: -2.0, z0: -1.0, x1: 2.0, z1: 1.0, y: 3.0 },
                Roof { x0: 3.0, z0: 3.0, x1: 4.0, z1: 4.0, y: 2.0 },
            ],
            drips: vec![Drip { x: 1.0, z: -2.0, from: 2.0, to: 0.1, period: 1.4, phase: 0.25 }],
            glints: vec![Glint { position: [0.0, 5.0, 0.0], radius: 1.5 }],
            wind_yaw: std::f64::consts::FRAC_PI_2,
            wind_slant: 0.2,
        }
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn roofs_pack_and_raise_only_inside_their_rectangle() {
        let shared = pack_shared_ground(&layout());
        assert_eq!(shared.roofs[0], [-2.0, -1.0, 2.0, 1.0]);
        assert_eq!(shared.roof_y[2], -100.0, "unused roof slots stay impossible");
        close(ground_height(&shared, 0.0, 0.0), 3.0);
        close(ground_height(&shared, 2.1, 0.0), 0.1);
        close(ground_height(&shared, 2.0, 0.0), 0.1);
        assert_eq!(ground_height(&shared, 2.0, 0.0), 0.1, "rectangle edges are strict");
    }

    #[test]
    fn wind_matches_yaw_and_glints_pack_defaults() {
        close(wind_vector(0.0, 0.2)[0], 0.0);
        close(wind_vector(0.0, 0.2)[1], 0.2);
        close(wind_vector(std::f64::consts::FRAC_PI_2, 0.2)[0], 0.2);
        let packed = pack_glints(&layout().glints);
        assert_eq!(packed[0], [0.0, 5.0, 0.0, 1.5]);
        assert_eq!(packed[1], [0.0, -100.0, 0.0, 0.001]);
    }

    #[test]
    fn generated_weather_is_deterministic_and_in_range() {
        let layout = layout();
        let counts = WeatherCounts { rain: 8, splash: 5, snow: 7 };
        let mut a = Rng::from_str("weather-test");
        let mut b = Rng::from_str("weather-test");
        let first = generate_weather_geometry(&layout, counts, &mut a);
        let second = generate_weather_geometry(&layout, counts, &mut b);
        assert_eq!(first, second);
        assert_eq!(first.rain_vertex_seeds.len(), 16);
        assert_eq!(
            first.rain_ends,
            vec![0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0]
        );
        for seed in &first.rain_seeds {
            assert!(seed[0].abs() <= 6.6 && seed[1].abs() <= 6.6);
            assert!((0.0..1.0).contains(&seed[2]) && (0.0..1.0).contains(&seed[3]));
        }
        for seed in &first.splash_seeds {
            assert!((0.0..10.0).contains(&seed[2]));
        }
        assert_eq!(first.drip_instances, vec![[1.0, -2.0, 2.0, 0.1]]);
        assert_eq!(first.drip_timings, vec![[1.4, 0.25]]);
    }

    #[test]
    fn rain_vertex_wraps_slants_fades_and_glints() {
        let shared = pack_shared_ground(&layout());
        let glints = pack_glints(&layout().glints);
        let seed = [0.0, 0.0, 0.0, 1.0];
        let speed = 11.0 * 1.15;
        let time = 4.5 / speed;
        let frame = rain_vertex_frame(seed, 0.0, time, &shared, [0.0, 0.0], RAIN_LENGTH, 11.0, 1.0, glints);
        close(frame.head[1], 5.0);
        close(frame.glint, 1.0);
        assert!(frame.alpha > 0.99);
        let tail = rain_vertex_frame(seed, 1.0, time, &shared, [0.0, 0.0], RAIN_LENGTH, 11.0, 1.0, glints);
        close(tail.alpha, frame.alpha * 0.15);
        assert!(tail.position[1] > frame.position[1], "the trailing end is above the falling head");
    }

    #[test]
    fn rain_respects_roof_landing_height() {
        let shared = pack_shared_ground(&layout());
        let seed = [0.0, 0.0, 0.0, 0.5];
        let frame = rain_vertex_frame(seed, 0.0, 0.0, &shared, [0.0, 0.0], RAIN_LENGTH, 11.0, 1.0, pack_glints(&[]));
        close(frame.ground, 3.0);
        close(frame.head[1], RAIN_TOP);
    }

    #[test]
    fn splash_positions_rehash_each_cycle_and_grow() {
        let shared = pack_shared_ground(&layout());
        let seed = [0.25, 0.75, 0.0, 0.0];
        let rate = SPLASH_RATE;
        let first = splash_frame(seed, 0.25, rate, 1.0, &shared);
        let factor = 0.8;
        let second = splash_frame(seed, 0.25 + 1.0 / (rate * factor), rate, 1.0, &shared);
        close(first.life, second.life);
        assert_ne!(first.position_xz, second.position_xz, "the next cycle chooses a new hashed landing spot");
        assert!(first.position_xz[0].abs() <= 5.95 && first.position_xz[1].abs() <= 5.95);
        close(first.size, 0.06 + 0.24 * first.life);
        assert!(
            splash_alpha([0.5, 0.91], 0.0) > splash_alpha([0.5, 0.5], 0.0),
            "the ring is annular, not a filled disc"
        );
    }

    #[test]
    fn drip_lifecycle_falls_splashes_then_hides() {
        let drip = Drip { x: 1.0, z: 2.0, from: 2.0, to: 0.0, period: 1.2, phase: 0.0 };
        let fall_time = (2.0 * 2.0 / 9.8f64).sqrt();
        let start = drip_frame(drip, 0.0);
        assert_eq!(start.mode, DripMode::Falling);
        close(start.center[1], 2.0);
        let mid = drip_frame(drip, fall_time * 0.5);
        assert!(mid.center[1] < 2.0 && mid.center[1] > 0.5);
        assert!(mid.stretch > start.stretch, "the droplet stretches as it accelerates");
        let splash = drip_frame(drip, fall_time + 0.14);
        assert_eq!(splash.mode, DripMode::Splashing);
        close(splash.center[1], 0.014);
        assert!(splash.spread > 0.05 && splash.fade < 1.0);
        let hidden = drip_frame(drip, fall_time + 0.29);
        assert_eq!(hidden.mode, DripMode::Hidden);
        assert_eq!(hidden.center, [0.0, -50.0, 0.0]);
    }

    #[test]
    fn snow_sways_sizes_and_honours_density() {
        let shared = pack_shared_ground(&layout());
        let seed = [0.0, 0.0, 0.0, 0.5];
        let frame = snow_vertex_frame(seed, 1.0, &shared, [0.2, 0.0], 0.75, 100.0, pack_glints(&[]));
        assert!(frame.position[0].abs() > 0.0, "sway moves the flake sideways");
        close(frame.point_size, (0.05 + 0.06 * 0.5) * 100.0);
        let hidden = snow_vertex_frame(seed, 1.0, &shared, [0.2, 0.0], 0.25, 100.0, pack_glints(&[]));
        assert_eq!(hidden.point_size, 0.0);
        assert_eq!(hidden.alpha, 0.0);
        assert!(snow_disc_alpha([0.5, 0.5], 1.0) > 0.99);
        assert_eq!(snow_disc_alpha([0.0, 0.5], 1.0), 0.0);
    }

    #[test]
    fn update_matches_the_original_density_visibility_and_glint_math() {
        let update = update_weather(
            WeatherFrame { time: 12.0, rain: 0.5, snow: 0.5, wetness: 0.5, glint: 0.4, pixels_per_unit: 91.0 },
            [2.0, 0.0, 3.0],
        );
        assert!(update.rain_visible && update.splash_visible && update.drips_visible && update.snow_visible);
        close(update.rain_density, 0.675);
        close(update.splash_density, 0.65);
        close(update.drip_amount, 0.6);
        close(update.snow_density, 0.425);
        for (actual, expected) in update.glint_radii.iter().zip([0.8, 0.001, 1.2]) {
            close(*actual, expected);
        }
        close(update.time, 12.0);
        close(update.pixels_per_unit, 91.0);
    }

    #[test]
    fn update_thresholds_hide_empty_systems() {
        let update = update_weather(
            WeatherFrame { time: 0.0, rain: 0.01, snow: 0.005, wetness: 0.05, glint: 0.0, pixels_per_unit: 60.0 },
            [1.0, 1.0, 1.0],
        );
        assert!(!update.rain_visible && !update.splash_visible && !update.drips_visible && !update.snow_visible);
        assert_eq!(update.glint_radii, [0.001, 0.001, 0.001]);
    }

    #[test]
    fn colors_follow_the_palette_mixes() {
        let palette = WeatherPalette {
            sky_bottom: [0.2, 0.3, 0.4],
            street_light: [1.0, 0.8, 0.5],
            interior_light: [1.0, 0.5, 0.2],
            hemi_sky: [0.1, 0.2, 0.5],
        };
        let colors = sync_weather_colors(palette);
        let expected_rain = mix_color(palette.sky_bottom, hex_to_linear(0xdfe9ff), 0.72);
        assert_eq!(colors.rain, expected_rain);
        assert_eq!(colors.splash, scale_color(expected_rain, 0.8));
        assert_eq!(colors.drip, mix_color(expected_rain, palette.interior_light, 0.25));
        assert_eq!(colors.snow_glint, palette.street_light);
    }
}
