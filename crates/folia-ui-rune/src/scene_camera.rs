//! The scene kit's camera math, ported from Electron `src/components/scenes/kit/camera.ts`.
//! Pure logic: head turning, camera aiming, the viewpoint/path rigs and the phase
//! director. No rendering — a rig produces the camera position and rotation Euler
//! angles the GPU surface applies.

pub const DEG: f64 = std::f64::consts::PI / 180.0;
/// The head stops just short of straight up and straight down, as in a game.
pub const PITCH_LIMIT: f64 = 89.0 * DEG;
/// How far a seated person turns their head to either side.
pub const YAW_LIMIT: f64 = 80.0 * DEG;

/// How far the user has turned their head by dragging (radians, left and up positive),
/// on top of where a rig looks.
#[derive(Clone, Copy, Debug, Default)]
pub struct Head {
    pub yaw: f64,
    pub pitch: f64,
}

/// Adds a frame's drag to the head: left and right it stops at YAW_LIMIT. (`turnHead`;
/// the look input arrives already resolved to radians per frame.)
pub fn turn_head(head: &mut Head, turned_yaw: f64, turned_pitch: f64) {
    head.yaw = (head.yaw + turned_yaw).clamp(-YAW_LIMIT, YAW_LIMIT);
    head.pitch += turned_pitch;
}

/// The camera aim: position, plus rotation as YXZ Euler (pitch, yaw, 0) — exactly what
/// `aimCamera` writes into `camera.rotation`. The head pitch is clamped against the base
/// pitch so dragging back down answers at once after the view stops at straight up.
pub fn aim_camera(position: [f64; 3], target: [f64; 3], head: &mut Head) -> ([f64; 3], [f64; 3]) {
    let direction = [target[0] - position[0], target[1] - position[1], target[2] - position[2]];
    let base_yaw = (-direction[0]).atan2(-direction[2]);
    let base_pitch = direction[1].atan2((direction[0] * direction[0] + direction[2] * direction[2]).sqrt());
    head.pitch = head.pitch.clamp(-PITCH_LIMIT - base_pitch, PITCH_LIMIT - base_pitch);
    (position, [base_pitch + head.pitch, base_yaw + head.yaw, 0.0])
}

/// One viewpoint anchor, as `publishCinemaAnchors` publishes them.
#[derive(Clone, Debug)]
pub struct Viewpoint {
    pub id: String,
    pub eye: [f64; 3],
    pub look_at: [f64; 3],
    pub preferred: bool,
    pub occupied: bool,
}

/// `viewpointRig`: picks the seat each frame — the wanted one unless taken, else the
/// preferred, else the first — and aims the camera, turned by the head.
pub fn viewpoint_seat<'a>(seats: &'a [Viewpoint], wanted: Option<&str>) -> Option<&'a Viewpoint> {
    seats
        .iter()
        .find(|entry| Some(entry.id.as_str()) == wanted && !entry.occupied)
        .or_else(|| seats.iter().find(|entry| entry.preferred))
        .or_else(|| seats.first())
}

/// One point of a path anchor: position, lookAt and the seconds the segment takes.
#[derive(Clone, Copy, Debug)]
pub struct PathPoint {
    pub position: [f64; 3],
    pub look_at: [f64; 3],
    pub seconds: f64,
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn smoothstep01(x: f64) -> f64 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `pathRig`: walks a path anchor's points, each segment over its seconds, eased, round
/// and round. Returns camera position and lookAt for `elapsed` seconds into the loop.
pub fn path_at(points: &[PathPoint], elapsed: f64) -> Option<([f64; 3], [f64; 3])> {
    if points.is_empty() {
        return None;
    }
    let total: f64 = points.iter().map(|entry| entry.seconds.max(0.001)).sum();
    let mut elapsed = elapsed % total;
    if elapsed < 0.0 {
        elapsed += total;
    }
    let mut index = 0;
    let mut start = 0.0;
    while start + points[index].seconds.max(0.001) < elapsed {
        start += points[index].seconds.max(0.001);
        index += 1;
    }
    let a = points[index];
    let b = points[(index + 1) % points.len()];
    let t = smoothstep01((elapsed - start) / a.seconds.max(0.001));
    Some((lerp3(a.position, b.position, t), lerp3(a.look_at, b.look_at, t)))
}

/// The lyric phase the director reads, mirroring `LyricPhase`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LyricPhase {
    Intro,
    Singing,
    BetweenLines,
    Interlude,
    Outro,
    Instrumental,
}

impl LyricPhase {
    fn is_seat_phase(self) -> bool {
        matches!(self, LyricPhase::Singing | LyricPhase::Intro | LyricPhase::Instrumental)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectorShot {
    Seat,
    Tour,
}

#[derive(Clone, Copy, Debug)]
pub struct DirectorTiming {
    /// Go touring when the next line is at least this far (seconds).
    pub tour_after_sec: f64,
    /// Be back in the seat this long before the next line.
    pub lead_in_sec: f64,
}

pub const DEFAULT_DIRECTOR_TIMING: DirectorTiming = DirectorTiming { tour_after_sec: 10.0, lead_in_sec: 2.5 };

/// The shot for this moment, given the one on now (the gap between the two thresholds
/// keeps it from flickering).
pub fn choose_director_shot(
    current: DirectorShot,
    phase: LyricPhase,
    next_line_in: f64,
    timing: DirectorTiming,
) -> DirectorShot {
    // A song opens in the seat: the tour is only for gaps once the singing has begun.
    if phase.is_seat_phase() {
        return DirectorShot::Seat;
    }
    if current == DirectorShot::Seat {
        return if next_line_in >= timing.tour_after_sec { DirectorShot::Tour } else { DirectorShot::Seat };
    }
    if next_line_in <= timing.lead_in_sec { DirectorShot::Seat } else { DirectorShot::Tour }
}

/// `cinemaSeats` in cinemaAnchors: every seat row by row from the front, left to right,
/// ids `R<row>-<number>`; the preferred one is the free seat nearest the middle of the
/// row two thirds back. The eye sits 1.15 above the row floor, 0.3 in front of the seat.
pub fn cinema_seats() -> Vec<Viewpoint> {
    use crate::cinema::{ROWS_COUNT, is_seat_taken, row_floor, row_z, seat_xs};
    use crate::cinema::SCREEN_CENTER_Y;
    let xs = seat_xs();
    let preferred_row = ((ROWS_COUNT - 1) as f64 * (2.0 / 3.0)).round() as usize;
    let mut seats = Vec::new();
    for row in 0..ROWS_COUNT {
        for (index, &x) in xs.iter().enumerate() {
            let eye = [x, row_floor(row) + 1.15, row_z(row, x) - 0.3];
            seats.push(Viewpoint {
                id: format!("R{}-{}", row + 1, index + 1),
                eye,
                look_at: [0.0, SCREEN_CENTER_Y - 0.2, 0.0],
                preferred: false,
                occupied: is_seat_taken(row, x),
            });
        }
    }
    // The free seat of that row nearest the middle.
    let mut best: Option<usize> = None;
    for (i, seat) in seats.iter().enumerate() {
        if seat.id.starts_with(&format!("R{}-", preferred_row + 1)) && !seat.occupied {
            if best.is_none_or(|b| seat.eye[0].abs() < seats[b].eye[0].abs()) {
                best = Some(i);
            }
        }
    }
    if let Some(i) = best {
        seats[i].preferred = true;
    }
    seats
}

/// The view matrix for the aimed camera: position, target and head exactly as
/// `aimCamera` composes them (YXZ Euler, pitch then yaw).
pub fn aim_view(position: [f64; 3], target: [f64; 3], head: &mut Head) -> crate::cinema_primitives::Mat4 {
    let (_, euler) = aim_camera(position, target, head);
    crate::cinema_primitives::mat4_view_yxz(position, euler[0], euler[1])
}
