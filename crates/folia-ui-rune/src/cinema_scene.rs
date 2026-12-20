//! The cinema scene's per-frame state machine, ported line-for-line from Electron
//! `cinemaScene.ts` `update()`. Pure logic: every uniform the shaders read is computed
//! here from dt/running/power/bass/lights and the intermission state, so it is fully
//! testable without a GPU. Rendering consumes [`CinemaUniforms`].

use crate::cinema::{Intermission, PROJECTOR_Y, PROJECTOR_Z, SCREEN_CENTER_Y, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::cinema_mesh::{CurtainPose, curtain_gap};

/// How long a change of reels takes.
pub const REEL_SECONDS: f64 = 1.7;
pub const SCREEN_MARGIN: f64 = 0.32;
pub const DUST_COUNT: usize = 520;
const THIRD_WEIGHTS: [f64; 3] = [0.32, 1.0, 0.32];

fn lerp(from: f64, to: f64, t: f64) -> f64 {
    from + (to - from) * t
}
fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Exponential approach, framerate-independent: `current + (target-current)(1-e^{-rate·dt})`.
fn ease(current: f64, target: f64, rate: f64, dt: f64) -> f64 {
    current + (target - current) * (1.0 - (-rate * dt).exp())
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}
fn scale3(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Every uniform value the cinema shaders read, as plain numbers.
#[derive(Clone, Debug, Default)]
pub struct CinemaUniforms {
    pub time: f64,
    pub day: f64,
    pub shutter: f64,
    pub change: f64,
    pub screen_l: [f64; 3],
    pub screen_c: [f64; 3],
    pub screen_r: [f64; 3],
    pub ambient: [f64; 3],
    pub haze: [f64; 3],
    pub house: f64,
    pub sconce: f64,
    pub foot: f64,
    pub box_lamp: f64,
    pub cove: [f64; 3],
    pub beam_gain: f64,
    pub smoke_time: f64,
    pub dust_time: f64,
    pub dust_gain: f64,
    pub focus: f64,
    /// bufferSize.y / (2 tan(fov/2)) — the projector scale for the beam's screen-space math.
    pub proj_scale: f64,
}

/// One frame of input, mirroring `CinemaFrameInput` minus the GPU objects.
#[derive(Clone, Copy, Debug)]
pub struct FrameInput {
    /// Seconds since the last frame, paused or not.
    pub dt: f64,
    pub running: bool,
    /// Audio, each 0..1.
    pub power: f64,
    pub bass: f64,
    /// The house lights up by hand.
    pub lights_up: bool,
    /// Static mode: no intermission.
    pub still: bool,
    pub curtains_on_pause: bool,
    /// The cove strips' colour, linear.
    pub cove: [f64; 3],
    pub camera_position: [f64; 3],
    pub camera_fov_deg: f64,
    pub buffer_height: f64,
}

/// Reel colours per screen third (r/g/b linear), as `CinemaReel.colors` carries them.
pub type ThirdColors = [[f64; 3]; 3];

/// The reel/light state machine. Reels themselves (textures) are the surface layer's
/// concern; this tracks the change-over timing and the light colours.
pub struct CinemaSceneState {
    intermission: Intermission,
    hung_left: CurtainPose,
    hung_right: CurtainPose,
    /// Curtain poses changed since the last frame: the surface re-uploads the curtain
    /// geometry only then (the Electron original calls `curtains.set` only while they move).
    pub curtains_dirty: bool,
    pub left_pose: CurtainPose,
    pub right_pose: CurtainPose,
    change: f64,
    time: f64,
    day: f64,
    power: f64,
    bass: f64,
    smoke_time: f64,
    dust_time: f64,
    light_a: ThirdColors,
    light_b: ThirdColors,
    live_target: ThirdColors,
    live: ThirdColors,
    live_on: bool,
    live_weight: f64,
}

/// `reelLights`: each third weighted.
pub fn reel_lights(colors: &ThirdColors) -> ThirdColors {
    let mut out = [[0.0; 3]; 3];
    for index in 0..3 {
        out[index] = scale3(colors[index], THIRD_WEIGHTS[index]);
    }
    out
}

impl Default for CinemaSceneState {
    fn default() -> Self {
        Self::new()
    }
}

impl CinemaSceneState {
    /// Both reels start as the leader; the caller seeds the leader's colours through
    /// `set_reel_lights` — or directly uses `reel_lights` and the setters below.
    pub fn new() -> Self {
        Self {
            intermission: Intermission::default(),
            hung_left: CurtainPose::default(),
            hung_right: CurtainPose::default(),
            curtains_dirty: false,
            left_pose: CurtainPose::default(),
            right_pose: CurtainPose::default(),
            change: 1.0,
            time: 0.0,
            day: 0.0,
            power: 0.0,
            bass: 0.0,
            smoke_time: 0.0,
            dust_time: 0.0,
            light_a: [[0.0; 3]; 3],
            light_b: [[0.0; 3]; 3],
            live_target: [[0.0; 3]; 3],
            live: [[0.0; 3]; 3],
            live_on: false,
            live_weight: 0.0,
        }
    }

    /// `setReel` light bookkeeping: the old A becomes B, the new reel's weighted lights
    /// become A; `animate` restarts the change-over.
    pub fn set_reel_lights(&mut self, colors: &ThirdColors, animate: bool) {
        self.light_b = self.light_a;
        self.light_a = reel_lights(colors);
        self.change = if animate { 0.0 } else { 1.0 };
    }

    /// `setScreenLight`: the screen's own picture sampled a few times a second; the first
    /// sample is taken as it is, later ones are eased to.
    pub fn set_screen_light(&mut self, colors: Option<&ThirdColors>) {
        if let Some(colors) = colors {
            self.live_target = *colors;
            if self.live_weight == 0.0 {
                self.live = self.live_target;
            }
        }
        self.live_on = colors.is_some();
    }

    /// The current curtain poses, for the surface's geometry re-upload.
    pub fn curtain_poses(&self) -> (CurtainPose, CurtainPose) {
        (self.left_pose, self.right_pose)
    }

    /// One frame. Returns the uniforms the shaders read; the projector's shutter
    /// (1 open to 0 shut) is `uniforms.shutter`.
    pub fn update(&mut self, input: &FrameInput) -> CinemaUniforms {
        let dt = input.dt;
        self.time += dt;
        self.power = if input.running { ease(self.power, input.power, 5.0, dt) } else { self.power };
        self.bass = if input.running { ease(self.bass, input.bass, 7.0, dt) } else { self.bass };
        // The house lights, the shutter and the curtains: a pause turns into an intermission.
        let show = self.intermission.step(dt, input.running, input.lights_up, input.still, input.curtains_on_pause);
        self.day = show.lights;
        let shutter = show.shutter;
        self.curtains_dirty = false;
        let moved = |pose: CurtainPose, last: CurtainPose| {
            (pose.top - last.top).abs() > 1e-4 || (pose.bottom - last.bottom).abs() > 1e-4
        };
        self.left_pose = show.left;
        self.right_pose = show.right;
        if moved(show.left, self.hung_left) || moved(show.right, self.hung_right) {
            self.curtains_dirty = true;
            self.hung_left = show.left;
            self.hung_right = show.right;
        }
        self.change = if input.running { (self.change + dt / REEL_SECONDS).min(1.0) } else { 1.0 };
        self.smoke_time += dt * (1.0 + 1.4 * self.power);
        self.dust_time += dt * (1.0 + 1.8 * self.power);

        let cross = smoothstep(0.42, 0.58, self.change);
        let breathe = 1.0 + 0.08 * self.bass;
        let day = self.day;
        let screen_power = lerp(6.5, 1.1, day) * breathe;
        // Drawn curtains catch the projector's light: the screen behind them is in their
        // shadow and gives no light. Share of each third left uncovered:
        let gap = curtain_gap(show.left, show.right);
        let third = SCREEN_WIDTH / 6.0;
        let side = ((gap - third) / (2.0 * third)).clamp(0.0, 1.0);
        let uncovered = [side, (gap / third).min(1.0), side];
        let mut average = [0.0; 3];
        let mut projected = [0.0; 3];
        self.live_weight = ease(self.live_weight, if self.live_on { 1.0 } else { 0.0 }, 2.0, dt);
        if self.live_weight < 1e-3 && !self.live_on {
            self.live_weight = 0.0;
        }
        let mut lights: ThirdColors = [[0.0; 3]; 3];
        for index in 0..3 {
            // live[index].lerp(liveTarget[index], 1 - exp(-3 dt))
            let k = 1.0 - (-3.0 * dt).exp();
            self.live[index] = lerp3(self.live[index], self.live_target[index], k);
            // mixed = lerpVectors(lightB, lightA, cross).lerp(live, liveWeight) * (1-day) * shutter
            let mut mixed = lerp3(self.light_b[index], self.light_a[index], cross);
            mixed = lerp3(mixed, self.live[index], self.live_weight);
            mixed = scale3(mixed, (1.0 - day) * shutter);
            // By day the house lights wash the screen out.
            mixed = [mixed[0] + day * 0.32, mixed[1] + day * 0.32, mixed[2] + day * 0.32];
            let light = scale3(mixed, screen_power);
            lights[index] = light;
            projected = add3(projected, light);
            average = add3(average, scale3(light, uncovered[index]));
        }
        average = scale3(average, 1.0 / 3.0);

        let ambient = add3(
            scale3(average, 0.012),
            scale3([0.0018, 0.002, 0.0027], 1.0 - day),
        );
        // By day a little warm air only: more haze greys the far hall over.
        let haze = add3(
            scale3(average, 0.004 * (1.0 - day)),
            scale3([0.2, 0.15, 0.1], day * 0.1),
        );
        let house = lerp(0.085, 1.7, day);
        let sconce = lerp(1.05, 0.9, day);
        let foot = lerp(0.7, 0.55, day);
        let box_lamp = lerp(0.78, 0.6, day);
        let cove = scale3(input.cove, lerp(0.32, 0.5, day));
        // Bright covers would fill the hall with fog: the beam is held to about the same
        // strength for every cover.
        let screen_luminance = (0.2126 * projected[0] + 0.7152 * projected[1] + 0.0722 * projected[2])
            / (3.0 * screen_power.max(1e-3));
        let beam_gain = lerp(0.06, 0.006, day)
            * (1.0 + 0.18 * self.bass)
            * (0.16 / screen_luminance.max(0.02)).min(1.6)
            * shutter;
        // Dust shows only in the beam.
        let dust_gain = lerp(0.35, 0.03, day) * (1.0 + 0.6 * self.power) * shutter;

        // Focused on the screen's centre from wherever the camera is.
        let focus = (input.camera_position[0].powi(2)
            + (input.camera_position[1] - SCREEN_CENTER_Y).powi(2)
            + input.camera_position[2].powi(2))
        .sqrt();
        let proj_scale = input.buffer_height / (2.0 * (input.camera_fov_deg.to_radians() / 2.0).tan());

        CinemaUniforms {
            time: self.time,
            day,
            shutter,
            change: self.change,
            screen_l: lights[0],
            screen_c: lights[1],
            screen_r: lights[2],
            ambient,
            haze,
            house,
            sconce,
            foot,
            box_lamp,
            cove,
            beam_gain,
            smoke_time: self.smoke_time,
            dust_time: self.dust_time,
            dust_gain,
            focus,
            proj_scale,
        }
    }
}

/// Post-frame parameters as `render()` derives them from the day level.
#[derive(Clone, Copy, Debug)]
pub struct PostFrame {
    pub time: f64,
    pub grain: f64,
    pub vignette: f64,
    pub bloom: f64,
    pub focus: f64,
    pub aperture: f64,
}

impl PostFrame {
    pub fn derive(state_time: f64, day: f64, focus: f64, aperture: f64) -> Self {
        let night = 1.0 - day.max(0.0);
        PostFrame {
            time: state_time,
            grain: lerp(0.022, 0.05, night),
            vignette: lerp(0.22, 0.5, night),
            bloom: lerp(0.15, 0.5, night),
            focus,
            aperture,
        }
    }
}

pub const _: () = {
    // SCREEN_MARGIN enters the screen plane size and the margin uniform; keep the
    // constants visibly tied to the layout.
    let _ = SCREEN_HEIGHT;
};

/// The four planes of the beam's pyramid (lens to the screen's edges), as (inward normal, offset).
/// Exact port of `beamPlanes` in cinemaScene.ts.
pub fn beam_planes() -> [[f64; 4]; 4] {
    let lens = [0.0, PROJECTOR_Y, PROJECTOR_Z];
    let bottom = SCREEN_CENTER_Y - SCREEN_HEIGHT / 2.0;
    let top = SCREEN_CENTER_Y + SCREEN_HEIGHT / 2.0;
    let half = SCREEN_WIDTH / 2.0;
    let corners = [
        [-half, bottom, 0.0],
        [half, bottom, 0.0],
        [half, top, 0.0],
        [-half, top, 0.0],
    ];
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let centre = sub([0.0, SCREEN_CENTER_Y, 0.0], lens);
    let mut out = [[0.0; 4]; 4];
    for index in 0..4 {
        let next = corners[(index + 1) % 4];
        let a = sub(corners[index], lens);
        let b = sub(next, lens);
        let n = cross(a, b);
        let len = dot(n, n).sqrt();
        let mut normal = [n[0] / len, n[1] / len, n[2] / len];
        if dot(normal, centre) < 0.0 {
            normal = [-normal[0], -normal[1], -normal[2]];
        }
        out[index] = [normal[0], normal[1], normal[2], -dot(normal, lens)];
    }
    out
}

/// `createSmokeNoise`: a 32³ volume of random values, trilinearly softened with
/// (2-|d|) weights and stretched back to full range. The original uses Math.random
/// deliberately (a fresh volume every visit); the port takes the random source as a
/// parameter so tests can pin it.
pub fn create_smoke_noise(mut random: impl FnMut() -> f64) -> Vec<u8> {
    let size = 32usize;
    let mut raw = vec![0.0f64; size * size * size];
    for v in raw.iter_mut() {
        *v = random();
    }
    let at = |x: i32, y: i32, z: i32| {
        let s = size as i32;
        raw[((z + s) % s) as usize * size * size + ((y + s) % s) as usize * size + ((x + s) % s) as usize]
    };
    let mut data = vec![0u8; size * size * size];
    for z in 0..size as i32 {
        for y in 0..size as i32 {
            for x in 0..size as i32 {
                let mut sum = 0.0;
                let mut weight = 0.0;
                for dz in -1i32..=1 {
                    for dy in -1i32..=1 {
                        for dx in -1i32..=1 {
                            let w = (2 - dx.abs()) * (2 - dy.abs()) * (2 - dz.abs());
                            sum += at(x + dx, y + dy, z + dz) * w as f64;
                            weight += w as f64;
                        }
                    }
                }
                // Stretch the softened values back to the full range.
                data[(z * size as i32 * size as i32 + y * size as i32 + x) as usize] =
                    (((sum / weight - 0.5) * 2.6 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
    data
}
