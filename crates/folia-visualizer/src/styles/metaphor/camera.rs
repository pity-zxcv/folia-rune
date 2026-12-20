//! The camera (`metaphorCamera.ts`): a shot's pose at a moment, transition flood amounts, and a
//! line's reveal/melt progress. The pose always faces the page — pan, distance and roll only.
//! Movement within a shot is a slow creep; distance is covered by jump cuts on word onsets.
//!
//! The original keeps a WeakMap of mutable track state per layout and processes checkpoints
//! incrementally, noting that the result equals computing from the shot start every frame.
//! This port does exactly that: a pure function of time, no carried state.

use super::layout::{Layout, Rect, Word};
use super::program::{Program, Shot, ShotKind, TAIL};

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    /// The look-at point; the camera sits straight in front of it.
    pub x: f64,
    pub y: f64,
    pub distance: f64,
    pub roll: f64,
    /// Vertical field of view, degrees.
    pub fov: f64,
}

/// Every shot shares one field of view; framing is distance only.
pub const FOV: f64 = 30.0;
/// Interludes have no words: the stage is left to the metaballs.
pub const EMPTY_STAGE: Rect = Rect { x0: -4.5, y0: -2.6, x1: 4.5, y1: 2.6 };

const WIDE_MARGIN: f64 = 1.1;
const PULLBACK_STEPS: usize = 3;
const PUSHIN_STEPS: usize = 3;
const MACRO_MARGIN: f64 = 0.8;
const CLOSE_MARGIN: f64 = 1.3;
/// Once a macro switches to close-follow, this much of its roll survives.
const MACRO_FOLLOW_ROLL: f64 = 0.12;
const PUSHIN_BEAT: f64 = 0.16;
const KEEP_OUT: f64 = 0.97;
const KEEP_IN: f64 = 0.9;
const MIN_SHIFT: f64 = 0.06;
/// Shots that look ahead when re-framing: pull later words in while they still fit.
const MIN_SUNG: f64 = 0.3;

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

fn lerp(from: f64, to: f64, amount: f64) -> f64 {
    from + (to - from) * amount
}

fn ease_out_cubic(u: f64) -> f64 {
    1.0 - (1.0 - u).powi(3)
}

#[derive(Clone, Copy)]
struct Focus {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn rect_focus(rect: &Rect) -> Focus {
    Focus {
        x: (rect.x0 + rect.x1) / 2.0,
        y: (rect.y0 + rect.y1) / 2.0,
        width: (rect.x1 - rect.x0).max(1.6),
        height: (rect.y1 - rect.y0).max(1.2),
    }
}

/// The word being sung (or just sung) at `time`; before the first word it is the first.
fn word_index_at(layout: &Layout, time: f64) -> usize {
    let mut found = 0;
    let mut latest = f64::NEG_INFINITY;
    for (index, word) in layout.words.iter().enumerate() {
        if word.t0 <= time && word.t0 >= latest {
            latest = word.t0;
            found = index;
        }
    }
    found
}

/// Without words (interludes): a patch of the stage picked by the shot's seed.
fn empty_focus(bounds: &Rect, seed: f64) -> Focus {
    let width = bounds.x1 - bounds.x0;
    let height = bounds.y1 - bounds.y0;
    Focus {
        x: bounds.x0 + width * (0.2 + 0.6 * seed),
        y: bounds.y0 + height * (0.2 + 0.6 * ((seed * 7.31) % 1.0)),
        width: width * 0.3,
        height: height * 0.3,
    }
}

fn word_focus(layout: &Layout, time: f64, seed: f64) -> Focus {
    if layout.words.is_empty() {
        empty_focus(&layout.bounds, seed)
    } else {
        rect_focus(&layout.words[word_index_at(layout, time)].rect)
    }
}

fn glyph_at(layout: &Layout, time: f64) -> usize {
    let mut found = 0;
    for (index, glyph) in layout.glyphs.iter().enumerate() {
        if glyph.t0 <= time && glyph.t0 >= layout.glyphs[found].t0 {
            found = index;
        }
    }
    found
}

fn glyph_focus(layout: &Layout, time: f64, seed: f64) -> Focus {
    if layout.glyphs.is_empty() {
        return empty_focus(&layout.bounds, seed);
    }
    let glyph = layout.glyphs[glyph_at(layout, time)].clone();
    Focus { x: glyph.x, y: glyph.y, width: glyph.size * 0.9, height: glyph.size * 0.9 }
}

/// The word the macro is anchored on (the glyph at the shot's start); -1 without glyphs.
fn macro_word(layout: &Layout, shot: &Shot) -> i32 {
    if layout.glyphs.is_empty() { -1 } else { layout.glyphs[glyph_at(layout, shot.start)].word as i32 }
}

/// After the macro's anchor word ends and a later word starts, the currently sung word.
fn macro_follow_word(layout: &Layout, shot: &Shot, time: f64) -> i32 {
    let anchor = macro_word(layout, shot);
    if anchor < 0 {
        return -1;
    }
    let current = word_index_at(layout, time);
    if current != anchor as usize && layout.words[current].t0 > layout.words[anchor as usize].t0 {
        current as i32
    } else {
        -1
    }
}

fn fit_distance(focus: Focus, margin: f64, aspect: f64) -> f64 {
    (focus.height.max(focus.width / aspect.max(0.2)) / 2.0 * margin) / (FOV * std::f64::consts::PI / 360.0).tan()
}

/// Which of the jump-cut steps `time` has reached (0..steps). Steps fall on word onsets within
/// the shot, or spread evenly when there are not enough words.
fn step_at(shot: &Shot, layout: &Layout, time: f64, steps: usize) -> usize {
    let mut onsets: Vec<f64> = layout.words.iter().map(|word| word.t0).collect();
    onsets.sort_by(f64::total_cmp);
    onsets.dedup();
    let onsets: Vec<f64> =
        onsets.into_iter().filter(|onset| *onset > shot.start + 0.3 && *onset < shot.end - 0.3).collect();
    let mut times = Vec::new();
    if onsets.len() >= steps {
        for index in 0..steps {
            times.push(onsets[index * onsets.len() / steps]);
        }
    } else {
        for index in 1..=steps {
            times.push(shot.start + (shot.end - shot.start) * index as f64 / (steps + 1) as f64);
        }
    }
    times.iter().filter(|at| **at <= time).count()
}

/// The very slow drift: one swing per dozen seconds.
fn wobble(time: f64, phase: f64) -> f64 {
    (time * 0.23 + phase).sin() * 0.6 + (time * 0.37 + phase * 2.3).sin() * 0.4
}

pub struct PoseInput<'a> {
    pub shot: &'a Shot,
    pub layout: &'a Layout,
    /// Time within the cue (looping cues already folded).
    pub time: f64,
    pub aspect: f64,
    /// Camera motion amount, 0..2.
    pub motion: f64,
}

/// The shot's planned pose at `time`, before keeping the sung word on screen.
fn planned_pose(input: &PoseInput) -> Pose {
    let PoseInput { shot, layout, time, aspect, motion } = *input;
    let u = clamp01((time - shot.start) / (shot.end - shot.start).max(0.001));
    // A shot creeps in (or out) a few percent over its length, linearly.
    let creep = 1.0 - 0.035 * motion * u;
    let whole = rect_focus(&layout.bounds);
    let mut focus = whole;
    let distance: f64;
    let mut roll = shot.roll;
    match shot.kind {
        ShotKind::Wide => {
            distance = fit_distance(whole, WIDE_MARGIN, aspect) * creep;
        }
        ShotKind::Close => {
            focus = word_focus(layout, shot.start, shot.seed);
            distance = fit_distance(focus, CLOSE_MARGIN, aspect) * creep;
        }
        ShotKind::Follow => {
            focus = word_focus(layout, time, shot.seed);
            distance = fit_distance(focus, 1.45, aspect);
        }
        ShotKind::Macro => {
            let following = macro_follow_word(layout, shot, time);
            if following >= 0 {
                focus = rect_focus(&layout.words[following as usize].rect);
                distance = fit_distance(focus, CLOSE_MARGIN, aspect) * creep;
                roll *= MACRO_FOLLOW_ROLL;
            } else {
                focus = glyph_focus(layout, shot.start, shot.seed);
                distance = fit_distance(focus, MACRO_MARGIN, aspect) * creep;
                roll += 0.03 * motion * (u - 0.5);
            }
        }
        ShotKind::Dutch => {
            distance = fit_distance(whole, 1.1, aspect) * creep;
        }
        ShotKind::Void => {
            distance = fit_distance(whole, 1.85, aspect) * (2.0 - creep);
        }
        ShotKind::Pullback => {
            // Jump away from the sung word step by step, ending on the whole line and the ink around it.
            let near = word_focus(layout, shot.start, shot.seed);
            let out = step_at(shot, layout, time, PULLBACK_STEPS) as f64 / PULLBACK_STEPS as f64;
            focus = Focus {
                x: lerp(near.x, whole.x, out),
                y: lerp(near.y, whole.y, out),
                width: whole.width,
                height: whole.height,
            };
            distance = lerp(fit_distance(near, 1.15, aspect), fit_distance(whole, 1.4, aspect), out);
        }
        ShotKind::Pushin => {
            // Crash in from far away in three jumps, landing on the first word.
            let near = word_focus(layout, shot.start, shot.seed);
            let into =
                (PUSHIN_STEPS as f64).min((time - shot.start).max(0.0) / PUSHIN_BEAT).floor() / PUSHIN_STEPS as f64;
            focus = Focus {
                x: lerp(whole.x, near.x, into),
                y: lerp(whole.y, near.y, into),
                width: near.width,
                height: near.height,
            };
            distance = lerp(fit_distance(whole, 3.2, aspect), fit_distance(near, 1.3, aspect), into) * creep;
        }
    }
    let visible = 2.0 * distance * (FOV * std::f64::consts::PI / 360.0).tan();
    let phase = shot.seed * 40.0;
    let drift = 0.008 * motion * visible;
    Pose {
        x: focus.x - shot.offset_x * visible + wobble(time, phase) * drift,
        y: focus.y - shot.offset_y * visible + wobble(time, phase + 11.0) * drift,
        distance,
        roll: roll + wobble(time, phase + 23.0) * 0.004 * motion,
        fov: FOV,
    }
}

/// The unit being sung at `at` (latest onset), or none when it is over or not yet started.
fn sung_unit_at(words: &[Word], at: f64) -> Option<usize> {
    let mut found: Option<usize> = None;
    for (index, word) in words.iter().enumerate() {
        if word.t0 <= at && found.is_none_or(|f| word.t0 >= words[f].t0) {
            found = Some(index);
        }
    }
    found.filter(|index| at < words[*index].t1.max(words[*index].t0 + MIN_SUNG))
}

/// Viewport half extents scaled by `inner`, and the rect's extent in rolled frame coordinates.
fn frame_extents(pose: &Pose, rect: &Rect, aspect: f64, inner: f64) -> ([f64; 2], [f64; 2], [f64; 2]) {
    let half_height = pose.distance * (pose.fov * std::f64::consts::PI / 360.0).tan();
    let half = [half_height * aspect * inner, half_height * inner];
    let (cos, sin) = (pose.roll.cos(), pose.roll.sin());
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for x in [rect.x0, rect.x1] {
        for y in [rect.y0, rect.y1] {
            let dx = x - pose.x;
            let dy = y - pose.y;
            let along = [dx * cos + dy * sin, -dx * sin + dy * cos];
            for axis in 0..2 {
                low[axis] = low[axis].min(along[axis]);
                high[axis] = high[axis].max(along[axis]);
            }
        }
    }
    (half, low, high)
}

fn fits_within(pose: &Pose, rect: &Rect, aspect: f64, inner: f64) -> bool {
    let (half, low, high) = frame_extents(pose, rect, aspect, inner);
    high[0] - low[0] <= 2.0 * half[0] && high[1] - low[1] <= 2.0 * half[1]
}

/// What to frame when cutting: the sung unit, plus — for close and pushin — the next words that
/// still fit in both poses.
fn place_target(shot: &Shot, order: &[usize], words: &[Word], unit: usize, poses: &[Pose], aspect: f64) -> Rect {
    if !matches!(shot.kind, ShotKind::Close | ShotKind::Pushin) {
        return words[unit].rect;
    }
    let mut target = words[unit].rect;
    let position = order.iter().position(|index| *index == unit).unwrap_or(0);
    for &next in order.iter().skip(position + 1) {
        let rect = words[next].rect;
        let grown = Rect {
            x0: target.x0.min(rect.x0),
            y0: target.y0.min(rect.y0),
            x1: target.x1.max(rect.x1),
            y1: target.y1.max(rect.y1),
        };
        if !poses.iter().all(|pose| fits_within(pose, &grown, aspect, KEEP_IN)) {
            break;
        }
        target = grown;
    }
    target
}

/// How far the pose must move (in rolled frame coordinates) to fit `rect` inside the `inner` band.
fn fit_shift(pose: &Pose, rect: &Rect, aspect: f64, inner: f64) -> (f64, f64) {
    let (half, low, high) = frame_extents(pose, rect, aspect, inner);
    let mut shift = [0.0; 2];
    for axis in 0..2 {
        let size = high[axis] - low[axis];
        let full = half[axis] / inner;
        if size > 2.0 * full {
            let room = half[axis] * 0.5;
            let center = (low[axis] + high[axis]) / 2.0;
            shift[axis] = if center > room {
                center - room
            } else if center < -room {
                center + room
            } else {
                0.0
            };
        } else {
            let limit = half[axis].max(size / 2.0);
            shift[axis] = if high[axis] > limit {
                high[axis] - limit
            } else if low[axis] < -limit {
                low[axis] + limit
            } else {
                0.0
            };
        }
    }
    (shift[0], shift[1])
}

/// The moments a shot's pose can change, ascending, starting with the shot start.
fn checkpoints(shot: &Shot, words: &[Word]) -> Vec<f64> {
    let mut times: Vec<f64> = words.iter().map(|word| word.t0).collect();
    if shot.kind == ShotKind::Pullback {
        for step in 1..=PULLBACK_STEPS {
            times.push(shot.start + (shot.end - shot.start) * step as f64 / (PULLBACK_STEPS + 1) as f64);
        }
    }
    if shot.kind == ShotKind::Pushin {
        times.push(shot.start + PUSHIN_STEPS as f64 * PUSHIN_BEAT);
    }
    times.sort_by(f64::total_cmp);
    times.dedup();
    let mut out = vec![shot.start];
    out.extend(times.into_iter().filter(|at| *at > shot.start));
    out
}

fn shift_pose(pose: &Pose, shift_x: f64, shift_y: f64) -> Pose {
    if shift_x == 0.0 && shift_y == 0.0 {
        return *pose;
    }
    let (cos, sin) = (pose.roll.cos(), pose.roll.sin());
    Pose { x: pose.x + shift_x * cos - shift_y * sin, y: pose.y + shift_x * sin + shift_y * cos, ..*pose }
}

fn outside(pose: &Pose, rect: &Rect, aspect: f64) -> bool {
    let shift = fit_shift(pose, rect, aspect, KEEP_OUT);
    shift.0 != 0.0 || shift.1 != 0.0
}

/// A shot's pose at `time`: the planned pose, hard-cut whenever the sung word would leave the
/// frame — the camera pans just enough to hold it, keeping distance and roll, and the offset
/// stays until the next rescue or the shot's own jump. Pure in time: seeking replays identically.
pub fn resolve_pose(input: &PoseInput) -> Pose {
    let pose = planned_pose(input);
    let PoseInput { shot, layout, time, aspect, .. } = *input;
    if time < shot.start || (layout.words.is_empty() && layout.glyphs.is_empty()) {
        return pose;
    }
    let words = &layout.words;
    if words.is_empty() {
        return pose;
    }
    let anchor = if shot.kind == ShotKind::Macro { macro_word(layout, shot) } else { -1 };
    let skip = if anchor >= 0 { Some(anchor as usize) } else { None };
    let mut order: Vec<usize> = (0..words.len()).collect();
    order.sort_by(|a, b| words[*a].t0.partial_cmp(&words[*b].t0).unwrap_or(std::cmp::Ordering::Equal));
    let times = checkpoints(shot, words);

    let mut shift = (0.0, 0.0);
    let mut still: Option<Pose> = None;
    for (position, at) in times.iter().enumerate() {
        if *at > time {
            break;
        }
        let checkpoint_input = PoseInput { time: *at, ..*input };
        let checkpoint_still = planned_pose(&PoseInput { motion: 0.0, ..checkpoint_input });
        // When the plan itself jumps (pull-back steps, push-in landing, word changes) the offset resets.
        if let Some(previous) = still {
            if checkpoint_still.x != previous.x
                || checkpoint_still.y != previous.y
                || checkpoint_still.distance != previous.distance
            {
                shift = (0.0, 0.0);
            }
        }
        still = Some(checkpoint_still);

        let Some(unit) = sung_unit_at(words, *at) else { continue };
        if Some(unit) == skip {
            continue;
        }
        let planned = planned_pose(&checkpoint_input);
        // Between checkpoints the pose may keep creeping in: check the segment end too.
        let next_checkpoint = times.get(position + 1).copied().unwrap_or(shot.end);
        let until = next_checkpoint.min(words[unit].t1.max(words[unit].t0 + MIN_SUNG)).min(shot.end) - 1e-3;
        let later = if until > *at { planned_pose(&PoseInput { time: until, ..*input }) } else { planned };
        if !outside(&shift_pose(&planned, shift.0, shift.1), &words[unit].rect, aspect)
            && !outside(&shift_pose(&later, shift.0, shift.1), &words[unit].rect, aspect)
        {
            continue;
        }
        let target = place_target(shot, &order, words, unit, &[planned, later], aspect);
        let mut need = fit_shift(&planned, &target, aspect, KEEP_IN);
        if outside(&shift_pose(&later, need.0, need.1), &words[unit].rect, aspect) {
            need = fit_shift(&later, &words[unit].rect, aspect, KEEP_IN);
        }
        let visible = 2.0 * planned.distance * (planned.fov * std::f64::consts::PI / 360.0).tan() * aspect.min(1.0);
        if ((need.0 - shift.0).powi(2) + (need.1 - shift.1).powi(2)).sqrt() < MIN_SHIFT * visible {
            continue;
        }
        shift = need;
    }
    shift_pose(&pose, shift.0, shift.1)
}

/// Static mode: one locked wide shot per line.
pub fn resolve_still_pose(layout: &Layout, aspect: f64) -> Pose {
    let whole = rect_focus(&layout.bounds);
    Pose { x: whole.x, y: whole.y, distance: fit_distance(whole, WIDE_MARGIN, aspect), roll: 0.0, fov: FOV }
}

const FLOOD_IN: f64 = 0.7;
const FLOOD_OUT: f64 = 0.9;

/// The transition flood amount at `time`: the outgoing half of the current cue's entry and the
/// incoming half of the next cue's.
pub fn transition_flood(program: &Program, cue_index: usize, time: f64) -> f64 {
    let mut flood = 0.0;
    let cue = &program.cues[cue_index];
    let since = time - cue.start;
    if since >= 0.0 && cue.transition == super::program::Transition::Flood && since < FLOOD_OUT {
        flood = 1.15 * (1.0 - ease_out_cubic(since / FLOOD_OUT));
    }
    if let Some(next) = program.cues.get(cue_index + 1) {
        let until = next.start - time;
        if next.transition == super::program::Transition::Flood && until < FLOOD_IN {
            flood = flood.max(1.15 * (1.0 - until / FLOOD_IN).powi(2));
        }
    }
    flood
}

/// How far a line's shadow has appeared (the pre-singing reveal).
pub fn reveal(cue: &super::program::Cue, time: f64) -> f64 {
    clamp01((time - cue.start) / 0.5 + if cue.line_index < 0 { 1.0 } else { 0.0 })
}

/// How far a sung line has melted away; lines followed closely cut instead.
pub fn melt(cue: &super::program::Cue, time: f64) -> f64 {
    if cue.line_index < 0 || cue.end - cue.sing_end < TAIL * 0.6 {
        return 0.0;
    }
    let from = (cue.sing_end + 0.3).max(cue.end - 1.5);
    clamp01((time - from) / (cue.end - from).max(0.05))
}

/// Re-export for callers that match shots to cues.
pub use super::program::find_shot as shot_at;
