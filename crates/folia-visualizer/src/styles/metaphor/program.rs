//! The shot list (`metaphorProgram.ts`): the whole song compiled into abutting cues — one per sung
//! line, interludes between them — each cut into hard-cut shots. Cut points snap to word onsets;
//! everything is deterministic per song seed. Composition kinds live in `layout.rs`.

use folia_core::Line;

use super::Rng;
use super::layout::Composition;

/// Lyrics appear this long before the singing starts, as a halftone shadow first.
pub const PREROLL: f64 = 0.6;
/// How long a finished line stays while melting away, ceded when the next line follows closely.
pub const TAIL: f64 = 2.0;
const INTERLUDE_MIN: f64 = 2.4;
const MIN_SHOT: f64 = 0.6;
const MIN_CUE: f64 = 0.15;
const LOOP_SECONDS: f64 = 48.0;
/// Long interludes are cut into segments of about this length, each its own cue.
const INTERLUDE_SEGMENT: f64 = 24.0;
const INTERLUDE_SPLIT: f64 = 36.0;
/// Endless interludes cut this far ahead, followed by one looping cue.
const INTERLUDE_HORIZON: f64 = 720.0;
/// Onsets closer than this (duets, simultaneous harmonies): only the first line gets its picture.
const SAME_ONSET: f64 = 0.3;
const SCREEN_ANGLES: [f64; 4] = [0.26, 0.52, 0.79, 1.31];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShotKind {
    Wide,
    Close,
    Follow,
    Macro,
    Dutch,
    Void,
    Pullback,
    Pushin,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Transition {
    Cut,
    Flood,
    Smash,
}

#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub start: f64,
    pub end: f64,
    pub kind: ShotKind,
    /// Roll around the view axis, radians.
    pub roll: f64,
    /// Target offset from the frame center, in units of the frame height.
    pub offset_x: f64,
    pub offset_y: f64,
    /// Paper and ink swapped.
    pub invert: bool,
    /// This shot's halftone screen angle, radians.
    pub screen_angle: f64,
    /// 0..1, the shot's own randomness (grain and drift phases).
    pub seed: f64,
}

#[derive(Clone, Debug)]
pub struct Cue {
    /// Index into the song's lines; -1 for interludes.
    pub line_index: i32,
    pub start: f64,
    pub end: f64,
    pub sing_start: f64,
    pub sing_end: f64,
    pub composition: Composition,
    pub shots: Vec<Shot>,
    /// The transition into this cue.
    pub transition: Transition,
    pub chorus: bool,
    /// Text over an interlude (the opening title card); empty when none.
    pub text: String,
    /// The shot loop length for the final endless cue; 0 when not looping.
    pub loop_seconds: f64,
}

pub struct Program {
    pub cues: Vec<Cue>,
}

pub struct Options<'a> {
    pub seed: &'a str,
    pub title: &'a str,
    pub cut_pace: f64,
    pub negative: bool,
    pub transitions: bool,
    /// 0 calm, 1 normal, 2 chaotic.
    pub intensity: u8,
}

fn intensity_pace(intensity: u8) -> f64 {
    match intensity {
        0 => 0.75,
        2 => 1.3,
        _ => 1.0,
    }
}

type Weights = [(ShotKind, f64); 5];

const FIRST_SHOT: Weights = [
    (ShotKind::Wide, 3.0),
    (ShotKind::Close, 2.0),
    (ShotKind::Dutch, 1.5),
    (ShotKind::Void, 0.8),
    (ShotKind::Follow, 1.5),
];

fn middle_shot() -> Vec<(ShotKind, f64)> {
    vec![
        (ShotKind::Close, 3.0),
        (ShotKind::Follow, 2.0),
        (ShotKind::Macro, 2.0),
        (ShotKind::Dutch, 1.5),
        (ShotKind::Wide, 1.0),
        (ShotKind::Void, 0.6),
    ]
}

fn interlude_shot() -> Vec<(ShotKind, f64)> {
    vec![
        (ShotKind::Void, 3.0),
        (ShotKind::Macro, 2.0),
        (ShotKind::Pullback, 1.5),
        (ShotKind::Wide, 1.5),
        (ShotKind::Dutch, 1.0),
    ]
}

fn pick(rng: &mut Rng, weights: &[(ShotKind, f64)], avoid: Option<ShotKind>) -> ShotKind {
    let entries: Vec<(ShotKind, f64)> =
        weights.iter().copied().filter(|(kind, weight)| *weight > 0.0 && Some(*kind) != avoid).collect();
    let pool = if entries.is_empty() { weights.to_vec() } else { entries };
    let total: f64 = pool.iter().map(|(_, weight)| weight).sum();
    let mut roll = rng.next() * total;
    for (kind, weight) in &pool {
        roll -= weight;
        if roll <= 0.0 {
            return *kind;
        }
    }
    pool.last().unwrap().0
}

fn span(rng: &mut Rng, min: f64, max: f64) -> f64 {
    min + rng.next() * (max - min)
}

fn sign(rng: &mut Rng) -> f64 {
    if rng.next() < 0.5 { -1.0 } else { 1.0 }
}

/// A shot's angle and offset; each kind has its own ranges.
fn shot_pose(kind: ShotKind, rng: &mut Rng) -> (f64, f64, f64) {
    match kind {
        ShotKind::Wide => (span(rng, -0.05, 0.05), 0.0, 0.0),
        ShotKind::Close => (span(rng, -0.07, 0.07), span(rng, -0.08, 0.08), span(rng, -0.05, 0.05)),
        ShotKind::Follow => (span(rng, -0.03, 0.03), 0.0, 0.0),
        ShotKind::Macro => (sign(rng) * span(rng, 0.25, 0.6), span(rng, -0.12, 0.12), span(rng, -0.12, 0.12)),
        ShotKind::Dutch => (sign(rng) * span(rng, 0.2, 0.4), span(rng, -0.1, 0.1), 0.0),
        ShotKind::Void => (span(rng, -0.04, 0.04), sign(rng) * span(rng, 0.18, 0.3), sign(rng) * span(rng, 0.1, 0.22)),
        ShotKind::Pullback => (span(rng, -0.1, 0.1), 0.0, 0.0),
        ShotKind::Pushin => (span(rng, -0.12, 0.12), 0.0, 0.0),
    }
}

struct ShotContext {
    rng: Rng,
    negative: bool,
    chorus: bool,
    /// How many inverted shots in a row so far: never three.
    inverted: u32,
    last_kind: Option<ShotKind>,
    last_angle: f64,
}

impl ShotContext {
    fn make_shot(&mut self, start: f64, end: f64, kind: ShotKind) -> Shot {
        let chance = if self.negative { if self.chorus { 0.34 } else { 0.2 } } else { 0.0 };
        // Draw first, decide after: toggling inversion never shifts the stream.
        let roll = self.rng.next();
        let invert = self.inverted < 2 && roll < chance;
        self.inverted = if invert { self.inverted + 1 } else { 0 };
        self.last_kind = Some(kind);
        let mut angle = SCREEN_ANGLES[(self.rng.next() * SCREEN_ANGLES.len() as f64) as usize % SCREEN_ANGLES.len()];
        if angle == self.last_angle {
            let index = SCREEN_ANGLES.iter().position(|entry| *entry == angle).unwrap_or(0);
            angle = SCREEN_ANGLES[(index + 1) % SCREEN_ANGLES.len()];
        }
        self.last_angle = angle;
        let (roll, offset_x, offset_y) = shot_pose(kind, &mut self.rng);
        Shot { start, end, kind, roll, offset_x, offset_y, invert, screen_angle: angle, seed: self.rng.next() }
    }
}

/// Cut points: evenly spaced first, then snapped to the nearest word onset.
fn plan_cuts(start: f64, end: f64, count: usize, onsets: &[f64]) -> Vec<f64> {
    let mut cuts = Vec::new();
    let spacing = (end - start) / count as f64;
    for index in 1..count {
        let ideal = start + spacing * index as f64;
        let near =
            onsets.iter().fold(
                f64::INFINITY,
                |best, onset| {
                    if (onset - ideal).abs() < (best - ideal).abs() { *onset } else { best }
                },
            );
        let at = if (near - ideal).abs() <= spacing * 0.4 { near } else { ideal };
        let previous = cuts.last().copied().unwrap_or(start);
        if at - previous >= MIN_SHOT && end - at >= MIN_SHOT {
            cuts.push(at);
        }
    }
    cuts
}

fn line_shots(
    context: &mut ShotContext,
    start: f64,
    end: f64,
    transition: Transition,
    line: &Line,
    pace: f64,
) -> Vec<Shot> {
    let duration = end - start;
    let count = ((duration * pace * if context.chorus { 1.25 } else { 1.0 }) / 2.6).round().clamp(1.0, 7.0) as usize;
    let onsets: Vec<f64> = line
        .words
        .iter()
        .map(|word| word.start)
        .filter(|time| *time > start + MIN_SHOT && *time < end - MIN_SHOT)
        .collect();
    let mut edges = vec![start];
    edges.extend(plan_cuts(start, end, count, &onsets));
    edges.push(end);
    let mut shots = Vec::new();
    for index in 0..edges.len() - 1 {
        let (start, end) = (edges[index], edges[index + 1]);
        let last = index == edges.len() - 2;
        if index == 0 && transition == Transition::Smash {
            shots.push(context.make_shot(start, end, ShotKind::Pushin));
            continue;
        }
        let mut weights: Vec<(ShotKind, f64)> = if index == 0 { FIRST_SHOT.to_vec() } else { middle_shot() };
        // A long final shot of a line is usually a pull-back, showing the whole line and the ink around it.
        if last && index > 0 && end - start >= 1.4 {
            weights.push((ShotKind::Pullback, 5.0));
        }
        if context.chorus {
            // The original's object spread adds Macro even to FIRST_SHOT (which has no Macro
            // entry), while existing entries keep their positions and are incremented.
            if !weights.iter().any(|(kind, _)| *kind == ShotKind::Macro) {
                weights.push((ShotKind::Macro, 0.0));
            }
            if !weights.iter().any(|(kind, _)| *kind == ShotKind::Dutch) {
                weights.push((ShotKind::Dutch, 0.0));
            }
            for (kind, weight) in weights.iter_mut() {
                if *kind == ShotKind::Macro {
                    *weight += 1.5;
                }
                if *kind == ShotKind::Dutch {
                    *weight += 1.0;
                }
            }
        }
        let kind = pick(&mut context.rng, &weights, context.last_kind);
        shots.push(context.make_shot(start, end, kind));
    }
    shots
}

fn interlude_shots(context: &mut ShotContext, start: f64, end: f64, pace: f64) -> Vec<Shot> {
    let mut shots = Vec::new();
    let mut at = start;
    while end - at > 0.01 {
        let length = span(&mut context.rng, 4.5, 8.0) / pace;
        let next = if end - (at + length) < 2.5 { end } else { at + length };
        let weights = interlude_shot();
        let kind = pick(&mut context.rng, &weights, context.last_kind);
        shots.push(context.make_shot(at, next, kind));
        at = next;
    }
    shots
}

fn pick_composition(rng: &mut Rng, text: &str, previous: Option<Composition>) -> Composition {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    let cjk_count = chars.iter().filter(|c| fume_is_cjk_char(**c)).count();
    let cjk = cjk_count as f64 / chars.len().max(1) as f64;
    let words = if cjk > 0.5 { chars.len() as f64 / 2.0 } else { text.split_whitespace().count() as f64 };
    let weights = [
        (Composition::Block, 2.0),
        (Composition::Justify, if words >= 3.0 { 3.0 } else { 0.0 }),
        (Composition::Stair, if chars.len() >= 6 { 2.0 } else { 0.0 }),
        (Composition::Hero, if words >= 2.0 { 2.5 } else { 0.0 }),
        (Composition::Column, if cjk > 0.7 && chars.len() >= 2 && chars.len() <= 16 { 2.0 } else { 0.0 }),
        (Composition::Scatter, if words >= 3.0 { 1.5 } else { 0.0 }),
    ];
    let entries: Vec<(Composition, f64)> =
        weights.iter().copied().filter(|(kind, weight)| *weight > 0.0 && Some(*kind) != previous).collect();
    let pool = if entries.is_empty() { weights.to_vec() } else { entries };
    let total: f64 = pool.iter().map(|(_, weight)| weight).sum();
    let mut roll = rng.next() * total;
    for (kind, weight) in &pool {
        roll -= weight;
        if roll <= 0.0 {
            return *kind;
        }
    }
    pool.last().unwrap().0
}

/// The original's CJK regex range test, per character.
fn fume_is_cjk_char(c: char) -> bool {
    ('\u{3040}'..='\u{30ff}').contains(&c)
        || ('\u{3400}'..='\u{9fff}').contains(&c)
        || ('\u{ac00}'..='\u{d7af}').contains(&c)
        || ('\u{ff66}'..='\u{ff9f}').contains(&c)
}

fn pick_transition(rng: &mut Rng, enabled: bool, into_chorus: bool) -> Transition {
    if !enabled {
        return Transition::Cut;
    }
    let weights: [(Transition, f64); 3] = if into_chorus {
        [(Transition::Flood, 3.0), (Transition::Smash, 3.0), (Transition::Cut, 1.5)]
    } else {
        [(Transition::Cut, 5.5), (Transition::Flood, 1.5), (Transition::Smash, 1.2)]
    };
    let total: f64 = weights.iter().map(|(_, weight)| weight).sum();
    let mut roll = rng.next() * total;
    for (kind, weight) in &weights {
        roll -= weight;
        if roll <= 0.0 {
            return *kind;
        }
    }
    weights.last().unwrap().0
}

/// Lines that get their own cues: sorted by onset, near-simultaneous followers and
/// punctuation-only placeholders dropped.
fn sung_lines(lines: &[Line]) -> Vec<(usize, Line)> {
    let mut entries: Vec<(usize, Line)> = lines
        .iter()
        .cloned()
        .enumerate()
        .filter(|(_, line)| line.text.chars().any(|c| c.is_alphanumeric()) && line.start.is_finite())
        .map(|(index, line)| (index, line))
        .collect();
    entries.sort_by(|a, b| a.1.start.partial_cmp(&b.1.start).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    let mut kept: Vec<(usize, Line)> = Vec::new();
    for entry in entries {
        match kept.last() {
            Some(previous) if entry.1.start - previous.1.start < SAME_ONSET => {}
            _ => kept.push(entry),
        }
    }
    kept
}

/// Compile the whole song into the shot list. Aspect-determining choices each use their own
/// random stream so changing one knob never reshuffles the others.
pub fn compile_program(lines: &[Line], options: &Options) -> Program {
    let rng = Rng::seeded(&format!("metaphor:{}", options.seed));
    let mut compose_rng = Rng::seeded(&format!("metaphor:{}:compose", options.seed));
    let mut transition_rng = Rng::seeded(&format!("metaphor:{}:transition", options.seed));
    let mut split_rng = Rng::seeded(&format!("metaphor:{}:split", options.seed));
    let pace = options.cut_pace * intensity_pace(options.intensity);
    let mut context =
        ShotContext { rng, negative: options.negative, chorus: false, inverted: 0, last_kind: None, last_angle: -1.0 };
    let mut cues: Vec<Cue> = Vec::new();
    let title = options.title.trim();

    // These need access to `context` and `cues` together; written as plain functions of both.
    fn push_interlude_cue(
        cues: &mut Vec<Cue>,
        context: &mut ShotContext,
        transition_rng: &mut Rng,
        transitions: bool,
        pace: f64,
        start: f64,
        end: f64,
        text: &str,
        loop_seconds: f64,
    ) {
        context.chorus = false;
        let shots_end = if loop_seconds > 0.0 { start + loop_seconds } else { end };
        cues.push(Cue {
            line_index: -1,
            start,
            end,
            sing_start: start,
            sing_end: end,
            composition: Composition::Block,
            shots: interlude_shots(context, start, shots_end, pace),
            transition: if cues.is_empty() {
                Transition::Cut
            } else {
                pick_transition(transition_rng, transitions, false)
            },
            chorus: false,
            text: text.to_owned(),
            loop_seconds,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn push_interlude(
        cues: &mut Vec<Cue>,
        context: &mut ShotContext,
        transition_rng: &mut Rng,
        split_rng: &mut Rng,
        transitions: bool,
        pace: f64,
        start: f64,
        end: f64,
        text: &str,
    ) {
        let endless = !end.is_finite();
        let stop = if endless { start + INTERLUDE_HORIZON } else { end };
        let length = stop - start;
        let count = if length > INTERLUDE_SPLIT { (length / INTERLUDE_SEGMENT).round().max(1.0) as usize } else { 1 };
        let mut from = start;
        for index in 1..=count {
            let to = if index == count {
                stop
            } else {
                start + (length * index as f64) / count as f64 + (split_rng.next() - 0.5) * 6.0
            };
            push_interlude_cue(
                cues,
                context,
                transition_rng,
                transitions,
                pace,
                from,
                to,
                if index == 1 { text } else { "" },
                0.0,
            );
            from = to;
        }
        if endless {
            push_interlude_cue(cues, context, transition_rng, transitions, pace, stop, f64::INFINITY, "", LOOP_SECONDS);
        }
    }

    let sung = sung_lines(lines);
    if sung.is_empty() {
        push_interlude(
            &mut cues,
            &mut context,
            &mut transition_rng,
            &mut split_rng,
            options.transitions,
            pace,
            0.0,
            f64::INFINITY,
            title,
        );
        return Program { cues };
    }

    let mut cursor: f64 = 0.0;
    let mut composition: Option<Composition> = None;
    for (order, (line_index, line)) in sung.iter().enumerate() {
        let begin = cursor.max(line.start - PREROLL);
        if begin - cursor >= INTERLUDE_MIN || (order == 0 && begin - cursor >= 1.2) {
            push_interlude(
                &mut cues,
                &mut context,
                &mut transition_rng,
                &mut split_rng,
                options.transitions,
                pace,
                cursor,
                begin,
                if order == 0 { title } else { "" },
            );
            cursor = begin;
        }
        let start = cursor;
        let next = sung.get(order + 1).map(|(_, line)| line);
        let sing_end = if line.end.is_finite() { line.end.max(line.start + 0.2) } else { line.start + 0.2 };
        let hold = sing_end + TAIL;
        let next_begin = next.map(|line| line.start - PREROLL).unwrap_or(f64::INFINITY);
        // When the next line is close the cue holds until it arrives; otherwise it cedes to an interlude.
        let end = if next_begin - hold >= INTERLUDE_MIN { hold } else { next_begin.max(start) };
        if end - start < MIN_CUE {
            continue;
        }
        let chorus = line.is_chorus;
        let transition = if cues.is_empty() {
            Transition::Cut
        } else {
            pick_transition(&mut transition_rng, options.transitions, chorus && !context.chorus)
        };
        context.chorus = chorus;
        let picked = pick_composition(&mut compose_rng, &line.text, composition);
        composition = Some(picked);
        let shots = line_shots(&mut context, start, end, transition, line, pace);
        cues.push(Cue {
            line_index: *line_index as i32,
            start,
            end,
            sing_start: line.start,
            sing_end,
            composition: picked,
            shots,
            transition,
            chorus,
            text: String::new(),
            loop_seconds: 0.0,
        });
        cursor = end;
    }
    push_interlude(
        &mut cues,
        &mut context,
        &mut transition_rng,
        &mut split_rng,
        options.transitions,
        pace,
        cursor,
        f64::INFINITY,
        "",
    );
    Program { cues }
}

/// Which cue `time` lands on (binary search); before the first cue counts as the first.
pub fn find_cue(program: &Program, time: f64) -> usize {
    let cues = &program.cues;
    let (mut low, mut high) = (0usize, cues.len().saturating_sub(1));
    while low < high {
        let middle = (low + high + 1) >> 1;
        if cues[middle].start <= time {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

/// The time within a cue: looping cues fold back into their loop length.
pub fn cue_time(cue: &Cue, time: f64) -> f64 {
    if cue.loop_seconds > 0.0 {
        cue.start + (((time - cue.start) % cue.loop_seconds) + cue.loop_seconds) % cue.loop_seconds
    } else {
        time
    }
}

/// Which shot of the cue `cue_time` lands on.
pub fn find_shot(cue: &Cue, time: f64) -> &Shot {
    for shot in cue.shots.iter().skip(1).rev() {
        if shot.start <= time {
            return shot;
        }
    }
    &cue.shots[0]
}
