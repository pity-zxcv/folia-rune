// Port of dioramaMoteField.ts + dioramaParticleCorridor.ts — the background dust field and
// the always-on point tunnel. The mote field is a SLIDING WINDOW in a ring buffer keyed by
// line index: a line is born at +5 (40 units ahead, past the fog's reach) and retired at -3
// (24 units behind, out of frustum), so recycling is never seen. The corridor is a fixed
// cylinder threaded straight along the flight path — no audio, no morphing, it can never
// drift off centre. Both extend themselves procedurally past a segment's ends: looking out
// of an open tunnel end was a bug, not an aesthetic.

use super::camera_path::{
    DIORAMA_STEP_DISTANCE as STEP_DISTANCE, DioramaFrame, DioramaVec, compose_local, get_frame, hash_seed, seeded_unit,
};
use super::sequencer::Sequencer;

pub const CORRIDOR_RADIUS: f64 = 7.4;

/// Straight procedural extension of a path frame `steps` lines past its own position — the
/// same heading carried onward so a field or tunnel keeps going past the last line.
pub fn extend_frame(frame: &DioramaFrame, steps: i64) -> DioramaFrame {
    if steps == 0 {
        return frame.clone();
    }
    DioramaFrame {
        position: DioramaVec {
            x: frame.position.x + frame.forward.x * STEP_DISTANCE * steps as f64,
            y: frame.position.y + frame.forward.y * STEP_DISTANCE * steps as f64,
            z: frame.position.z + frame.forward.z * STEP_DISTANCE * steps as f64,
        },
        forward: frame.forward,
        right: frame.right,
        up: frame.up,
    }
}

// ─── Corridor spans ────────────────────────────────────────────────────────

/// One line-local span of the point tunnel.
pub struct CorridorSpan {
    pub start: DioramaVec,
    pub end: DioramaVec,
    pub start_right: DioramaVec,
    pub end_right: DioramaVec,
    pub start_up: DioramaVec,
    pub end_up: DioramaVec,
    /// Absolute along-path coordinate — the wave's longitudinal phase, anchoring the tunnel
    /// pattern to world sections rather than the mounted window, and keeping neighbouring
    /// spans' waves continuous.
    pub path_start: i64,
    pub enabled: bool,
}

fn corridor_span(
    frame: &DioramaFrame,
    next_frame: Option<&DioramaFrame>,
    path_start: i64,
    enabled: bool,
) -> CorridorSpan {
    let start = frame.position;
    let end = next_frame.map(|f| f.position).unwrap_or(DioramaVec {
        x: start.x + frame.forward.x * STEP_DISTANCE,
        y: start.y + frame.forward.y * STEP_DISTANCE,
        z: start.z + frame.forward.z * STEP_DISTANCE,
    });
    CorridorSpan {
        start,
        end,
        start_right: frame.right,
        end_right: next_frame.map(|f| f.right).unwrap_or(frame.right),
        start_up: frame.up,
        end_up: next_frame.map(|f| f.up).unwrap_or(frame.up),
        path_start,
        enabled,
    }
}

/// One continuous run of tunnel around `center`, built INSIDE that line's own segment and
/// extended procedurally past the segment's ends. The window is NOT clamped to the lyric
/// range (nothing to mount past the last line meant looking straight out of the tunnel's
/// open end), and indices resolve against the window's OWN segment (during a song change
/// global resolution walked one tunnel into the other corridor TRANSITION_DISTANCE away).
pub fn build_corridor_window(sequencer: &Sequencer, center: i64, behind: i64, ahead: i64) -> Vec<CorridorSpan> {
    let Some(anchor) = sequencer.resolve(center) else { return Vec::new() };
    let segment = anchor.segment;
    let first = segment.global_start;
    let last = segment.global_start + segment.span - 1;
    let frame_at = |index: i64| -> DioramaFrame {
        let clamped = index.clamp(first, last);
        extend_frame(&get_frame(&segment.frames, clamped - first), index - clamped)
    };
    let mut spans = Vec::new();
    for i in (center - behind)..=(center + ahead) {
        // frame_at(i + 1) rather than the raw next frame: every span's end is exactly the
        // next span's start and the rings never gap.
        let frame = frame_at(i);
        let next = frame_at(i + 1);
        spans.push(corridor_span(&frame, Some(&next), i, true));
    }
    spans
}

// ─── The mote field ────────────────────────────────────────────────────────

pub const MOTE_LINES_BEHIND: i64 = 2;
pub const MOTE_LINES_AHEAD: i64 = 5;
pub const MOTE_WINDOW_LINES: i64 = MOTE_LINES_BEHIND + MOTE_LINES_AHEAD + 1;
pub const MOTE_LINES: usize = MOTE_WINDOW_LINES as usize;

/// Motes sit in an elliptical shell around the path axis: the inner clearance keeps them off
/// the lyrics and out of the camera's own rail; the outer radius stays inside the corridor's
/// wall so in corridor mode the dust reads as air inside the tunnel.
const MOTE_INNER_RADIUS: f64 = 2.4;
const MOTE_RADIAL_SPAN: f64 = 5.2;
const MOTE_VERTICAL_SQUASH: f64 = 0.64;

/// Which ring-buffer slot a line owns. Consecutive lines always land in distinct slots.
pub fn mote_slot(line: i64) -> usize {
    (((line % MOTE_WINDOW_LINES) + MOTE_WINDOW_LINES) % MOTE_WINDOW_LINES) as usize
}

/// Radical inverse (van der Corput) — stratified but NOT correlated with linear index order.
/// Radius already ramps with the stratum, so drawing depth from it too would rake every
/// line's motes into a visible helix.
fn radical_inverse(mut index: u32, base: u32) -> f64 {
    let mut result = 0.0;
    let mut fraction = 1.0 / base as f64;
    while index > 0 {
        result += (index % base) as f64 * fraction;
        index /= base;
        fraction /= base as f64;
    }
    result
}

/// One line's worth of mote positions, deterministic per (seed, line): a phyllotaxis disc
/// crossed with Hammersley depth — golden angle spreads motes around the ring and keeps
/// consecutive lines out of phase, sqrt-stratified radius keeps the shell area-uniform,
/// radical inverse spreads depth, seeded jitter breaks the lattice so no pattern reads.
/// Returns xyz triples, circumference × radial points.
pub fn mote_line_positions(
    frame: &DioramaFrame,
    line: i64,
    circumference: usize,
    radial: usize,
    seed: &str,
) -> Vec<f32> {
    let base = hash_seed(seed);
    let golden_angle = std::f64::consts::PI * (3.0 - 5.0f64.sqrt());
    let two_pi = std::f64::consts::TAU;
    let phase = seeded_unit(base + 991.0) * two_pi;
    let total = circumference * radial;
    let mut out = Vec::with_capacity(total * 3);
    for ri in 0..radial {
        for ci in 0..circumference {
            let p = ri * circumference + ci;
            let s = base + line as f64 * 131.0 + p as f64 * 17.0;
            let stratum = (ri as f64 + 0.35 + seeded_unit(s + 4.0) * 0.3) / radial as f64;
            let radius = MOTE_INNER_RADIUS + stratum.sqrt() * MOTE_RADIAL_SPAN;
            let angle = phase
                + (line + ri as i64) as f64 * golden_angle
                + (ci as f64 / circumference as f64) * two_pi
                + (seeded_unit(s + 3.0) - 0.5) * (two_pi / circumference as f64);
            let depth =
                (radical_inverse(p as u32 + 1, 2) + (seeded_unit(s + 2.0) - 0.5) / total as f64 - 0.5) * STEP_DISTANCE;
            let point = compose_local(frame, angle.cos() * radius, angle.sin() * radius * MOTE_VERTICAL_SQUASH, depth);
            out.extend_from_slice(&[point.x as f32, point.y as f32, point.z as f32]);
        }
    }
    out
}

/// Recycle the sliding mote window onto the read head, the port of
/// `recycleDioramaMoteWindow`. `written[slot]` holds the line currently resident there;
/// lines outside the lyric range clamp to an end frame and extend it procedurally, but keep
/// their own index as the pattern seed so re-entry never reshuffles. Returns true when any
/// slot was rewritten.
#[allow(clippy::too_many_arguments)]
pub fn recycle_mote_window(
    written: &mut [i64],
    positions: &mut [f32],
    sequencer: &Sequencer,
    global_index: i64,
    total: i64,
    circumference: usize,
    radial: usize,
    seed: &str,
) -> bool {
    let last_line = (total - 1).max(0);
    let per_line = circumference * radial * 3;
    let mut dirty = false;
    for line in (global_index - MOTE_LINES_BEHIND)..=(global_index + MOTE_LINES_AHEAD) {
        let slot = mote_slot(line);
        if written.get(slot).copied() == Some(line) {
            continue;
        }
        let anchor_line = line.clamp(0, last_line);
        let Some(resolved) = sequencer.resolve(anchor_line) else { continue };
        let frame = extend_frame(&resolved.frame, line - anchor_line);
        let points = mote_line_positions(&frame, line, circumference, radial, seed);
        let start = slot * per_line;
        if start + points.len() <= positions.len() {
            positions[start..start + points.len()].copy_from_slice(&points);
        }
        if slot < written.len() {
            written[slot] = line;
        }
        dirty = true;
    }
    dirty
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::diorama::camera_path::build_diorama_path;
    use folia_core::Line;

    fn lines(count: usize) -> Vec<Line> {
        (0..count)
            .map(|i| Line {
                text: format!("l{i}"),
                start: i as f64 * 3.0,
                end: i as f64 * 3.0 + 2.5,
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn corridor_extends_past_the_segment_end() {
        let mut seq = Sequencer::new();
        seq.append("corr", lines(3), 0, DioramaVec::default());
        // Center on the LAST line and ask ahead: the window extends beyond the segment.
        let spans = build_corridor_window(&seq, 2, 1, 4);
        assert_eq!(spans.len(), 6);
        // The extension keeps heading — positions beyond the end continue forward.
        let last = spans.last().unwrap();
        assert!(last.start.x.is_finite() && last.end.x.is_finite());
        // Consecutive spans chain exactly.
        for pair in spans.windows(2) {
            let gap = ((pair[1].start.x - pair[0].end.x).powi(2)
                + (pair[1].start.y - pair[0].end.y).powi(2)
                + (pair[1].start.z - pair[0].end.z).powi(2))
            .sqrt();
            assert!(gap < 1e-9, "spans never gap: {gap}");
        }
    }

    #[test]
    fn mote_slots_are_distinct_for_consecutive_lines() {
        let slots: Vec<usize> = (0..MOTE_WINDOW_LINES).map(mote_slot).collect();
        let mut deduped = slots.clone();
        deduped.sort();
        deduped.dedup();
        assert_eq!(slots.len(), deduped.len(), "no collision inside the window");
    }

    #[test]
    fn motes_stay_in_the_shell() {
        let frames = build_diorama_path(2, "motes");
        let positions = mote_line_positions(&frames[0], 0, 24, 6, "motes");
        assert_eq!(positions.len(), 24 * 6 * 3);
        let frame = &frames[0];
        for i in 0..24 * 6 {
            let dx = positions[i * 3] as f64 - frame.position.x;
            let dy = positions[i * 3 + 1] as f64 - frame.position.y;
            let dz = positions[i * 3 + 2] as f64 - frame.position.z;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            assert!(dist > MOTE_INNER_RADIUS * 0.5, "off the camera rail");
            assert!(dist < CORRIDOR_RADIUS + STEP_DISTANCE, "inside the tunnel");
        }
    }

    #[test]
    fn motes_are_deterministic_per_line() {
        let frames = build_diorama_path(2, "motes-det");
        let a = mote_line_positions(&frames[0], 3, 12, 4, "motes-det");
        let b = mote_line_positions(&frames[0], 3, 12, 4, "motes-det");
        assert_eq!(a, b, "same line same dust — loops don't reshuffle");
        let c = mote_line_positions(&frames[0], 4, 12, 4, "motes-det");
        assert_ne!(a, c, "different lines differ");
    }
}
