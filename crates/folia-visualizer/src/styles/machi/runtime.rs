// createMachiRuntime integration logic — frame loop, environment stepping, scene lifecycle.
// This is the logic-first port of machi/createMachiRuntime.ts. It deliberately owns no GPU
// objects: every frame is reduced to pure state plus the uniforms/flags a wgpu renderer will
// consume. The original's construction order and render-target chain are preserved below as
// structural data for the GPU milestone.

use folia_core::{AnimationIntensity, BeatEvent, DrumHits, Line, Theme};

use crate::seed_hash::hash_seed;
use crate::styles::machi::beat_fx::{self, BeatFrame, BeatFxInput};
use crate::styles::machi::camera::{self, CustomView, MachiView, Vec3};
use crate::styles::machi::clock::MachiClock;
use crate::styles::machi::director::{self, AudioFollower, BoardTarget};
use crate::styles::machi::environment::{self, EnvironmentLook, EnvironmentState, EnvironmentTarget, WeatherKind};
use crate::styles::machi::lens::{LensParams, resolve_lens};
use crate::styles::machi::materials::ColorBlend;
use crate::styles::machi::palette::{MachiPalette, PaletteTheme, resolve_palette};
use crate::styles::machi::quality::{self, DegradeState, RenderQuality, RenderQualityOptions};
use crate::styles::machi::types::{MachiCameraView as TuningView, MachiTuning, RenderScale, resolve_machi_scene_id};
use crate::styles::machi::{sky_lights, types as tuning_types};

// ——— Exact constants from createMachiRuntime.ts ————————————————————————————————

/// Theme animation intensity → weather/sign motion multiplier.
pub const INTENSITY_SCALE_CALM: f64 = 0.7;
pub const INTENSITY_SCALE_NORMAL: f64 = 1.0;
pub const INTENSITY_SCALE_CHAOTIC: f64 = 1.3;
/// Per-window traffic chance by theme animation intensity.
pub const TRAFFIC_CHANCE_CALM: f64 = 0.4;
pub const TRAFFIC_CHANCE_NORMAL: f64 = 0.6;
pub const TRAFFIC_CHANCE_CHAOTIC: f64 = 0.78;
/// Automatic quality degradation is examined at most this often.
pub const DEGRADE_WINDOW_MS: f64 = 2500.0;
/// Startup/quality-change warmup excluded from degradation decisions.
pub const DEGRADE_SETTLE_MS: f64 = 10000.0;
/// Theme edits repaint signs after this debounce.
pub const SIGN_REPAINT_DEBOUNCE_MS: f64 = 150.0;
/// The next lyric line is preheated this far ahead.
pub const PREHEAT_LEAD_SECONDS: f64 = 2.5;
/// The automatic time-of-day clock is checked this often.
pub const CLOCK_CHECK_MS: f64 = 30_000.0;
/// Scene crossfade durations in seconds.
pub const SCENE_FADE_OUT: f64 = 0.18;
pub const SCENE_FADE_IN: f64 = 0.32;
/// ColorBlend's original default exponential damp rate.
pub const COLOR_DAMP_RATE: f32 = 2.4;
/// Frame intervals outside this range do not count for adaptive quality.
pub const FRAME_INTERVAL_MAX_MS: f64 = 100.0;
pub const FRAME_TIMES_CAPACITY: usize = 120;
pub const FRAME_TIMES_REQUIRED: usize = 60;
/// Post constants passed to the lens pass every frame.
pub const POST_ABERRATION: f64 = 0.014;
pub const POST_VIGNETTE: f64 = 0.55;
pub const POST_GRAIN: f64 = 0.032;
/// The original camera's fixed orthographic orbit distance.
pub const CAMERA_DISTANCE: f64 = 60.0;
/// Bottom strip reserved for subtitles in the orthographic frustum (camera.rs keeps this
/// private because its pure fitter returns only the resulting target shift).
pub const CAMERA_SUBTITLE_RESERVE: f64 = 0.05;
pub const CAMERA_NEAR: f64 = 0.1;
pub const CAMERA_FAR: f64 = 200.0;

pub fn intensity_scale(intensity: AnimationIntensity) -> f64 {
    match intensity {
        AnimationIntensity::Calm => INTENSITY_SCALE_CALM,
        AnimationIntensity::Normal => INTENSITY_SCALE_NORMAL,
        AnimationIntensity::Chaotic => INTENSITY_SCALE_CHAOTIC,
    }
}

pub fn traffic_chance(intensity: AnimationIntensity) -> f64 {
    match intensity {
        AnimationIntensity::Calm => TRAFFIC_CHANCE_CALM,
        AnimationIntensity::Normal => TRAFFIC_CHANCE_NORMAL,
        AnimationIntensity::Chaotic => TRAFFIC_CHANCE_CHAOTIC,
    }
}

// ——— GPU construction blueprint (documentation/data, deliberately not objects) ———
//
// The three.js runtime constructs exactly one WebGL context and rebuilds scenes inside it:
//
// * renderer: antialias=false (AA lives in post), alpha=transparent-mode, powerPreference=
//   "high-performance", stencil=false; outputColorSpace=sRGB; NeutralToneMapping exposure 1.0;
//   shadowMap enabled with PCFShadowMap, autoUpdate=false; info.autoReset=false;
//   debug.checkShaderErrors only in development. The canvas starts visibility:hidden until the
//   first warmed frame.
// * scene target: a half-float HDR WebGLRenderTarget with an UnsignedIntType DepthTexture and
//   quality-dependent MSAA samples. It is not one of the composer's ping-pong buffers. A second
//   half-float "lit" target belongs to the atmosphere pass. Composer ping-pong targets are
//   unsigned-byte, depthless display-color buffers.
// * reflection target: half-float, depth enabled, mipmapped (LinearMipmapLinear), initially
//   0.3× resolution even when reflections are off; active resolution is 0.3×/0.5× by quality.
//   The mirror camera is restricted to layer 1 (MACHI_REFLECT_LAYER) and the pass is skipped
//   unless wetness > 0.02 and reflection_scale > 0.
// * composer pass order is exact and important:
//     1. MachiAtmospherePass — reads scene color/depth, draws ink lines, ground mist and two
//        scene-filled fog glows, clouds/stars/haze/lightning into the lit HDR target;
//     2. MachiBloomPass — quarter-resolution chain (BLOOM_SCALE=4), disabled-but-precompiled
//        when strength reaches zero;
//     3. MachiStreakPass — horizontal streaks, likewise low-resolution;
//     4. MachiLensPass — AFTER bloom and streaks because it samples and adds their textures;
//        this is the tilt-shift/depth-of-field lens pass. It also applies chromatic aberration,
//        vignette, grain, Neutral tone mapping and sRGB output. Its DoF bokeh layer is gated by
//        quality.dof, but the pass itself always runs;
//     5. FXAAPass;
//     6. SMAAPass.
//   At most one of FXAA/SMAA is enabled. If neither is enabled the lens pass is the final pass
//   to screen. AA intentionally runs after the lens pass in sRGB display space; the ink lines
//   are drawn in atmosphere and are not covered by scene-target MSAA.
// * shadows: one directional moon/sun light, PCF shadow map, autoUpdate=false. Size is 0/1024/
//   2048 by quality. Scene logic invalidates on moving geometry and environment settling; the
//   original copies skyLights.moon.shadow.needsUpdate to renderer.shadowMap.needsUpdate before
//   rendering. sky_lights.rs carries the direction hysteresis (0.012 unit-vector distance).
// * weather budgets: full rain=2000, splash=560, snow=1400; preview rain=800, splash=160,
//   snow=500. All are ambient-clock shaders and freeze while paused.
// * warmup: compileInto(renderer, post.sceneTarget, scene, camera, scene, layer-filter), then
//   reflection.compile when enabled, then post.compile. KHR_parallel_shader_compile polling is
//   12ms with an 8000ms give-up. Programs must be compiled against the same target type they
//   will really render into because three.js selects different variants for HDR targets and
//   screen output.
//
// These notes are part of the port contract: the wgpu milestone implements objects from this
// ordering, while this file implements every scene-independent decision around it.

/// The composer order as data, for tests and for the GPU implementation to iterate over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostPassKind {
    Atmosphere,
    Bloom,
    Streaks,
    Lens,
    Fxaa,
    Smaa,
}

pub const COMPOSER_PASS_ORDER: [PostPassKind; 6] = [
    PostPassKind::Atmosphere,
    PostPassKind::Bloom,
    PostPassKind::Streaks,
    PostPassKind::Lens,
    PostPassKind::Fxaa,
    PostPassKind::Smaa,
];

pub const BLOOM_SCALE: u32 = 4;
pub const REFLECT_LAYER: u32 = 1;
pub const PROGRAM_WARMUP_POLL_MS: f64 = 12.0;
pub const PROGRAM_WARMUP_GIVE_UP_MS: f64 = 8000.0;
pub const FULL_WEATHER_BUDGET: WeatherBudget = WeatherBudget { rain: 2000, splash: 560, snow: 1400 };
pub const PREVIEW_WEATHER_BUDGET: WeatherBudget = WeatherBudget { rain: 800, splash: 160, snow: 500 };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeatherBudget {
    pub rain: u32,
    pub splash: u32,
    pub snow: u32,
}

/// Renderer construction facts from the three.js runtime. `alpha` follows the host transparent
/// option; everything else is constant. AA is deliberately false here because MSAA belongs to
/// the HDR scene target and post AA to the composer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RendererBlueprint {
    pub antialias: bool,
    pub alpha_follows_transparent_option: bool,
    pub power_preference: &'static str,
    pub stencil: bool,
    pub output_color_space: &'static str,
    pub tone_mapping: &'static str,
    pub tone_mapping_exposure: f64,
    pub shadow_map_type: &'static str,
    pub shadow_map_auto_update: bool,
    pub renderer_info_auto_reset: bool,
    pub shader_error_checking: &'static str,
}

pub const RENDERER_BLUEPRINT: RendererBlueprint = RendererBlueprint {
    antialias: false,
    alpha_follows_transparent_option: true,
    power_preference: "high-performance",
    stencil: false,
    output_color_space: "srgb",
    tone_mapping: "neutral",
    tone_mapping_exposure: 1.0,
    shadow_map_type: "pcf",
    shadow_map_auto_update: false,
    renderer_info_auto_reset: false,
    shader_error_checking: "development-only",
};

/// One render-target/link in the post chain. Sample count is quality-dependent where marked;
/// the composer ping-pong buffers themselves are depthless unsigned-byte display-color targets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderTargetBlueprint {
    pub name: &'static str,
    pub color_format: &'static str,
    pub depth: &'static str,
    pub msaa: &'static str,
    pub mipmaps: bool,
    pub role: &'static str,
}

pub const RENDER_TARGET_CHAIN: [RenderTargetBlueprint; 4] = [
    RenderTargetBlueprint {
        name: "scene",
        color_format: "rgba16f/half-float HDR",
        depth: "unsigned-int depth texture",
        msaa: "quality.samples",
        mipmaps: false,
        role: "scene geometry input to atmosphere; never a composer ping-pong buffer",
    },
    RenderTargetBlueprint {
        name: "lit",
        color_format: "rgba16f/half-float HDR",
        depth: "none",
        msaa: "none",
        mipmaps: false,
        role: "atmosphere pass output read by bloom, streaks and the lens pass",
    },
    RenderTargetBlueprint {
        name: "reflection",
        color_format: "rgba16f/half-float",
        depth: "enabled",
        msaa: "none",
        mipmaps: true,
        role: "wet-ground mirror at 0.3x/0.5x, layer 1 only, skipped when dry or disabled",
    },
    RenderTargetBlueprint {
        name: "composer-ping-pong",
        color_format: "rgba8/display color",
        depth: "none",
        msaa: "none",
        mipmaps: false,
        role: "effect composer buffers after the lens pass has tone-mapped to sRGB",
    },
];

// ——— Shared small types ————————————————————————————————————————————————

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MachiSceneId {
    Konbini,
    Station,
    Kowloon,
}

impl MachiSceneId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Konbini => "konbini",
            Self::Station => "station",
            Self::Kowloon => "kowloon",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "station" => Self::Station,
            "kowloon" => Self::Kowloon,
            _ => Self::Konbini,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Konbini => 0,
            Self::Station => 1,
            Self::Kowloon => 2,
        }
    }
}

/// Resolve the tuning's scene choice exactly as machiTuning.ts does. `seed` remains the outer
/// string seed; only the arithmetic helpers below reduce it to the numeric seed used by the
/// already-ported machi modules.
pub fn resolve_scene_id(scene_choice: &str, seed: &str) -> MachiSceneId {
    MachiSceneId::from_id(resolve_machi_scene_id(scene_choice, seed))
}

/// The machi logic modules are already typed around u32 seeds. Numeric strings pass through
/// unchanged (matching the original numeric-seed formatting); nonnumeric song ids hash once.
pub fn numeric_seed(seed: &str) -> u32 {
    seed.parse::<u32>().unwrap_or_else(|_| hash_seed(seed))
}

#[derive(Debug, Clone, PartialEq)]
pub struct MachiSongContext {
    pub seed: String,
    pub lines: Vec<Line>,
    pub is_instrumental: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
}

impl Default for MachiSongContext {
    fn default() -> Self {
        Self {
            seed: "0".into(),
            lines: Vec::new(),
            is_instrumental: false,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
        }
    }
}

/// The theme key preserves the original comparison semantics: only visual fields participate,
//  so a fresh object with identical contents does not repaint signs. Rust keeps font choices
//  outside Theme, so the host passes their already-normalized key parts explicitly.
pub fn theme_key(
    theme: &Theme,
    font_style: &str,
    font_family: &str,
    font_family_stack: &str,
    font_weight: &str,
) -> String {
    let rgb = |rgb: folia_core::Rgb| format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b);
    let words =
        theme.word_colors.iter().map(|entry| format!("{}={}", entry.word, entry.color)).collect::<Vec<_>>().join(",");
    let icons = theme.lyrics_icons.join(",");
    let intensity = match theme.intensity {
        AnimationIntensity::Calm => "calm",
        AnimationIntensity::Normal => "normal",
        AnimationIntensity::Chaotic => "chaotic",
    };
    [
        rgb(theme.background),
        rgb(theme.primary),
        rgb(theme.accent),
        rgb(theme.secondary),
        words,
        icons,
        font_style.to_string(),
        font_family.to_string(),
        font_family_stack.to_string(),
        font_weight.to_string(),
        theme.name.to_string(),
        theme.description.clone().unwrap_or_default(),
        intensity.to_string(),
    ]
    .join("|")
}

/// A scene's renderer-independent contract. The concrete scene workers are still filling in
/// scene assembly (station especially), so the runtime owns this small data abstraction rather
/// than referencing their in-progress types. The GPU/scene adapter fills one definition per id:
/// static framing/weather/reflection facts, plus whether seed changes require a rebuild.
#[derive(Debug, Clone)]
pub struct SceneDefinition {
    pub id: MachiSceneId,
    pub framing_points: Vec<Vec3>,
    pub default_view: MachiView,
    pub focus_point: [f64; 3],
    pub reflection_plane_y: f64,
    pub puddle_offset: [f64; 2],
    pub puddle_amount: f64,
    pub wind_yaw: f64,
    pub rebuilds_for_seed: bool,
    /// Flattened scene-art colors (key, #rrggbb), the result of the original scene resolveArt.
    pub art: Vec<(String, String)>,
}

impl Default for SceneDefinition {
    fn default() -> Self {
        Self {
            id: MachiSceneId::Konbini,
            framing_points: vec![Vec3::default()],
            default_view: MachiView { azimuth: 45.0 * camera::DEG, elevation: 31.0 * camera::DEG, zoom: 1.0 },
            focus_point: [0.0, 1.0, 0.0],
            reflection_plane_y: 0.06,
            puddle_offset: [0.0, 0.0],
            puddle_amount: 0.6,
            wind_yaw: 0.0,
            rebuilds_for_seed: false,
            art: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
struct ActiveScene {
    id: MachiSceneId,
    focus_point: [f64; 3],
    reflection_plane_y: f64,
    puddle_offset: [f64; 2],
    puddle_amount: f64,
    wind_yaw: f64,
    rebuilds_for_seed: bool,
    seed: String,
}

// ——— Stateful orthographic camera adapter ————————————————————————————————
//
// camera.rs ports the pure math. This adapter reproduces the original MachiCamera state machine
// closely enough for the runtime contract: fitting, custom rest views, idle return, ambient-time
// drift ramping, busy/needs-render semantics. DOM OrbitControls damping itself is input-layer
// behavior and remains outside the logic port.

fn same_camera_view(a: Option<CustomView>, b: Option<CustomView>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            (a.azimuth - b.azimuth).abs() < 1e-4
                && (a.elevation - b.elevation).abs() < 1e-4
                && (a.zoom - b.zoom).abs() < 1e-5
                && (a.pan_x - b.pan_x).abs() < 1e-4
                && (a.pan_z - b.pan_z).abs() < 1e-4
        }
        _ => false,
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeCamera {
    pub home: MachiView,
    pub view: MachiView,
    pub custom: Option<CustomView>,
    pub base: Vec3,
    pub target: Vec3,
    pub position: Vec3,
    framing_points: Vec<Vec3>,
    fit_center: Vec3,
    fit_up: Vec3,
    fit_half_width: f64,
    fit_half_height: f64,
    half_height: f64,
    aspect: f64,
    motion: bool,
    motion_speed: f64,
    pub motion_time: f64,
    pub motion_weight: f64,
    interacting: bool,
    idle_since: Option<f64>,
    returning: bool,
    commit_pending: bool,
    controls_attached: bool,
    pub needs_render: bool,
}

impl Default for RuntimeCamera {
    fn default() -> Self {
        let home = MachiView { azimuth: 45.0 * camera::DEG, elevation: 31.0 * camera::DEG, zoom: 1.0 };
        let mut camera = RuntimeCamera {
            home,
            view: home,
            custom: None,
            base: Vec3::default(),
            target: Vec3::default(),
            position: Vec3::default(),
            framing_points: vec![Vec3::default()],
            fit_center: Vec3::default(),
            fit_up: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            fit_half_width: 9.0,
            fit_half_height: 7.0,
            half_height: 8.0,
            aspect: 16.0 / 9.0,
            motion: false,
            motion_speed: 1.0,
            motion_time: 0.0,
            motion_weight: 0.0,
            interacting: false,
            idle_since: None,
            returning: false,
            commit_pending: false,
            controls_attached: false,
            needs_render: true,
        };
        camera.place(home, Vec3::default());
        camera
    }
}

impl RuntimeCamera {
    pub fn set_controls_attached(&mut self, attached: bool) {
        self.controls_attached = attached;
    }

    pub fn set_framing(&mut self, points: Vec<Vec3>, view: MachiView, custom: Option<CustomView>) {
        self.framing_points = if points.is_empty() { vec![Vec3::default()] } else { points };
        self.home = view;
        self.custom = custom;
        self.interacting = false;
        self.returning = false;
        self.commit_pending = false;
        self.idle_since = None;
        self.fit_default();
        self.settle();
    }

    fn fit_default(&mut self) {
        let (center, up, half_width, half_height) = camera::fit_framing(&self.framing_points, self.home);
        self.fit_center = center;
        self.fit_up = up;
        self.fit_half_width = half_width;
        self.fit_half_height = half_height;
        self.apply_frustum();
    }

    fn apply_frustum(&mut self) {
        let (half_height, upward_shift) =
            camera::frustum_fit(self.fit_half_width, self.fit_half_height, self.aspect, self.home.zoom);
        self.half_height = half_height;
        let view = self.view;
        let pan = self.target.sub(self.base);
        self.base = self.fit_center.add(self.fit_up.scale(upward_shift));
        self.place(view, self.base.add(pan));
    }

    pub fn set_aspect(&mut self, width: f64, height: f64) {
        let aspect = width / height.max(1.0);
        if (aspect - self.aspect).abs() < 1e-4 {
            return;
        }
        self.aspect = aspect;
        self.apply_frustum();
    }

    pub fn set_motion(&mut self, motion: bool, speed: f64) {
        self.motion_speed = speed;
        if self.motion == motion {
            return;
        }
        self.motion = motion;
        self.needs_render = true;
    }

    pub fn set_custom(&mut self, view: Option<CustomView>) -> Option<CustomView> {
        if same_camera_view(view, self.custom) {
            return None;
        }
        let adopt = view.is_some()
            && self.custom.is_none()
            && self.controls_attached
            && (self.idle_since.is_some() || self.returning);
        self.custom = view;
        self.returning = false;
        self.idle_since = None;
        self.commit_pending = false;
        if adopt {
            let adopted = self.offset();
            self.custom = Some(adopted);
            return Some(adopted);
        }
        if self.interacting {
            return None;
        }
        if view.is_none() && self.controls_attached {
            self.returning = true;
            self.needs_render = true;
            return None;
        }
        self.settle();
        None
    }

    fn rest_target(&self, extra_x: f64, extra_z: f64) -> Vec3 {
        camera::rest_target(self.base, self.home.azimuth, self.custom, extra_x, extra_z)
    }

    fn settle(&mut self) {
        let (view, pan_x, pan_z) = camera::settle_view(self.home, self.custom, self.motion_weight, self.motion_time);
        self.place(view, self.rest_target(pan_x, pan_z));
    }

    fn place(&mut self, view: MachiView, target: Vec3) {
        self.view = view;
        self.target = target;
        self.position = target.add(camera::orbit_direction(view.azimuth, view.elevation).scale(CAMERA_DISTANCE));
        self.needs_render = true;
    }

    pub fn place_at(&mut self, view: MachiView) {
        self.place(view, self.target);
    }

    pub fn place_at_rest(&mut self) {
        self.settle();
    }

    /// Current view as an offset from the default composition, in the tuning's units.
    pub fn offset(&self) -> CustomView {
        let pan = self.target.sub(self.base);
        let (right, back) = camera::ground_axes(self.home.azimuth);
        CustomView {
            azimuth: (self.view.azimuth - self.home.azimuth) / camera::DEG,
            elevation: (self.view.elevation - self.home.elevation) / camera::DEG,
            zoom: self.view.zoom / self.home.zoom,
            pan_x: pan.dot(right),
            pan_z: pan.dot(back),
        }
    }

    pub fn begin_drag(&mut self) {
        self.interacting = true;
        self.motion_weight = 0.0;
        self.returning = false;
        self.commit_pending = false;
    }

    pub fn end_drag(&mut self, now_ms: f64) {
        self.interacting = false;
        if self.custom.is_some() {
            self.commit_pending = true;
        } else {
            self.idle_since = Some(now_ms);
        }
    }

    /// Input-layer hook for tests/adapters: place an interacted camera directly. OrbitControls'
    /// damping is intentionally not reproduced here.
    pub fn drag_to(&mut self, view: MachiView, pan_x: f64, pan_z: f64) {
        let (right, back) = camera::ground_axes(self.home.azimuth);
        let x = camera::clamp(pan_x, -camera::PAN_LIMIT, camera::PAN_LIMIT);
        let z = camera::clamp(pan_z, -camera::PAN_LIMIT, camera::PAN_LIMIT);
        self.place(view, self.base.add(right.scale(x)).add(back.scale(z)));
    }

    fn still(&self) -> bool {
        !self.interacting && !self.returning && !self.commit_pending && self.idle_since.is_none()
    }

    fn ramping(&self) -> bool {
        if self.motion { self.still() && self.motion_weight < 1.0 } else { self.motion_weight > 0.0 }
    }

    pub fn busy(&self) -> bool {
        self.interacting || self.returning || self.commit_pending || self.needs_render || self.ramping()
    }

    /// Advance interface motion in real time and drift in ambient time. Returns a newly committed
    /// custom view when the drag has settled, mirroring onCommit.
    pub fn update(&mut self, real_delta: f64, ambient_delta: f64, now_ms: f64) -> Option<CustomView> {
        if !self.controls_attached {
            self.step_motion(real_delta, ambient_delta);
            return None;
        }
        if self.custom.is_none()
            && !self.interacting
            && !self.returning
            && self.idle_since.is_some_and(|since| now_ms - since > camera::IDLE_RETURN_SECONDS * 1000.0)
        {
            let off = (self.view.azimuth - self.home.azimuth).abs()
                + (self.view.elevation - self.home.elevation).abs()
                + (self.view.zoom - self.home.zoom).abs()
                + self.target.sub(self.base).length();
            self.returning = off > 1e-3;
            self.idle_since = None;
        }
        if self.returning {
            let rest = camera::rest_view(self.home, self.custom);
            let k = camera::return_blend(real_delta);
            let next = MachiView {
                azimuth: self.view.azimuth + (rest.azimuth - self.view.azimuth) * k,
                elevation: self.view.elevation + (rest.elevation - self.view.elevation) * k,
                zoom: self.view.zoom + (rest.zoom - self.view.zoom) * k,
            };
            let rest_target = self.rest_target(0.0, 0.0);
            let target = self.target.lerp(rest_target, k);
            let done = (next.azimuth - rest.azimuth).abs() < 2e-4
                && (next.elevation - rest.elevation).abs() < 2e-4
                && (next.zoom - rest.zoom).abs() < 2e-4
                && target.sub(rest_target).length() < 2e-3;
            self.place(if done { rest } else { next }, if done { rest_target } else { target });
            if done {
                self.returning = false;
            }
        }
        self.step_motion(real_delta, ambient_delta);
        self.clamp_pan();
        if self.commit_pending && !self.interacting {
            self.commit_pending = false;
            let committed = self.offset();
            self.custom = Some(committed);
            return Some(committed);
        }
        None
    }

    /// Keep the controls target inside the ground-plane pan limits. OrbitControls performs
    /// the position correction in the original; because this adapter owns the pose directly,
    /// placing the same view at the corrected target is the same rigid translation.
    fn clamp_pan(&mut self) {
        let pan = self.target.sub(self.base);
        let (right, back) = camera::ground_axes(self.home.azimuth);
        let x = pan.dot(right);
        let z = pan.dot(back);
        if x.abs() <= camera::PAN_LIMIT && z.abs() <= camera::PAN_LIMIT && pan.y.abs() < 1e-6 {
            return;
        }
        let next = self
            .base
            .add(right.scale(camera::clamp(x, -camera::PAN_LIMIT, camera::PAN_LIMIT)))
            .add(back.scale(camera::clamp(z, -camera::PAN_LIMIT, camera::PAN_LIMIT)));
        let view = self.view;
        self.place(view, next);
    }

    fn step_motion(&mut self, real_delta: f64, ambient_delta: f64) {
        if !self.still() {
            self.motion_weight = 0.0;
            return;
        }
        if self.motion {
            self.motion_time += ambient_delta * self.motion_speed;
        }
        let weight = self.motion_weight;
        self.motion_weight = camera::step_motion_weight(weight, self.motion, true, real_delta);
        if weight > 0.0 || self.motion_weight > 0.0 {
            if self.motion_weight != weight || (self.motion && ambient_delta > 0.0) {
                self.settle();
            }
        }
    }

    pub fn rendered(&mut self) {
        self.needs_render = false;
    }

    pub fn focus_distance(&self) -> f64 {
        self.position.sub(self.target).length()
    }

    pub fn depth_of(&self, point: [f64; 3]) -> f64 {
        let point = Vec3 { x: point[0], y: point[1], z: point[2] };
        let forward = self.target.sub(self.position).normalized();
        point.sub(self.position).dot(forward)
    }

    pub fn frustum_half_height(&self) -> f64 {
        self.half_height / self.view.zoom
    }

    /// Unzoomed orthographic bounds exactly as three's camera.left/right/top/bottom. The GPU
    /// projection applies view.zoom itself, just as OrthographicCamera does.
    pub fn ortho_half_width(&self) -> f64 {
        self.half_height * self.aspect
    }

    pub fn ortho_top(&self) -> f64 {
        self.half_height - self.half_height * CAMERA_SUBTITLE_RESERVE
    }

    pub fn ortho_bottom(&self) -> f64 {
        -self.half_height - self.half_height * CAMERA_SUBTITLE_RESERVE
    }

    /// Camera-space view-up vector for snow shading: (0,1,0).transformDirection(matrixWorldInverse).
    pub fn view_up(&self) -> [f64; 3] {
        let z_axis = self.position.sub(self.target).normalized();
        let world_up = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
        let x_axis = world_up.cross(z_axis).normalized();
        let y_axis = z_axis.cross(x_axis).normalized();
        let v = Vec3 { x: x_axis.dot(world_up), y: y_axis.dot(world_up), z: z_axis.dot(world_up) }.normalized();
        [v.x, v.y, v.z]
    }
}

// ——— Frame input/output data ————————————————————————————————————————————

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenKey {
    pub width: u32,
    pub height: u32,
    pub device_pixel_ratio: f64,
    pub avail_left: i32,
    pub avail_top: i32,
    pub frame_rate_cap: u32,
}

impl ScreenKey {
    pub fn key(self) -> String {
        format!(
            "{}x{}@{}:{},{}|{}",
            self.width, self.height, self.device_pixel_ratio, self.avail_left, self.avail_top, self.frame_rate_cap
        )
    }
}

impl Default for ScreenKey {
    fn default() -> Self {
        Self { width: 1920, height: 1080, device_pixel_ratio: 1.0, avail_left: 0, avail_top: 0, frame_rate_cap: 60 }
    }
}

/// Smart-beat inputs collected by the host for this frame. Strengths are effect-specific because
/// folia_core::SmartBeat does not yet carry machi's three effect slots.
#[derive(Debug, Clone, Copy)]
pub struct BeatInput<'a> {
    pub smart_active: bool,
    pub ready: bool,
    pub neon_strength: f64,
    pub ripple_strength: f64,
    pub flash_strength: f64,
    pub events: &'a [BeatEvent],
    pub track_scale: f64,
    /// The analysis clock's heard time; None falls back to song time exactly like beatFxLive.
    pub heard_time: Option<f64>,
    pub drum_hits: Option<&'a DrumHits>,
    /// Drum separation can be incomplete: hits are valid only before this time when present.
    pub drum_hits_until: Option<f64>,
}

impl<'a> BeatInput<'a> {
    pub fn disabled() -> Self {
        BeatInput {
            smart_active: false,
            ready: false,
            neon_strength: 0.0,
            ripple_strength: 0.0,
            flash_strength: 0.0,
            events: &[],
            track_scale: 1.0,
            heard_time: None,
            drum_hits: None,
            drum_hits_until: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FrameInput<'a> {
    /// Milliseconds on the same clock as requestAnimationFrame/performance.now.
    pub now_ms: f64,
    pub song_time: f64,
    /// 0..1 or the player byte scale 0..255; AudioFollower normalizes exactly like the original.
    pub audio_power: f64,
    pub beat: BeatInput<'a>,
    pub gpu_analysis_active: bool,
    pub visible: bool,
    pub screen: ScreenKey,
}

impl<'a> FrameInput<'a> {
    pub fn at(now_ms: f64, song_time: f64) -> Self {
        FrameInput {
            now_ms,
            song_time,
            audio_power: 0.0,
            beat: BeatInput::disabled(),
            gpu_analysis_active: false,
            visible: true,
            screen: ScreenKey::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FadePhase {
    Idle,
    Out,
    Building,
    In,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeEvent {
    CompilePrograms { scene: MachiSceneId },
    SceneBuildQueued { scene: MachiSceneId },
    SceneMounted { scene: MachiSceneId },
    SceneShown { scene: MachiSceneId },
    SceneBuildFailed { scene: MachiSceneId },
    SceneSongSwapped { scene: MachiSceneId, seed: String },
    SignsRepainted { generation: u64 },
    QualityApplied { degrade: u32 },
    DegradeReported { degrade: u32 },
    DegradeStep { degrade: u32, average_ms: f64, threshold_ms: f64 },
    ContextLost,
    ViewCommitted { scene: MachiSceneId, view: TuningView },
    ShadowsInvalidated,
    ShadowsSettled,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockFrame {
    pub elapsed: f64,
    pub delta: f64,
    pub real_delta: f64,
    pub paused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraFrame {
    pub view: MachiView,
    pub position: [f64; 3],
    pub target: [f64; 3],
    pub focus_distance: f64,
    pub default_zoom: f64,
    pub zoom_ratio: f64,
    pub frustum_half_height: f64,
    /// Unzoomed orthographic bounds; the projection still applies `view.zoom`.
    pub ortho_half_width: f64,
    pub ortho_top: f64,
    pub ortho_bottom: f64,
    pub near: f64,
    pub far: f64,
    pub pixel_world_size: f64,
    pub pixels_per_unit: f64,
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SceneDirection {
    pub song_time: f64,
    pub ambient_time: f64,
    pub delta: f64,
    pub static_mode: bool,
    pub immediate: bool,
    pub show_text: bool,
    pub seed: String,
    pub target: BoardTarget,
    pub target_changed: bool,
    pub preheat: Option<BoardTarget>,
    pub chorus: f64,
    pub audio: f64,
    pub flicker: f64,
    pub rain: f64,
    pub traffic_chance: f64,
    pub environment: EnvironmentState,
    pub look: EnvironmentLook,
    pub pixels_per_unit: f64,
    pub beat: BeatFrame,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherFrame {
    pub time: f64,
    pub rain: f64,
    pub snow: f64,
    pub wetness: f64,
    pub glint: f64,
    pub pixels_per_unit: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyLightFrame {
    pub daylight: f64,
    pub sun_intensity: f64,
    pub hemi_intensity: f64,
    pub flash: f64,
    pub light_position: [f64; 3],
    pub shadow_map_size: u32,
    pub shadow_dirty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtmosphereFrame {
    pub time: f64,
    pub mist_color: [f32; 3],
    pub mist_amount: f64,
    pub cloud_color: [f32; 3],
    pub cloud_amount: f64,
    pub stars: f64,
    pub haze: f64,
    pub lightning: f64,
    /// Scene-filled fog glow positions/sizes. The runtime carries them; scene adapters write them.
    pub glow_a: [f64; 4],
    pub glow_color_a: [f32; 3],
    pub glow_b: [f64; 4],
    pub glow_color_b: [f32; 3],
    pub wind: [f64; 2],
}

impl Default for AtmosphereFrame {
    fn default() -> Self {
        Self {
            time: 0.0,
            mist_color: [0.0; 3],
            mist_amount: 0.2,
            cloud_color: [0.0; 3],
            cloud_amount: 1.0,
            stars: 0.0,
            haze: 0.0,
            lightning: 0.0,
            glow_a: [0.0; 4],
            glow_color_a: [0.0; 3],
            glow_b: [0.0; 4],
            glow_color_b: [0.0; 3],
            wind: [0.0; 2],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundFrame {
    pub time: f64,
    pub rain: f64,
    pub wetness: f64,
    pub reflection_active: bool,
    pub reflection_scale: f64,
    pub reflection_plane_y: f64,
    pub puddle_offset: [f64; 2],
    pub puddle_amount: f64,
    pub kick_center: [f64; 2],
    pub kick_age: [f64; 4],
    pub kick_amp: [f64; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnowFrame {
    pub cover: f64,
    pub wetness: f64,
    pub view_up: [f64; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostFrame {
    pub bloom_strength: f64,
    pub streak_strength: f64,
    pub focus: f64,
    pub center_distance: f64,
    pub lens: LensParams,
    pub aberration: f64,
    pub vignette: f64,
    pub grain: f64,
    pub fade: f64,
    pub dof_enabled: bool,
    pub msaa_samples: u32,
    pub post_aa: quality::PostAA,
    pub ink_scale: f64,
}

/// Everything one rendered frame needs after the logic step. GPU construction consumes this;
/// scene adapters consume `scene` and may fill the two atmosphere glows before submitting.
#[derive(Debug, Clone)]
pub struct RuntimeFrame {
    pub now_ms: f64,
    pub clock: ClockFrame,
    pub fade: f64,
    pub fade_phase: FadePhase,
    pub scene_id: MachiSceneId,
    pub target_scene_id: MachiSceneId,
    pub camera: CameraFrame,
    pub environment: EnvironmentState,
    pub environment_target: EnvironmentTarget,
    pub environment_moving: bool,
    pub look: EnvironmentLook,
    pub colors_synced: bool,
    pub scene: SceneDirection,
    pub weather: WeatherFrame,
    pub lightning: f64,
    pub sky_lights: SkyLightFrame,
    pub atmosphere: AtmosphereFrame,
    pub ground: GroundFrame,
    pub snow: SnowFrame,
    pub post: PostFrame,
    /// Quality that governed the frame just produced. Automatic degradation applies only after
    /// the original's post.render call, so it never retroactively changes this frame.
    pub quality: RenderQuality,
    /// Quality state after this frame's adaptation check; the GPU reconciles resources to this
    /// before submitting the next frame.
    pub quality_next: RenderQuality,
    pub degrade: u32,
    pub frame_intervals: usize,
    pub events: Vec<RuntimeEvent>,
    /// Whether the original requestAnimationFrame chain would still be alive after this frame.
    pub next_frame_scheduled: bool,
}

// ——— The runtime state machine ———————————————————————————————————————————

#[derive(Debug, Clone)]
pub struct MachiRuntimeConfig {
    pub song: MachiSongContext,
    pub theme: Theme,
    /// Precomputed with theme_key so font-stack ownership stays in the shell.
    pub theme_signature: String,
    pub tuning: MachiTuning,
    pub global_quality: quality::GlobalQuality,
    pub device_pixel_ratio: f64,
    pub width: f64,
    pub height: f64,
    pub clock_hour: f64,
    pub paused: bool,
    pub static_mode: bool,
    pub show_text: bool,
    pub preview_mode: bool,
    pub transparent: bool,
}

impl Default for MachiRuntimeConfig {
    fn default() -> Self {
        Self {
            song: MachiSongContext::default(),
            theme: Theme::MIDNIGHT,
            theme_signature: theme_key(&Theme::MIDNIGHT, "", "", "", ""),
            tuning: MachiTuning::default(),
            global_quality: quality::DEFAULT_GLOBAL,
            device_pixel_ratio: 1.0,
            width: 1280.0,
            height: 720.0,
            clock_hour: 22.0,
            paused: false,
            static_mode: false,
            show_text: true,
            preview_mode: false,
            transparent: false,
        }
    }
}

pub struct MachiRuntime {
    clock: MachiClock,
    camera: RuntimeCamera,
    catalog: Vec<SceneDefinition>,
    scene: ActiveScene,
    scene_busy: bool,
    fade: f64,
    fade_phase: FadePhase,
    pending_scene: Option<MachiSceneId>,
    scene_build_queued: Option<MachiSceneId>,
    waiting_for_build: Option<MachiSceneId>,
    holding: bool,
    song_changed_while_building: bool,
    environment_target: EnvironmentTarget,
    environment: EnvironmentState,
    look: EnvironmentLook,
    environment_dirty: bool,
    clock_hour: f64,
    blend: ColorBlend,
    lightning_times: Vec<f64>,
    beat: BeatFrame,
    degrade: u32,
    render_quality: RenderQuality,
    quality_checked_at: f64,
    degrade_state: DegradeState,
    degrade_screen: String,
    settle_until: f64,
    analysis_seen_at: f64,
    size: (u32, u32),
    pixel_ratio: f64,
    audio: AudioFollower,
    board_target: Option<BoardTarget>,
    chorus: f64,
    sign_repaint_at: Option<f64>,
    sign_repaint_generation: u64,
    scene_shown_generation: u64,
    paused: bool,
    static_mode: bool,
    show_text: bool,
    song: MachiSongContext,
    theme: Theme,
    theme_signature: String,
    tuning: MachiTuning,
    global_quality: quality::GlobalQuality,
    device_pixel_ratio: f64,
    preview_mode: bool,
    transparent: bool,
    wants_frame: bool,
    frame_scheduled: bool,
    frame_times: Vec<f64>,
    last_frame_at: f64,
    shadow_dirty: bool,
    /// Direction at which the sky-light logic last invalidated the shadow map. This mirrors
    /// MachiSkyLights.shadowDirection; it is not reset merely because the GPU drew the map.
    shadow_direction: [f64; 3],
    disposed: bool,
    pending_events: Vec<RuntimeEvent>,
    /// Transient drum-ring handoff. In the GPU adapter this becomes uKickAge/uKickAmp directly.
    kick_rings: [(f64, f64); 4],
}

impl MachiRuntime {
    /// Construct the logic runtime in the original's initial holding state. The GPU host calls
    /// `finish_initial_load` after program warmup; tests can use `new_ready`.
    pub fn new(config: MachiRuntimeConfig, catalog: Vec<SceneDefinition>) -> Self {
        let catalog = if catalog.is_empty() { default_catalog() } else { catalog };
        let initial_scene = resolve_scene_id(&config.tuning.scene, &config.song.seed);
        let quality_input = quality_input(&config.tuning.quality);
        let render_quality = quality::resolve_render_quality(
            quality_input,
            &RenderQualityOptions {
                degrade: 0,
                device_pixel_ratio: config.device_pixel_ratio,
                preview_mode: config.preview_mode,
                global: config.global_quality,
            },
        );
        let palette = resolve_palette(&PaletteTheme::from_theme(&config.theme), &config.song.seed);
        let initial_definition = catalog
            .iter()
            .find(|scene| scene.id == initial_scene)
            .cloned()
            .unwrap_or_else(|| SceneDefinition { id: initial_scene, ..SceneDefinition::default() });
        let blend = ColorBlend::new(&palette, &scene_art_entries(&initial_definition, &palette));
        let environment_target = resolve_environment_target(&config.tuning, &config.song.seed, config.clock_hour);
        let environment = environment::create_state(environment_target);
        let look = environment::resolve_look(environment);
        let mut runtime = MachiRuntime {
            clock: MachiClock::new(),
            camera: RuntimeCamera::default(),
            catalog,
            scene: ActiveScene {
                id: initial_scene,
                focus_point: initial_definition.focus_point,
                reflection_plane_y: initial_definition.reflection_plane_y,
                puddle_offset: initial_definition.puddle_offset,
                puddle_amount: initial_definition.puddle_amount,
                wind_yaw: initial_definition.wind_yaw,
                rebuilds_for_seed: initial_definition.rebuilds_for_seed,
                seed: config.song.seed.clone(),
            },
            scene_busy: false,
            fade: 1.0,
            fade_phase: FadePhase::Idle,
            pending_scene: None,
            scene_build_queued: None,
            waiting_for_build: None,
            holding: true,
            song_changed_while_building: false,
            environment_target,
            environment,
            look,
            environment_dirty: true,
            clock_hour: config.clock_hour,
            blend,
            lightning_times: director::build_lightning_times(&config.song.lines),
            beat: BeatFrame::normal(),
            degrade: 0,
            render_quality,
            quality_checked_at: 0.0,
            degrade_state: DegradeState::new(),
            degrade_screen: String::new(),
            settle_until: f64::NAN,
            analysis_seen_at: f64::NEG_INFINITY,
            size: (1, 1),
            pixel_ratio: render_quality.pixel_ratio,
            audio: AudioFollower::new(),
            board_target: None,
            chorus: 0.0,
            sign_repaint_at: None,
            sign_repaint_generation: 0,
            scene_shown_generation: 0,
            paused: config.paused,
            static_mode: config.static_mode,
            show_text: config.show_text,
            song: config.song,
            theme: config.theme,
            theme_signature: config.theme_signature,
            tuning: config.tuning,
            global_quality: config.global_quality,
            device_pixel_ratio: config.device_pixel_ratio,
            preview_mode: config.preview_mode,
            transparent: config.transparent,
            wants_frame: true,
            frame_scheduled: false,
            frame_times: Vec::new(),
            last_frame_at: 0.0,
            shadow_dirty: true,
            shadow_direction: sky_lights::light_direction(environment.daylight),
            disposed: false,
            pending_events: Vec::new(),
            kick_rings: [(-1.0, 0.0); 4],
        };
        runtime.clock.paused = runtime.paused || runtime.static_mode;
        runtime.camera.set_controls_attached(!runtime.preview_mode);
        runtime.camera.set_motion(runtime.tuning.motion, runtime.tuning.motion_speed);
        runtime.install_scene_framing(initial_scene);
        runtime.resize(config.width, config.height);
        runtime.fill_stage();
        runtime.pending_events.push(RuntimeEvent::CompilePrograms { scene: initial_scene });
        runtime
    }

    /// A ready runtime for logic tests and non-GPU adapters: initial program warmup is complete.
    pub fn new_ready(config: MachiRuntimeConfig, catalog: Vec<SceneDefinition>) -> Self {
        let mut runtime = Self::new(config, catalog);
        runtime.finish_initial_load();
        runtime
    }

    /// The original start(): initial shaders are ready, input attaches and the frame loop wakes.
    pub fn finish_initial_load(&mut self) {
        if !self.holding {
            return;
        }
        self.holding = false;
        self.report_degrade();
        self.camera.set_controls_attached(!self.preview_mode);
        self.wants_frame = true;
        self.wake();
    }

    fn definition(&self, id: MachiSceneId) -> SceneDefinition {
        self.catalog
            .iter()
            .find(|scene| scene.id == id)
            .cloned()
            .unwrap_or_else(|| SceneDefinition { id, ..SceneDefinition::default() })
    }

    fn palette(&self) -> MachiPalette {
        resolve_palette(&PaletteTheme::from_theme(&self.theme), &self.song.seed)
    }

    fn install_scene_framing(&mut self, id: MachiSceneId) {
        let definition = self.definition(id);
        self.camera.set_framing(definition.framing_points, definition.default_view, self.custom_view(id));
    }

    fn mount_scene(&mut self, id: MachiSceneId) {
        // The initial mount is already snapped by ColorBlend::new; every later mount follows
        // the original `!stage || staticMode` rule with `stage` necessarily present.
        let definition = self.definition(id);
        let palette = self.palette();
        self.blend.set_target(&palette, &scene_art_entries(&definition, &palette), self.static_mode);
        self.scene = ActiveScene {
            id,
            focus_point: definition.focus_point,
            reflection_plane_y: definition.reflection_plane_y,
            puddle_offset: definition.puddle_offset,
            puddle_amount: definition.puddle_amount,
            wind_yaw: definition.wind_yaw,
            rebuilds_for_seed: definition.rebuilds_for_seed,
            seed: self.song.seed.clone(),
        };
        self.song_changed_while_building = false;
        self.scene_busy = false;
        self.camera.set_framing(definition.framing_points, definition.default_view, self.custom_view(id));
        self.pending_events.push(RuntimeEvent::SceneMounted { scene: id });
    }

    fn fill_stage(&mut self) {
        let id = self.scene.id;
        self.scene_shown_generation += 1;
        self.pending_events.push(RuntimeEvent::SceneShown { scene: id });
        self.board_target = None;
        self.environment_dirty = true;
        self.sync_colors();
        self.invalidate_shadows();
        self.wants_frame = true;
    }

    fn begin_scene_build(&mut self, id: MachiSceneId) {
        self.mount_scene(id);
        self.fill_stage();
        self.waiting_for_build = Some(id);
        self.pending_events.push(RuntimeEvent::CompilePrograms { scene: id });
    }

    /// Run the asynchronous switchScene job's first synchronous build step after its
    /// yieldToMain. Returns the scene whose GPU compile/warmup must now be performed.
    pub fn pump_scene_builder(&mut self) -> Option<MachiSceneId> {
        let id = self.scene_build_queued.take()?;
        self.begin_scene_build(id);
        Some(id)
    }

    /// GPU warmup completion for the scene currently being built. In the original this is the
    /// end of loadScene/switchScene; failure clears the pending request and fades back in.
    pub fn complete_scene_build(&mut self, success: bool) {
        let Some(built) = self.waiting_for_build.take() else { return };
        if !success {
            self.pending_scene = None;
            self.pending_events.push(RuntimeEvent::SceneBuildFailed { scene: built });
        } else if let Some(next) = self.pending_scene.take() {
            self.begin_scene_build(next);
            return;
        }
        if success && self.song_changed_while_building {
            self.song_changed_while_building = false;
            let palette = self.palette();
            let definition = self.definition(self.scene.id);
            self.blend.set_target(&palette, &scene_art_entries(&definition, &palette), self.static_mode);
            self.scene.seed = self.song.seed.clone();
            self.board_target = None;
            self.pending_events
                .push(RuntimeEvent::SceneSongSwapped { scene: self.scene.id, seed: self.song.seed.clone() });
        }
        self.fade_phase = FadePhase::In;
        self.wants_frame = true;
        self.wake();
    }

    /// Request a scene switch. Immediate mode is the original preview/debug path; otherwise the
    /// runtime fades to black, builds there, and fades back in.
    pub fn request_scene(&mut self, id: MachiSceneId, immediate: bool) {
        if immediate && self.fade_phase != FadePhase::Building {
            self.pending_scene = None;
            self.scene_build_queued = None;
            self.waiting_for_build = None;
            self.fade_phase = FadePhase::Idle;
            self.fade = 1.0;
            self.mount_scene(id);
            self.fill_stage();
            self.pending_events.push(RuntimeEvent::CompilePrograms { scene: id });
            return;
        }
        self.pending_scene = Some(id);
        if self.fade_phase == FadePhase::Building {
            return;
        }
        self.fade_phase = FadePhase::Out;
        self.wants_frame = true;
        self.wake();
    }

    fn step_fade(&mut self, delta: f64) {
        let step = delta.min(1.0 / 30.0);
        if self.fade_phase == FadePhase::Out {
            self.fade = (self.fade - step / SCENE_FADE_OUT).max(0.0);
            if self.fade == 0.0 {
                if let Some(id) = self.pending_scene.take() {
                    // switchScene() first awaits yieldToMain: the build is queued here but the
                    // old scene still directs the remainder of this frame. The host pumps the
                    // queued build once, then reports program compilation completion.
                    self.fade_phase = FadePhase::Building;
                    self.scene_build_queued = Some(id);
                    self.pending_events.push(RuntimeEvent::SceneBuildQueued { scene: id });
                } else {
                    self.fade_phase = FadePhase::In;
                }
            }
        } else if self.fade_phase == FadePhase::In {
            self.fade = (self.fade + step / SCENE_FADE_IN).min(1.0);
            if self.fade == 1.0 {
                self.fade_phase = FadePhase::Idle;
            }
        }
    }

    fn custom_view(&self, id: MachiSceneId) -> Option<CustomView> {
        if self.tuning.camera != "custom" {
            return None;
        }
        let view = self.tuning.views.get(id.index()).copied().unwrap_or(tuning_types::DEFAULT_MACHI_VIEW);
        Some(CustomView {
            azimuth: view.azimuth,
            elevation: view.elevation,
            zoom: view.zoom,
            pan_x: view.pan_x,
            pan_z: view.pan_z,
        })
    }

    pub fn target_scene_id(&self) -> MachiSceneId {
        self.pending_scene.or(self.scene_build_queued).unwrap_or(self.scene.id)
    }

    pub fn resize(&mut self, width: f64, height: f64) {
        let w = width.round().max(1.0) as u32;
        let h = height.round().max(1.0) as u32;
        self.size = (w, h);
        self.camera.set_aspect(w as f64, h as f64);
        self.wants_frame = true;
    }

    /// ResizeObserver semantics: the low-level resize only dirties a frame, while the host
    /// notification also wakes a possibly sleeping paused loop.
    pub fn host_resized(&mut self, width: f64, height: f64) {
        self.resize(width, height);
        self.wake();
    }

    fn quality_options(&self, degrade: u32) -> RenderQualityOptions {
        RenderQualityOptions {
            degrade,
            device_pixel_ratio: self.device_pixel_ratio,
            preview_mode: self.preview_mode,
            global: self.global_quality,
        }
    }

    pub fn resolve_quality(&self, degrade: u32) -> RenderQuality {
        quality::resolve_render_quality(quality_input(&self.tuning.quality), &self.quality_options(degrade))
    }

    fn report_degrade(&mut self) {
        if !self.preview_mode {
            let degrade = self.render_quality.degrade;
            self.pending_events.push(RuntimeEvent::DegradeReported { degrade });
        }
    }

    fn apply_quality(&mut self, now_ms: f64) {
        let quality = self.resolve_quality(self.degrade);
        self.render_quality = quality;
        self.pixel_ratio = quality.pixel_ratio;
        self.resize(self.size.0 as f64, self.size.1 as f64);
        self.frame_times.clear();
        self.degrade_state.slow_checks = 0;
        self.settle_until = now_ms + DEGRADE_SETTLE_MS;
        self.pending_events.push(RuntimeEvent::QualityApplied { degrade: quality.degrade });
        self.report_degrade();
        self.wake();
    }

    fn adapt_quality(&mut self, input: &FrameInput) {
        let now = input.now_ms;
        if self.preview_mode || !self.tuning.quality.adaptive {
            return;
        }
        if input.gpu_analysis_active {
            self.analysis_seen_at = now;
        }
        if self.settle_until.is_nan() {
            self.settle_until = now + DEGRADE_SETTLE_MS;
        }
        if now < self.settle_until
            || self.clock.paused
            || !input.visible
            || now - self.analysis_seen_at < DEGRADE_WINDOW_MS
        {
            self.frame_times.clear();
            if self.degrade_state.slow_checks != 0 {
                self.degrade_state.slow_checks = 0;
            }
            self.quality_checked_at = now;
            return;
        }
        if now - self.quality_checked_at < DEGRADE_WINDOW_MS || self.frame_times.len() < FRAME_TIMES_REQUIRED {
            return;
        }
        self.quality_checked_at = now;
        let screen_key = input.screen.key();
        if screen_key != self.degrade_screen {
            let changed = !self.degrade_screen.is_empty();
            self.degrade_screen = screen_key;
            self.degrade_state = DegradeState::new();
            if changed {
                self.frame_times.clear();
                return;
            }
        }
        let step = quality::step_degrade(self.degrade_state, &self.frame_times);
        self.degrade_state = step.state;
        if !step.degrade {
            return;
        }
        if self.resolve_quality(self.degrade + 1).degrade <= self.render_quality.degrade {
            return;
        }
        self.degrade += 1;
        self.apply_quality(now);
        self.pending_events.push(RuntimeEvent::DegradeStep {
            degrade: self.degrade,
            average_ms: step.average,
            threshold_ms: step.threshold,
        });
    }

    fn invalidate_shadows(&mut self) {
        self.shadow_dirty = true;
        self.pending_events.push(RuntimeEvent::ShadowsInvalidated);
    }

    fn settle_shadows(&mut self) {
        let direction = sky_lights::light_direction(self.environment.daylight);
        if direction == self.shadow_direction {
            return;
        }
        self.shadow_direction = direction;
        self.shadow_dirty = true;
        self.pending_events.push(RuntimeEvent::ShadowsSettled);
    }

    /// The GPU layer calls this after drawing the shadow map.
    pub fn mark_shadows_drawn(&mut self) {
        self.shadow_dirty = false;
    }

    /// Environment-dependent palette derivation, exact from applyEnvironmentColors.
    fn apply_environment_colors(&mut self) {
        let daylight = self.environment.daylight as f32;
        let snow_cover = self.environment.snow_cover as f32;
        let overcast = self.look.overcast as f32;
        let dusk = environment::DAYLIGHT_DUSK as f32;
        for key in ["skyTop", "skyBottom", "hemiSky", "hemiGround", "moon"] {
            let dusk_key = format!("{key}Dusk");
            let day_key = format!("{key}Day");
            let base = self.blend.raw(key);
            let dusk_color = self.blend.raw(&dusk_key);
            let day_color = self.blend.raw(&day_key);
            let mut color = if daylight <= dusk {
                lerp_color(base, dusk_color, daylight / dusk)
            } else {
                lerp_color(dusk_color, day_color, (daylight - dusk) / (1.0 - dusk))
            };
            let luminance = color[0] * 0.2126 + color[1] * 0.7152 + color[2] * 0.0722;
            let neutral_scale = if key == "moon" { 1.0 } else { 0.9 + 0.35 * daylight };
            let neutral = [luminance * neutral_scale; 3];
            color = lerp_color(color, neutral, overcast * if key == "moon" { 0.45 } else { 0.7 });
            if key == "hemiGround" {
                let bounce_scale = 0.35 + 0.65 * daylight;
                let bounce = [0.55 * bounce_scale, 0.6 * bounce_scale, 0.7 * bounce_scale];
                color = lerp_color(color, bounce, snow_cover * 0.5);
            }
            self.blend.set_derived(key, color);
        }
    }

    /// The original syncColors ordering is preserved logically: environment derivation happens
    /// first, then materials/lights/sky/ground/weather/scene would consume the same ColorBlend.
    fn sync_colors(&mut self) {
        self.apply_environment_colors();
    }

    /// Wake the frame chain exactly like wake(): only a newly scheduled chain resyncs the clock.
    pub fn wake(&mut self) -> bool {
        if self.disposed || self.frame_scheduled || self.holding || self.fade_phase == FadePhase::Building {
            return false;
        }
        self.clock.resync();
        self.frame_scheduled = true;
        true
    }

    pub fn stop_loop(&mut self) {
        self.frame_scheduled = false;
    }

    /// WebGL context-loss semantics in logic form: stop the chain and surface an event whose
    /// consumer must destroy/rebuild the whole runtime rather than trying to continue it.
    pub fn context_lost(&mut self) {
        self.stop_loop();
        self.pending_events.push(RuntimeEvent::ContextLost);
    }

    /// requestAnimationFrame callback semantics. Returns None when the runtime is held/disposed
    /// or a scene is being built; otherwise advances exactly one frame and decides whether the
    /// render chain remains alive.
    pub fn frame(&mut self, input: &FrameInput) -> Option<RuntimeFrame> {
        self.frame_scheduled = false;
        if self.disposed || self.holding || self.fade_phase == FadePhase::Building {
            return None;
        }
        let mut frame = self.advance(input);
        if !self.frame_scheduled {
            let animating = !self.clock.paused;
            if animating
                || self.camera.busy()
                || self.scene_busy
                || self.wants_frame
                || self.environment_moving()
                || self.fade_phase != FadePhase::Idle
            {
                self.frame_scheduled = true;
            }
        }
        frame.next_frame_scheduled = self.frame_scheduled;
        Some(frame)
    }

    /// The original renderFrame, in exact operation order up to the GPU boundary.
    pub fn advance(&mut self, input: &FrameInput) -> RuntimeFrame {
        self.pump_timers(input.now_ms);
        self.clock.tick(input.now_ms);
        self.wants_frame = false;
        if self.last_frame_at > 0.0 {
            let interval = input.now_ms - self.last_frame_at;
            if interval > 0.0 && interval < FRAME_INTERVAL_MAX_MS {
                self.frame_times.push(interval);
                if self.frame_times.len() > FRAME_TIMES_CAPACITY {
                    self.frame_times.remove(0);
                }
            }
        }
        self.last_frame_at = input.now_ms;

        self.step_fade(self.clock.real_delta);
        let committed = self.camera.update(self.clock.real_delta, self.clock.delta, input.now_ms);
        if let Some(view) = committed {
            self.pending_events.push(RuntimeEvent::ViewCommitted {
                scene: self.scene.id,
                view: TuningView {
                    azimuth: view.azimuth,
                    elevation: view.elevation,
                    zoom: view.zoom,
                    pan_x: view.pan_x,
                    pan_z: view.pan_z,
                },
            });
        }
        self.step_environment(self.clock.real_delta);
        let colors_synced = if self.blend.step(self.clock.real_delta as f32, COLOR_DAMP_RATE) || self.environment_dirty
        {
            self.environment_dirty = false;
            self.sync_colors();
            self.wants_frame = true;
            true
        } else {
            false
        };
        let direction = self.direct(input);

        let reflection_active = self.environment.wetness > 0.02 && self.render_quality.reflection_scale > 0.0;
        let camera = self.camera_frame();
        let zoom = self.camera.view.zoom / self.camera.home.zoom.max(1e-9);
        let lens =
            resolve_lens(self.tuning.aperture, self.tuning.dof, self.tuning.dof_range, self.tuning.tilt_shift, zoom);
        let focus = self.focus_depth();
        // post.render has already happened at this point in the original. A degradation triggered
        // below therefore applies to the next frame, never retroactively to this one.
        let quality_for_frame = self.render_quality;
        self.adapt_quality(input);

        let mut kick_age = [-1.0; 4];
        let mut kick_amp = [0.0; 4];
        for (index, ring) in direction.kick_rings.iter().enumerate() {
            kick_age[index] = ring.0;
            kick_amp[index] = ring.1;
        }

        let beat_bloom = direction.scene.beat.bloom;
        let frame = RuntimeFrame {
            now_ms: input.now_ms,
            clock: ClockFrame {
                elapsed: self.clock.elapsed,
                delta: self.clock.delta,
                real_delta: self.clock.real_delta,
                paused: self.clock.paused,
            },
            fade: self.fade,
            fade_phase: self.fade_phase,
            scene_id: self.scene.id,
            target_scene_id: self.target_scene_id(),
            camera,
            environment: self.environment,
            environment_target: self.environment_target,
            environment_moving: self.environment_moving(),
            look: self.look,
            colors_synced,
            scene: direction.scene,
            weather: direction.weather,
            lightning: direction.lightning,
            sky_lights: SkyLightFrame {
                daylight: self.environment.daylight,
                sun_intensity: direction.sun_intensity,
                hemi_intensity: direction.hemi_intensity,
                flash: direction.lightning,
                light_position: sky_lights::light_position(self.environment.daylight),
                shadow_map_size: quality_for_frame.shadow_map_size,
                shadow_dirty: self.shadow_dirty,
            },
            atmosphere: direction.atmosphere,
            ground: GroundFrame {
                time: self.clock.elapsed,
                rain: direction.ground_rain,
                wetness: self.environment.wetness,
                reflection_active,
                reflection_scale: if reflection_active { quality_for_frame.reflection_scale } else { 0.0 },
                reflection_plane_y: self.scene.reflection_plane_y,
                puddle_offset: self.scene.puddle_offset,
                puddle_amount: self.scene.puddle_amount,
                kick_center: [self.scene.focus_point[0], self.scene.focus_point[2]],
                kick_age,
                kick_amp,
            },
            snow: SnowFrame {
                cover: self.environment.snow_cover,
                wetness: self.environment.wetness,
                view_up: self.camera.view_up(),
            },
            post: PostFrame {
                bloom_strength: self.look.bloom * beat_bloom,
                streak_strength: self.look.streaks,
                focus,
                center_distance: self.camera.focus_distance(),
                lens,
                aberration: POST_ABERRATION,
                vignette: POST_VIGNETTE,
                grain: POST_GRAIN,
                fade: self.fade,
                dof_enabled: quality_for_frame.dof,
                msaa_samples: quality_for_frame.samples,
                post_aa: quality_for_frame.post_aa,
                ink_scale: quality_for_frame.ink_scale,
            },
            quality: quality_for_frame,
            quality_next: self.render_quality,
            degrade: self.degrade,
            frame_intervals: self.frame_times.len(),
            events: std::mem::take(&mut self.pending_events),
            next_frame_scheduled: self.frame_scheduled,
        };
        self.camera.rendered();
        frame
    }

    fn camera_frame(&self) -> CameraFrame {
        let pixels_per_unit = (self.size.1 as f64 * self.pixel_ratio)
            / ((2.0 * self.camera.half_height) / self.camera.view.zoom.max(1e-9));
        let pixel_world_size = if pixels_per_unit > 0.0 { 1.0 / pixels_per_unit } else { 0.0 };
        CameraFrame {
            view: self.camera.view,
            position: [self.camera.position.x, self.camera.position.y, self.camera.position.z],
            target: [self.camera.target.x, self.camera.target.y, self.camera.target.z],
            focus_distance: self.camera.focus_distance(),
            default_zoom: self.camera.home.zoom,
            zoom_ratio: self.camera.view.zoom / self.camera.home.zoom.max(1e-9),
            frustum_half_height: self.camera.frustum_half_height(),
            ortho_half_width: self.camera.ortho_half_width(),
            ortho_top: self.camera.ortho_top(),
            ortho_bottom: self.camera.ortho_bottom(),
            near: CAMERA_NEAR,
            far: CAMERA_FAR,
            pixel_world_size,
            pixels_per_unit,
            busy: self.camera.busy(),
        }
    }

    /// Per-frame arrangement: board, chorus, lightning, weather, sky lights, atmosphere, ground,
    /// snow and the scene-direction payload. This is `direct()` in the original call order.
    fn direct(&mut self, input: &FrameInput) -> DirectionComputation {
        let song_time = input.song_time;
        let beat = self.step_beat(song_time, input.beat);
        let kick_rings = self.kick_rings;
        self.beat = beat.clone();
        let target = if self.show_text {
            director::resolve_board_target(&self.song.lines, song_time)
        } else {
            BoardTarget::Card
        };
        let target_changed = self.board_target != Some(target);
        let mut preheat = None;
        if target_changed {
            self.board_target = Some(target);
            self.wants_frame = true;
        } else if let BoardTarget::Line(index) = target {
            if !self.clock.paused {
                if let Some(next) = self.song.lines.get(index + 1) {
                    if next.start - song_time < PREHEAT_LEAD_SECONDS {
                        preheat = Some(BoardTarget::Line(index + 1));
                    }
                }
            }
        }
        let chorus_target = director::resolve_chorus(&self.song.lines, target);
        self.chorus += (chorus_target - self.chorus) * (1.0 - (-self.clock.delta * 2.5).exp());
        if self.static_mode {
            self.chorus = chorus_target;
        }
        let audio = if self.clock.paused {
            self.audio.step(0.0, 0.0)
        } else {
            self.audio.step(input.audio_power, self.clock.delta)
        };
        let flicker = if self.static_mode {
            1.0
        } else {
            director::resolve_flicker(self.clock.elapsed, &self.song.seed, 1.0)
        };
        let intensity = intensity_scale(self.theme.intensity);
        let environment = self.environment;
        let look = self.look;
        let rain = environment.rain * (0.62 + 0.22 * audio + 0.12 * self.chorus) * intensity;
        let camera_frame = self.camera_frame();
        let lightning = if self.static_mode || environment.rain < 0.5 {
            0.0
        } else {
            director::resolve_lightning(&self.lightning_times, song_time) * environment.rain
        };
        let light_direction = sky_lights::light_direction(environment.daylight);
        if sky_lights::shadow_needs_redraw(light_direction, self.shadow_direction) {
            self.shadow_direction = light_direction;
            self.invalidate_shadows();
        }
        let sun_intensity = sky_lights::sun_intensity(look.sun_intensity, lightning);
        let hemi_intensity = sky_lights::hemi_intensity(look.hemi_intensity, lightning);

        let mut atmosphere = AtmosphereFrame::default();
        atmosphere.lightning = lightning;
        atmosphere.time = self.clock.elapsed;
        let sky_bottom = self.blend.get("skyBottom");
        let moon = self.blend.get("moon");
        let mist_scale = (1.35 - 0.4 * environment.daylight) as f32;
        atmosphere.mist_color = [sky_bottom[0] * mist_scale, sky_bottom[1] * mist_scale, sky_bottom[2] * mist_scale];
        atmosphere.mist_amount = look.mist + 0.06 * rain.min(1.0);
        let night_cloud = scale_color(lerp_color(sky_bottom, moon, 0.25), 0.7);
        let day_mix = 0.55 - 0.25 * look.overcast as f32;
        let day_cloud = scale_color(lerp_color(sky_bottom, [1.0, 1.0, 1.0], day_mix), 0.55);
        atmosphere.cloud_color = lerp_color(night_cloud, day_cloud, environment.daylight as f32);
        atmosphere.cloud_amount = look.clouds;
        atmosphere.stars = look.stars;
        atmosphere.haze = look.haze;
        atmosphere.wind = [self.scene.wind_yaw.sin() * 0.06, self.scene.wind_yaw.cos() * 0.06];

        let ground_rain = if environment.rain > 0.02 { (0.45 + 0.5 * rain).min(1.0) } else { 0.0 };
        let scene = SceneDirection {
            song_time,
            ambient_time: self.clock.elapsed,
            delta: self.clock.delta,
            static_mode: self.static_mode,
            immediate: self.static_mode || self.clock.paused,
            show_text: self.show_text,
            seed: self.song.seed.clone(),
            target,
            target_changed,
            preheat,
            chorus: self.chorus,
            audio,
            flicker,
            rain,
            traffic_chance: traffic_chance(self.theme.intensity),
            environment,
            look,
            pixels_per_unit: camera_frame.pixels_per_unit,
            beat,
        };
        DirectionComputation {
            scene,
            weather: WeatherFrame {
                time: self.clock.elapsed,
                rain,
                snow: environment.snow * (0.75 + 0.25 * intensity),
                wetness: environment.wetness,
                glint: 1.0 - 0.9 * environment.daylight,
                pixels_per_unit: camera_frame.pixels_per_unit,
            },
            lightning,
            sun_intensity,
            hemi_intensity,
            atmosphere,
            ground_rain,
            kick_rings,
        }
    }

    fn step_beat(&mut self, song_time: f64, input: BeatInput) -> BeatFrame {
        let mut beat = BeatFrame::normal();
        let idle = self.clock.paused;
        if !input.smart_active {
            self.kick_rings = [(-1.0, 0.0); 4];
            if idle || !self.tuning.simulated_beat {
                return beat;
            }
            beat_fx::resolve_steady_neon_pulse(self.clock.elapsed, 1.0, &mut beat);
            beat_fx::resolve_steady_screen_flash(self.clock.elapsed, 1.0, &mut beat);
            return beat;
        }
        let neon_strength = if idle { 0.0 } else { input.neon_strength };
        let ripple_strength = if idle { 0.0 } else { input.ripple_strength };
        let flash_strength = if idle { 0.0 } else { input.flash_strength };
        let time = input.heard_time.unwrap_or(song_time);
        if neon_strength > 0.0 && input.ready {
            let events: Vec<BeatFxInput> = input.events.iter().map(BeatFxInput::from_event).collect();
            beat_fx::resolve_neon_pulse(&events, time, neon_strength, input.track_scale, &mut beat);
        }
        let hits = if ripple_strength > 0.0 || flash_strength > 0.0 {
            input.drum_hits.filter(|_| input.drum_hits_until.map(|until| time < until).unwrap_or(true))
        } else {
            None
        };
        let (rings, pulse) = beat_fx::resolve_drum_ripples(hits, time, ripple_strength);
        self.kick_rings = rings;
        beat.thump = pulse * (1.0 - beat_fx::ripple_wetness(self.environment.wetness));
        beat_fx::resolve_screen_flash(hits, time, flash_strength, &mut beat);
        beat
    }

    fn resolve_environment_target(&self) -> EnvironmentTarget {
        resolve_environment_target(&self.tuning, &self.song.seed, self.clock_hour)
    }

    pub fn refresh_environment_target(&mut self, immediate: bool) {
        self.environment_target = self.resolve_environment_target();
        if immediate {
            self.environment = environment::create_state(self.environment_target);
            self.look = environment::resolve_look(self.environment);
            self.invalidate_shadows();
        }
        self.environment_dirty = true;
        self.wants_frame = true;
        self.wake();
    }

    /// The 30-second wall-clock check used only when timeOfDay == auto.
    pub fn clock_check(&mut self, clock_hour: f64) {
        self.clock_hour = clock_hour;
        if self.tuning.time_of_day != "auto" || self.disposed {
            return;
        }
        let daylight = environment::resolve_daylight(None, clock_hour);
        if (daylight - self.environment_target.daylight).abs() > 1e-3 {
            self.refresh_environment_target(self.static_mode);
        }
    }

    fn step_environment(&mut self, delta: f64) {
        let next = environment::step(self.environment, self.environment_target, delta.min(0.1));
        if next == self.environment {
            return;
        }
        self.environment = next;
        self.look = environment::resolve_look(next);
        self.environment_dirty = true;
        if next.daylight == self.environment_target.daylight {
            self.settle_shadows();
        }
    }

    pub fn environment_moving(&self) -> bool {
        let target = self.environment_target;
        let state = self.environment;
        state.daylight != target.daylight
            || state.rain != target.rain
            || state.snow != target.snow
            || state.fog != target.fog
            || state.wetness != target.rain.max(target.fog * 0.35)
            || state.snow_cover != target.snow
    }

    fn focus_depth(&self) -> f64 {
        if self.tuning.focus == "lyrics" {
            return self.camera.depth_of(self.scene.focus_point);
        }
        let center = self.camera.focus_distance();
        if self.tuning.focus == "manual" { center + self.tuning.focus_offset } else { center }
    }

    pub fn pump_timers(&mut self, now_ms: f64) -> bool {
        let Some(due) = self.sign_repaint_at else { return false };
        if now_ms < due {
            return false;
        }
        self.sign_repaint_at = None;
        self.repaint_signs();
        self.wake();
        true
    }

    fn repaint_signs(&mut self) {
        self.sign_repaint_generation += 1;
        self.board_target = None;
        self.wants_frame = true;
        self.pending_events.push(RuntimeEvent::SignsRepainted { generation: self.sign_repaint_generation });
    }

    pub fn swap_song(&mut self, song: MachiSongContext) {
        let seed_changed = song.seed != self.song.seed;
        self.song = song;
        self.lightning_times = director::build_lightning_times(&self.song.lines);
        self.refresh_environment_target(self.static_mode);
        let scene_id = resolve_scene_id(&self.tuning.scene, &self.song.seed);
        if scene_id != self.target_scene_id() || (seed_changed && self.scene.rebuilds_for_seed) {
            self.request_scene(scene_id, self.preview_mode);
        } else if self.fade_phase == FadePhase::Building {
            self.song_changed_while_building = true;
        } else if self.pending_scene.is_none() {
            let palette = self.palette();
            let definition = self.definition(self.scene.id);
            self.blend.set_target(&palette, &scene_art_entries(&definition, &palette), self.static_mode);
            self.scene.seed = self.song.seed.clone();
            self.board_target = None;
            self.pending_events
                .push(RuntimeEvent::SceneSongSwapped { scene: self.scene.id, seed: self.song.seed.clone() });
        }
        self.wants_frame = true;
        self.wake();
    }

    /// Theme update; `signature` is theme_key including the shell's font fields. Identical visual
    /// content returns after replacing the object, exactly like the original reference comparison.
    pub fn set_theme(&mut self, theme: Theme, signature: String, now_ms: f64) {
        self.theme = theme;
        if signature == self.theme_signature {
            return;
        }
        self.theme_signature = signature;
        let palette = self.palette();
        let definition = self.definition(self.scene.id);
        self.blend.set_target(&palette, &scene_art_entries(&definition, &palette), self.static_mode);
        if self.static_mode {
            self.sync_colors();
        }
        self.sign_repaint_at = Some(now_ms + SIGN_REPAINT_DEBOUNCE_MS);
        self.wake();
    }

    pub fn set_tuning(&mut self, tuning: MachiTuning, now_ms: f64) {
        let previous = self.tuning.clone();
        if previous == tuning {
            return;
        }
        self.tuning = tuning;
        if previous.scene != self.tuning.scene {
            let scene_id = resolve_scene_id(&self.tuning.scene, &self.song.seed);
            if scene_id != self.target_scene_id() {
                self.request_scene(scene_id, self.preview_mode);
            }
        }
        if previous.time_of_day != self.tuning.time_of_day || previous.weather != self.tuning.weather {
            self.refresh_environment_target(self.static_mode);
        }
        if let Some(adopted) = self.camera.set_custom(self.custom_view(self.scene.id)) {
            self.pending_events.push(RuntimeEvent::ViewCommitted {
                scene: self.scene.id,
                view: TuningView {
                    azimuth: adopted.azimuth,
                    elevation: adopted.elevation,
                    zoom: adopted.zoom,
                    pan_x: adopted.pan_x,
                    pan_z: adopted.pan_z,
                },
            });
        }
        self.camera.set_motion(self.tuning.motion, self.tuning.motion_speed);
        if quality_key(&previous.quality) != quality_key(&self.tuning.quality) {
            self.degrade = 0;
            self.degrade_state.degraded_average = 0.0;
            self.apply_quality(now_ms);
        }
        self.wants_frame = true;
        self.wake();
    }

    pub fn set_render_quality(&mut self, render_quality: quality::GlobalQuality, now_ms: f64) {
        let previous = self.global_quality;
        if previous.scale == render_quality.scale && previous.antialias_on == render_quality.antialias_on {
            return;
        }
        self.global_quality = render_quality;
        if self.tuning.quality.render_scale != RenderScale::Global
            && self.tuning.quality.antialias != tuning_types::MACHI_FOLLOW_GLOBAL
        {
            return;
        }
        self.degrade = 0;
        self.degrade_state.degraded_average = 0.0;
        self.apply_quality(now_ms);
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.clock.paused = self.paused || self.static_mode;
        self.wake();
    }

    pub fn set_static_mode(&mut self, static_mode: bool) {
        self.static_mode = static_mode;
        if static_mode {
            self.refresh_environment_target(true);
        }
        self.clock.paused = self.paused || self.static_mode;
        self.wake();
    }

    pub fn set_show_text(&mut self, show_text: bool) {
        if self.show_text == show_text {
            return;
        }
        self.show_text = show_text;
        self.board_target = None;
        self.wants_frame = true;
        self.wake();
    }

    /// Paused shells call this after seeks/line edits: one frame is wanted even though ambient
    /// time remains frozen.
    pub fn render_once(&mut self) {
        self.wants_frame = true;
        self.wake();
    }

    pub fn set_scene_busy(&mut self, busy: bool) {
        self.scene_busy = busy;
    }

    pub fn destroy(&mut self) {
        self.disposed = true;
        self.frame_scheduled = false;
        self.sign_repaint_at = None;
        self.scene_build_queued = None;
        self.pending_scene = None;
    }

    pub fn clock(&self) -> &MachiClock {
        &self.clock
    }

    pub fn camera(&self) -> &RuntimeCamera {
        &self.camera
    }

    pub fn fade_phase(&self) -> FadePhase {
        self.fade_phase
    }

    pub fn fade(&self) -> f64 {
        self.fade
    }

    pub fn active_scene(&self) -> MachiSceneId {
        self.scene.id
    }

    pub fn render_quality(&self) -> RenderQuality {
        self.render_quality
    }

    pub fn degrade(&self) -> u32 {
        self.degrade
    }

    pub fn wants_frame(&self) -> bool {
        self.wants_frame
    }

    pub fn frame_scheduled(&self) -> bool {
        self.frame_scheduled
    }

    pub fn transparent(&self) -> bool {
        self.transparent
    }

    pub fn song(&self) -> &MachiSongContext {
        &self.song
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn environment(&self) -> EnvironmentState {
        self.environment
    }

    pub fn environment_target(&self) -> EnvironmentTarget {
        self.environment_target
    }

    pub fn sign_repaint_generation(&self) -> u64 {
        self.sign_repaint_generation
    }

    pub fn color(&self, key: &str) -> [f32; 3] {
        self.blend.get(key)
    }
}

struct DirectionComputation {
    scene: SceneDirection,
    weather: WeatherFrame,
    lightning: f64,
    sun_intensity: f64,
    hemi_intensity: f64,
    atmosphere: AtmosphereFrame,
    ground_rain: f64,
    kick_rings: [(f64, f64); 4],
}

// ——— Free helpers ————————————————————————————————————————————————————————

fn lerp_color(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn scale_color(a: [f32; 3], scale: f32) -> [f32; 3] {
    [a[0] * scale, a[1] * scale, a[2] * scale]
}

fn resolve_environment_target(tuning: &MachiTuning, seed: &str, clock_hour: f64) -> EnvironmentTarget {
    let time = match tuning.time_of_day.as_str() {
        "day" => Some(environment::TimeOfDay::Day),
        "dusk" => Some(environment::TimeOfDay::Dusk),
        "night" => Some(environment::TimeOfDay::Night),
        _ => None,
    };
    let weather = match tuning.weather.as_str() {
        "clear" => Some(WeatherKind::Clear),
        "rain" => Some(WeatherKind::Rain),
        "snow" => Some(WeatherKind::Snow),
        "fog" => Some(WeatherKind::Fog),
        _ => None,
    };
    environment::resolve_target(
        environment::resolve_daylight(time, clock_hour),
        environment::resolve_weather_kind(weather, seed),
    )
}

fn scene_art_entries(definition: &SceneDefinition, palette: &MachiPalette) -> Vec<(String, String)> {
    // materials.rs currently flattens only the shared palette's scalar keys. The original
    // Object.keys flattening also carries the dusk/day environment keys, so the runtime adds
    // them as supplemental art entries without editing that concurrently-owned module. They go
    // first: scene resolveArt entries keep the original override priority.
    let mut entries = Vec::with_capacity(definition.art.len() + 10);
    for (key, value) in [
        ("skyTopDusk", &palette.sky_top_dusk),
        ("skyBottomDusk", &palette.sky_bottom_dusk),
        ("hemiSkyDusk", &palette.hemi_sky_dusk),
        ("hemiGroundDusk", &palette.hemi_ground_dusk),
        ("moonDusk", &palette.moon_dusk),
        ("skyTopDay", &palette.sky_top_day),
        ("skyBottomDay", &palette.sky_bottom_day),
        ("hemiSkyDay", &palette.hemi_sky_day),
        ("hemiGroundDay", &palette.hemi_ground_day),
        ("moonDay", &palette.moon_day),
    ] {
        entries.push((key.to_string(), value.clone()));
    }
    entries.extend(definition.art.iter().cloned());
    entries
}

fn detail_level(value: &str) -> quality::DetailLevel {
    match value {
        "off" => quality::DetailLevel::Off,
        "low" => quality::DetailLevel::Low,
        _ => quality::DetailLevel::High,
    }
}

fn quality_input(value: &tuning_types::MachiQuality) -> quality::MachiQuality {
    quality::MachiQuality {
        render_scale: match value.render_scale {
            RenderScale::Global => None,
            RenderScale::Scale(scale) => Some(scale),
        },
        antialias: match value.antialias.as_str() {
            "off" => Some(quality::Antialias::Off),
            "fxaa" => Some(quality::Antialias::Fxaa),
            "smaa" => Some(quality::Antialias::Smaa),
            "ssaa" => Some(quality::Antialias::Ssaa),
            _ => None,
        },
        shadows: detail_level(&value.shadows),
        reflections: detail_level(&value.reflections),
        glow: value.glow,
        adaptive: value.adaptive,
    }
}

/// Content fingerprint corresponding to the original qualityKey; revision is deliberately not
/// part of it, just as in the JavaScript array.
pub fn quality_key(value: &tuning_types::MachiQuality) -> String {
    let scale = match value.render_scale {
        RenderScale::Global => "global".to_string(),
        RenderScale::Scale(scale) => scale.to_string(),
    };
    [
        scale,
        value.antialias.clone(),
        value.shadows.clone(),
        value.reflections.clone(),
        value.glow.to_string(),
        value.adaptive.to_string(),
    ]
    .join("|")
}

fn default_catalog() -> Vec<SceneDefinition> {
    [MachiSceneId::Konbini, MachiSceneId::Station, MachiSceneId::Kowloon]
        .into_iter()
        .map(|id| SceneDefinition { id, ..SceneDefinition::default() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-9, "expected {expected}, got {actual}");
    }

    fn line(text: &str, start: f64, end: f64) -> Line {
        Line { text: text.into(), start, end, ..Line::default() }
    }

    fn scene_definition(id: MachiSceneId, rebuilds_for_seed: bool) -> SceneDefinition {
        let mut definition = SceneDefinition { id, rebuilds_for_seed, ..SceneDefinition::default() };
        definition.framing_points = vec![
            Vec3 { x: -6.0, y: 0.0, z: -4.0 },
            Vec3 { x: 6.0, y: 0.0, z: -4.0 },
            Vec3 { x: -6.0, y: 7.0, z: 4.0 },
            Vec3 { x: 6.0, y: 7.0, z: 4.0 },
        ];
        definition.focus_point = [1.0, 1.4, -0.5];
        definition.wind_yaw = match id {
            MachiSceneId::Konbini => 0.25,
            MachiSceneId::Station => -0.4,
            MachiSceneId::Kowloon => 0.8,
        };
        definition
    }

    fn catalog() -> Vec<SceneDefinition> {
        vec![
            scene_definition(MachiSceneId::Konbini, false),
            scene_definition(MachiSceneId::Station, true),
            scene_definition(MachiSceneId::Kowloon, false),
        ]
    }

    fn test_config(lines: Vec<Line>) -> MachiRuntimeConfig {
        let theme = Theme::MIDNIGHT;
        let signature = theme_key(&theme, "normal", "test-font", "test-font, sans-serif", "400");
        let mut tuning = MachiTuning::default();
        tuning.scene = "konbini".into();
        tuning.time_of_day = "night".into();
        tuning.weather = "clear".into();
        MachiRuntimeConfig {
            song: MachiSongContext {
                seed: "42".into(),
                lines,
                is_instrumental: false,
                title: "song".into(),
                artist: "artist".into(),
                album: "album".into(),
            },
            theme,
            theme_signature: signature,
            tuning,
            width: 1280.0,
            height: 720.0,
            ..MachiRuntimeConfig::default()
        }
    }

    fn ready(lines: Vec<Line>) -> MachiRuntime {
        MachiRuntime::new_ready(test_config(lines), catalog())
    }

    fn frame_at(runtime: &mut MachiRuntime, now_ms: f64, song_time: f64) -> RuntimeFrame {
        let input = FrameInput::at(now_ms, song_time);
        runtime.frame(&input).expect("the frame chain should render outside scene builds")
    }

    fn settle_initial(runtime: &mut MachiRuntime) {
        frame_at(runtime, 1000.0, 0.0);
        frame_at(runtime, 1016.0, 0.016);
    }

    fn fade_to_black(runtime: &mut MachiRuntime, start_ms: f64) -> (f64, RuntimeFrame) {
        let mut now = start_ms;
        for _ in 0..40 {
            let frame = frame_at(runtime, now, 0.0);
            now += 16.0;
            if frame.fade_phase == FadePhase::Building {
                return (now, frame);
            }
        }
        panic!("fade-out did not reach black");
    }

    #[test]
    fn exact_runtime_constants_and_composer_order() {
        assert_eq!(INTENSITY_SCALE_CALM, 0.7);
        assert_eq!(INTENSITY_SCALE_NORMAL, 1.0);
        assert_eq!(INTENSITY_SCALE_CHAOTIC, 1.3);
        assert_eq!(TRAFFIC_CHANCE_CALM, 0.4);
        assert_eq!(TRAFFIC_CHANCE_NORMAL, 0.6);
        assert_eq!(TRAFFIC_CHANCE_CHAOTIC, 0.78);
        assert_eq!(DEGRADE_WINDOW_MS, 2500.0);
        assert_eq!(DEGRADE_SETTLE_MS, 10000.0);
        assert_eq!(SIGN_REPAINT_DEBOUNCE_MS, 150.0);
        assert_eq!(PREHEAT_LEAD_SECONDS, 2.5);
        assert_eq!(CLOCK_CHECK_MS, 30_000.0);
        assert_eq!(SCENE_FADE_OUT, 0.18);
        assert_eq!(SCENE_FADE_IN, 0.32);
        assert_eq!(POST_ABERRATION, 0.014);
        assert_eq!(POST_VIGNETTE, 0.55);
        assert_eq!(POST_GRAIN, 0.032);
        let lens = COMPOSER_PASS_ORDER.iter().position(|pass| *pass == PostPassKind::Lens).unwrap();
        let streaks = COMPOSER_PASS_ORDER.iter().position(|pass| *pass == PostPassKind::Streaks).unwrap();
        let fxaa = COMPOSER_PASS_ORDER.iter().position(|pass| *pass == PostPassKind::Fxaa).unwrap();
        assert!(streaks < lens && lens < fxaa, "tilt-shift lens sits after bloom/streaks and before AA");
        assert_eq!(FULL_WEATHER_BUDGET, WeatherBudget { rain: 2000, splash: 560, snow: 1400 });
        assert_eq!(PREVIEW_WEATHER_BUDGET, WeatherBudget { rain: 800, splash: 160, snow: 500 });
    }

    #[test]
    fn pause_freezes_ambient_clock_but_environment_and_fade_use_real_time() {
        let mut runtime = ready(Vec::new());
        settle_initial(&mut runtime);
        let mut tuning = runtime.tuning.clone();
        tuning.weather = "rain".into();
        runtime.set_tuning(tuning, 1016.0);

        let moving = frame_at(&mut runtime, 1032.0, 0.032);
        assert!(moving.environment.rain > 0.0, "unpaused real time starts the rain transition");
        let ambient_before = moving.clock.elapsed;
        let rain_before = moving.environment.rain;
        runtime.set_paused(true);
        let paused = frame_at(&mut runtime, 1048.0, 0.048);
        assert_eq!(paused.clock.delta, 0.0, "ambient delta is frozen");
        assert_eq!(paused.clock.elapsed, ambient_before, "ambient elapsed is frozen");
        close(paused.clock.real_delta, 0.016);
        assert!(paused.environment.rain > rain_before, "environment intentionally uses real_delta");
        assert_eq!(paused.scene.delta, 0.0, "scene animation receives ambient delta");

        let fade_before = runtime.fade();
        runtime.request_scene(MachiSceneId::Kowloon, false);
        let fading = frame_at(&mut runtime, 1064.0, 0.064);
        assert_eq!(fading.clock.delta, 0.0);
        assert!(fading.fade < fade_before, "scene fades continue while paused");
    }

    #[test]
    fn wake_resync_discards_the_stopped_span() {
        let mut runtime = ready(Vec::new());
        settle_initial(&mut runtime);
        let elapsed = runtime.clock().elapsed;
        runtime.stop_loop();
        assert!(!runtime.frame_scheduled());
        runtime.render_once();
        assert!(runtime.frame_scheduled(), "render_once re-arms the chain");
        let resumed = frame_at(&mut runtime, 8000.0, 0.0);
        assert_eq!(resumed.clock.real_delta, 0.0, "the long stopped stretch is discarded");
        assert_eq!(resumed.clock.elapsed, elapsed);
        let next = frame_at(&mut runtime, 8016.0, 0.016);
        close(next.clock.real_delta, 0.016);
        assert!(next.clock.elapsed > elapsed, "the following live frame advances normally");
    }

    #[test]
    fn paused_stillness_stops_the_loop_and_render_once_draws_one_frame() {
        let mut config = test_config(Vec::new());
        config.paused = true;
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        frame_at(&mut runtime, 1000.0, 0.0);
        let second = frame_at(&mut runtime, 1016.0, 0.0);
        assert!(!second.next_frame_scheduled, "a frozen settled scene does not burn frames");
        assert!(!runtime.frame_scheduled());
        runtime.render_once();
        assert!(runtime.frame_scheduled());
        let frame = frame_at(&mut runtime, 9000.0, 12.0);
        assert_eq!(frame.clock.real_delta, 0.0, "wake resynced before the single frame");
        assert_eq!(frame.clock.elapsed, 0.0);
    }

    #[test]
    fn scene_fade_queues_the_build_after_black_and_fades_back_in() {
        let mut runtime = ready(Vec::new());
        settle_initial(&mut runtime);
        runtime.request_scene(MachiSceneId::Kowloon, false);
        assert_eq!(runtime.fade_phase(), FadePhase::Out);
        let (mut now, black) = fade_to_black(&mut runtime, 1032.0);
        assert_eq!(black.fade, 0.0);
        assert_eq!(black.scene_id, MachiSceneId::Konbini, "yieldToMain means the old scene directs this frame");
        assert_eq!(black.target_scene_id, MachiSceneId::Kowloon);
        assert!(
            black
                .events
                .iter()
                .any(|event| matches!(event, RuntimeEvent::SceneBuildQueued { scene: MachiSceneId::Kowloon }))
        );
        assert!(runtime.frame(&FrameInput::at(now, 0.0)).is_none(), "no frames render while building");
        now += 16.0;
        assert_eq!(runtime.pump_scene_builder(), Some(MachiSceneId::Kowloon));
        assert_eq!(runtime.active_scene(), MachiSceneId::Kowloon, "the build step mounts the new scene");
        runtime.complete_scene_build(true);
        assert_eq!(runtime.fade_phase(), FadePhase::In);

        let mut faded_in = false;
        for _ in 0..40 {
            let frame = frame_at(&mut runtime, now, 0.0);
            now += 16.0;
            if frame.fade_phase == FadePhase::Idle {
                faded_in = true;
                assert_eq!(frame.fade, 1.0);
                break;
            }
        }
        assert!(faded_in, "fade-in completes at the exact SCENE_FADE_IN rate");
    }

    #[test]
    fn pending_scene_requests_coalesce_while_building() {
        let mut runtime = ready(Vec::new());
        settle_initial(&mut runtime);
        runtime.request_scene(MachiSceneId::Kowloon, false);
        fade_to_black(&mut runtime, 1032.0);
        assert_eq!(runtime.pump_scene_builder(), Some(MachiSceneId::Kowloon));
        runtime.request_scene(MachiSceneId::Station, false);
        assert_eq!(runtime.target_scene_id(), MachiSceneId::Station);
        runtime.complete_scene_build(true);
        assert_eq!(runtime.fade_phase(), FadePhase::Building, "the queued scene is built before fade-in");
        assert_eq!(runtime.active_scene(), MachiSceneId::Station);
        runtime.complete_scene_build(true);
        assert_eq!(runtime.fade_phase(), FadePhase::In);
    }

    #[test]
    fn immediate_preview_mount_skips_the_fade_state_machine() {
        let mut config = test_config(Vec::new());
        config.preview_mode = true;
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        runtime.request_scene(MachiSceneId::Kowloon, true);
        assert_eq!(runtime.active_scene(), MachiSceneId::Kowloon);
        assert_eq!(runtime.fade_phase(), FadePhase::Idle);
        assert_eq!(runtime.fade(), 1.0);
    }

    #[test]
    fn song_change_while_building_is_applied_before_fade_in() {
        let mut runtime = ready(Vec::new());
        settle_initial(&mut runtime);
        runtime.request_scene(MachiSceneId::Kowloon, false);
        fade_to_black(&mut runtime, 1032.0);
        assert_eq!(runtime.pump_scene_builder(), Some(MachiSceneId::Kowloon));
        let mut tuning = runtime.tuning.clone();
        tuning.scene = "kowloon".into();
        runtime.set_tuning(tuning, 1200.0);
        runtime.swap_song(MachiSongContext { seed: "43".into(), ..runtime.song.clone() });
        assert!(runtime.song_changed_while_building);
        runtime.complete_scene_build(true);
        assert!(!runtime.song_changed_while_building);
        assert_eq!(runtime.scene.seed, "43");
        assert!(runtime.pending_events.iter().any(|event| matches!(event, RuntimeEvent::SceneSongSwapped { scene: MachiSceneId::Kowloon, seed } if seed == "43")));
        assert_eq!(runtime.fade_phase(), FadePhase::In);
    }

    #[test]
    fn scenes_marked_rebuild_for_seed_switch_even_when_the_id_is_unchanged() {
        let mut config = test_config(Vec::new());
        config.tuning.scene = "station".into();
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        assert_eq!(runtime.active_scene(), MachiSceneId::Station);
        runtime.swap_song(MachiSongContext { seed: "43".into(), ..runtime.song.clone() });
        assert_eq!(runtime.fade_phase(), FadePhase::Out);
        assert_eq!(runtime.target_scene_id(), MachiSceneId::Station);
    }

    #[test]
    fn board_target_preheat_chorus_and_hidden_text_follow_song_time() {
        let mut first = line("verse", 1.0, 4.0);
        first.is_chorus = true;
        let lines = vec![first, line("next", 5.0, 8.0), line("later", 9.0, 12.0)];
        let mut runtime = ready(lines);
        let initial = frame_at(&mut runtime, 1000.0, 2.0);
        assert_eq!(initial.scene.target, BoardTarget::Line(0));
        assert!(initial.scene.target_changed);
        assert_eq!(initial.scene.preheat, None, "no preheat in the same frame that first shows a target");
        assert_eq!(initial.scene.chorus, 0.0, "zero delta does not smooth yet");

        let second = frame_at(&mut runtime, 1016.0, 2.016);
        assert!(!second.scene.target_changed);
        assert_eq!(second.scene.preheat, None, "next line is still more than 2.5s away");
        close(second.scene.chorus, 1.0 - (-0.016f64 * 2.5).exp());

        let preheated = frame_at(&mut runtime, 1032.0, 2.6);
        assert_eq!(preheated.scene.preheat, Some(BoardTarget::Line(1)));
        runtime.set_show_text(false);
        let hidden = frame_at(&mut runtime, 1048.0, 2.616);
        assert_eq!(hidden.scene.target, BoardTarget::Card, "hiding lyrics forces the card");
    }

    #[test]
    fn paused_seek_uses_the_new_song_time_without_moving_ambient_time() {
        let lines = vec![line("one", 1.0, 4.0), line("two", 5.0, 8.0)];
        let mut config = test_config(lines);
        config.paused = true;
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        frame_at(&mut runtime, 1000.0, 0.0);
        frame_at(&mut runtime, 1016.0, 0.0);
        let ambient = runtime.clock().elapsed;
        runtime.render_once();
        let sought = frame_at(&mut runtime, 9000.0, 5.2);
        assert_eq!(sought.scene.song_time, 5.2);
        assert_eq!(sought.scene.target, BoardTarget::Line(1));
        assert_eq!(sought.clock.elapsed, ambient, "seeks are lyric-time only");
        assert_eq!(sought.clock.real_delta, 0.0, "render_once resynced the wall-clock gap");
    }

    #[test]
    fn steady_beat_uses_ambient_time_and_pause_clears_every_effect() {
        let mut runtime = ready(Vec::new());
        let mut last = None;
        for index in 0..6 {
            last = Some(frame_at(&mut runtime, 1000.0 + index as f64 * 16.0, 0.0));
        }
        let frame = last.unwrap();
        let mut expected = BeatFrame::normal();
        beat_fx::resolve_steady_neon_pulse(frame.clock.elapsed, 1.0, &mut expected);
        beat_fx::resolve_steady_screen_flash(frame.clock.elapsed, 1.0, &mut expected);
        assert_eq!(frame.scene.beat, expected);
        assert_ne!(expected, BeatFrame::normal(), "the chosen ambient time is inside a steady pulse");

        runtime.set_paused(true);
        let paused = frame_at(&mut runtime, 1120.0, 0.0);
        assert_eq!(paused.scene.beat, BeatFrame::normal());
        assert_eq!(paused.ground.kick_age, [-1.0; 4]);
        assert_eq!(paused.ground.kick_amp, [0.0; 4]);
    }

    #[test]
    fn smart_beat_uses_heard_time_hit_validity_and_pause_zeroes_strengths() {
        let events =
            [BeatEvent { time: 2.0, downbeat: true, impact: Some(1.0), rhythmic: Some(true), ..BeatEvent::default() }];
        let hits = DrumHits { times: vec![2.0, 2.0], strengths: vec![1.0, 1.0], kinds: vec![0, 1], until: None };
        let mut runtime = ready(Vec::new());
        frame_at(&mut runtime, 1000.0, 0.0);
        let beat = BeatInput {
            smart_active: true,
            ready: true,
            neon_strength: 1.0,
            ripple_strength: 1.0,
            flash_strength: 1.0,
            events: &events,
            track_scale: 1.0,
            heard_time: Some(2.1),
            drum_hits: Some(&hits),
            drum_hits_until: None,
        };
        let input = FrameInput { beat, ..FrameInput::at(1016.0, 99.0) };
        let frame = runtime.frame(&input).unwrap();
        close(frame.ground.kick_age[0], 0.1);
        assert!(frame.scene.beat.thump > 0.0, "dry ground turns kick separation into thump");
        assert!(frame.scene.beat.neon_groups.iter().any(|group| *group != 1.0));
        assert!(frame.scene.beat.swell_amp[0] > 0.0, "snare flash is alive at heard time, not song time 99");

        let expired = BeatInput { drum_hits_until: Some(2.05), ..beat };
        let input = FrameInput { beat: expired, ..FrameInput::at(1032.0, 99.0) };
        let frame = runtime.frame(&input).unwrap();
        assert_eq!(frame.ground.kick_age, [-1.0; 4], "incomplete separation stops at its until time");
        assert_eq!(frame.scene.beat.thump, 0.0);
        assert_eq!(frame.scene.beat.swell_amp, [0.0; 4]);

        runtime.set_paused(true);
        let input = FrameInput { beat, ..FrameInput::at(1048.0, 99.0) };
        let paused = runtime.frame(&input).unwrap();
        assert_eq!(paused.scene.beat, BeatFrame::normal(), "pause zeroes all three smart strengths");
    }

    #[test]
    fn lightning_rain_ground_and_atmosphere_uniforms_are_derived_in_frame_order() {
        let mut chorus = line("hook", 10.0, 14.0);
        chorus.is_chorus = true;
        let mut config = test_config(vec![chorus]);
        config.tuning.weather = "rain".into();
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        let frame = frame_at(&mut runtime, 1000.0, 10.04);
        assert_eq!(frame.environment.rain, 1.0);
        close(frame.scene.rain, 0.62);
        close(frame.ground.rain, 0.45 + 0.5 * 0.62);
        assert!(frame.lightning > 0.0, "chorus lightning is live at 10.04");
        assert_eq!(frame.sky_lights.flash, frame.lightning);
        assert_eq!(frame.atmosphere.lightning, frame.lightning);
        assert!(frame.ground.reflection_active, "initially saturated wet ground reflects");
        close(frame.weather.glint, 1.0 - 0.9 * frame.environment.daylight);
        let sky_bottom = runtime.color("skyBottom");
        let mist_scale = (1.35 - 0.4 * frame.environment.daylight) as f32;
        assert_eq!(
            frame.atmosphere.mist_color,
            [sky_bottom[0] * mist_scale, sky_bottom[1] * mist_scale, sky_bottom[2] * mist_scale]
        );
    }

    #[test]
    fn static_mode_disables_lightning_preheat_and_snaps_chorus() {
        let mut chorus = line("hook", 0.0, 20.0);
        chorus.is_chorus = true;
        let lines = vec![chorus, line("next", 3.0, 5.0)];
        let mut config = test_config(lines);
        config.tuning.weather = "rain".into();
        config.static_mode = true;
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        let frame = frame_at(&mut runtime, 1000.0, 0.04);
        assert_eq!(frame.lightning, 0.0);
        assert_eq!(frame.scene.preheat, None);
        assert_eq!(frame.scene.chorus, 1.0, "static mode snaps chorus directly");
        assert_eq!(frame.scene.flicker, 1.0);
        assert!(frame.scene.immediate);
    }

    #[test]
    fn camera_motion_advances_on_ambient_time_while_its_weight_uses_real_time() {
        let mut config = test_config(Vec::new());
        config.tuning.motion = true;
        config.tuning.motion_speed = 2.0;
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        frame_at(&mut runtime, 1000.0, 0.0);
        frame_at(&mut runtime, 1016.0, 0.0);
        let motion_time = runtime.camera().motion_time;
        let weight = runtime.camera().motion_weight;
        close(motion_time, 0.032);
        assert!(weight > 0.0);
        runtime.set_paused(true);
        frame_at(&mut runtime, 1032.0, 0.0);
        assert_eq!(runtime.camera().motion_time, motion_time, "drift time is ambient and freezes");
        assert!(runtime.camera().motion_weight > weight, "the drift ramp itself is interface real time");
    }

    #[test]
    fn quality_key_and_follow_global_updates_match_the_original_contract() {
        let quality = tuning_types::default_machi_quality();
        assert_eq!(quality_key(&quality), "global|global|high|high|true|true");
        let mut runtime = ready(Vec::new());
        assert_eq!(runtime.render_quality().samples, 4);
        runtime.set_render_quality(quality::GlobalQuality { scale: 0.5, antialias_on: false }, 1000.0);
        close(runtime.render_quality().pixel_ratio, 0.5);
        assert_eq!(runtime.render_quality().post_aa, quality::PostAA::None);

        let mut tuning = runtime.tuning.clone();
        tuning.quality.render_scale = RenderScale::Scale(0.75);
        tuning.quality.antialias = "fxaa".into();
        runtime.set_tuning(tuning, 1100.0);
        close(runtime.render_quality().pixel_ratio, 0.75);
        assert_eq!(runtime.render_quality().post_aa, quality::PostAA::Fxaa);
        runtime.set_render_quality(quality::GlobalQuality { scale: 1.0, antialias_on: true }, 1200.0);
        close(runtime.render_quality().pixel_ratio, 0.75);
        assert_eq!(
            runtime.render_quality().post_aa,
            quality::PostAA::Fxaa,
            "explicit settings ignore later global changes"
        );
    }

    #[test]
    fn adaptive_quality_requires_two_slow_checks_and_applies_the_first_step() {
        let mut runtime = ready(Vec::new());
        runtime.settle_until = 0.0;
        runtime.quality_checked_at = 0.0;
        runtime.frame_times.clear();
        runtime.last_frame_at = 0.0;
        let mut now = 1000.0;
        let mut first_check_at = 0.0;
        let mut degrade_events = Vec::new();
        let mut degrade_frame = None;
        for _ in 0..170 {
            let input = FrameInput::at(now, 0.0);
            let frame = runtime.frame(&input).unwrap();
            if first_check_at == 0.0 && runtime.degrade_state.slow_checks == 1 {
                first_check_at = now;
                assert_eq!(runtime.degrade(), 0, "one slow check is only a warning");
            }
            now += 30.0;
            if runtime.degrade() > 0 {
                degrade_events = frame.events.clone();
                degrade_frame = Some(frame);
                break;
            }
        }
        assert!(first_check_at > 0.0, "a first slow check happened");
        assert_eq!(runtime.degrade(), 1);
        assert_eq!(runtime.render_quality().samples, 0, "first effective step removes edge MSAA");
        assert_eq!(runtime.degrade_state.slow_checks, 0);
        assert!(runtime.frame_times.is_empty(), "applyQuality clears mixed frame history");
        let degrade_frame = degrade_frame.expect("the degrade happened inside a rendered frame");
        assert_eq!(
            degrade_frame.quality.samples, 4,
            "the frame that triggers degradation still uses the old MSAA target"
        );
        assert_eq!(degrade_frame.quality_next.samples, 0, "the new quality is staged for the next frame");
        assert!(degrade_events.iter().any(|event| matches!(event, RuntimeEvent::DegradeStep { degrade: 1, .. })));
    }

    #[test]
    fn adaptive_quality_ignores_paused_hidden_and_analysis_frames() {
        let mut config = test_config(Vec::new());
        config.paused = true;
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        runtime.settle_until = 0.0;
        runtime.quality_checked_at = 0.0;
        for index in 0..100 {
            let input = FrameInput::at(1000.0 + index as f64 * 30.0, 0.0);
            runtime.frame(&input);
        }
        assert_eq!(runtime.degrade(), 0);
        assert!(runtime.frame_times.is_empty(), "paused periods are excluded and history is cleared");
    }

    #[test]
    fn theme_repaint_is_debounced_and_identical_signatures_do_not_repaint() {
        let mut runtime = ready(Vec::new());
        let same = runtime.theme_signature.clone();
        runtime.set_theme(Theme::MIDNIGHT, same, 1000.0);
        assert_eq!(runtime.sign_repaint_generation(), 0);
        assert_eq!(runtime.sign_repaint_at, None);

        runtime.set_theme(Theme::MIDNIGHT, "changed-signature".into(), 1000.0);
        assert_eq!(runtime.sign_repaint_generation(), 0);
        assert!(!runtime.pump_timers(1149.0), "not yet at the 150ms debounce");
        assert!(runtime.pump_timers(1150.0));
        assert_eq!(runtime.sign_repaint_generation(), 1);
        assert!(
            runtime.pending_events.iter().any(|event| matches!(event, RuntimeEvent::SignsRepainted { generation: 1 }))
        );
    }

    #[test]
    fn automatic_time_of_day_clock_checks_refresh_the_target_only_in_auto() {
        let mut config = test_config(Vec::new());
        config.tuning.time_of_day = "auto".into();
        config.clock_hour = 12.0;
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        assert_eq!(runtime.environment_target().daylight, 1.0);
        runtime.clock_check(22.0);
        assert_eq!(runtime.environment_target().daylight, 0.0);
        assert!(runtime.environment_moving());

        let mut config = test_config(Vec::new());
        config.tuning.time_of_day = "day".into();
        config.clock_hour = 12.0;
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        runtime.clock_check(22.0);
        assert_eq!(runtime.environment_target().daylight, 1.0, "explicit timeOfDay ignores the wall clock");
    }

    #[test]
    fn post_focus_lens_pixel_size_and_quality_flags_are_frame_outputs() {
        let mut config = test_config(Vec::new());
        config.tuning.weather = "rain".into();
        let mut runtime = MachiRuntime::new_ready(config, catalog());
        let frame = frame_at(&mut runtime, 1000.0, 0.0);
        close(frame.camera.focus_distance, CAMERA_DISTANCE);
        close(frame.post.center_distance, CAMERA_DISTANCE);
        close(frame.post.focus, CAMERA_DISTANCE);
        assert_eq!(frame.post.lens, resolve_lens(8.0, 1.0, 1.0, 0.3, 1.0));
        close(frame.camera.pixel_world_size * frame.camera.pixels_per_unit, 1.0);
        assert!(frame.ground.reflection_active);
        close(frame.ground.reflection_scale, 0.5);
        assert_eq!(frame.sky_lights.shadow_map_size, 2048);
        assert_eq!(frame.post.aberration, POST_ABERRATION);
        assert_eq!(frame.post.vignette, POST_VIGNETTE);
        assert_eq!(frame.post.grain, POST_GRAIN);
        assert!(frame.colors_synced, "initial fill synchronizes environment-derived colors");
    }
}
