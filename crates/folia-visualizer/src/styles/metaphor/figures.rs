//! The line art (`metaphorFigures.ts`): figures drawn with thin lines, arcs, waves, dots and
//! annotation glyphs, like illustrations in papers and scratch pads. Two families:
//!
//! 1. Figures (`plan_figures`) — planet orbits, star maps, lattices, unit cells, molecules,
//!    detector cross-sections, Feynman diagrams, path integrals, calculation drafts, and ten
//!    high-energy-physics sketches (EM showers, decay chains, bubble chamber photos, invariant
//!    mass spectra, penguin and box diagrams, accelerator rings, the Higgs potential, running
//!    couplings, Cherenkov cones). A cue picks a few, placed outside the text bounding box (or
//!    on stage during interludes); strokes appear in groups of three every 0.2 s and stay.
//!    One large figure additionally sits behind the text, rendered in halftone tone only.
//! 2. Furniture (`plan_backdrop`) — a halftone layer behind the text (band, grid, concentric
//!    arcs, dot grid) plus frame rules, crop marks, line numbers and timecodes.
//!
//! Everything is deterministic given the cue's rng stream, which the runtime threads through
//! layout → shapes → collisions → backdrop → figures in the original's order.

use super::Rng;
use super::layout::Rect;
use super::shapes::{SHAPE_ARC, SHAPE_BAR, SHAPE_BLOB, SHAPE_WAVE, Shape, static_shape};

/// An annotation: the serif-italic formula or label, positioned by the figure pens and laid
/// out into glyphs by `layout_notes`.
#[derive(Clone, Debug)]
pub struct Note {
    pub text: String,
    /// Anchor: align 0 is the left end, 0.5 the middle, 1 the right; vertically the midline.
    pub x: f64,
    pub y: f64,
    /// Em height in world units.
    pub size: f64,
    pub rot: f64,
    pub align: f64,
    /// Seconds after the cue start when the note appears.
    pub born: f64,
}

#[derive(Clone, Debug)]
pub struct NoteGlyph {
    pub key: String,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub rot: f64,
    pub born: f64,
}

#[derive(Default)]
pub struct Figures {
    pub shapes: Vec<Shape>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Orbit,
    Starmap,
    Lattice,
    Cell,
    Molecule,
    Detector,
    Feynman,
    Paths,
    Draft,
    Shower,
    Decay,
    Bubble,
    Spectrum,
    Penguin,
    Box,
    Collider,
    Potential,
    Running,
    Cherenkov,
}

pub const KINDS: [Kind; 19] = [
    Kind::Orbit,
    Kind::Starmap,
    Kind::Lattice,
    Kind::Cell,
    Kind::Molecule,
    Kind::Detector,
    Kind::Feynman,
    Kind::Paths,
    Kind::Draft,
    Kind::Shower,
    Kind::Decay,
    Kind::Bubble,
    Kind::Spectrum,
    Kind::Penguin,
    Kind::Box,
    Kind::Collider,
    Kind::Potential,
    Kind::Running,
    Kind::Cherenkov,
];

/// One figure's or layer's shape count cap.
const FIGURE_LIMIT: usize = 240;
const BACKDROP_LIMIT: usize = 48;

const TAU: f64 = std::f64::consts::TAU;
const PI: f64 = std::f64::consts::PI;
/// Line half-width in world units.
const STROKE: f64 = 0.016;
/// The metaball core as a fraction of the half axes (see the shader's metaball threshold).
const BLOB_CORE: f64 = 0.55;
/// Arcs run at this fraction of their cell.
const ARC_AT: f64 = 0.9;
/// The wave amplitude as a fraction of the cell's half height.
const WAVE_AMP: f64 = 0.75;

/// A pen drawing in a figure's own coordinates (the figure spans roughly radius 1), mapped
/// into the world with a translation, scale and rotation. Strokes group three per 0.2 s.
struct Pen {
    shapes: Vec<Shape>,
    notes: Vec<Note>,
    cx: f64,
    cy: f64,
    scale: f64,
    rot: f64,
    delay: f64,
    ink: f64,
    tone: f64,
    accent: f64,
    heavy: f64,
    cos: f64,
    sin: f64,
    stroke: u32,
}

impl Pen {
    fn new(cx: f64, cy: f64, scale: f64, rot: f64, delay: f64, ink: f64, tone: f64, accent: f64, heavy: f64) -> Self {
        Pen {
            shapes: Vec::new(),
            notes: Vec::new(),
            cx,
            cy,
            scale,
            rot,
            delay,
            ink,
            tone,
            accent,
            heavy,
            cos: rot.cos(),
            sin: rot.sin(),
            stroke: 0,
        }
    }

    fn plain(cx: f64, cy: f64, scale: f64, rot: f64, delay: f64) -> Self {
        Pen::new(cx, cy, scale, rot, delay, 1.0, 0.0, 0.0, 1.0)
    }

    fn at(&self, x: f64, y: f64) -> (f64, f64) {
        (self.cx + (x * self.cos - y * self.sin) * self.scale, self.cy + (x * self.sin + y * self.cos) * self.scale)
    }

    /// Groups of three strokes, each group 0.2 s later.
    fn born(&mut self) -> f64 {
        let born = self.delay + (self.stroke / 3) as f64 * 0.2;
        self.stroke += 1;
        born
    }

    fn line(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, dashes: f64, weight: f64) {
        let (ax, ay) = self.at(x0, y0);
        let (bx, by) = self.at(x1, y1);
        let born = self.born();
        self.shapes.push(Shape {
            x: (ax + bx) / 2.0,
            y: (ay + by) / 2.0,
            sx: (bx - ax).hypot(by - ay) / 2.0,
            sy: STROKE * weight * self.heavy,
            rot: (by - ay).atan2(bx - ax),
            param: dashes,
            born,
            ink: self.ink,
            tone: self.tone,
            accent: self.accent,
            ..static_shape(SHAPE_BAR)
        });
    }

    /// A wave between two points: half_waves half waves (both ends on the points), amp amplitude.
    fn wave(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, half_waves: f64, amp: f64) {
        let (ax, ay) = self.at(x0, y0);
        let (bx, by) = self.at(x1, y1);
        let born = self.born();
        self.shapes.push(Shape {
            x: (ax + bx) / 2.0,
            y: (ay + by) / 2.0,
            sx: (bx - ax).hypot(by - ay) / 2.0,
            sy: (amp * self.scale) / WAVE_AMP + STROKE * 3.0,
            rot: (by - ay).atan2(bx - ax),
            param: half_waves,
            born,
            ink: self.ink,
            tone: self.tone + if self.heavy > 1.0 { 0.2 } else { 0.0 },
            accent: self.accent,
            ..static_shape(SHAPE_WAVE)
        });
    }

    /// Arc: center, radius, mid direction and half angle (a full circle by default).
    fn arc(&mut self, x: f64, y: f64, radius: f64, mid: f64, half: f64, weight: f64) {
        let (cx, cy) = self.at(x, y);
        let size = (radius * self.scale) / ARC_AT;
        let born = self.born();
        self.shapes.push(Shape {
            x: cx,
            y: cy,
            sx: size,
            sy: weight * self.heavy,
            rot: mid + self.rot,
            param: (half / PI).min(1.0),
            born,
            ink: self.ink,
            tone: self.tone,
            accent: self.accent,
            ..static_shape(SHAPE_ARC)
        });
    }

    fn circle(&mut self, x: f64, y: f64, radius: f64) {
        self.arc(x, y, radius, 0.0, PI, 1.0);
    }

    fn dot(&mut self, x: f64, y: f64, radius: f64) {
        let (cx, cy) = self.at(x, y);
        let size = (radius * self.scale) / BLOB_CORE;
        let born = self.born();
        self.shapes.push(Shape {
            x: cx,
            y: cy,
            sx: size,
            sy: size,
            born,
            ink: self.ink,
            tone: self.tone,
            accent: self.accent,
            ..static_shape(SHAPE_BLOB)
        });
    }

    /// A point orbiting another at constant speed (a planet).
    fn orbiter(&mut self, x: f64, y: f64, orbit: f64, radius: f64, speed: f64, phase: f64) {
        let (cx, cy) = self.at(x, y);
        let size = (radius * self.scale) / BLOB_CORE;
        let born = self.born();
        self.shapes.push(Shape {
            x: cx,
            y: cy,
            sx: size,
            sy: size,
            orbit: orbit * self.scale,
            orbit_speed: speed,
            p1: phase,
            steady: true,
            born,
            ink: self.ink,
            tone: self.tone,
            accent: self.accent,
            ..static_shape(SHAPE_BLOB)
        });
    }

    /// An arrowed line: the head sits at `at` along the line, pointing at the end.
    fn arrow(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, at: f64) {
        self.line(x0, y0, x1, y1, 0.0, 1.0);
        let angle = (y1 - y0).atan2(x1 - x0);
        let hx = x0 + (x1 - x0) * at;
        let hy = y0 + (y1 - y0) * at;
        for side in [0.45f64, -0.45] {
            self.line(hx, hy, hx - (angle + side).cos() * 0.11, hy - (angle + side).sin() * 0.11, 0.0, 1.0);
        }
    }

    fn note(&mut self, text: &str, x: f64, y: f64, size: f64, align: f64, rot: f64) {
        let (ax, ay) = self.at(x, y);
        let born = self.born();
        self.notes.push(Note {
            text: text.to_owned(),
            x: ax,
            y: ay,
            size: size * self.scale,
            rot: rot + self.rot,
            align,
            born,
        });
    }
}

fn span(rng: &mut Rng, min: f64, max: f64) -> f64 {
    min + rng.next() * (max - min)
}

fn choose<T: Copy>(rng: &mut Rng, items: &[T]) -> T {
    items[(items.len() - 1).min((rng.next() * items.len() as f64) as usize)]
}

fn shuffle<T: Copy>(rng: &mut Rng, items: &[T]) -> Vec<T> {
    let mut list = items.to_vec();
    for index in (1..list.len()).rev() {
        let other = (rng.next() * (index + 1) as f64) as usize;
        list.swap(index, other);
    }
    list
}

/// Planetary orbits: the sun, a few rings with slowly walking planets (outer slower), a dashed
/// semi-major axis.
fn draw_orbit(pen: &mut Pen, rng: &mut Rng) {
    let rings = 3 + (rng.next() * 2.0) as usize;
    pen.dot(0.0, 0.0, 0.085);
    for index in 0..rings {
        let radius = 0.3 + (index as f64 * 0.7) / (rings - 1) as f64;
        pen.circle(0.0, 0.0, radius);
        pen.orbiter(
            0.0,
            0.0,
            radius,
            span(rng, 0.03, 0.055),
            (if rng.next() < 0.85 { 1.0 } else { -1.0 }) * 0.1 / radius.powf(1.5),
            rng.next() * TAU,
        );
    }
    let angle = span(rng, 0.2, 1.2);
    pen.line(0.0, 0.0, angle.cos(), angle.sin(), 9.0, 1.0);
    pen.arc(0.0, 0.0, 0.16, angle / 2.0, angle / 2.0, 1.0);
    pen.note(
        choose(rng, &["T² ∝ a³", "a = 1.52 AU", "e = 0.0167", "v² = GM/r"]),
        angle.cos() * 1.08,
        angle.sin() * 1.08,
        0.15,
        0.0,
        0.0,
    );
    // A comet's long loop.
    pen.arc(span(rng, -0.4, 0.4), span(rng, 0.9, 1.3), 1.5, -PI / 2.0, 0.55, 1.0);
}

/// A star map: a constellation of connected stars, one circled and named, one crossed, a
/// right-ascension arc with ticks.
fn draw_starmap(pen: &mut Pen, rng: &mut Rng) {
    let mut stars: Vec<(f64, f64)> = Vec::new();
    let mut tries = 0;
    while stars.len() < 7 && tries < 60 {
        tries += 1;
        let angle = rng.next() * TAU;
        let radius = rng.next().sqrt() * 0.85;
        let (x, y) = (angle.cos() * radius, angle.sin() * radius);
        if stars.iter().all(|(sx, sy)| (sx - x).hypot(sy - y) > 0.32) {
            stars.push((x, y));
        }
    }
    stars.sort_by(|a, b| a.0.total_cmp(&b.0));
    for index in 0..stars.len() {
        let (x, y) = stars[index];
        pen.dot(x, y, span(rng, 0.03, 0.07));
        if index > 0 {
            let prev = stars[index - 1];
            pen.line(prev.0, prev.1, x, y, 0.0, 1.0);
        }
    }
    if stars.is_empty() {
        return;
    }
    let named = stars.get(1).copied().unwrap_or(stars[0]);
    let crossed = stars.last().copied().unwrap_or(stars[0]);
    pen.circle(named.0, named.1, 0.14);
    pen.note(choose(rng, &["α", "β", "γ", "δ"]), named.0 + 0.18, named.1 + 0.14, 0.17, 0.0, 0.0);
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        pen.line(crossed.0 + dx * 0.1, crossed.1 + dy * 0.1, crossed.0 + dx * 0.24, crossed.1 + dy * 0.24, 0.0, 1.0);
    }
    let mid = span(rng, 0.9, 2.2);
    pen.arc(0.0, 0.0, 1.08, mid, 0.5, 1.0);
    for tick in -2..=2 {
        let angle = mid + tick as f64 * 0.22;
        pen.line(angle.cos() * 1.08, angle.sin() * 1.08, angle.cos() * 1.16, angle.sin() * 1.16, 0.0, 1.0);
    }
    pen.note(choose(rng, &["δ −05° 23′", "RA 05h 35m", "z = 0.0073", "d = 4.2 ly"]), -0.95, -1.05, 0.14, 0.0, 0.0);
}

/// A lattice: a skewed 2D grid with bonds, a bolded unit cell, basis vector names, Bragg.
fn draw_lattice(pen: &mut Pen, rng: &mut Rng) {
    let gamma = choose(rng, &[PI / 3.0, PI / 2.0, 1.3]);
    let pitch = 0.46;
    let bx = gamma.cos() * pitch;
    let by = gamma.sin() * pitch;
    let at = |column: f64, row: f64| ((column - 1.5) * pitch + (row - 1.0) * bx, (row - 1.0) * by);
    for row in 0..3 {
        for column in 0..4 {
            let (x, y) = at(column as f64, row as f64);
            if column < 3 {
                let (nx, ny) = at(column as f64 + 1.0, row as f64);
                pen.line(x, y, nx, ny, 0.0, 1.0);
            }
            if row < 2 {
                let (nx, ny) = at(column as f64, row as f64 + 1.0);
                pen.line(x, y, nx, ny, 0.0, 1.0);
            }
            pen.dot(x, y, 0.045);
        }
    }
    let (ox, oy) = at(1.0, 0.0);
    let (ax, ay) = at(2.0, 0.0);
    pen.line(ox, oy, ax, ay, 0.0, 2.2);
    let (bx2, by2) = at(1.0, 1.0);
    pen.line(ox, oy, bx2, by2, 0.0, 2.2);
    pen.note("a", ox + pitch / 2.0, oy - 0.14, 0.16, 0.5, 0.0);
    pen.note("b", ox + bx / 2.0 - 0.14, oy + by / 2.0, 0.16, 0.5, 0.0);
    // The second atom species inside the cell: hollow circles.
    for column in 0..3 {
        let (x, y) = at(column as f64, 1.0);
        pen.circle(x + (pitch + bx) / 2.0, y + by / 2.0, 0.05);
    }
    pen.note(choose(rng, &["nλ = 2d sinθ", "a = 5.43 Å", "(1 1 1)", "G · R = 2πn"]), -0.9, -0.82, 0.15, 0.0, 0.0);
}

/// A unit cell: a cube seen at an angle (back edges dashed), corner atoms, face or body centered.
fn draw_cell(pen: &mut Pen, rng: &mut Rng) {
    let half = 0.52;
    let front: [(f64, f64); 4] = [
        (-half - 0.2, -half - 0.14),
        (half - 0.2, -half - 0.14),
        (half - 0.2, half - 0.14),
        (-half - 0.2, half - 0.14),
    ];
    let back: [(f64, f64); 4] = [
        (front[0].0 + 0.44, front[0].1 + 0.32),
        (front[1].0 + 0.44, front[1].1 + 0.32),
        (front[2].0 + 0.44, front[2].1 + 0.32),
        (front[3].0 + 0.44, front[3].1 + 0.32),
    ];
    for index in 0..4 {
        let next = (index + 1) % 4;
        pen.line(front[index].0, front[index].1, front[next].0, front[next].1, 0.0, 1.0);
        pen.line(
            back[index].0,
            back[index].1,
            back[next].0,
            back[next].1,
            if index == 0 || index == 3 { 7.0 } else { 0.0 },
            1.0,
        );
        pen.line(front[index].0, front[index].1, back[index].0, back[index].1, if index == 0 { 5.0 } else { 0.0 }, 1.0);
        pen.dot(front[index].0, front[index].1, 0.055);
        pen.dot(back[index].0, back[index].1, 0.045);
    }
    let face_centred = rng.next() < 0.5;
    if face_centred {
        for face in [&front, &back] {
            pen.circle((face[0].0 + face[2].0) / 2.0, (face[0].1 + face[2].1) / 2.0, 0.06);
        }
        for index in 0..4 {
            let next = (index + 1) % 4;
            pen.circle((front[index].0 + back[next].0) / 2.0, (front[index].1 + back[next].1) / 2.0, 0.05);
        }
    } else {
        pen.dot(0.02, 0.02, 0.075);
        pen.line(front[0].0, front[0].1, back[2].0, back[2].1, 9.0, 1.0);
    }
    pen.note(if face_centred { "fcc" } else { "bcc" }, -half - 0.2, half + 0.38, 0.18, 0.0, 0.0);
    pen.note(choose(rng, &["a = 3.61 Å", "a = 2.87 Å", "[1 0 0]", "Z = 4"]), -half - 0.2, -half - 0.36, 0.14, 0.0, 0.0);
}

/// A molecule: a benzene skeletal formula with substituents, or a ball-and-stick with angles.
fn draw_molecule(pen: &mut Pen, rng: &mut Rng) {
    if rng.next() < 0.55 {
        let vertex = |index: usize, radius: f64| {
            let angle = PI / 6.0 + (index as f64 * PI) / 3.0;
            (angle.cos() * radius, angle.sin() * radius)
        };
        for index in 0..6 {
            let (x0, y0) = vertex(index, 0.5);
            let (x1, y1) = vertex(index + 1, 0.5);
            pen.line(x0, y0, x1, y1, 0.0, 1.0);
            if index % 2 == 0 {
                let (ax, ay) = vertex(index, 0.39);
                let (bx, by) = vertex(index + 1, 0.39);
                pen.line(
                    ax + (bx - ax) * 0.12,
                    ay + (by - ay) * 0.12,
                    bx + (ax - bx) * 0.12,
                    by + (ay - by) * 0.12,
                    0.0,
                    1.0,
                );
            }
        }
        let groups = shuffle(rng, &["OH", "NH₂", "CH₃", "Cl", "COOH"]);
        // JS evaluates the second shuffle before the slice count: keep that exact rng order.
        let positions = shuffle(rng, &[0usize, 1, 2, 3, 4, 5]);
        let count = 1 + (rng.next() * 2.0) as usize;
        for (order, index) in positions.into_iter().take(count).enumerate() {
            let (x, y) = vertex(index, 0.5);
            let (ex, ey) = vertex(index, 0.86);
            pen.line(x, y, ex, ey, 0.0, 1.0);
            let (nx, ny) = vertex(index, 1.02);
            pen.note(groups[order], nx, ny, 0.16, 0.5, 0.0);
        }
        pen.note(choose(rng, &["C₆H₆", "sp²", "π", "1.39 Å"]), 0.0, -1.05, 0.15, 0.5, 0.0);
        return;
    }
    let (arms, angle, formula) =
        choose(rng, &[(2usize, 104.5f64, "H₂O"), (3, 120.0, "BF₃"), (4, 109.5, "CH₄"), (2, 180.0, "CO₂")]);
    let spread = if arms == 2 { angle.to_radians() } else { TAU / arms as f64 };
    let start = PI / 2.0 - if arms == 2 { spread / 2.0 } else { 0.0 };
    pen.dot(0.0, 0.0, 0.13);
    for index in 0..arms {
        let direction = start + index as f64 * spread;
        pen.line(
            direction.cos() * 0.14,
            direction.sin() * 0.14,
            direction.cos() * 0.62,
            direction.sin() * 0.62,
            0.0,
            1.6,
        );
        pen.dot(direction.cos() * 0.7, direction.sin() * 0.7, 0.08);
    }
    if angle < 180.0 {
        pen.arc(0.0, 0.0, 0.3, start + spread / 2.0, spread / 2.0, 1.0);
        pen.note(
            &format!("{angle}°"),
            (start + spread / 2.0).cos() * 0.42,
            (start + spread / 2.0).sin() * 0.42,
            0.13,
            0.5,
            0.0,
        );
    }
    pen.note(formula, 0.0, -0.95, 0.18, 0.5, 0.0);
}

/// A detector cross-section: tracking layers, curved tracks in the magnetic field, calorimeter
/// towers around the outside.
fn draw_detector(pen: &mut Pen, rng: &mut Rng) {
    pen.circle(0.0, 0.0, 0.32);
    pen.circle(0.0, 0.0, 0.62);
    pen.arc(0.0, 0.0, 1.0, 0.0, PI, 1.6);
    pen.dot(0.0, 0.0, 0.035);
    for _ in 0..5 + (rng.next() * 4.0) as usize {
        let bend = span(rng, 0.55, 2.4);
        let direction = rng.next() * TAU;
        let side = if rng.next() < 0.5 { 1.0 } else { -1.0 };
        let reach = if rng.next() < 0.3 { 0.62 } else { 1.0 };
        let centre = direction + side * PI / 2.0;
        let half = (reach / (2.0 * bend)).min(1.0).asin();
        pen.arc(centre.cos() * bend, centre.sin() * bend, bend, centre + PI + side * half, half, 1.0);
    }
    let jets = [rng.next() * TAU, rng.next() * TAU];
    for _ in 0..7 + (rng.next() * 4.0) as usize {
        let angle = choose(rng, &jets) + span(rng, -0.35, 0.35);
        let height = span(rng, 0.05, 0.3);
        pen.line(
            angle.cos() * 1.04,
            angle.sin() * 1.04,
            angle.cos() * (1.04 + height),
            angle.sin() * (1.04 + height),
            0.0,
            2.4,
        );
    }
    pen.note(choose(rng, &["√s = 13 TeV", "pT > 20 GeV", "|η| < 2.5", "B = 3.8 T"]), -1.0, -1.3, 0.14, 0.0, 0.0);
}

/// A Feynman diagram: s-channel annihilation, t-channel exchange, or a loop on the propagator.
fn draw_feynman(pen: &mut Pen, rng: &mut Rng) {
    let variant = (rng.next() * 3.0) as usize;
    if variant == 0 {
        let (in_a, in_b, boson, out_a, out_b) =
            choose(rng, &[("e⁻", "e⁺", "γ", "μ⁻", "μ⁺"), ("u", "d", "W", "e", "ν"), ("q", "q", "g", "t", "t")]);
        pen.arrow(-1.0, 0.6, -0.35, 0.0, 0.55);
        pen.arrow(-0.35, 0.0, -1.0, -0.6, 0.55);
        pen.wave(-0.35, 0.0, 0.35, 0.0, 7.0, 0.07);
        pen.arrow(0.35, 0.0, 1.0, 0.6, 0.55);
        pen.arrow(1.0, -0.6, 0.35, 0.0, 0.55);
        pen.dot(-0.35, 0.0, 0.04);
        pen.dot(0.35, 0.0, 0.04);
        pen.note(in_a, -1.02, 0.78, 0.17, 0.5, 0.0);
        pen.note(in_b, -1.02, -0.78, 0.17, 0.5, 0.0);
        pen.note(boson, 0.0, 0.22, 0.17, 0.5, 0.0);
        pen.note(out_a, 1.02, 0.78, 0.17, 0.5, 0.0);
        pen.note(out_b, 1.02, -0.78, 0.17, 0.5, 0.0);
    } else if variant == 1 {
        for y in [0.45f64, -0.45] {
            pen.arrow(-1.0, y, 0.0, y, 0.55);
            pen.arrow(0.0, y, 1.0, y, 0.55);
            pen.dot(0.0, y, 0.04);
        }
        pen.wave(0.0, 0.45, 0.0, -0.45, 9.0, 0.07);
        pen.note("e⁻", -1.02, 0.64, 0.17, 0.5, 0.0);
        pen.note("p", -1.02, -0.66, 0.17, 0.5, 0.0);
        pen.note("γ", 0.2, 0.0, 0.17, 0.5, 0.0);
        pen.note("−ie γμ", 0.2, 0.68, 0.13, 0.0, 0.0);
    } else {
        pen.wave(-1.0, 0.0, -0.4, 0.0, 7.0, 0.07);
        pen.circle(0.0, 0.0, 0.4);
        pen.wave(0.4, 0.0, 1.0, 0.0, 7.0, 0.07);
        pen.dot(-0.4, 0.0, 0.04);
        pen.dot(0.4, 0.0, 0.04);
        pen.line(0.0, 0.4, -0.1, 0.46, 0.0, 1.0);
        pen.line(0.0, 0.4, -0.1, 0.34, 0.0, 1.0);
        pen.line(0.0, -0.4, 0.1, -0.34, 0.0, 1.0);
        pen.line(0.0, -0.4, 0.1, -0.46, 0.0, 1.0);
        pen.note("γ", -0.72, 0.2, 0.17, 0.5, 0.0);
        pen.note("k", 0.0, 0.6, 0.15, 0.5, 0.0);
        pen.note("O(α²)", 0.5, -0.66, 0.14, 0.0, 0.0);
    }
    pen.line(-0.9, -1.0, 0.9, -1.0, 0.0, 0.8);
    pen.line(0.9, -1.0, 0.8, -0.95, 0.0, 0.8);
    pen.line(0.9, -1.0, 0.8, -1.05, 0.0, 0.8);
    pen.note("t", 1.0, -1.0, 0.14, 0.0, 0.0);
}

/// Path integral: all possible paths between two points — the straight classical one and a
/// family wandering ever farther.
fn draw_paths(pen: &mut Pen, rng: &mut Rng) {
    pen.dot(-0.9, 0.0, 0.06);
    pen.dot(0.9, 0.0, 0.06);
    pen.line(-0.9, 0.0, 0.9, 0.0, 0.0, 1.5);
    for half_waves in 1..=6 {
        pen.wave(-0.9, 0.0, 0.9, 0.0, half_waves as f64, span(rng, 0.12, 0.6) / (half_waves as f64).sqrt());
    }
    pen.note("A", -1.08, 0.0, 0.17, 0.5, 0.0);
    pen.note("B", 1.08, 0.0, 0.17, 0.5, 0.0);
    pen.note(
        choose(rng, &["Z = ∫Dφ exp(iS/ħ)", "δS = 0", "S = ∫ L dt", "⟨B|A⟩ = Σ exp(iS/ħ)"]),
        -0.9,
        -0.85,
        0.15,
        0.0,
        0.0,
    );
}

const FORMULAS: [&str; 15] = [
    "E² = p²c² + m²c⁴",
    "S = ∫ L d⁴x",
    "∇·E = ρ/ε₀",
    "Δx Δp ≥ ħ/2",
    "r = 2GM/c²",
    "1/(p² − m² + iε)",
    "∫ d⁴k/(2π)⁴",
    "α ≈ 1/137",
    "Σ 1/n² = π²/6",
    "H ψ = E ψ",
    "∂μ Fμν = Jν",
    "T = 2.725 K",
    "F = G m₁m₂/r²",
    "dS ≥ 0",
    "β = −11 + 2n/3",
];

/// A calculation draft: formula lines — one struck out, one underlined, one boxed; a small
/// plot with data points over a resonance peak.
fn draw_draft(pen: &mut Pen, rng: &mut Rng) {
    let lines = shuffle(rng, &FORMULAS);
    let lines = &lines[..4];
    let struck = (rng.next() * 2.0) as usize;
    for (row, text) in lines.iter().enumerate() {
        let y = 0.85 - row as f64 * 0.3;
        let width = text.chars().count() as f64 * 0.085;
        pen.note(text, -1.0, y, 0.16, 0.0, 0.0);
        if row == struck {
            pen.line(-1.04, y - 0.03, -1.0 + width + 0.04, y + 0.04, 0.0, 1.0);
        }
        if row == 2 {
            pen.line(-1.0, y - 0.12, -1.0 + width, y - 0.12, 0.0, 1.0);
        }
        if row == 3 {
            let (x0, x1, y0, y1) = (-1.08, -1.0 + width + 0.08, y - 0.14, y + 0.14);
            pen.line(x0, y0, x1, y0, 0.0, 1.0);
            pen.line(x1, y0, x1, y1, 0.0, 1.0);
            pen.line(x1, y1, x0, y1, 0.0, 1.0);
            pen.line(x0, y1, x0, y0, 0.0, 1.0);
        }
    }
    let (ox, oy) = (-0.2, -1.1);
    pen.line(ox, oy, ox + 1.2, oy, 0.0, 1.0);
    pen.line(ox, oy, ox, oy + 0.62, 0.0, 1.0);
    let peak = span(rng, 0.45, 0.8);
    for index in 0..11 {
        let x = 0.08 + index as f64 * 0.1;
        let offset = (x - peak) / 0.11;
        pen.dot(ox + x, oy + 0.06 + 0.5 / (1.0 + offset * offset) + span(rng, -0.025, 0.025), 0.022);
    }
    pen.line(ox + peak, oy, ox + peak, oy + 0.6, 7.0, 1.0);
    pen.note(choose(rng, &["m = 125 GeV", "Γ", "m₀", "σ(E)"]), ox + peak + 0.06, oy + 0.64, 0.13, 0.0, 0.0);
    pen.note(choose(rng, &["∴", "= 0 ?", "→ ∞", "+ h.c.", "QED"]), 0.55, 0.55, 0.2, 0.0, 0.0);
}

/// An EM shower: an electron enters, splitting each radiation length — photons radiate, pairs
/// convert — four generations deep.
fn draw_shower(pen: &mut Pen, rng: &mut Rng) {
    pen.arrow(-1.05, 0.0, -0.6, 0.0, 0.55);
    pen.note("e⁻", -1.05, 0.16, 0.16, 0.0, 0.0);
    #[derive(Clone, Copy)]
    struct Node {
        x: f64,
        y: f64,
        photon: bool,
    }
    let mut layer = vec![Node { x: -0.6, y: 0.0, photon: false }];
    for generation in 0..4 {
        let spread = 0.42 / 2f64.powi(generation);
        let mut next: Vec<Node> = Vec::new();
        if generation > 0 {
            pen.line(layer[0].x, -0.95, layer[0].x, 0.95, 11.0, 1.0);
        }
        for node in &layer {
            pen.dot(node.x, node.y, 0.022);
            for side in [1.0f64, -1.0] {
                let child = Node {
                    x: node.x + 0.38,
                    y: node.y + side * spread * span(rng, 0.8, 1.15),
                    photon: if node.photon { false } else { side > 0.0 },
                };
                if child.photon {
                    pen.wave(node.x, node.y, child.x, child.y, 5.0, 0.028);
                } else {
                    pen.line(node.x, node.y, child.x, child.y, 0.0, 1.0);
                }
                next.push(child);
            }
        }
        layer = next;
    }
    pen.note("X₀", -0.22, -1.08, 0.15, 0.5, 0.0);
    pen.note(choose(rng, &["N ≈ 2ⁿ", "E/2ⁿ < Ec", "tmax ∝ ln E"]), 0.2, 1.1, 0.14, 0.0, 0.0);
}

/// A decay chain: a heavy particle into two bosons, each into a pair, four final-state particles.
fn draw_decay(pen: &mut Pen, rng: &mut Rng) {
    let (parent, boson, leaves, tail) = choose(
        rng,
        &[
            ("H", "Z", [("μ⁺", "μ⁻"), ("e⁺", "e⁻")], "m = 125 GeV"),
            ("H", "W", [("ℓ", "ν"), ("q", "q")], "BR ≈ 21%"),
            ("t t", "W", [("b", "ℓν"), ("b", "jj")], "m = 173 GeV"),
        ],
    );
    pen.dot(-0.95, 0.0, 0.07);
    pen.line(-0.95, 0.0, -0.4, 0.0, 5.0, 1.0);
    pen.dot(-0.4, 0.0, 0.035);
    pen.note(parent, -0.95, 0.2, 0.18, 0.5, 0.0);
    for (branch, side) in [1.0f64, -1.0].iter().enumerate() {
        let y = side * 0.52;
        pen.wave(-0.4, 0.0, 0.2, y, 7.0, 0.045);
        pen.dot(0.2, y, 0.035);
        pen.note(boson, -0.16, y * 0.5 + side * 0.2, 0.16, 0.5, 0.0);
        for (leaf, fork) in [1.0f64, -1.0].iter().enumerate() {
            let end = y + fork * 0.3;
            pen.arrow(0.2, y, 0.9, end, 0.55);
            let name = if branch == 0 {
                if leaf == 0 { leaves[0].0 } else { leaves[0].1 }
            } else if leaf == 0 {
                leaves[1].0
            } else {
                leaves[1].1
            };
            pen.note(name, 1.04, end, 0.16, 0.5, 0.0);
        }
    }
    pen.note(tail, -1.0, -1.0, 0.14, 0.0, 0.0);
}

/// A tightening spiral: half circles joined end to end, the centre alternating between two
/// points, the radius shrinking each swap. flip -1 curls the other way.
fn spiral(pen: &mut Pen, x: f64, y: f64, radius: f64, shrink: f64, direction: f64, flip: f64) {
    let mut turn = 0;
    while turn < 5 && radius - turn as f64 * shrink > 0.03 {
        let centre = x + direction * (radius - if turn % 2 == 0 { 0.0 } else { shrink });
        pen.arc(
            centre,
            y,
            radius - turn as f64 * shrink,
            (if turn % 2 == 0 { 1.0 } else { -1.0 }) * flip * (PI / 2.0),
            PI / 2.0,
            1.0,
        );
        turn += 1;
    }
}

/// A bubble chamber photo: an invisible neutral particle flies in and produces a pair of
/// opposite-charge spirals curling apart in the field, plus straight tracks and fiducial crosses.
fn draw_bubble(pen: &mut Pen, rng: &mut Rng) {
    let (vx, vy) = (span(rng, -0.15, 0.15), span(rng, -0.25, 0.05));
    pen.line(-1.1, vy - 0.25, vx, vy, 9.0, 1.0);
    pen.dot(vx, vy, 0.03);
    spiral(pen, vx, vy, span(rng, 0.3, 0.42), 0.07, -1.0, 1.0);
    spiral(pen, vx, vy, span(rng, 0.36, 0.5), 0.085, 1.0, -1.0);
    for _ in 0..2 + (rng.next() * 2.0) as usize {
        let angle = span(rng, -0.5, 0.5);
        pen.line(vx, vy, vx + angle.cos() * 1.1, vy + angle.sin() * 1.1, 0.0, 1.0);
    }
    // A slow track: a train of bubbles bunching up.
    for bubble in 0..7 {
        let b = bubble as f64;
        pen.dot(-0.95 + b * (0.2 - b * 0.012), 0.75 + b * 0.03, 0.02);
    }
    for (cx, cy) in [(-0.85, -0.85), (0.85, 0.8)] {
        pen.line(cx - 0.1, cy, cx + 0.1, cy, 0.0, 1.0);
        pen.line(cx, cy - 0.1, cx, cy + 0.1, 0.0, 1.0);
    }
    pen.note("γ → e⁺e⁻", vx - 0.5, vy - 0.62, 0.15, 0.0, 0.0);
    pen.note(choose(rng, &["B = 2 T", "p = 0.3 B r", "Λ → p π⁻"]), 0.3, -1.0, 0.14, 0.0, 0.0);
}

/// An invariant mass spectrum: a bump on a falling exponential background; each bin a step,
/// a data point with error bars.
fn draw_spectrum(pen: &mut Pen, rng: &mut Rng) {
    let (ox, oy) = (-0.9, -0.8);
    pen.line(ox, oy, 1.0, oy, 0.0, 1.0);
    pen.line(ox, oy, ox, 0.85, 0.0, 1.0);
    let peak = 6 + (rng.next() * 4.0) as usize;
    let bins = 14;
    let width = 1.8 / bins as f64;
    for bin in 0..bins {
        let offset = (bin as f64 - peak as f64) / 0.9;
        let height = 1.35 * (-0.2 * bin as f64).exp() + 0.3 * (-offset * offset).exp() + 0.05;
        let x = ox + 0.05 + bin as f64 * width;
        pen.line(x, oy + height, x + width, oy + height, 0.0, 1.0);
        let point = oy + height + span(rng, -0.06, 0.06);
        pen.dot(x + width / 2.0, point, 0.022);
        pen.line(x + width / 2.0, point - 0.07, x + width / 2.0, point + 0.07, 0.0, 1.0);
    }
    let px = ox + 0.05 + (peak as f64 + 0.5) * width;
    pen.line(px, oy, px, oy + 0.95, 7.0, 1.0);
    pen.note(choose(rng, &["125", "91.2", "3.1"]), px, oy - 0.14, 0.14, 0.5, 0.0);
    pen.note(choose(rng, &["m(γγ)  GeV", "m(μμ)  GeV", "m(4ℓ)  GeV"]), 1.0, oy - 0.14, 0.14, 1.0, 0.0);
    pen.note("Events", ox - 0.14, 0.85, 0.14, 1.0, PI / 2.0);
    pen.note(choose(rng, &["5σ", "S/√B", "χ²/ndf = 1.1"]), px + 0.12, oy + 1.02, 0.16, 0.0, 0.0);
}

/// A penguin diagram: a b quark becomes an s quark through a W loop, shedding a gluon that
/// pairs into quarks.
fn draw_penguin(pen: &mut Pen, rng: &mut Rng) {
    pen.arrow(-1.05, 0.15, -0.45, 0.15, 0.55);
    pen.arrow(-0.45, 0.15, 0.45, 0.15, 0.3);
    pen.arrow(0.45, 0.15, 1.05, 0.15, 0.55);
    pen.arc(0.0, 0.15, 0.45, PI / 2.0, PI / 2.0, 1.0);
    pen.dot(-0.45, 0.15, 0.035);
    pen.dot(0.45, 0.15, 0.035);
    pen.dot(0.0, 0.15, 0.035);
    pen.wave(0.0, 0.15, 0.0, -0.5, 9.0, 0.05);
    pen.dot(0.0, -0.5, 0.035);
    pen.arrow(0.0, -0.5, 0.75, -0.3, 0.55);
    pen.arrow(0.75, -0.8, 0.0, -0.5, 0.55);
    pen.note("b", -1.05, 0.33, 0.17, 0.5, 0.0);
    pen.note("s", 1.05, 0.33, 0.17, 0.5, 0.0);
    pen.note("W", 0.0, 0.76, 0.17, 0.5, 0.0);
    pen.note(choose(rng, &["t", "u, c, t"]), -0.22, 0.02, 0.14, 0.5, 0.0);
    pen.note("g", 0.18, -0.2, 0.16, 0.5, 0.0);
    pen.note("q", 0.88, -0.28, 0.15, 0.5, 0.0);
    pen.note("q", 0.88, -0.84, 0.15, 0.5, 0.0);
    pen.note(choose(rng, &["b → s g", "Vtb V*ts", "O(GF αs)"]), -1.0, -0.95, 0.14, 0.0, 0.0);
}

/// A box diagram: a neutral meson oscillating into its antiparticle — two quark lines, two Ws.
fn draw_box(pen: &mut Pen, rng: &mut Rng) {
    let (meson, upper, lower) = choose(rng, &[("K⁰", "s", "d"), ("B⁰", "b", "d"), ("D⁰", "c", "u")]);
    pen.arrow(-1.05, 0.38, -0.42, 0.38, 0.55);
    pen.arrow(-0.42, 0.38, 0.42, 0.38, 0.55);
    pen.arrow(0.42, 0.38, 1.05, 0.38, 0.55);
    pen.arrow(1.05, -0.38, 0.42, -0.38, 0.55);
    pen.arrow(0.42, -0.38, -0.42, -0.38, 0.55);
    pen.arrow(-0.42, -0.38, -1.05, -0.38, 0.55);
    pen.wave(-0.42, 0.38, -0.42, -0.38, 7.0, 0.05);
    pen.wave(0.42, 0.38, 0.42, -0.38, 7.0, 0.05);
    for x in [-0.42f64, 0.42] {
        pen.dot(x, 0.38, 0.035);
        pen.dot(x, -0.38, 0.035);
    }
    pen.note(upper, -0.75, 0.56, 0.16, 0.5, 0.0);
    pen.note(lower, -0.75, -0.58, 0.16, 0.5, 0.0);
    pen.note(lower, 0.75, 0.56, 0.16, 0.5, 0.0);
    pen.note(upper, 0.75, -0.58, 0.16, 0.5, 0.0);
    pen.note("u, c, t", 0.0, 0.56, 0.13, 0.5, 0.0);
    pen.note("W", -0.62, 0.0, 0.16, 0.5, 0.0);
    pen.note("W", 0.62, 0.0, 0.16, 0.5, 0.0);
    pen.note(meson, -1.25, 0.0, 0.18, 0.5, 0.0);
    pen.note(choose(rng, &["Δm", "ΔF = 2", "ε ≈ 2.2×10⁻³"]), -0.3, -1.0, 0.15, 0.0, 0.0);
}

/// The accelerator chain: linac, booster and injection rings feeding the big ring, four
/// collision points, two beams running opposite ways.
fn draw_collider(pen: &mut Pen, rng: &mut Rng) {
    pen.arc(0.15, 0.1, 0.85, 0.0, PI, 1.4);
    pen.circle(0.15, 0.1, 0.79);
    pen.circle(-0.52, -0.68, 0.27);
    pen.circle(-0.92, -0.9, 0.1);
    pen.line(-1.3, -1.02, -1.0, -0.96, 0.0, 2.2);
    pen.line(-0.84, -0.84, -0.72, -0.86, 0.0, 1.0);
    pen.line(-0.33, -0.49, -0.42, -0.52, 0.0, 1.0);
    let turn = rng.next() * 0.6;
    for point in 0..4 {
        let angle = turn + point as f64 * PI / 2.0;
        let (cos, sin) = (angle.cos(), angle.sin());
        pen.dot(0.15 + cos * 0.82, 0.1 + sin * 0.82, 0.05);
        pen.line(0.15 + cos * 0.7, 0.1 + sin * 0.7, 0.15 + cos * 0.95, 0.1 + sin * 0.95, 0.0, 1.6);
        pen.note(&format!("IP{}", [1, 2, 5, 8][point]), 0.15 + cos * 1.12, 0.1 + sin * 1.12, 0.13, 0.5, 0.0);
    }
    // The beams' directions: arrows at opposite points of the ring.
    for (angle, radius, way) in [(turn + 0.8, 0.85, 1.0f64), (turn + 0.8 + PI, 0.79, -1.0)] {
        let (x, y) = (0.15 + angle.cos() * radius, 0.1 + angle.sin() * radius);
        let along = angle + way * PI / 2.0;
        for side in [0.5f64, -0.5] {
            pen.line(x, y, x - (along + side).cos() * 0.12, y - (along + side).sin() * 0.12, 0.0, 1.0);
        }
    }
    pen.note(choose(rng, &["27 km", "C = 26.7 km", "2808 bunches"]), 0.15, 0.1, 0.16, 0.5, 0.0);
    pen.note(choose(rng, &["√s = 13.6 TeV", "L = 2×10³⁴", "B = 8.3 T"]), 0.15, -0.14, 0.13, 0.5, 0.0);
    pen.note("LINAC", -1.3, -1.18, 0.12, 0.0, 0.0);
}

/// The Higgs potential: the mexican-hat curve; the ball rolls off the top into one valley and
/// symmetry breaks.
fn draw_potential(pen: &mut Pen, rng: &mut Rng) {
    let curve = |x: f64| 3.2 * (x * x - 0.5).powi(2) - 0.6;
    pen.line(-1.15, -0.78, 1.15, -0.78, 0.0, 1.0);
    pen.line(0.0, -0.9, 0.0, 0.9, 0.0, 1.0);
    let steps = 22;
    for step in 0..steps {
        let x0 = -1.05 + (step as f64 * 2.1) / steps as f64;
        let x1 = -1.05 + ((step + 1) as f64 * 2.1) / steps as f64;
        pen.line(x0, curve(x0), x1, curve(x1), 0.0, 1.3);
    }
    let side = if rng.next() < 0.5 { 1.0 } else { -1.0 };
    let valley = side * std::f64::consts::FRAC_1_SQRT_2;
    pen.circle(0.0, curve(0.0) + 0.07, 0.06);
    pen.dot(valley, curve(valley) + 0.07, 0.065);
    pen.line(side * 0.1, curve(0.0) + 0.02, valley - side * 0.12, curve(valley) + 0.24, 6.0, 1.0);
    pen.line(valley, -0.78, valley, curve(valley), 5.0, 1.0);
    pen.note("V(φ)", 0.08, 0.92, 0.16, 0.0, 0.0);
    pen.note("φ", 1.2, -0.92, 0.16, 0.5, 0.0);
    pen.note("v", valley, -0.92, 0.15, 0.5, 0.0);
    pen.note(choose(rng, &["v = 246 GeV", "μ² < 0", "V = μ²φ² + λφ⁴", "mH² = 2λv²"]), -1.1, -1.12, 0.14, 0.0, 0.0);
}

/// Running couplings: inverse strengths of the three interactions versus energy, nearly
/// meeting at very high energy.
fn draw_running(pen: &mut Pen, rng: &mut Rng) {
    let (ox, oy) = (-0.9, -0.8);
    pen.line(ox, oy, 1.05, oy, 0.0, 1.0);
    pen.line(ox, oy, ox, 0.85, 0.0, 1.0);
    for tick in 1..=6 {
        pen.line(
            ox + tick as f64 * 0.28,
            oy,
            ox + tick as f64 * 0.28,
            oy + if tick % 2 == 0 { 0.08 } else { 0.05 },
            0.0,
            1.0,
        );
    }
    let meet = span(rng, 0.5, 0.7);
    let gap = if rng.next() < 0.5 { 0.09 } else { 0.02 };
    let starts = [0.62f64, 0.05, -0.5];
    for (index, start) in starts.iter().enumerate() {
        let end = -0.02 + (index as f64 - 1.0) * -gap;
        let slope = (end - start) / (meet - ox);
        pen.line(ox, *start, 1.0, start + slope * (1.0 - ox), 0.0, if index == 2 { 1.6 } else { 1.0 });
        pen.note(&format!("α{}⁻¹", ["₁", "₂", "₃"][index]), ox + 0.08, start + 0.13, 0.15, 0.0, 0.0);
    }
    pen.line(meet, oy, meet, 0.6, 9.0, 1.0);
    pen.note(choose(rng, &["10¹⁶ GeV", "MGUT", "Λ"]), meet, oy - 0.14, 0.14, 0.5, 0.0);
    pen.note("log Q", 1.05, oy - 0.14, 0.14, 1.0, 0.0);
    pen.note(choose(rng, &["β₀ = 11 − 2n/3", "dα/d ln Q = β(α)", "SUSY ?"]), 0.0, 0.92, 0.14, 0.0, 0.0);
}

/// Cherenkov light: a charged particle outruns light in the medium, the spherical waves piling
/// into a cone.
fn draw_cherenkov(pen: &mut Pen, rng: &mut Rng) {
    let sine = span(rng, 0.42, 0.6);
    let angle = sine.asin();
    pen.arrow(-1.1, 0.0, 1.05, 0.0, 0.92);
    for wave in 0..6 {
        let x = -0.85 + wave as f64 * 0.3;
        pen.circle(x, 0.0, (0.9 - x) * sine);
        pen.dot(x, 0.0, 0.02);
    }
    let reach = 1.75 * angle.cos();
    for side in [1.0f64, -1.0] {
        pen.line(0.9, 0.0, 0.9 - angle.cos() * reach, side * angle.sin() * reach, 0.0, 1.5);
        // Light leaves perpendicular to the cone.
        let (fx, fy) = (0.9 - angle.cos() * reach * 0.55, side * angle.sin() * reach * 0.55);
        pen.wave(fx, fy, fx + angle.sin() * 0.5, fy + side * angle.cos() * 0.5, 6.0, 0.035);
    }
    pen.arc(0.9, 0.0, 0.3, PI - angle / 2.0, angle / 2.0, 1.0);
    pen.note("θ", 0.5, 0.1, 0.15, 0.5, 0.0);
    pen.note("cos θ = 1/nβ", -1.1, -1.12, 0.15, 0.0, 0.0);
    pen.note(choose(rng, &["β > 1/n", "n = 1.33", "v > c/n"]), 0.35, 1.02, 0.14, 0.0, 0.0);
}

fn draw(kind: Kind, pen: &mut Pen, rng: &mut Rng) {
    match kind {
        Kind::Orbit => draw_orbit(pen, rng),
        Kind::Starmap => draw_starmap(pen, rng),
        Kind::Lattice => draw_lattice(pen, rng),
        Kind::Cell => draw_cell(pen, rng),
        Kind::Molecule => draw_molecule(pen, rng),
        Kind::Detector => draw_detector(pen, rng),
        Kind::Feynman => draw_feynman(pen, rng),
        Kind::Paths => draw_paths(pen, rng),
        Kind::Draft => draw_draft(pen, rng),
        Kind::Shower => draw_shower(pen, rng),
        Kind::Decay => draw_decay(pen, rng),
        Kind::Bubble => draw_bubble(pen, rng),
        Kind::Spectrum => draw_spectrum(pen, rng),
        Kind::Penguin => draw_penguin(pen, rng),
        Kind::Box => draw_box(pen, rng),
        Kind::Collider => draw_collider(pen, rng),
        Kind::Potential => draw_potential(pen, rng),
        Kind::Running => draw_running(pen, rng),
        Kind::Cherenkov => draw_cherenkov(pen, rng),
    }
}

/// The behind-the-text figure: halftone only, strokes thick enough for dots to render.
const TONE_MIX: (f64, f64, f64) = (0.0, 0.75, 0.0);
const TONE_HEAVY: f64 = 2.6;

/// One figure on its own: centred at (x, y), sized `scale`. Toned draws it as the under-text
/// kind (halftone only, thick lines, no notes).
pub fn draw_figure(
    kind: Kind,
    rng: &mut Rng,
    x: f64,
    y: f64,
    scale: f64,
    rot: f64,
    delay: f64,
    toned: bool,
) -> Figures {
    let mut pen = if toned {
        Pen::new(x, y, scale, rot, delay, TONE_MIX.0, TONE_MIX.1, TONE_MIX.2, TONE_HEAVY)
    } else {
        Pen::plain(x, y, scale, rot, delay)
    };
    draw(kind, &mut pen, rng);
    if toned {
        Figures { shapes: pen.shapes, notes: Vec::new() }
    } else {
        Figures { shapes: pen.shapes, notes: pen.notes }
    }
}

/// Where figures sit during interludes, as multiples of the stage's half extents.
const STAGE_SLOTS: [(f64, f64); 3] = [(-0.72, 0.3), (0.72, -0.3), (0.0, -0.1)];
/// A figure with notes spans roughly this multiple of its scale.
const FIGURE_REACH: f64 = 1.35;

/// The wide shot's margin (metaphorCamera's WIDE_MARGIN); figures spill a further factor past
/// the frame so farther shots have content too.
const WIDE_MARGIN: f64 = 1.1;
const FRAME_SPILL: f64 = 1.15;

/// The free cells of the wide frame: the visible region (given the aspect) split into large
/// cells, those touching the text bounding box dropped, the rest shuffled.
fn free_cells(half_w: f64, half_h: f64, aspect: f64, rng: &mut Rng) -> Vec<(f64, f64, f64)> {
    let frame_h = half_h.max(0.6).max(half_w.max(0.8) / aspect) * WIDE_MARGIN * FRAME_SPILL;
    let frame_w = frame_h * aspect;
    let cell = (frame_w.min(frame_h) / 1.1).clamp(2.4, 5.0);
    let columns = ((frame_w * 2.0) / cell).round().max(1.0) as usize;
    let rows = ((frame_h * 2.0) / cell).round().max(1.0) as usize;
    let cell_w = (frame_w * 2.0) / columns as f64;
    let cell_h = (frame_h * 2.0) / rows as f64;
    let mut cells: Vec<(f64, f64, f64)> = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            let x0 = -frame_w + column as f64 * cell_w;
            let y0 = -frame_h + row as f64 * cell_h;
            if x0 < half_w + 0.15 && x0 + cell_w > -half_w - 0.15 && y0 < half_h + 0.15 && y0 + cell_h > -half_h - 0.15
            {
                continue;
            }
            cells.push((x0 + cell_w / 2.0, y0 + cell_h / 2.0, (cell_w.min(cell_h) / (2.0 * FIGURE_REACH)).min(2.4)));
        }
    }
    shuffle(rng, &cells)
}

/// A cue's figures. Lyrics: placed in the free cells outside the text bounding box so they
/// never cover glyphs. Interludes: spread on stage. `amount` is the blobs tuning multiplier
/// (zero means none).
pub fn plan_figures(bounds: Rect, rng: &mut Rng, amount: f64, interlude: bool, aspect: f64) -> Figures {
    let mut figures = Figures::default();
    if amount <= 0.0 {
        return figures;
    }
    let half_w = (bounds.x1 - bounds.x0) / 2.0;
    let half_h = (bounds.y1 - bounds.y0) / 2.0;
    let reach = half_w.max(half_h).max(2.0);
    let cells = if interlude { Vec::new() } else { free_cells(half_w, half_h, aspect.clamp(0.25, 4.0), rng) };
    let wanted = if !cells.is_empty() {
        cells.len() as f64 * 0.5 * amount.min(1.5) + rng.next() * 0.6
    } else {
        1.6 * amount + rng.next() * 0.9
    };
    let total = if interlude {
        STAGE_SLOTS.len().min(1 + amount.round() as usize)
    } else {
        (wanted.round() as usize).clamp(1, 4)
    };
    let kinds = shuffle(rng, &KINDS);
    let sides = shuffle(rng, &[0usize, 1, 2, 3]);
    // The figure behind the text: about the text block's size, slightly off-centre.
    // Arguments pre-evaluated in the original's left-to-right order: the rng stream must match.
    let under_x = span(rng, -0.35, 0.35) * half_w;
    let under_y = span(rng, -0.35, 0.35) * half_h;
    let under_scale = reach * if interlude { 0.6 } else { 0.85 } * span(rng, 0.85, 1.2);
    let under_rot = span(rng, -0.3, 0.3);
    let under = draw_figure(kinds[total], rng, under_x, under_y, under_scale, under_rot, 0.0, true);
    figures.shapes.extend(under.shapes);
    for index in 0..total {
        let mut scale = (if interlude { 1.2 } else { (reach * 0.36).clamp(1.0, 2.0) }) * span(rng, 0.85, 1.15);
        let x: f64;
        let y: f64;
        if interlude {
            let (slot_x, slot_y) = STAGE_SLOTS[index % STAGE_SLOTS.len()];
            x = slot_x * half_w + span(rng, -0.25, 0.25);
            y = slot_y * half_h + span(rng, -0.3, 0.3);
        } else if index < cells.len() {
            // Inside a cell: the figure is smaller than the cell and shifted within it.
            let cell = cells[index];
            let fit = span(rng, 0.7, 0.95);
            scale = (cell.2 * fit).max(0.8);
            x = cell.0 + span(rng, -1.0, 1.0) * cell.2 * (1.0 - fit) * FIGURE_REACH;
            y = cell.1 + span(rng, -1.0, 1.0) * cell.2 * (1.0 - fit) * FIGURE_REACH;
        } else {
            let out = scale * FIGURE_REACH + 0.2;
            let side = sides[index];
            let along = span(rng, -0.7, 0.7);
            // Top, bottom, left, right.
            x = if side < 2 { along * half_w } else { (if side == 2 { -1.0 } else { 1.0 }) * (half_w + out) };
            y = if side < 2 { (if side == 0 { 1.0 } else { -1.0 }) * (half_h + out) } else { along * half_h };
        }
        let figure_rot = span(rng, -0.12, 0.12);
        let figure =
            draw_figure(kinds[index % kinds.len()], rng, x, y, scale, figure_rot, 0.3 + index as f64 * 0.7, false);
        figures.shapes.extend(figure.shapes);
        figures.notes.extend(figure.notes);
    }
    figures.shapes.truncate(FIGURE_LIMIT);
    figures
}

fn pad2(value: f64) -> String {
    format!("{:02}", value.floor().max(0.0) as u32)
}

fn timecode(seconds: f64) -> String {
    format!("{}:{}", pad2(seconds / 60.0), pad2(seconds % 60.0))
}

/// A cue's furniture: a halftone layer behind the text plus frame rules, crop marks, the line
/// number and timecode hugging the text block (lyrics only).
pub fn plan_backdrop(bounds: Rect, rng: &mut Rng, amount: f64, interlude: bool, index: usize, time: f64) -> Figures {
    let half_w = (bounds.x1 - bounds.x0) / 2.0;
    let half_h = (bounds.y1 - bounds.y0) / 2.0;
    let reach = half_w.max(half_h).max(2.0);
    let mut shapes: Vec<Shape> = Vec::new();
    let mut tone = |shape: f32, x: f64, y: f64, sx: f64, sy: f64, rot: f64, param: f64, tone: f64| {
        shapes.push(Shape { x, y, sx, sy, rot, param, tone, ink: 0.0, accent: 0.0, ..static_shape(shape) });
    };

    if amount > 0.0 {
        let layer = choose(rng, &["band", "band", "grid", "arcs", "dots", "plain"]);
        if layer == "band" {
            // A flat halftone band crossing the block horizontally, vertically or at a slant.
            let upright = rng.next() < 0.3;
            let half = (if upright { half_w } else { half_h }) * span(rng, 0.3, 0.75);
            let shift = (if upright { half_w } else { half_h }) * span(rng, -0.7, 0.7);
            // The object literal in the original evaluates `tone` before `rot`; preserve
            // that rng order even though Rust's positional call lists rotation first.
            let band_tone = span(rng, 0.3, 0.5);
            let band_rot =
                (if upright { PI / 2.0 } else { 0.0 }) + if rng.next() < 0.4 { span(rng, -0.2, 0.2) } else { 0.0 };
            tone(
                SHAPE_BAR,
                if upright { shift } else { 0.0 },
                if upright { 0.0 } else { shift },
                reach * 9.0,
                half,
                band_rot,
                0.0,
                band_tone,
            );
        } else if layer == "grid" {
            // Graph paper.
            let pitch = (reach / 3.5).max(1.0);
            let columns = ((half_w + pitch * 2.0) / pitch).ceil().min(7.0) as i32;
            let rows = ((half_h + pitch * 2.0) / pitch).ceil().min(5.0) as i32;
            for column in -columns..=columns {
                tone(
                    SHAPE_BAR,
                    column as f64 * pitch,
                    0.0,
                    rows as f64 * pitch,
                    0.022,
                    PI / 2.0,
                    0.0,
                    if column == 0 { 0.8 } else { 0.4 },
                );
            }
            for row in -rows..=rows {
                tone(
                    SHAPE_BAR,
                    0.0,
                    row as f64 * pitch,
                    columns as f64 * pitch,
                    0.022,
                    0.0,
                    0.0,
                    if row == 0 { 0.8 } else { 0.4 },
                );
            }
        } else if layer == "arcs" {
            // Concentric arcs centred on a corner outside the frame.
            let cx = (if rng.next() < 0.5 { -1.0 } else { 1.0 }) * (half_w + reach * 0.6);
            let cy = (if rng.next() < 0.5 { -1.0 } else { 1.0 }) * (half_h + reach * 0.4);
            for ring in 1..=5 {
                tone(SHAPE_ARC, cx, cy, (reach * 0.7 * ring as f64) / ARC_AT, 2.5, 0.0, 1.0, 0.55);
            }
        } else if layer == "dots" {
            // A dot grid.
            let pitch = (reach / 3.0).max(0.9);
            let skew = if rng.next() < 0.5 { 0.5 } else { 0.0 };
            for row in -2..=2 {
                for column in -3..=3 {
                    tone(
                        SHAPE_BLOB,
                        (column as f64 + if row % 2 == 0 { 0.0 } else { skew }) * pitch,
                        row as f64 * pitch * 0.87,
                        0.2,
                        0.2,
                        0.0,
                        0.0,
                        1.0,
                    );
                }
            }
        }
    }
    shapes.truncate(BACKDROP_LIMIT);
    if interlude {
        return Figures { shapes, notes: Vec::new() };
    }

    // The furniture: hugging the text block, drawn as ink lines, present from the start.
    let mut pen = Pen::plain(0.0, 0.0, 1.0, 0.0, 0.0);
    let furniture = choose(rng, &["rules", "rules", "crop", "margin", "none"]);
    let left = -half_w - 0.1;
    let right = half_w + 0.1;
    let size = (reach * 0.07).clamp(0.2, 0.34);
    if furniture == "rules" {
        // A heavy rule above, a light one below, line number and timecode outside them.
        pen.line(left, half_h + 0.3, right, half_h + 0.3, 0.0, 2.6);
        pen.line(left, -half_h - 0.3, right, -half_h - 0.3, 0.0, 1.0);
        pen.note(&pad2(index as f64), left, half_h + 0.3 + size * 0.95, size, 0.0, 0.0);
        pen.note(&timecode(time), right, -half_h - 0.3 - size * 0.95, size, 1.0, 0.0);
    } else if furniture == "crop" {
        // Crop marks in the four corners.
        for sx in [-1.0f64, 1.0] {
            for sy in [-1.0f64, 1.0] {
                let x = sx * (half_w + 0.3);
                let y = sy * (half_h + 0.3);
                pen.line(x + sx * 0.12, y, x + sx * 0.5, y, 0.0, 1.0);
                pen.line(x, y + sy * 0.12, x, y + sy * 0.5, 0.0, 1.0);
            }
        }
        pen.note(
            &format!("{} — {}", pad2(index as f64), timecode(time)),
            0.0,
            -half_h - 0.3 - size * 1.1,
            size,
            0.5,
            0.0,
        );
    } else if furniture == "margin" {
        // A vertical rule with ticks on the left, the line number written along it.
        let x = left - 0.3;
        pen.line(x, -half_h, x, half_h, 0.0, 1.8);
        for tick in 0..=4 {
            let y = -half_h + tick as f64 * half_h / 2.0;
            pen.line(x, y, x + if tick % 2 == 0 { 0.22 } else { 0.12 }, y, 0.0, 1.0);
        }
        pen.note(&format!("{} / {}", pad2(index as f64), timecode(time)), x - size * 0.9, half_h, size, 1.0, PI / 2.0);
    }
    shapes.extend(pen.shapes);
    Figures { shapes, notes: pen.notes }
}

/// Notes laid out into glyphs: characters spaced along the note's direction by their measured
/// advance widths. The keys carry the note prefix so the atlas rasterizes the serif italic face.
pub fn layout_notes(notes: &[Note], measure: &mut dyn FnMut(&str) -> f64) -> Vec<NoteGlyph> {
    let mut glyphs = Vec::new();
    for note in notes {
        let chars: Vec<String> = note.text.chars().map(|char| char.to_string()).collect();
        let advances: Vec<f64> = chars.iter().map(|char| measure(char) * note.size).collect();
        let total: f64 = advances.iter().sum();
        let cos = note.rot.cos();
        let sin = note.rot.sin();
        let mut pen = -total * note.align;
        for (index, char) in chars.iter().enumerate() {
            let along = pen + advances[index] / 2.0;
            pen += advances[index];
            if char.trim().is_empty() {
                continue;
            }
            glyphs.push(NoteGlyph {
                key: char.clone(),
                x: note.x + along * cos,
                y: note.y + along * sin,
                size: note.size,
                rot: note.rot,
                born: note.born,
            });
        }
    }
    glyphs
}
