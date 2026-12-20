// crates/folia-player/src/automix/stem_gesture.rs
// Exact port of upstream stemGesture.ts: the round-eleven stem handover as arithmetic. Given the two
// windows' envelopes and a bar length it says when each stem changes hands and how the outgoing voice
// leaves. Every constant was settled by listening tests upstream; several are counter-intuitive and
// must not be "fixed" — the reasoning is summarised beside each one.

/// Cell length the envelopes are measured at. 50ms, as upstream.
pub const CELL_SEC: f64 = 0.05;
/// How far below the window's own median the outgoing voice must get for its exit to be a cut.
pub const REST_DB: f64 = -30.0;
/// How long the cut takes. Half a second reads as an edit; shorter reads as a dropout.
pub const CUT_SEC: f64 = 0.5;
/// The exit never starts at zero — the first moment of a window is where a splice lands.
const EXIT_FLOOR_SEC: f64 = 0.05;
/// Shortest a recede may be squeezed to before it stops being one.
const MIN_RECEDE_SEC: f64 = 1.0;
/// Quiet enough that a cut takes nothing with it.
const DEEP_REST_DB: f64 = -45.0;
/// Longest a cut may stretch to when the rest it lands in is only just quiet enough.
const SOFT_EXIT_SEC: f64 = 1.2;
/// Shortest a note has to be held before it counts as held rather than merely sung.
const SUSTAIN_MIN_SEC: f64 = 1.2;
/// How far a held note may wander from its own peak and still be the same note.
const SUSTAIN_FLAT_DB: f64 = 7.0;
/// How long a run of cells has to stay up before it counts as singing.
const SUSTAIN_CELLS: usize = 5;
/// How much past the last sounding cell the voice is called finished.
const VOCAL_TAIL_SEC: f64 = 0.3;
/// Where the drums change hands, as a fraction of the window.
const SWAP_TARGET: f64 = 0.42;
/// How much blend may be left after the low end has changed hands, in bars.
const MAX_TAIL_BARS: f64 = 2.0;
/// Room left after the last stem move so nothing is still changing as the window ends.
const TAIL_GUARD_SEC: f64 = 0.3;
/// How fast a stem changes hands once its moment comes. A swap, not a fade.
const SWAP_EDGE_SEC: f64 = 0.006;
/// Points per second in a scheduled curve. 200 is well inside a millisecond of the ideal shape.
const CURVE_RATE: f64 = 200.0;
/// Where the outgoing `other` stem's high-pass starts and ends, in Hz.
pub const OTHER_SWEEP_HZ: [f32; 2] = [25.0, 2200.0];
/// The fraction of the window the sweep runs over. Ends before the stem's own fade does.
pub const OTHER_SWEEP_END: f64 = 0.92;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VocalExitKind {
    Rest,
    Recede,
    Release,
}

#[derive(Debug, Clone, Copy)]
pub struct VocalExit {
    /// Seconds into the window where the outgoing voice starts leaving.
    pub from: f64,
    /// Seconds into the window where it is gone.
    pub to: f64,
    /// Which branch fired.
    pub kind: VocalExitKind,
    /// How loud the quietest reachable half-second was, in dB below the window's median.
    pub loud_db: f64,
    /// The held note the voice is on as it leaves, if it is on one.
    pub held: Option<VocalSustain>,
}

#[derive(Debug, Clone, Copy)]
pub struct VocalSustain {
    /// Seconds into the window where the note is first held.
    pub from: f64,
    /// Where it lets go — the first moment it has fallen out of its own band.
    pub to: f64,
    /// How far the note sits above the mix's median level, in dB.
    pub hold_db: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct StemHandover {
    /// Seconds into the window where drums change hands.
    pub swap: f64,
    /// Where the bass follows, one bar later.
    pub bass_at: f64,
    /// Where the incoming voice arrives.
    pub vocal_in: f64,
    /// Where the choreography alone would have put it.
    pub due_at: f64,
    pub exit: VocalExit,
}

/// Per-cell RMS of one stem over a window. Mono-summed: a voice panned off centre is not quieter.
pub fn envelope_of(channels: &[&[f32]], sample_rate: u32, cell_sec: f64) -> Vec<f32> {
    let cell = (cell_sec * f64::from(sample_rate)).round().max(1.0) as usize;
    let length = channels.first().map_or(0, |channel| channel.len());
    let cells = length / cell;
    let count = channels.len().max(1) as f64;
    let mut out = vec![0.0_f32; cells];
    for (c, slot) in out.iter_mut().enumerate() {
        let mut sum = 0.0_f64;
        for i in c * cell..(c + 1) * cell {
            let mut frame = 0.0_f64;
            for channel in channels {
                frame += f64::from(channel[i]);
            }
            let mean = frame / count;
            sum += mean * mean;
        }
        *slot = (sum / cell as f64).sqrt() as f32;
    }
    out
}

fn median(values: &[f32]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted: Vec<f64> = values.iter().map(|v| f64::from(*v)).collect();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let middle = sorted.len() / 2;
    if sorted.len() % 2 == 1 { sorted[middle] } else { (sorted[middle - 1] + sorted[middle]) / 2.0 }
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.max(1e-12).log10()
}

/// The last note the outgoing voice HOLDS inside the window, or null if it never holds one.
pub fn find_sustain(vocals: &[f32], mix: &[f32], cell_sec: f64) -> Option<VocalSustain> {
    let reference = median(mix).max(1e-12);
    let floor = reference * 10_f64.powf(REST_DB / 20.0);
    let band = 10_f64.powf(-SUSTAIN_FLAT_DB / 20.0);
    let need = (SUSTAIN_MIN_SEC / cell_sec).round().max(1.0) as usize;

    let mut held: Option<VocalSustain> = None;
    let mut start: i64 = -1;
    let mut peak = 0.0_f64;
    // One past the end, so a note still ringing as the window closes is closed by the loop rather
    // than dropped — that case is the whole point.
    for cell in 0..=vocals.len() {
        let level = if cell < vocals.len() { f64::from(vocals[cell]) } else { 0.0 };
        if start >= 0 && level > floor && level >= peak * band {
            if level > peak {
                peak = level;
            }
            continue;
        }
        if start >= 0 && cell as i64 - start >= need as i64 {
            held = Some(VocalSustain {
                from: start as f64 * cell_sec,
                to: cell as f64 * cell_sec,
                hold_db: db(peak / reference),
            });
        }
        start = if level > floor { cell as i64 } else { -1 };
        peak = level;
    }
    held
}

/// How the outgoing voice leaves: cut it in a rest, otherwise let it recede.
pub fn plan_vocal_exit(
    vocals: &[f32],
    mix: &[f32],
    hard_end: f64,
    recede_from: f64,
    cell_sec: f64,
    may_ride: bool,
) -> VocalExit {
    let reference = median(mix);
    let span = (CUT_SEC / cell_sec).round().max(1.0) as usize;
    // The LOUDEST the voice gets anywhere in the half second, not its average: a cut is only
    // painless if nothing is being cut off, and an average hides a syllable inside a pause.
    let loud_at = |cell: usize| -> f64 {
        let mut peak = 0.0_f64;
        for c in cell..cell + span {
            peak = peak.max(f64::from(vocals.get(c).copied().unwrap_or(0.0)));
        }
        db(peak / reference.max(1e-12))
    };

    // From `recedeFrom`, never earlier: on a long window the quietest half-second anywhere is barely
    // correlated with when the voice may leave. And of the moments that pass the threshold, the LAST
    // rather than the quietest — every moment under REST_DB is equally painless as an edit, and what
    // separates them is how much singing the choice keeps.
    let first_cell = (recede_from / cell_sec).round() as usize;
    let last_cell = ((hard_end - CUT_SEC) / cell_sec).floor().max(0.0) as usize;
    let mut last: (i64, f64) = (-1, f64::INFINITY);
    let mut quietest: (usize, f64) = (first_cell, f64::INFINITY);
    for cell in first_cell..=last_cell {
        let value = loud_at(cell);
        if value < quietest.1 {
            quietest = (cell, value);
        }
        if value <= REST_DB {
            last = (cell as i64, value);
        }
    }
    if !quietest.1.is_finite() {
        quietest = (first_cell, loud_at(first_cell));
    }
    let best = if last.0 >= 0 { (last.0 as usize, last.1) } else { quietest };
    let at = best.0 as f64 * cell_sec;

    // Cut speed graded by how quiet the moment actually is: deep silence keeps the half second the
    // listening rounds were scored on; a marginal rest gets up to a second and a bit.
    let softness = ((best.1 - DEEP_REST_DB) / (REST_DB - DEEP_REST_DB)).clamp(0.0, 1.0);
    let exit_sec = CUT_SEC + softness * (SOFT_EXIT_SEC - CUT_SEC);

    let held = find_sustain(vocals, mix, cell_sec);

    // A note still sounding at the deadline is ridden to its release instead of faded across. The
    // note has to be sounding at the deadline, and it has to release inside the window — one cell
    // of margin, because an unreleased note closes exactly at the window's end.
    let window_sec = vocals.len() as f64 * cell_sec;
    let ridable =
        may_ride && held.is_some_and(|h| h.from <= hard_end && h.to > hard_end && h.to <= window_sec - cell_sec);
    if ridable && let Some(h) = held {
        return VocalExit {
            from: h.to,
            to: (h.to + CUT_SEC).min(window_sec),
            kind: VocalExitKind::Release,
            loud_db: best.1,
            held,
        };
    }

    if last.0 >= 0 {
        VocalExit { from: at, to: (at + exit_sec).min(hard_end), kind: VocalExitKind::Rest, loud_db: best.1, held }
    } else {
        // Nowhere quiet to hide, so the voice recedes instead. A fade needs somewhere to hide;
        // where there is none, the ear forgives a decision but not a drift.
        VocalExit { from: recede_from, to: hard_end, kind: VocalExitKind::Recede, loud_db: best.1, held }
    }
}

/// The last moment the outgoing track is still singing, in seconds from the window's start.
/// None when it never sings inside the window at all — a bound, not a time.
pub fn last_vocal_moment(vocals: &[f32], mix: &[f32], cell_sec: f64) -> Option<f64> {
    let floor = median(mix) * 10_f64.powf(REST_DB / 20.0);
    // Walked backwards, so the first qualifying run found is the LAST one in the window.
    let mut run = 0_usize;
    let mut edge: i64 = -1;
    for cell in (0..vocals.len()).rev() {
        if f64::from(vocals[cell]) <= floor {
            run = 0;
            continue;
        }
        if run == 0 {
            edge = cell as i64;
        }
        run += 1;
        if run >= SUSTAIN_CELLS {
            return Some((edge + 1) as f64 * cell_sec + VOCAL_TAIL_SEC);
        }
    }
    None
}

/// Whether the INCOMING track sings anywhere inside the window. `reference` is the mix envelope of
/// the WHOLE separated head, not this window — an intro-only window's own median drags the floor
/// down until leakage clears it. A positive means nothing; a negative is usable.
pub fn sings_in_window(vocals: &[f32], reference: &[f32]) -> bool {
    let floor = median(reference) * 10_f64.powf(REST_DB / 20.0);
    let mut run = 0_usize;
    for &cell in vocals {
        if f64::from(cell) <= floor {
            run = 0;
            continue;
        }
        run += 1;
        if run >= SUSTAIN_CELLS {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Copy, Default)]
pub struct IncomingHints {
    /// The two keys are known to clash — a semitone or a tritone apart.
    pub keys_clash: bool,
    /// Whether the incoming track sings at all inside this window. None means "assume it does".
    pub sings: Option<bool>,
}

/// When each stem changes hands across one window. Drums swap first and near-instantly, bass
/// follows a bar later, and the incoming voice arrives a bar after the drums.
#[allow(clippy::too_many_arguments)]
pub fn plan_stem_handover(
    window_sec: f64,
    outgoing_bar_sec: Option<f64>,
    incoming_bar_sec: Option<f64>,
    downbeats: &[f64],
    vocals: &[f32],
    mix: &[f32],
    incoming: &IncomingHints,
    cell_sec: f64,
) -> StemHandover {
    let bar = match outgoing_bar_sec {
        Some(bar) if bar > 0.0 => bar,
        _ => window_sec / 4.0,
    };
    // The fraction, unless it would leave more than MAX_TAIL_BARS behind the handover — then the
    // handover moves back towards the end until it does not.
    let target = (SWAP_TARGET * window_sec).max(window_sec - (1.0 + MAX_TAIL_BARS) * bar);
    // A bar line if one is in reach, because a handover on the count reads as an edit.
    let swap = downbeats
        .iter()
        .copied()
        .filter(|at| *at >= 1.0 && *at <= window_sec - 1.5)
        .reduce(|best, at| if (at - target).abs() < (best - target).abs() { at } else { best })
        .unwrap_or(target);
    let bass_at = (swap + bar).min(window_sec - TAIL_GUARD_SEC);
    let in_bar = match incoming_bar_sec {
        Some(bar) if bar > 0.0 => bar,
        _ => bar,
    };
    // When the incoming track does not sing inside this window at all there is no entry to be due:
    // the entry goes to the end of the window and every deadline dissolves with it.
    let no_one_waiting = incoming.sings == Some(false);
    let entry = if no_one_waiting { window_sec } else { (window_sec - 0.6).min(swap + in_bar) };
    let hard_end = if no_one_waiting { window_sec } else { (entry + CUT_SEC).min(window_sec - 0.4) };

    // Where a recede starts: at the drum swap in the ordinary case, because before it the outgoing
    // voice is the only voice in the room. Floored so it stays a fade; where nobody is waiting the
    // floor degenerates to a short fade at the window's edge.
    let recede_floor = if no_one_waiting { CUT_SEC } else { MIN_RECEDE_SEC };
    let hold_until = if no_one_waiting { hard_end - recede_floor } else { swap };
    let recede_from = EXIT_FLOOR_SEC.max(hold_until.min(hard_end - recede_floor));
    let exit = plan_vocal_exit(vocals, mix, hard_end, recede_from, cell_sec, !incoming.keys_clash);

    // When the outgoing voice rides a note out, the incoming voice waits for the note — one of its
    // own bars before the release. `max`, so this only ever delays the entry.
    let vocal_in =
        if exit.kind == VocalExitKind::Release { entry.max((exit.from - in_bar).min(window_sec - 0.6)) } else { entry };

    StemHandover { swap, bass_at, vocal_in, due_at: entry, exit }
}

/// Equal-power rise from 0 to 1 across [from, to], evaluated at `at`.
pub fn rise(from: f64, to: f64, at: f64) -> f64 {
    if at <= from {
        return 0.0;
    }
    if at >= to {
        return 1.0;
    }
    (((at - from) / (to - from)) * std::f64::consts::FRAC_PI_2).sin()
}

/// The falling shape, deliberately NOT the equal-power complement of `rise`: cos(rise*pi/2).
/// The two together dip 1.6 dB at their midpoint — part of what was heard in the listening rounds,
/// and the crossings it is used for are six milliseconds long.
pub fn fall(from: f64, to: f64, at: f64) -> f64 {
    (rise(from, to, at) * std::f64::consts::FRAC_PI_2).cos()
}

/// Samples a shape into the curve the renderer wants.
pub fn curve_of(seconds: f64, shape: impl Fn(f64) -> f64) -> Vec<f32> {
    let points = (seconds * CURVE_RATE).ceil().max(2.0) as usize;
    let mut out = vec![0.0_f32; points];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = shape((i as f64 / (points - 1) as f64) * seconds) as f32;
    }
    out
}

/// Per-stem gain curves across the window. Index order matches the stem order: vocals, drums, bass, other.
pub struct StemCurves {
    pub window_sec: f64,
    pub curves: [Vec<f32>; 4],
}

/// The gain curve each stem of the outgoing deck follows across the window.
pub fn outgoing_curves(window_sec: f64, plan: &StemHandover) -> StemCurves {
    StemCurves {
        window_sec,
        curves: [
            curve_of(window_sec, |at| fall(plan.exit.from, plan.exit.to, at)),
            curve_of(window_sec, |at| fall(plan.swap, plan.swap + SWAP_EDGE_SEC, at)),
            curve_of(window_sec, |at| fall(plan.bass_at, plan.bass_at + SWAP_EDGE_SEC, at)),
            // The pad bed neither swaps nor cuts: it is thinned from below by the sweep as it goes,
            // and its own fade rides the last 8% of the window.
            curve_of(window_sec, |at| fall(window_sec * 0.92, window_sec, at)),
        ],
    }
}

/// And the incoming deck's. Deliberately not the mirror image.
pub fn incoming_curves(window_sec: f64, plan: &StemHandover) -> StemCurves {
    StemCurves {
        window_sec,
        curves: [
            curve_of(window_sec, |at| rise(plan.vocal_in, plan.vocal_in + CUT_SEC, at)),
            curve_of(window_sec, |at| rise(plan.swap, plan.swap + SWAP_EDGE_SEC, at)),
            curve_of(window_sec, |at| rise(plan.bass_at, plan.bass_at + SWAP_EDGE_SEC, at)),
            // Arrives before its own drums, so the incoming track is already present as atmosphere
            // when the beat changes hands.
            curve_of(window_sec, |at| rise((plan.swap - 1.2).max(0.0), plan.swap, at)),
        ],
    }
}

/// Reads a stem curve at a position in seconds, with linear interpolation between the 200Hz points.
pub fn curve_at(curves: &StemCurves, stem: usize, at_sec: f64) -> f32 {
    let curve = &curves.curves[stem];
    if curve.is_empty() {
        return 0.0;
    }
    let span = curves.window_sec.max(f64::EPSILON);
    let x = (at_sec / span).clamp(0.0, 1.0) * (curve.len() - 1) as f64;
    let index = x.floor() as usize;
    let frac = (x - index as f64) as f32;
    let a = curve[index.min(curve.len() - 1)];
    let b = curve[(index + 1).min(curve.len() - 1)];
    a + (b - a) * frac
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constant_envelope(cells: usize, level: f32) -> Vec<f32> {
        vec![level; cells]
    }

    #[test]
    fn rise_and_fall_shapes() {
        assert_eq!(rise(1.0, 3.0, 0.5), 0.0);
        assert_eq!(rise(1.0, 3.0, 3.5), 1.0);
        let mid = rise(1.0, 3.0, 2.0);
        assert!((mid - std::f64::consts::FRAC_PI_4.sin()).abs() < 1e-9);
        // fall is cos(rise*pi/2): 1 at start, 0 at end.
        assert!((fall(1.0, 3.0, 0.5) - 1.0).abs() < 1e-9);
        assert!(fall(1.0, 3.0, 3.5).abs() < 1e-9);
    }

    #[test]
    fn finds_sustain_in_held_note() {
        // 10s window at 50ms cells: 200 cells. Singing at 0.5 for cells 20..100, then quiet.
        let mut vocals = constant_envelope(200, 0.001);
        for cell in vocals.iter_mut().take(100).skip(20) {
            *cell = 0.5;
        }
        let mix = constant_envelope(200, 0.5);
        let held = find_sustain(&vocals, &mix, CELL_SEC);
        let held = held.expect("a 4-second held note above the floor is a sustain");
        assert!((held.from - 1.0).abs() < 0.1, "from={}", held.from);
        assert!((held.to - 5.0).abs() < 0.1, "to={}", held.to);
    }

    #[test]
    fn no_sustain_in_brief_syllables() {
        let mut vocals = constant_envelope(200, 0.001);
        for cell in vocals.iter_mut().take(24).skip(20) {
            *cell = 0.5;
        }
        let mix = constant_envelope(200, 0.5);
        assert!(find_sustain(&vocals, &mix, CELL_SEC).is_none());
    }

    #[test]
    fn exit_cuts_in_last_painless_rest() {
        // Voice sings throughout except rests at cells 40-60 and 120-140; the later one must win.
        let mut vocals = constant_envelope(200, 0.4);
        for cell in vocals.iter_mut().take(61).skip(40) {
            *cell = 0.0;
        }
        for cell in vocals.iter_mut().take(141).skip(120) {
            *cell = 0.0;
        }
        let mix = constant_envelope(200, 0.4);
        let exit = plan_vocal_exit(&vocals, &mix, 9.0, 0.05, CELL_SEC, true);
        assert_eq!(exit.kind, VocalExitKind::Rest);
        // The rest spans cells 120-140 (6.0-7.0s); the cut needs 10 quiet cells, so the LAST
        // painless placement starts at cell 131 = 6.55s — and last is what the search keeps.
        assert!((exit.from - 6.55).abs() < 0.05, "from={} should land in the later rest", exit.from);
    }

    #[test]
    fn exit_recedes_when_no_rest() {
        let vocals = constant_envelope(200, 0.4);
        let mix = constant_envelope(200, 0.4);
        let exit = plan_vocal_exit(&vocals, &mix, 8.0, 2.0, CELL_SEC, true);
        assert_eq!(exit.kind, VocalExitKind::Recede);
        assert!((exit.from - 2.0).abs() < 1e-9);
        assert!((exit.to - 8.0).abs() < 1e-9);
    }

    #[test]
    fn exit_rides_release_when_note_held_at_deadline() {
        // Voice quiet everywhere except a long held note spanning the deadline.
        let mut vocals = constant_envelope(200, 0.0);
        for cell in vocals.iter_mut().take(190).skip(100) {
            *cell = 0.5;
        }
        let mix = constant_envelope(200, 0.5);
        let exit = plan_vocal_exit(&vocals, &mix, 7.0, 0.05, CELL_SEC, true);
        assert_eq!(exit.kind, VocalExitKind::Release, "kind={:?}", exit.kind);
        assert!((exit.from - 9.5).abs() < 0.15, "from={}", exit.from);
    }

    #[test]
    fn no_ride_when_keys_clash() {
        let mut vocals = constant_envelope(200, 0.0);
        for cell in vocals.iter_mut().take(190).skip(100) {
            *cell = 0.5;
        }
        let mix = constant_envelope(200, 0.5);
        let exit = plan_vocal_exit(&vocals, &mix, 7.0, 0.05, CELL_SEC, false);
        assert_ne!(exit.kind, VocalExitKind::Release);
    }

    #[test]
    fn sings_in_window_requires_run() {
        let reference = constant_envelope(600, 0.5);
        let quiet = constant_envelope(200, 0.0001);
        assert!(!sings_in_window(&quiet, &reference));
        let mut brief = constant_envelope(200, 0.0001);
        brief[50] = 0.5; // one loud cell is leakage, not singing
        assert!(!sings_in_window(&brief, &reference));
        let mut sung = constant_envelope(200, 0.0001);
        for cell in sung.iter_mut().take(56).skip(50) {
            *cell = 0.4;
        }
        assert!(sings_in_window(&sung, &reference));
    }

    #[test]
    fn handover_places_swap_near_target() {
        let vocals = constant_envelope(200, 0.0);
        let mix = constant_envelope(200, 0.4);
        let downbeats: Vec<f64> = (1..9).map(|i| f64::from(i)).collect();
        let plan = plan_stem_handover(
            10.0,
            Some(2.0),
            Some(2.0),
            &downbeats,
            &vocals,
            &mix,
            &IncomingHints { keys_clash: false, sings: None },
            CELL_SEC,
        );
        // Target is 4.2s; nearest reachable downbeat is 4.0.
        assert!((plan.swap - 4.0).abs() < 1e-9, "swap={}", plan.swap);
        assert!((plan.bass_at - 6.0).abs() < 1e-9, "bass one bar later: {}", plan.bass_at);
        assert!(plan.vocal_in >= plan.due_at);
    }

    #[test]
    fn handover_without_incoming_voice_drops_deadline() {
        let vocals = constant_envelope(200, 0.4);
        let mix = constant_envelope(200, 0.4);
        let plan = plan_stem_handover(
            10.0,
            Some(2.0),
            Some(2.0),
            &[],
            &vocals,
            &mix,
            &IncomingHints { keys_clash: false, sings: Some(false) },
            CELL_SEC,
        );
        assert!((plan.vocal_in - 10.0).abs() < 1e-9, "entry at window end: {}", plan.vocal_in);
    }

    #[test]
    fn curves_have_expected_shape() {
        let vocals = constant_envelope(200, 0.0);
        let mix = constant_envelope(200, 0.4);
        let handover = plan_stem_handover(
            10.0,
            Some(2.0),
            Some(2.0),
            &[],
            &vocals,
            &mix,
            &IncomingHints { keys_clash: false, sings: None },
            CELL_SEC,
        );
        let out = outgoing_curves(10.0, &handover);
        let inc = incoming_curves(10.0, &handover);
        // Outgoing drums are full before the swap and silent well after it.
        assert!((curve_at(&out, 1, handover.swap - 0.5) - 1.0).abs() < 0.01);
        assert!(curve_at(&out, 1, handover.swap + 0.5).abs() < 0.01);
        // Incoming drums mirror that.
        assert!(curve_at(&inc, 1, handover.swap - 0.5).abs() < 0.01);
        assert!((curve_at(&inc, 1, handover.swap + 0.5) - 1.0).abs() < 0.01);
        // Incoming other is already present before the drums arrive.
        assert!(curve_at(&inc, 3, handover.swap - 0.3) > 0.5);
    }

    #[test]
    fn envelope_measures_mono_summed_rms() {
        let rate = 1000_u32;
        let left = vec![0.5_f32; 1000];
        let right = vec![0.5_f32; 1000];
        let envelope = envelope_of(&[&left, &right], rate, 0.05);
        assert_eq!(envelope.len(), 20);
        assert!((envelope[0] - 0.5).abs() < 1e-3, "mono sum of two 0.5 channels is 0.5: {}", envelope[0]);
    }
}
