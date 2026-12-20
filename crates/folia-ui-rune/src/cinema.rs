//! The cinema scene's measurement and anchor math — ported constant-for-constant
//! from Electron `src/components/scenes/cinema/cinemaLayout.ts`,
//! `cinemaAnchors.ts`, `cinemaCamera.ts` and the `seatHash`/`isSeatTaken`
//! parts of `cinemaGeometry.ts`.
//!
//! ## Electron truth
//!
//! The hall is measured in metres; the screen stands in the plane z = 0
//! facing +z, the audience sits toward +z, y is up. The shaders read the
//! same measurements as GLSL constants (`LAYOUT_GLSL`) "so a light and the
//! thing it lights cannot drift apart" — the port keeps one constants table
//! for the same reason.
//!
//! Coordinate math uses f64 throughout to match JavaScript's double
//! precision bit-for-bit (the seat hash in particular is precision-sensitive:
//! `sin(row·127.1 + x·311.7) · 43758.5453` fract).

// --- cinemaLayout.ts constants ---

pub const HALL_HALF_WIDTH: f64 = 9.5;
pub const HALL_CEILING: f64 = 10.6;
pub const HALL_BACK: f64 = 30.0;

/// 1.85:1 flat screen — "14 m wide fills about 40 degrees of view from the
/// back row (19.3 m away), the angle THX asks of a premium hall".
pub const SCREEN_WIDTH: f64 = 14.0;
pub const SCREEN_HEIGHT: f64 = 7.57;
pub const SCREEN_CENTER_Y: f64 = 4.885;

pub const PROSCENIUM_Z: f64 = 0.4;
pub const PROSCENIUM_HALF_WIDTH: f64 = 8.2;
pub const PROSCENIUM_TOP: f64 = 9.7;
pub const PROSCENIUM_PILASTER_INNER: f64 = 8.8;
pub const PROSCENIUM_PILASTER_OUTER: f64 = 9.3;

pub const STAGE_FRONT: f64 = 2.0;
pub const STAGE_HEIGHT: f64 = 0.95;

pub const ROWS_FIRST: f64 = 5.6;
pub const ROWS_PITCH: f64 = 1.05;
pub const ROWS_COUNT: usize = 14;
pub const ROWS_FLAT_ROWS: usize = 3;
pub const ROWS_RISE: f64 = 0.32;
pub const ROWS_ARC_RADIUS: f64 = 40.0;
pub const ROWS_TREAD_FRONT: f64 = 0.62;

pub const BLOCKS_SEAT_PITCH: f64 = 0.56;
pub const BLOCKS_CENTER_SEATS: usize = 7;
pub const BLOCKS_AISLE_INNER: f64 = 3.92;
pub const BLOCKS_AISLE_OUTER: f64 = 5.08;
pub const BLOCKS_SIDE_SEATS: usize = 6;

pub const BAYS_FIRST: f64 = 2.6;
pub const BAYS_PITCH: f64 = 3.4;
pub const BAYS_COUNT: usize = 8;
pub const BAYS_SCONCE_Y: f64 = 4.6;

pub const EXIT_DOOR_Z: f64 = 3.4;
pub const EXIT_DOOR_WIDTH: f64 = 1.3;
pub const EXIT_DOOR_HEIGHT: f64 = 2.4;
pub const EXIT_DOOR_SIGN_Y: f64 = 2.78;

pub const BOXES_Z0: f64 = 1.15;
pub const BOXES_Z1: f64 = 5.35;
pub const BOXES_FLOOR_Y: f64 = 4.1;
pub const BOXES_RAIL_Y: f64 = 5.15;
pub const BOXES_END_OUT: f64 = 0.35;
pub const BOXES_BOW_OUT: f64 = 0.75;
pub const BOXES_LAMP_Y: f64 = 5.42;
pub const BOXES_LAMP_AT: [f64; 2] = [0.26, 0.74];

pub const PROJECTOR_Y: f64 = 8.9;

/// "behind the back wall, so the beam comes out of the wall".
pub const PROJECTOR_Z: f64 = HALL_BACK + 1.0;

pub const STAGE_LIGHTS_FOOT_Y: f64 = 1.02;
pub const STAGE_LIGHTS_FOOT_Z: f64 = 1.92;
pub const STAGE_LIGHTS_FOOT_HALF_WIDTH: f64 = PROSCENIUM_HALF_WIDTH - 0.7;

// --- cinemaLayout.ts functions ---

fn row_radius(row: usize) -> f64 {
    ROWS_ARC_RADIUS + row as f64 * ROWS_PITCH
}

fn focus_z() -> f64 {
    ROWS_FIRST - ROWS_ARC_RADIUS
}

/// The z of a row's seat backs at lateral position x (rows bow toward the
/// screen at the sides).
pub fn row_z(row: usize, x: f64) -> f64 {
    let radius = row_radius(row);
    focus_z() + (radius * radius - x * x).sqrt()
}

/// How far a seat at x turns toward the hall's axis, in radians about y.
pub fn row_yaw(row: usize, x: f64) -> f64 {
    (x / row_radius(row)).asin()
}

/// Floor height of a row's tread: flat through the first rows, then stadium
/// rising. Electron `Math.max(0, row - flatRows + 1) * rise` — note row is
/// 0-based, so rows 0..=flatRows-1 sit at 0.
pub fn row_floor(row: usize) -> f64 {
    (row as f64 - ROWS_FLAT_ROWS as f64 + 1.0).max(0.0) * ROWS_RISE
}

/// The lateral positions of the seats in one row, left to right: the centre
/// block mirrors around the aisle, then the side blocks outside it.
pub fn seat_xs() -> Vec<f64> {
    let mut xs = Vec::new();
    let half = BLOCKS_SEAT_PITCH / 2.0;
    for index in 0..BLOCKS_CENTER_SEATS {
        let x = half + index as f64 * BLOCKS_SEAT_PITCH;
        xs.push(-x);
        xs.push(x);
    }
    for index in 0..BLOCKS_SIDE_SEATS {
        let x = BLOCKS_AISLE_OUTER + half + index as f64 * BLOCKS_SEAT_PITCH;
        xs.push(-x);
        xs.push(x);
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    xs
}

pub fn bay_z(index: usize) -> f64 {
    BAYS_FIRST + index as f64 * BAYS_PITCH
}

/// How far the box front stands out from the wall at t (0..1 along it).
pub fn box_out(t: f64) -> f64 {
    BOXES_END_OUT + BOXES_BOW_OUT * (std::f64::consts::PI * t).sin()
}

fn box_lamp_z(index: usize) -> f64 {
    BOXES_Z0 + (BOXES_Z1 - BOXES_Z0) * BOXES_LAMP_AT[index]
}

fn box_lamp_x() -> f64 {
    HALL_HALF_WIDTH - box_out(BOXES_LAMP_AT[0]) + 0.08
}

/// The box lamps' positions, left box then right box.
pub fn box_lamp_positions() -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for side in [-1.0f64, 1.0] {
        for index in 0..2 {
            out.push([side * box_lamp_x(), BOXES_LAMP_Y, box_lamp_z(index)]);
        }
    }
    out
}

// --- cinemaGeometry.ts seat hash ---

/// A number from 0 to 1 that stays the same for the same seat on every
/// visit. Precision-sensitive: matches JavaScript doubles exactly.
pub fn seat_hash(row: usize, x: f64) -> f64 {
    let value = (row as f64 * 127.1 + x * 311.7).sin() * 43758.5453;
    value - value.floor()
}

/// Whether someone sits in the seat (row from 0, x its lateral place).
/// "about a third of the seats, none in the rows the camera passes through
/// (6 and 7)" — nor in the last row.
pub fn is_seat_taken(row: usize, x: f64) -> bool {
    row < ROWS_COUNT - 1 && row != 6 && row != 7 && seat_hash(row, x) <= 0.34
}

// --- cinemaAnchors.ts ---

/// The picture area of the screen in the plane of the screen mesh:
/// top-left, top-right, bottom-right, bottom-left.
pub const SURFACE_Z: f64 = 0.02;

pub fn screen_corners() -> [[f64; 3]; 4] {
    [
        [-SCREEN_WIDTH / 2.0, SCREEN_CENTER_Y + SCREEN_HEIGHT / 2.0, SURFACE_Z],
        [SCREEN_WIDTH / 2.0, SCREEN_CENTER_Y + SCREEN_HEIGHT / 2.0, SURFACE_Z],
        [SCREEN_WIDTH / 2.0, SCREEN_CENTER_Y - SCREEN_HEIGHT / 2.0, SURFACE_Z],
        [-SCREEN_WIDTH / 2.0, SCREEN_CENTER_Y - SCREEN_HEIGHT / 2.0, SURFACE_Z],
    ]
}

/// "The row the preferred seat is in: about two thirds back (where halls
/// are calibrated)."
pub fn preferred_row() -> usize {
    ((ROWS_COUNT - 1) as f64 * (2.0 / 3.0)).round() as usize
}

/// One seat anchor: eye position, look target, and the seat-map metadata.
#[derive(Debug, Clone)]
pub struct Seat {
    pub id: String,
    pub eye: [f64; 3],
    pub look_at: [f64; 3],
    pub row: usize,
    pub number: usize,
    pub occupied: bool,
    pub preferred: bool,
}

/// Every seat, row by row from the front, left to right; ids `R<row>-<n>`.
/// The free seat of the preferred row nearest the middle is marked
/// preferred — Electron sorts by `Math.abs(eye[0])` ascending and takes the
/// first.
pub fn cinema_seats() -> Vec<Seat> {
    let xs = seat_xs();
    let mut seats = Vec::new();
    for row in 0..ROWS_COUNT {
        for (index, &x) in xs.iter().enumerate() {
            let eye = [x, row_floor(row) + 1.15, row_z(row, x) - 0.3];
            seats.push(Seat {
                id: format!("R{}-{}", row + 1, index + 1),
                eye,
                look_at: [0.0, SCREEN_CENTER_Y - 0.2, 0.0],
                row: row + 1,
                number: index + 1,
                occupied: is_seat_taken(row, x),
                preferred: false,
            });
        }
    }
    let preferred_row_label = preferred_row() + 1;
    // The free seat of that row nearest the middle. Ties (±x pairs) break
    // toward the seat that sorts first in iteration order — same as
    // JavaScript's stable sort.
    let mut candidates: Vec<usize> = seats
        .iter()
        .enumerate()
        .filter(|(_, seat)| seat.row == preferred_row_label && !seat.occupied)
        .map(|(i, _)| i)
        .collect();
    candidates.sort_by(|&a, &b| {
        seats[a].eye[0].abs().partial_cmp(&seats[b].eye[0].abs()).unwrap()
    });
    if let Some(&first) = candidates.first() {
        seats[first].preferred = true;
    }
    seats
}

// --- cinemaCamera.ts ---

/// "A seated view: about 70 degrees across, the screen and some of the hall
/// round it."
pub const SEAT_HALF_TAN: f64 = 0.7;

/// Sets the vertical fov (degrees) for a horizontal half-width tangent at
/// the given aspect ratio, capped for tall windows.
/// Electron: `radToDeg(2 * atan(min(halfTan / aspect, 0.78)))`.
pub fn fit_view_fov(aspect: f64, half_tan: f64) -> f64 {
    let capped = (half_tan / aspect).min(0.78);
    (2.0 * capped.atan()).to_degrees()
}

// --- cinemaIntermission.ts: the pause ceremony simulation ---
//
// Electron truth (full read): a few seconds after the music stops the
// projector's shutter closes, then the house curtains close from both sides,
// then the house lights come up to about half. The curtains move as on a
// real track: a motor drives the carriage at the top (ramp up, slowing into
// its stop), and the hem hangs from it like a pendulum.

/// Seconds of pause before the shutter closes; a shorter pause changes nothing.
pub const SHUTTER_AFTER: f64 = 3.0;
/// Seconds of pause before the curtains start to close.
pub const CURTAINS_AFTER: f64 = 3.8;
/// The house lights come up once the curtains are this far closed.
pub const LIGHTS_AT_CLOSURE: f64 = 0.85;
pub const INTERMISSION_LIGHTS: f64 = 0.5;

pub const SHUTTER_CLOSE_SECONDS: f64 = 0.7;
pub const SHUTTER_OPEN_SECONDS: f64 = 0.25;
/// Lights: up slowly (about 3 s), down within about a second.
pub const LIGHTS_UP_RATE: f64 = 0.9;
pub const LIGHTS_DOWN_RATE: f64 = 4.5;

/// The carriage: top speed (closure per second), how hard it slows into its
/// stop, how fast it gets up to speed.
pub const CARRIAGE_SPEED: f64 = 0.17;
pub const CARRIAGE_GAIN: f64 = 0.8;
pub const CARRIAGE_ACCEL: f64 = 2.5;
/// The hem as a pendulum under the carriage; the two sides differ a little,
/// as two real curtains would.
pub const HEM_OMEGA: [f64; 2] = [1.6, 1.72];
pub const HEM_DAMPING: f64 = 0.12;
pub const SUBSTEP: f64 = 1.0 / 120.0;

fn ease(current: f64, target: f64, rate: f64, dt: f64) -> f64 {
    current + (target - current) * (1.0 - (-rate * dt).exp())
}

fn clampf(value: f64, min: f64, max: f64) -> f64 {
    max.min(value.max(min))
}

/// How closed a curtain's leading edge is, 0 open to 1 closed, at the
/// carriage (top) and at the hem (bottom).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CurtainPose {
    pub top: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntermissionState {
    /// The projector's shutter, 1 open to 0 shut.
    pub shutter: f64,
    /// The house lights, 0 down to 1 full; the intermission brings them to half.
    pub lights: f64,
    pub left: CurtainPose,
    pub right: CurtainPose,
}

struct Hem {
    omega: f64,
    at: f64,
    speed: f64,
}

/// The intermission simulation — stateful, stepped per frame exactly like
/// Electron's `createIntermission`.
pub struct Intermission {
    paused_for: f64,
    lit: bool,
    first: bool,
    carriage: f64,
    carriage_speed: f64,
    hems: [Hem; 2],
    state: IntermissionState,
}

impl Default for Intermission {
    fn default() -> Self {
        Self::new()
    }
}

impl Intermission {
    pub fn new() -> Self {
        Self {
            paused_for: 0.0,
            lit: false,
            first: true,
            carriage: 0.0,
            carriage_speed: 0.0,
            hems: [
                Hem { omega: HEM_OMEGA[0], at: 0.0, speed: 0.0 },
                Hem { omega: HEM_OMEGA[1], at: 0.0, speed: 0.0 },
            ],
            state: IntermissionState {
                shutter: 1.0,
                lights: 0.0,
                left: CurtainPose { top: 0.0, bottom: 0.0 },
                right: CurtainPose { top: 0.0, bottom: 0.0 },
            },
        }
    }

    /// Moves the intermission one frame. `playing`: the music plays;
    /// `lights_up`: the house lights up by hand; `still` (the app's static
    /// mode): no ceremony, everything at once where it belongs. `on_pause`
    /// false (the user's setting): a pause is no intermission.
    pub fn step(&mut self, dt: f64, playing: bool, lights_up: bool, still: bool, on_pause: bool) -> IntermissionState {
        if still {
            self.paused_for = 0.0;
            self.lit = false;
            self.carriage = 0.0;
            self.carriage_speed = 0.0;
            for hem in &mut self.hems {
                hem.at = 0.0;
                hem.speed = 0.0;
            }
            self.state.shutter = 1.0;
            self.state.lights = if lights_up { 1.0 } else { 0.0 };
        } else {
            self.paused_for = if playing || !on_pause { 0.0 } else { self.paused_for + dt };
            self.state.shutter = if self.paused_for > SHUTTER_AFTER {
                (self.state.shutter - dt / SHUTTER_CLOSE_SECONDS).max(0.0)
            } else {
                (self.state.shutter + dt / SHUTTER_OPEN_SECONDS).min(1.0)
            };
            let target = if self.paused_for > CURTAINS_AFTER { 1.0 } else { 0.0 };
            let count = (dt / SUBSTEP).ceil().max(1.0) as usize;
            let h = dt / count as f64;
            for _ in 0..count {
                let wanted = clampf(CARRIAGE_GAIN * (target - self.carriage), -CARRIAGE_SPEED, CARRIAGE_SPEED);
                self.carriage_speed += (wanted - self.carriage_speed) * (1.0 - (-CARRIAGE_ACCEL * h).exp());
                self.carriage += self.carriage_speed * h;
                for hem in &mut self.hems {
                    hem.speed += (hem.omega * hem.omega * (self.carriage - hem.at) - 2.0 * HEM_DAMPING * hem.omega * hem.speed) * h;
                    hem.at += hem.speed * h;
                }
            }
            // The lights come up once the curtains are nearly closed, and
            // stay up until play. `lit` latches — Electron `lit || carriage > …`.
            self.lit = !playing && (self.lit || self.carriage > LIGHTS_AT_CLOSURE);
            let lights_target = (if lights_up { 1.0f64 } else { 0.0 }).max(if self.lit { INTERMISSION_LIGHTS } else { 0.0 });
            self.state.lights = if self.first {
                lights_target
            } else {
                let rate = if lights_target > self.state.lights { LIGHTS_UP_RATE } else { LIGHTS_DOWN_RATE };
                ease(self.state.lights, lights_target, rate, dt)
            };
        }
        self.first = false;
        self.state.left = CurtainPose { top: self.carriage, bottom: self.hems[0].at };
        self.state.right = CurtainPose { top: self.carriage, bottom: self.hems[1].at };
        self.state
    }
}

// --- cinemaReel.ts: the light a cover throws into the hall ---

/// Lifts the saturation a little and keeps very dark covers from going out
/// entirely. Input channels are 0-255 sRGB; output is linear, matching
/// THREE's `setRGB(…, SRGBColorSpace)` conversion.
pub fn as_light(r: f64, g: f64, b: f64) -> [f64; 3] {
    let decode = |v: f64| {
        let c = v / 255.0;
        // sRGB → linear, as THREE.SRGBColorSpace conversion.
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (mut cr, mut cg, mut cb) = (decode(r), decode(g), decode(b));
    let luminance = 0.2126 * cr + 0.7152 * cg + 0.0722 * cb;
    let vivid = |channel: f64| (luminance + (channel - luminance) * 1.3).max(0.0);
    cr = vivid(cr);
    cg = vivid(cg);
    cb = vivid(cb);
    if luminance < 0.05 {
        let scale = (0.05 / luminance.max(0.004)).sqrt();
        cr *= scale;
        cg *= scale;
        cb *= scale;
    }
    [cr, cg, cb]
}

/// The light a picture throws: average the left/middle/right thirds of a
/// 24×8 sampling, then `as_light` each. `pixels` is RGBA bytes row-major,
/// 24×8×4 — the caller rasterizes the cover the way Electron rasterizes
/// onto the sampling canvas.
pub const SAMPLE_WIDTH: usize = 24;
pub const SAMPLE_HEIGHT: usize = 8;

pub fn third_colors(pixels: &[u8]) -> Option<[[f64; 3]; 3]> {
    if pixels.len() < SAMPLE_WIDTH * SAMPLE_HEIGHT * 4 {
        return None;
    }
    let third = SAMPLE_WIDTH / 3;
    let mut sums = [[0.0f64; 3]; 3];
    for y in 0..SAMPLE_HEIGHT {
        for x in 0..SAMPLE_WIDTH {
            let index = (y * SAMPLE_WIDTH + x) * 4;
            let bucket = (x / third).min(2);
            sums[bucket][0] += pixels[index] as f64;
            sums[bucket][1] += pixels[index + 1] as f64;
            sums[bucket][2] += pixels[index + 2] as f64;
        }
    }
    let count = (third * SAMPLE_HEIGHT) as f64;
    let mut out = [[0.0f64; 3]; 3];
    for (i, sum) in sums.iter().enumerate() {
        out[i] = as_light(sum[0] / count, sum[1] / count, sum[2] / count);
    }
    Some(out)
}
