// Pure automix transition planning: which join, where it starts, and how much tail it occupies.

use super::chooser::{CUT_LEAD_SEC, HEAD_BUDGET_SEC, KeyRelation, TransitionStyle, choose_transition_style};
use super::musical_time::{
    BEATS_PER_PHRASE, TempoRelation, align_entry, bar_grid, quantise_to_music, settled_bpm, snap_to_grid,
};
use super::profile::TrackProfile;

pub const AUTOMIX_MAX_OVERLAP_SEC: f64 = 25.0;
pub const AUTOMIX_MIN_OVERLAP_SEC: f64 = 0.8;
const AUTOMIX_MIN_CUT_ROOM_SEC: f64 = 0.15;
pub const AUTOMIX_DEFAULT_OVERLAP_SEC: f64 = 5.0;
const AUTOMIX_DEFAULT_OVERLAP_BEATS: f64 = BEATS_PER_PHRASE * 2.0;
const GRID_SNAP_BEATS: f64 = 1.0;
const SECTION_SNAP_SEC: f64 = 2.0;
const MAX_TRIMMED_TAIL_SEC: f64 = 10.0;
pub const ENTRY_MARGIN_SEC: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeparatedWindow {
    pub from: f64,
    pub to: f64,
}

/// The facts the planner needs about one side. Lyrics are already reduced to their trusted end.
#[derive(Debug, Clone, PartialEq)]
pub struct TransitionTrack {
    pub duration: f64,
    pub lyric_last_sung: Option<f64>,
    pub has_lyrics: bool,
    pub profile: Option<TrackProfile>,
    pub vocal_end: Option<f64>,
    pub separated: Option<SeparatedWindow>,
}

impl TransitionTrack {
    pub fn new(duration: f64, profile: Option<TrackProfile>) -> Self {
        Self { duration, lyric_last_sung: None, has_lyrics: false, profile, vocal_end: None, separated: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    HardCut,
    Fade,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TransitionPlan {
    pub kind: TransitionKind,
    pub style: TransitionStyle,
    pub relation: KeyRelation,
    pub tempo: TempoRelation,
    pub stretch: f64,
    pub tilt_db: [f64; 2],
    pub echo_throw: bool,
    pub out_start: f64,
    pub in_start: f64,
    pub overlap: f64,
    pub min_overlap: f64,
    pub reason: String,
    pub expansion: Option<f64>,
    /// Execution evidence copied from the profiles; not part of the browser plan's public contract.
    pub outgoing_bpm: Option<f64>,
    pub outgoing_beat_offset: Option<f64>,
    pub outgoing_downbeat_offset: Option<f64>,
    pub outgoing_beats_per_bar: u32,
    pub outgoing_tail_db: Option<f64>,
    pub incoming_head_db: Option<f64>,
    pub incoming_lead_in: Option<f64>,
    /// Separated head/tail windows for the stem gesture, armed ahead of the transition. None
    /// anywhere a blend falls back to the master crossfade, exactly as upstream does.
    pub stems: Option<crate::automix::stem_voice::StemWindowPair>,
}

fn beat_sec(bpm: Option<f64>) -> Option<f64> {
    bpm.filter(|bpm| bpm.is_finite() && *bpm > 0.0).map(|bpm| 60.0 / bpm)
}

/// The sounding end and the top of the decay, both measured backwards from the media end.
pub fn ends_of(track: &TransitionTrack) -> (f64, f64) {
    let profile = track.profile.as_ref().filter(|profile| !profile.partial);
    let back = |seconds: Option<f64>| {
        seconds
            .filter(|seconds| *seconds > 0.0)
            .map_or(track.duration, |seconds| track.duration - seconds.min(MAX_TRIMMED_TAIL_SEC))
    };
    (back(profile.and_then(|profile| profile.lead_out)), back(profile.and_then(|profile| profile.body_out)))
}

pub fn hard_cut(reason: impl Into<String>) -> TransitionPlan {
    TransitionPlan {
        kind: TransitionKind::HardCut,
        style: TransitionStyle::PlainBlend,
        relation: KeyRelation::Unknown,
        tempo: TempoRelation::Unknown,
        stretch: 1.0,
        tilt_db: [0.0, 0.0],
        echo_throw: false,
        out_start: 0.0,
        in_start: 0.0,
        overlap: 0.0,
        min_overlap: AUTOMIX_MIN_OVERLAP_SEC,
        reason: reason.into(),
        expansion: None,
        outgoing_bpm: None,
        outgoing_beat_offset: None,
        outgoing_downbeat_offset: None,
        outgoing_beats_per_bar: 4,
        outgoing_tail_db: None,
        incoming_head_db: None,
        incoming_lead_in: None,
        stems: None,
    }
}

fn round(seconds: f64) -> f64 {
    (seconds * 100.0).round() / 100.0
}

/// JS template-literal number formatting: integers print without a fraction.
fn js_num(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn style_reason_name(style: TransitionStyle) -> &'static str {
    match style {
        TransitionStyle::BeatCut => "beatCut",
        TransitionStyle::BassSwap => "bassSwap",
        TransitionStyle::TailRide => "tailRide",
        TransitionStyle::PlainBlend => "plainBlend",
    }
}

fn relation_reason_name(relation: KeyRelation) -> &'static str {
    match relation {
        KeyRelation::Compatible => "compatible",
        KeyRelation::Adjacent => "adjacent",
        KeyRelation::Neutral => "neutral",
        KeyRelation::Clashing => "clashing",
        KeyRelation::Unknown => "unknown",
    }
}

fn nearest_within(moments: &[f64], target: f64, tolerance: f64, usable: impl Fn(f64) -> bool) -> Option<f64> {
    let mut best = None;
    for &moment in moments {
        if (moment - target).abs() > tolerance || !usable(moment) {
            continue;
        }
        if best.is_none_or(|best: f64| (moment - target).abs() < (best - target).abs()) {
            best = Some(moment);
        }
    }
    best
}

fn bar_phase(grid: super::musical_time::Grid, seconds: f64) -> f64 {
    (grid.offset - seconds).rem_euclid(grid.period)
}

fn entry_grid(bpm: Option<f64>, beat_offset: Option<f64>) -> Option<super::musical_time::Grid> {
    // Upstream transitionPlanner.ts: `entryGrid(bpm, beatOffset) => barGrid(bpm, beatOffset, 1)` -
    // the beat grid itself, one line per beat. The measured downbeat and meter do NOT feed the
    // alignment walk; both sides compare grids measured the same way so their shared bias cancels.
    bar_grid(bpm, beat_offset, 1.0)
}

fn with_execution(mut plan: TransitionPlan, from: &TransitionTrack, to: &TransitionTrack) -> TransitionPlan {
    plan.outgoing_bpm = from.profile.as_ref().and_then(|profile| settled_bpm(profile.bpm, profile.outro_bpm));
    plan.outgoing_beat_offset = from.profile.as_ref().map(|profile| profile.beat_offset);
    plan.outgoing_downbeat_offset = from.profile.as_ref().and_then(|profile| profile.downbeat_offset);
    plan.outgoing_beats_per_bar = from.profile.as_ref().map_or(4, |profile| profile.beats_per_bar.max(1));
    plan.outgoing_tail_db = from.profile.as_ref().and_then(|profile| profile.tail_db);
    plan.incoming_head_db = to.profile.as_ref().map(|profile| profile.head_db);
    plan.incoming_lead_in = to.profile.as_ref().map(|profile| profile.lead_in);
    plan
}

/// Picks how long a song change should overlap and exactly where it belongs.
pub fn plan_transition(from: &TransitionTrack, to: &TransitionTrack, bpm: Option<f64>, at: f64) -> TransitionPlan {
    if !from.duration.is_finite() || from.duration <= 0.0 {
        return hard_cut("outgoing duration unknown, nothing to schedule a fade against");
    }
    let choice = choose_transition_style(from.profile.as_ref(), to.profile.as_ref());
    let (end, body) = ends_of(from);
    let left = (end - at).max(0.0);
    let trimmed = from.duration - end;
    let silence = if trimmed > 0.05 {
        format!(", skipped {}s of silence at the end", js_num(round(trimmed)))
    } else {
        String::new()
    };
    let decay = from.profile.as_ref().and_then(|profile| profile.body_out).unwrap_or(0.0);
    let clipped = if decay > MAX_TRIMMED_TAIL_SEC {
        format!(
            ", its last {}s is decay but only {}s of that may be trimmed",
            js_num(round(decay)),
            js_num(MAX_TRIMMED_TAIL_SEC)
        )
    } else {
        String::new()
    };

    if choice.style == TransitionStyle::BeatCut {
        let placeable = to.profile.as_ref().map_or(CUT_LEAD_SEC, |profile| profile.lead_in + HEAD_BUDGET_SEC);
        let room = CUT_LEAD_SEC.min(end / 4.0).min(placeable).min(left);
        if room < AUTOMIX_MIN_CUT_ROOM_SEC {
            return hard_cut(if (room - left).abs() < 1e-9 {
                format!("only {}s of the outgoing track left to cut in", js_num(round(left)))
            } else {
                format!("track too short to place a cut in ({}s)", js_num(round(end)))
            });
        }
        return with_execution(
            TransitionPlan {
                kind: TransitionKind::Fade,
                style: choice.style,
                relation: choice.relation,
                tempo: choice.tempo.relation,
                stretch: 1.0,
                tilt_db: [0.0, 0.0],
                echo_throw: choice.echo_throw,
                out_start: round(end - room),
                in_start: 0.0,
                overlap: round(room),
                min_overlap: AUTOMIX_MIN_CUT_ROOM_SEC,
                reason: format!("{} - {}{}", style_reason_name(choice.style), choice.reason, silence),
                expansion: None,
                outgoing_bpm: None,
                outgoing_beat_offset: None,
                outgoing_downbeat_offset: None,
                outgoing_beats_per_bar: 4,
                outgoing_tail_db: None,
                incoming_head_db: None,
                incoming_lead_in: None,
                stems: None,
            },
            from,
            to,
        );
    }

    let beat = beat_sec(bpm);
    let lyric_sung = from.lyric_last_sung;
    let last_sung = from.vocal_end.or(lyric_sung);
    let tail = last_sung.map(|last| (end - last).max(0.0));
    let intro = to.profile.as_ref().and_then(|profile| profile.section_start);
    let vouch_for = |window: Option<f64>| window.filter(|window| *window >= AUTOMIX_MIN_OVERLAP_SEC);
    let tail_room = vouch_for(tail);
    let intro_room = vouch_for(intro);
    let single_voice_room = if tail_room.is_none() && intro_room.is_none() {
        f64::INFINITY
    } else {
        tail_room.unwrap_or(0.0).max(intro_room.unwrap_or(0.0))
    };
    let entry_floor = MAX_TRIMMED_TAIL_SEC
        .min((to.profile.as_ref().map_or(0.0, |profile| profile.lead_in) - ENTRY_MARGIN_SEC).max(0.0));
    let gesture_room = if let (Some(outgoing), Some(incoming)) = (from.separated, to.separated) {
        (end - outgoing.from).min(incoming.to - entry_floor - beat.unwrap_or(0.0)).max(0.0)
    } else {
        f64::INFINITY
    };

    let wanted =
        beat.map_or(AUTOMIX_DEFAULT_OVERLAP_SEC, |beat| beat * AUTOMIX_DEFAULT_OVERLAP_BEATS) * choice.length_scale;
    let ceiling = AUTOMIX_MAX_OVERLAP_SEC.min(end / 4.0).min(single_voice_room).min(gesture_room).min(left);
    let overlap = quantise_to_music(wanted.min(ceiling), beat, ceiling);

    if overlap < AUTOMIX_MIN_OVERLAP_SEC {
        let bound = if (ceiling - left).abs() < 1e-12 {
            format!("only {}s of the outgoing track left", js_num(round(left)))
        } else if single_voice_room.is_finite() && single_voice_room <= end / 4.0 {
            if tail_room.is_some_and(|tail_room| (single_voice_room - tail_room).abs() < 1e-12) {
                format!("only {}s after the outgoing track stops singing", js_num(round(single_voice_room)))
            } else {
                format!("only {}s before the next track sings", js_num(round(single_voice_room)))
            }
        } else {
            format!("a {}s track leaves only {}s to fade across", js_num(round(end)), js_num(round(end / 4.0)))
        };
        return hard_cut(format!("no room to fade - {bound}"));
    }

    let latest = end - overlap;
    let anchor = latest.min(body.max(last_sung.unwrap_or(0.0)).max(at));
    let lowest = anchor.min(latest);
    let within_range = |value: f64| value >= lowest - 1e-6 && value <= latest + 1e-6;
    let boundary = from
        .profile
        .as_ref()
        .and_then(|profile| nearest_within(&profile.sections, anchor, SECTION_SNAP_SEC, within_range));
    let grid = entry_grid(bpm, from.profile.as_ref().map(|profile| profile.beat_offset));
    let snapped = snap_to_grid(boundary.unwrap_or(anchor), grid, beat.unwrap_or(0.0) * GRID_SNAP_BEATS);
    let out_start = if within_range(snapped) { snapped } else { boundary.unwrap_or(anchor) };
    let in_start = align_entry(
        entry_floor,
        entry_grid(to.profile.as_ref().and_then(|profile| profile.bpm), to.profile.as_ref().map(|profile| profile.beat_offset)),
        grid.map(|grid| bar_phase(grid, out_start) / choice.tempo.stretch),
    );

    // The reason is upstream's diagnostic string verbatim: every number the
    // planner computed, with its provenance, in the same clause order.
    let rode = latest - anchor;
    let fade_out = if rode > 0.05 {
        format!(", started {}s early to ride the fade-out", js_num(round(rode)))
    } else {
        String::new()
    };
    let placed = if boundary.is_some() {
        ", on a section edge"
    } else if (out_start - anchor).abs() > 0.01 {
        ", on a beat"
    } else {
        ""
    };
    let length = {
        let base = beat.map_or_else(|| "default".to_string(), |beat| format!("{} beats", js_num(round(overlap / beat))));
        let suffix = if overlap >= wanted - 0.05 {
            String::new()
        } else if ceiling < wanted - 0.05 {
            if (ceiling - left).abs() < 1e-12 {
                format!(", wanted {}s, capped by the {}s left of this track", js_num(round(wanted)), js_num(round(left)))
            } else {
                format!(", wanted {}s, capped by what the pair has room for ({}s)", js_num(round(wanted)), js_num(round(ceiling)))
            }
        } else {
            format!(", wanted {}s, rounded down to the grid", js_num(round(wanted)))
        };
        format!("{base}{suffix}")
    };
    let outro_missing = if from.has_lyrics { "nothing sung in the outgoing lyrics" } else { "no lyrics for the outgoing track" };
    let intro_missing = if to.profile.is_some() {
        "nothing measurable at the start of the incoming track"
    } else {
        "the incoming track was never analysed"
    };
    let window = match (tail, intro) {
        (None, _) => outro_missing.to_string(),
        (Some(_), None) => intro_missing.to_string(),
        (Some(tail), Some(intro)) => format!("outro {}s, intro {}s", js_num(round(tail)), js_num(round(intro))),
    };
    let key = if choice.relation == KeyRelation::Unknown {
        String::new()
    } else {
        format!(", {} keys", relation_reason_name(choice.relation))
    };
    let outgoing_tail = if from.profile.is_none() {
        ", outgoing never analysed"
    } else if from.profile.as_ref().is_some_and(|profile| profile.partial) {
        ", outgoing tail not analysed"
    } else {
        ""
    };
    let sung_from = if from.vocal_end.is_some() { "the vocal stem" } else { "the lyric file" };
    let sung_gap = if let (Some(vocal_end), Some(lyric)) = (from.vocal_end, lyric_sung) {
        if (vocal_end - lyric).abs() > 0.5 {
            format!(", the lyric file said {}s", js_num(round(lyric)))
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    let sung = last_sung.map_or_else(
        || ", nothing says where the singing stops".to_string(),
        |last| format!(", sung to {}s off {sung_from}{sung_gap}", js_num(round(last))),
    );
    let voices_gated = from.separated.is_some() && to.separated.is_some();
    let next_sings = intro.is_some_and(|intro| in_start + overlap > intro);
    let outgoing_sings = last_sung.is_some_and(|last| out_start < last);
    let sung_over = if voices_gated {
        ", both voices held by the gesture"
    } else if next_sings && outgoing_sings {
        ", BOTH tracks sing inside this blend"
    } else if next_sings {
        ", the next track sings over the outgoing instrumental"
    } else if outgoing_sings {
        ", the outgoing track sings over the next one's intro"
    } else {
        ""
    };
    let apart = ((choice.tempo.ratio - 1.0).abs() * 100.0).round();
    let bend = if (choice.tempo.stretch - 1.0).abs() > 1e-12 {
        format!(", outgoing bent {:.1}% onto the next tempo", (choice.tempo.stretch - 1.0) * 100.0)
    } else if choice.tempo.relation == TempoRelation::Drifting {
        format!(", tempos {}% apart, left to drift", js_num(apart))
    } else if choice.tempo.relation == TempoRelation::Far {
        format!(", tempos {}% apart, too far to overlap", js_num(apart))
    } else {
        String::new()
    };
    let entry = if in_start > 0.05 {
        format!(", entering the next track at {}s", js_num(round(in_start)))
    } else {
        String::new()
    };
    let reason = format!(
        "{} {}s {} - {} ({}{}{}{}{}{}{}{}{}{}{})",
        style_reason_name(choice.style),
        js_num(round(overlap)),
        length,
        choice.reason,
        window,
        sung_over,
        key,
        outgoing_tail,
        sung,
        silence,
        clipped,
        fade_out,
        placed,
        bend,
        entry,
    );

    with_execution(
        TransitionPlan {
            kind: TransitionKind::Fade,
            style: choice.style,
            relation: choice.relation,
            tempo: choice.tempo.relation,
            stretch: choice.tempo.stretch,
            tilt_db: choice.tilt_db,
            echo_throw: choice.echo_throw,
            out_start: round(out_start),
            in_start: round(in_start),
            overlap: round(overlap),
            min_overlap: AUTOMIX_MIN_OVERLAP_SEC,
            reason,
            expansion: None,
            outgoing_bpm: None,
            outgoing_beat_offset: None,
            outgoing_downbeat_offset: None,
            outgoing_beats_per_bar: 4,
            outgoing_tail_db: None,
            incoming_head_db: None,
            incoming_lead_in: None,
            stems: None,
        },
        from,
        to,
    )
}

/// Final gate at the instant the incoming deck starts: clamp to what is actually left.
pub fn resolve_overlap(plan: &TransitionPlan, remaining_sec: f64) -> f64 {
    if plan.kind != TransitionKind::Fade || !remaining_sec.is_finite() {
        return 0.0;
    }
    let overlap = plan.overlap.min(remaining_sec);
    if overlap >= plan.min_overlap { round(overlap) } else { 0.0 }
}

/// The fixed-length crossfade mode: predictable, blind to every musical measurement except silence.
pub fn plan_crossfade(from: &TransitionTrack, to: &TransitionTrack, seconds: f64, at: f64) -> TransitionPlan {
    if !from.duration.is_finite() || from.duration <= 0.0 {
        return hard_cut("outgoing duration unknown, nothing to schedule a fade against");
    }
    let (end, _) = ends_of(from);
    let in_start = (to.profile.as_ref().map_or(0.0, |profile| profile.lead_in) - ENTRY_MARGIN_SEC).max(0.0);
    let asked = if seconds.is_finite() {
        seconds.clamp(1.0, AUTOMIX_MAX_OVERLAP_SEC).round()
    } else {
        AUTOMIX_DEFAULT_OVERLAP_SEC
    };
    let incoming = if to.duration.is_finite() { (to.duration - in_start).max(0.0) } else { f64::INFINITY };
    let room = (end - at).max(0.0).min(incoming).min(end / 4.0);
    let overlap = asked.min(room);
    if overlap < AUTOMIX_MIN_OVERLAP_SEC {
        return hard_cut(format!("no room to crossfade - {:.2}s available", room.max(0.0)));
    }
    with_execution(
        TransitionPlan {
            kind: TransitionKind::Fade,
            style: TransitionStyle::PlainBlend,
            relation: KeyRelation::Unknown,
            tempo: TempoRelation::Unknown,
            stretch: 1.0,
            tilt_db: [0.0, 0.0],
            echo_throw: false,
            out_start: round(end - overlap),
            in_start: round(in_start),
            overlap: round(overlap),
            min_overlap: AUTOMIX_MIN_OVERLAP_SEC,
            reason: format!("crossfade {:.2}s", overlap),
            expansion: None,
            outgoing_bpm: None,
            outgoing_beat_offset: None,
            outgoing_downbeat_offset: None,
            outgoing_beats_per_bar: 4,
            outgoing_tail_db: None,
            incoming_head_db: None,
            incoming_lead_in: None,
            stems: None,
        },
        from,
        to,
    )
}

fn has_evidence(from: &TransitionTrack, to: &TransitionTrack, bpm: Option<f64>) -> bool {
    from.profile.is_some()
        || to.profile.is_some()
        || bpm.is_some_and(|bpm| bpm.is_finite() && bpm > 0.0)
        || from.has_lyrics
}

/// Picks the planner for the transition mode. Evidence-free automix deliberately becomes the plain planner.
pub fn plan_for_mode(
    automix_mode: bool,
    crossfade_seconds: f64,
    from: &TransitionTrack,
    to: &TransitionTrack,
    bpm: Option<f64>,
    at: f64,
    performance: bool,
) -> TransitionPlan {
    if !automix_mode {
        return plan_crossfade(from, to, crossfade_seconds, at);
    }
    if has_evidence(from, to, bpm) {
        let mut plan = plan_transition(from, to, bpm, at);
        if performance {
            // Strength only. WHERE the build goes needs the swap, which does not exist until the
            // stem handover is planned against real audio — the planner decides how hard and the
            // renderer lays it out, the same split `style` already has with shapeBlend.
            plan.expansion = Some(crate::automix::expansion::choose_expansion_intensity(
                from.profile.as_ref().and_then(|profile| profile.tail_db),
                to.profile.as_ref().map(|profile| profile.head_db),
                to.profile.as_ref().map(|profile| profile.starts_hot),
            ));
        }
        return plan;
    }
    let mut plan = plan_crossfade(from, to, AUTOMIX_DEFAULT_OVERLAP_SEC, at);
    plan.reason = format!("automix has no evidence here, {} instead", plan.reason);
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automix::profile::{KeyEstimate, TrackProfile};

    fn profile(duration: f64) -> TrackProfile {
        let mut profile = TrackProfile::unknown(duration);
        profile.partial = false;
        profile.loudness = -14.0;
        profile.head_db = -14.0;
        profile.bpm = Some(120.0);
        profile.outro_bpm = Some(120.0);
        profile.key = -1;
        profile.major = true;
        profile.key_confidence = 0.0;
        profile.intro_key = KeyEstimate { key: -1, major: true, confidence: 0.0 };
        profile.outro_key = Some(KeyEstimate { key: -1, major: true, confidence: 0.0 });
        profile
    }

    #[test]
    fn overlap_aims_at_the_sounding_end_not_the_file_end() {
        let mut out_profile = profile(100.0);
        out_profile.lead_out = Some(5.0);
        out_profile.ends_hot = Some(true);
        let from = TransitionTrack::new(100.0, Some(out_profile));
        let to = TransitionTrack::new(100.0, Some(profile(100.0)));
        let plan = plan_transition(&from, &to, Some(120.0), 0.0);
        assert_eq!(plan.kind, TransitionKind::Fade);
        assert!((plan.out_start + plan.overlap - 95.0).abs() < 0.051, "{plan:?}");
    }

    #[test]
    fn body_out_rides_a_produced_fade() {
        let mut out_profile = profile(100.0);
        out_profile.lead_out = Some(1.0);
        out_profile.body_out = Some(8.0);
        out_profile.ends_hot = Some(false);
        out_profile.outro_slope = Some(-2.0);
        let from = TransitionTrack::new(100.0, Some(out_profile));
        let mut in_profile = profile(100.0);
        in_profile.section_start = Some(12.0);
        in_profile.lead_in = 0.3;
        let to = TransitionTrack::new(100.0, Some(in_profile));
        let plan = plan_transition(&from, &to, Some(120.0), 0.0);
        assert_eq!(plan.style, TransitionStyle::BassSwap);
        assert!(plan.out_start <= 92.0 + 0.01, "{plan:?}");
    }

    #[test]
    fn fixed_crossfade_is_flush_with_the_file_end_and_unmoved_by_measurements() {
        let mut out_profile = profile(100.0);
        out_profile.lead_out = Some(0.0);
        out_profile.bpm = Some(80.0);
        let from = TransitionTrack::new(100.0, Some(out_profile));
        let mut in_profile = profile(100.0);
        in_profile.lead_in = 1.2;
        let to = TransitionTrack::new(100.0, Some(in_profile));
        let plan = plan_crossfade(&from, &to, 6.0, 0.0);
        assert_eq!(plan.style, TransitionStyle::PlainBlend);
        assert!((plan.out_start + plan.overlap - 100.0).abs() < 0.01);
        assert!((plan.in_start - 1.1).abs() < 0.01);
    }

    #[test]
    fn resolve_overlap_clamps_late_start_or_refuses_a_stub() {
        let mut plan = hard_cut("x");
        plan.kind = TransitionKind::Fade;
        plan.overlap = 5.0;
        plan.min_overlap = 0.8;
        assert_eq!(resolve_overlap(&plan, 3.0), 3.0);
        assert_eq!(resolve_overlap(&plan, 0.4), 0.0);
        assert_eq!(resolve_overlap(&plan, f64::NAN), 0.0);
    }

    fn bare(duration: f64) -> TransitionTrack {
        TransitionTrack::new(duration, None)
    }

    #[test]
    fn fixed_crossfade_is_capped_by_what_is_left_and_by_the_incoming_track() {
        let plan = plan_crossfade(&bare(200.0), &bare(200.0), 10.0, 197.0);
        assert_eq!(plan.kind, TransitionKind::Fade);
        assert!((plan.overlap - 3.0).abs() < 0.01, "{plan:?}");
        let plan = plan_crossfade(&bare(200.0), &bare(3.0), 10.0, 0.0);
        assert!((plan.overlap - 3.0).abs() < 0.01, "{plan:?}");
    }

    #[test]
    fn fixed_crossfade_cuts_when_even_a_stub_does_not_fit() {
        let plan = plan_crossfade(&bare(2.0), &bare(200.0), 10.0, 0.0);
        assert_eq!(plan.kind, TransitionKind::HardCut);
        assert_eq!(plan.overlap, 0.0);
    }

    #[test]
    fn evidence_free_automix_is_the_plain_five_second_crossfade() {
        let plan = plan_for_mode(true, 9.0, &bare(200.0), &bare(200.0), None, 0.0, false);
        assert_eq!(plan.style, TransitionStyle::PlainBlend);
        assert_eq!(plan.stretch, 1.0);
        assert!(!plan.echo_throw);
        assert!((plan.overlap - AUTOMIX_DEFAULT_OVERLAP_SEC).abs() < 0.01);
        assert!(plan.reason.contains("automix has no evidence here"), "{}", plan.reason);
    }

    #[test]
    fn a_live_tempo_counts_as_evidence_and_lengths_the_blend_in_beats() {
        let plan = plan_for_mode(true, 9.0, &bare(200.0), &bare(200.0), Some(90.0), 150.0, false);
        assert!(!plan.reason.contains("automix has no evidence"), "{}", plan.reason);
        assert!(plan.overlap > AUTOMIX_DEFAULT_OVERLAP_SEC, "{plan:?}");
    }

    #[test]
    fn lyrics_alone_count_as_evidence_like_the_original_lines_array() {
        let mut from = bare(200.0);
        from.has_lyrics = true;
        let plan = plan_for_mode(true, 9.0, &from, &bare(200.0), None, 0.0, false);
        assert!(!plan.reason.contains("automix has no evidence"), "{}", plan.reason);
    }
}

#[cfg(test)]
mod downbeat_tests {
    use super::*;

    #[test]
    fn execution_plan_carries_the_measured_downbeat_to_the_stem_gesture() {
        let mut profile = TrackProfile::unknown(100.0);
        profile.partial = false;
        profile.bpm = Some(120.0);
        profile.outro_bpm = Some(120.0);
        profile.beat_offset = 0.25;
        profile.downbeat_offset = Some(1.25);
        profile.beats_per_bar = 3;
        let from = TransitionTrack::new(100.0, Some(profile));
        let to = TransitionTrack::new(100.0, Some(TrackProfile::unknown(100.0)));
        let plan = plan_crossfade(&from, &to, 6.0, 0.0);
        assert_eq!(plan.outgoing_downbeat_offset, Some(1.25));
        assert_eq!(plan.outgoing_beats_per_bar, 3);
    }
}
