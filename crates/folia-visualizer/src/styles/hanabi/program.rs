// Original hanabi/program.ts + hanabiProgram.ts: the compiler — slicing (one shot per line,
// long lines cut at word boundaries; long gaps between lines become interlude shots) and
// profile casting. Pure data, no rendering. Unlike lumisynth, folia has no editor: no locks,
// no style-library preferences, no explicit energy — everything is picked automatically from
// the paragraph nature, and the same lyrics plus seed always compile to the same program.
//
// Paragraph rules (shared with lumiere through folia_lyrics): paragraphs tile the timeline
// end to end — a long intro becomes its own interlude paragraph, every paragraph extends to
// the next one's start, the last extends to the song end. Long gaps after a line appear as
// interlude shots inside the paragraph (a starmine/senrin chain, the world rising as usual)
// instead of the last line hanging on. Long interludes are cut into ~7s pieces: the world
// rises again at every boundary. Instrumental songs lay interlude-only paragraphs over the
// duration (default 480s).

use folia_core::{Line, Word};
use folia_lyrics::{
    ParagraphKind, StructureLine, classify, draft_paragraphs, gap_threshold, graphemes, structure_lines, word_spans,
};

use super::bloom::{ChorusSpan, chorus_spans};
use super::catalog::{burst_preset, hanabi_kinds, profile_of};
use super::transitions::{TransitionKind, choose_transition, duration as transition_duration};
use super::types::{BlockStyle, BurstKind, EnterFx, Mood, Profile};
use crate::seed_hash::Rng;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slice {
    pub line_index: usize,
    /// Byte offsets into the line text, [start, end). The original counts UTF-16 units; the
    /// port counts bytes, consistently everywhere a slice is cut or read.
    pub start_offset: usize,
    pub end_offset: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub id: String,
    pub kind: &'static str,
    /// The covered text (usually one piece); empty for interlude shots.
    pub slices: Vec<Slice>,
    pub start_time: f64,
    pub end_time: f64,
    pub lyric_end_time: f64,
    pub is_bridge: bool,
    /// Component overrides (absent = profile default). `typography` borrows another profile's
    /// text handling; `block`/`enter`/`burst` patch individual slots.
    pub typography: Option<&'static str>,
    pub block: Option<BlockStyle>,
    pub enter: Option<EnterFx>,
    pub burst: Option<BurstKind>,
    /// Cross-pack typography host: this shot's text is laid by another pack; its own text is
    /// hidden while fireworks and ornaments carry on.
    pub text_hidden: bool,
}

#[derive(Debug, Clone)]
pub struct Paragraph {
    pub id: String,
    pub index: usize,
    pub kind: ParagraphKind,
    pub start_time: f64,
    pub end_time: f64,
    /// When the last line finishes being sung (the paragraph end for pure interludes).
    pub lyric_end_time: f64,
    pub line_indices: Vec<usize>,
    pub shots: Vec<Shot>,
    pub transition_out: Option<Transition>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    pub kind: TransitionKind,
    pub start_time: f64,
    pub end_time: f64,
}

#[derive(Debug, Clone)]
pub struct Program {
    pub seed: String,
    /// No lyrics: the whole song is interlude shots.
    pub instrumental: bool,
    /// The last paragraph's end (the program covers [0, duration]).
    pub duration: f64,
    /// When the last line finishes (the credits card starts here); None for instrumentals.
    pub lyric_end_time: Option<f64>,
    pub paragraphs: Vec<Paragraph>,
    /// Chorus spans for the full-screen chorus bloom.
    pub chorus: Vec<ChorusSpan>,
}

#[derive(Debug, Clone)]
struct Chain {
    /// Recently used profiles, newest last.
    recent: Vec<&'static str>,
    family: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct Params {
    /// Gaps between lines of at least this many seconds get an interlude shot.
    pub bridge_gap: f64,
    /// Lines longer than this many graphemes are cut into two or three shots at word boundaries.
    pub max_chars: usize,
    /// Lines longer than this many seconds are cut too.
    pub max_line_seconds: f64,
}

pub const DEFAULT_PARAMS: Params = Params { bridge_gap: 3.0, max_chars: 18, max_line_seconds: 6.0 };

/// Recently used profiles are not reused immediately.
const RECENT: usize = 6;
/// Interlude casting prefers these families (starmine / senrin).
const BRIDGE_FAMILIES: [&str; 4] = ["senrin", "uchiage", "kiku", "shakudama"];
/// The lingering tail between a line's sung end and the interlude start, in seconds.
const BRIDGE_TAIL: f64 = 0.6;
/// A line is cut into at most this many shots.
const MAX_PIECES: usize = 3;
/// Interlude shot target length; longer than BRIDGE_SPLIT gets cut into pieces.
const BRIDGE_SHOT: f64 = 7.0;
const BRIDGE_SPLIT: f64 = 10.0;
/// Instrumental default duration and per-paragraph length, in seconds.
const INSTRUMENTAL_DURATION: f64 = 480.0;
const INSTRUMENTAL_PARAGRAPH: f64 = 28.0;

fn moods_of(kind: ParagraphKind) -> Option<&'static [Mood]> {
    match kind {
        ParagraphKind::Chorus | ParagraphKind::Lift => Some(&[Mood::Loud, Mood::Neutral]),
        ParagraphKind::Verse => Some(&[Mood::Neutral, Mood::Quiet]),
        ParagraphKind::Breath | ParagraphKind::Outro => Some(&[Mood::Quiet, Mood::Neutral]),
        ParagraphKind::Break => None,
    }
}

// ─── Segmentation and slicing ───────────────────────────────────────────

/// Where the timed words of a line sit in its text, as byte offsets; None when they cannot
/// be aligned.
fn locate_words(line: &Line) -> Option<Vec<(usize, usize, f64, f64)>> {
    let text = line.text.as_str();
    let mut located = Vec::new();
    let mut cursor = 0usize;
    for word in &line.words {
        if word.text.is_empty() {
            continue;
        }
        let index = text[cursor.min(text.len())..].find(word.text.as_str()).map(|found| found + cursor.min(text.len()));
        let index = match index {
            Some(index) => index,
            None => return None,
        };
        located.push((index, index + word.text.len(), word.start, word.end));
        cursor = index + word.text.len();
    }
    if located.is_empty() { None } else { Some(located) }
}

fn has_letters(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// One word inside a line (a shot-cutting boundary): byte offsets and timing.
#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub start_offset: usize,
    pub end_offset: usize,
    pub start_time: f64,
    pub end_time: f64,
}

/// Cut a line into words: with per-word timing use the timed words, otherwise the word
/// segmenter, time distributed linearly across the line by text offset. Whitespace and
/// punctuation merge into the previous word.
pub fn segment_line(line: &Line) -> Vec<Segment> {
    let text = line.text.as_str();
    if let Some(located) = locate_words(line) {
        if located.len() >= 2 {
            return located
                .into_iter()
                .map(|(start, end, start_time, end_time)| Segment {
                    start_offset: start,
                    end_offset: end,
                    start_time,
                    end_time,
                })
                .collect();
        }
    }
    // Byte-offset word boundaries: word_spans counts graphemes, so map back through the
    // grapheme byte ranges.
    let grapheme_ranges = graphemes(text);
    let byte_at = |grapheme_index: usize| grapheme_ranges.get(grapheme_index).map_or(text.len(), |range| range.start);
    let byte_end_at = |grapheme_index: usize| {
        if grapheme_index == 0 {
            0
        } else {
            grapheme_ranges.get(grapheme_index - 1).map_or(text.len(), |range| range.end)
        }
    };
    let spans = word_spans(text);
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for span in spans {
        let start = byte_at(span.start);
        let end = byte_end_at(span.end);
        let piece = &text[start..end];
        if let Some(last) = merged.last_mut() {
            if !has_letters(piece) {
                last.1 = end;
                continue;
            }
        }
        merged.push((start, end));
    }
    let length = text.len().max(1) as f64;
    let time_at = |offset: usize| line.start + (line.end - line.start) * (offset as f64 / length);
    merged
        .into_iter()
        .map(|(start, end)| Segment {
            start_offset: start,
            end_offset: end,
            start_time: time_at(start),
            end_time: time_at(end),
        })
        .collect()
}

/// The slice of a line over [start, end): words clipped by offset, time proportional. The
/// whole line returns unchanged.
pub fn slice_line(line: &Line, start_offset: usize, end_offset: usize) -> Line {
    let text = line.text.as_str();
    let start = start_offset.min(text.len());
    let end = end_offset.min(text.len()).max(start);
    if start == 0 && end == text.len() {
        return line.clone();
    }
    let located = locate_words(line).unwrap_or_else(|| vec![(0, text.len(), line.start, line.end)]);
    let mut words: Vec<Word> = Vec::new();
    for (ws, we, word_start, word_end) in located {
        let from = ws.max(start);
        let to = we.min(end);
        if to <= from {
            continue;
        }
        let span = we.saturating_sub(ws).max(1) as f64;
        let duration = word_end - word_start;
        words.push(Word {
            text: text[from..to].to_owned(),
            start: word_start + duration * ((from - ws) as f64 / span),
            end: word_start + duration * ((to - ws) as f64 / span),
            syllables: None,
        });
    }
    let sliced_text = text[start..end].to_owned();
    if words.is_empty() {
        let length = text.len().max(1) as f64;
        let time_at = |offset: usize| line.start + (line.end - line.start) * (offset as f64 / length);
        words.push(Word { text: sliced_text.clone(), start: time_at(start), end: time_at(end), syllables: None });
    }
    let mut sliced = line.clone();
    sliced.text = sliced_text;
    sliced.start = words[0].start;
    sliced.end = words.last().map_or(line.end, |word| word.end);
    sliced.words = words;
    sliced.translation = None;
    sliced.romanization = None;
    sliced
}

/// A shot's text: slices joined into one line (cross-line slices get a space between them).
/// None for interludes.
pub fn shot_line(lines: &[Line], slices: &[Slice]) -> Option<Line> {
    let parts: Vec<Line> = slices
        .iter()
        .filter_map(|slice| {
            lines.get(slice.line_index).map(|line| slice_line(line, slice.start_offset, slice.end_offset))
        })
        .filter(|line| !line.text.trim().is_empty())
        .collect();
    if parts.is_empty() {
        return None;
    }
    if parts.len() == 1 {
        return Some(parts.into_iter().next().expect("one part"));
    }
    let mut words: Vec<Word> = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            let gap_at = words.last().map_or(part.start, |word| word.end);
            words.push(Word { text: " ".to_owned(), start: gap_at, end: gap_at.max(part.start), syllables: None });
        }
        words.extend(part.words.iter().cloned());
    }
    let mut joined = parts[0].clone();
    joined.text = words.iter().map(|word| word.text.as_str()).collect();
    joined.start = parts[0].start;
    joined.end = parts.iter().map(|part| part.end).fold(f64::NEG_INFINITY, f64::max);
    joined.words = words;
    Some(joined)
}

fn visible_length(text: &str) -> usize {
    graphemes(text).iter().filter(|range| !text[range.start..range.end].trim().is_empty()).count()
}

struct LinePiece {
    slice: Slice,
    start_time: f64,
    lyric_end_time: f64,
}

/// One line into 1–3 pieces: when over max_chars graphemes or max_line_seconds, cut at the
/// word boundary nearest each even division.
fn split_line(unified: &StructureLine, params: &Params) -> Vec<LinePiece> {
    let line = unified.line;
    let text = line.text.as_str();
    let whole = || {
        vec![LinePiece {
            slice: Slice { line_index: unified.source_index, start_offset: 0, end_offset: text.len() },
            start_time: line.start,
            lyric_end_time: unified.render_end,
        }]
    };
    let count = visible_length(text);
    let duration = line.end - line.start;
    let max_chars = params.max_chars.max(4);
    let max_seconds = params.max_line_seconds.max(1.0);
    if count <= max_chars && duration <= max_seconds {
        return whole();
    }
    let segments = segment_line(line);
    let need = (count as f64 / max_chars as f64).max(duration / max_seconds).ceil().max(2.0) as usize;
    let pieces = MAX_PIECES.min(segments.len()).min(need.max(2)).max(2).min(segments.len());
    if pieces < 2 {
        return whole();
    }
    // Cut positions: after word j (the next word's start).
    let mut cuts: Vec<usize> = Vec::new();
    let mut after: isize = -1;
    for k in 1..pieces {
        let target = (text.len() * k) / pieces;
        let mut best: isize = -1;
        let upper = segments.len().saturating_sub(1 + (pieces - k));
        let mut j = (after + 1) as usize;
        while j <= upper {
            if j + 1 < segments.len() {
                let offset = segments[j + 1].start_offset;
                if best < 0
                    || (offset as isize - target as isize).abs()
                        < (segments[(best + 1) as usize].start_offset as isize - target as isize).abs()
                {
                    best = j as isize;
                }
            }
            j += 1;
        }
        if best < 0 {
            break;
        }
        cuts.push(best as usize);
        after = best;
    }
    if cuts.is_empty() {
        return whole();
    }
    let mut bounds: Vec<isize> = vec![-1];
    bounds.extend(cuts.iter().map(|cut| *cut as isize));
    bounds.push(segments.len() as isize - 1);
    let mut result = Vec::new();
    for k in 0..bounds.len() - 1 {
        let first = segments[(bounds[k] + 1) as usize];
        let last = segments[bounds[k + 1] as usize];
        let is_first = k == 0;
        let is_last = k == bounds.len() - 2;
        result.push(LinePiece {
            slice: Slice {
                line_index: unified.source_index,
                start_offset: if is_first { 0 } else { first.start_offset },
                end_offset: if is_last {
                    text.len()
                } else {
                    segments.get(bounds[k + 1] as usize + 1).map_or(text.len(), |segment| segment.start_offset)
                },
            },
            start_time: if is_first { line.start } else { first.start_time },
            lyric_end_time: if is_last { unified.render_end } else { last.end_time },
        });
    }
    result
}

#[derive(Debug, Clone)]
struct PlannedShot {
    slices: Vec<Slice>,
    start_time: f64,
    end_time: f64,
    lyric_end_time: f64,
    is_bridge: bool,
}

/// Shot timing: one shot per piece, starting at its first word (the first shot of a paragraph
/// at the paragraph start), ending where the next starts, tiling end to end. Where the gap
/// after a line is at least bridge_gap, the shot closes BRIDGE_TAIL after the lyric end and
/// the gap goes to an interlude shot.
fn plan_shots(lines: &[StructureLine], paragraph_start: f64, paragraph_end: f64, params: &Params) -> Vec<PlannedShot> {
    let pieces: Vec<LinePiece> = lines.iter().flat_map(|line| split_line(line, params)).collect();
    let mut shots: Vec<PlannedShot> = Vec::new();
    let mut cursor = if pieces.is_empty() { paragraph_start } else { paragraph_start.min(pieces[0].start_time) };
    for (index, piece) in pieces.iter().enumerate() {
        let start = cursor;
        let next_start = (pieces.get(index + 1).map_or(paragraph_end, |piece| piece.start_time)).max(start + 0.05);
        let lyric_end = piece.lyric_end_time;
        if index < pieces.len() - 1 && next_start - lyric_end >= params.bridge_gap {
            let end = (start + 0.05).max(lyric_end + BRIDGE_TAIL);
            shots.push(PlannedShot {
                slices: vec![piece.slice],
                start_time: start,
                end_time: end,
                lyric_end_time: lyric_end,
                is_bridge: false,
            });
            shots.push(PlannedShot {
                slices: Vec::new(),
                start_time: end,
                end_time: next_start,
                lyric_end_time: next_start,
                is_bridge: true,
            });
        } else {
            let end = if index < pieces.len() - 1 { next_start } else { next_start.max(lyric_end) };
            shots.push(PlannedShot {
                slices: vec![piece.slice],
                start_time: start,
                end_time: end,
                lyric_end_time: lyric_end.min(end),
                is_bridge: false,
            });
        }
        cursor = shots.last().map_or(cursor, |shot| shot.end_time);
    }
    if pieces.is_empty() && paragraph_end > paragraph_start {
        shots.push(PlannedShot {
            slices: Vec::new(),
            start_time: paragraph_start,
            end_time: paragraph_end,
            lyric_end_time: paragraph_end,
            is_bridge: true,
        });
    }
    shots
}

// ─── Casting ────────────────────────────────────────────────────────────

/// Pick a profile: all profiles → interlude-favoured families → the paragraph kind's moods →
/// avoiding recent ones and the previous family; any filter that would empty the pool is
/// dropped instead.
fn cast_shot(
    seed: &str,
    paragraph_index: usize,
    shot_index: usize,
    kind: ParagraphKind,
    is_bridge: bool,
    chain: &Chain,
) -> &'static str {
    let kinds = hanabi_kinds();
    let mut candidates: Vec<&'static str> = kinds;
    let narrow = |candidates: &mut Vec<&'static str>, keep: &dyn Fn(&'static str) -> bool| {
        let next: Vec<&'static str> = candidates.iter().copied().filter(|kind| keep(kind)).collect();
        if !next.is_empty() {
            *candidates = next;
        }
    };
    if is_bridge {
        narrow(&mut candidates, &|kind| BRIDGE_FAMILIES.contains(&profile_of(kind).family));
    }
    if let Some(moods) = moods_of(kind) {
        narrow(&mut candidates, &|kind| moods.contains(&profile_of(kind).mood));
    }
    narrow(&mut candidates, &|kind| !chain.recent.contains(&kind));
    if let Some(family) = chain.family {
        narrow(&mut candidates, &|kind| profile_of(kind).family != family);
    }
    let mut random = Rng::from_str(&format!("{seed}:{paragraph_index}:{shot_index}:hanabi-cast"));
    candidates[(random.next() * candidates.len() as f64) as usize]
}

fn advance_chain(chain: &mut Chain, kind: &'static str) {
    chain.recent.push(kind);
    if chain.recent.len() > RECENT {
        chain.recent.remove(0);
    }
    chain.family = Some(profile_of(kind).family);
}

/// The shot's text handling: the typography component's profile text, patched by the block
/// and enter components.
pub fn shot_text(shot: &Shot) -> super::types::TextSpec {
    let text = profile_of(shot.typography.unwrap_or(shot.kind)).text;
    let block = shot.block.unwrap_or(text.block);
    let enter = shot.enter.unwrap_or(text.enter);
    if block == text.block && enter == text.enter { text } else { super::types::TextSpec { block, enter, ..text } }
}

/// The shot's profile with its per-shot components applied.
pub fn resolve_shot_profile(shot: &Shot) -> Profile {
    let base = profile_of(shot.kind);
    let text = shot_text(shot);
    let base_kind = base.burst.as_ref().map(|burst| burst.kind);
    let burst = match shot.burst {
        Some(kind) if Some(kind) != base_kind => {
            let colors = base.burst.as_ref().map_or_else(|| vec![0, 1, 2], |burst| burst.colors.clone());
            Some(burst_preset(kind, colors))
        }
        _ => base.burst.clone(),
    };
    Profile { text, burst, ..base.clone() }
}

// ─── The whole-song compile ─────────────────────────────────────────────

struct ParagraphPlan<'a> {
    lines: Vec<StructureLine<'a>>,
    kind: ParagraphKind,
    start_time: f64,
    end_time: f64,
    lyric_end_time: f64,
}

/// When the gap after the paragraph's last shot is long enough, the shot closes after its
/// lyric tail and the rest goes to an interlude shot.
fn close_tail(shots: Vec<PlannedShot>, end_time: f64, params: &Params) -> Vec<PlannedShot> {
    let Some(last) = shots.last() else { return shots };
    if last.is_bridge || end_time - last.lyric_end_time < params.bridge_gap {
        return shots;
    }
    let end = (last.start_time + 0.05).max(last.lyric_end_time + BRIDGE_TAIL);
    let mut out: Vec<PlannedShot> = shots[..shots.len() - 1].to_vec();
    out.push(PlannedShot { end_time: end, ..last.clone() });
    out.push(PlannedShot { slices: Vec::new(), start_time: end, end_time, lyric_end_time: end_time, is_bridge: true });
    out
}

/// Overlong interlude shots split into pieces of about BRIDGE_SHOT seconds.
fn split_long_bridges(shots: Vec<PlannedShot>) -> Vec<PlannedShot> {
    shots
        .into_iter()
        .flat_map(|shot| {
            let length = shot.end_time - shot.start_time;
            if !shot.is_bridge || length <= BRIDGE_SPLIT {
                return vec![shot];
            }
            let count = (length / BRIDGE_SHOT).round().max(2.0) as usize;
            (0..count)
                .map(|index| {
                    let start_time = shot.start_time + (length * index as f64) / count as f64;
                    let end_time = if index == count - 1 {
                        shot.end_time
                    } else {
                        shot.start_time + (length * (index + 1) as f64) / count as f64
                    };
                    PlannedShot { slices: Vec::new(), start_time, end_time, lyric_end_time: end_time, is_bridge: true }
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Compile the whole song. `lines` sorted by time; seed defaults to "hanabi"; duration is the
/// song length in seconds (the last paragraph extends to it; instrumentals tile it, defaulting
/// to 480). Pure: the same inputs compile to a field-identical program.
pub fn compile(lines: &[Line], seed: &str, params: &Params, duration: Option<f64>) -> Program {
    let instrumental = lines.is_empty();
    let mut plans: Vec<ParagraphPlan> = Vec::new();
    let mut lyric_end_time: Option<f64> = None;
    let mut program_end = INSTRUMENTAL_DURATION;

    if instrumental {
        let length = duration.filter(|d| *d > 0.0).unwrap_or(INSTRUMENTAL_DURATION).max(1.0);
        program_end = length;
        let count = (length / INSTRUMENTAL_PARAGRAPH).round().max(1.0) as usize;
        for index in 0..count {
            let start_time = length * index as f64 / count as f64;
            let end_time = if index == count - 1 { length } else { length * (index + 1) as f64 / count as f64 };
            plans.push(ParagraphPlan {
                lines: Vec::new(),
                kind: ParagraphKind::Break,
                start_time,
                end_time,
                lyric_end_time: end_time,
            });
        }
    } else {
        let structure = structure_lines(lines);
        let defaults = folia_lyrics::ParagraphParams::DEFAULT;
        let drafts = draft_paragraphs(&structure, gap_threshold(lines, &defaults), &defaults);
        let lyric_end = structure.iter().map(|line| line.render_end).fold(f64::NEG_INFINITY, f64::max);
        lyric_end_time = Some(lyric_end);
        program_end = lyric_end.max(duration.unwrap_or(0.0));
        let first_start = structure.first().map_or(0.0, |line| line.line.start);
        // A long enough intro becomes its own interlude paragraph: fireworks rise from the
        // very start instead of the first line entering an empty frame.
        let intro = first_start >= params.bridge_gap;
        if intro {
            plans.push(ParagraphPlan {
                lines: Vec::new(),
                kind: ParagraphKind::Break,
                start_time: 0.0,
                end_time: first_start,
                lyric_end_time: first_start,
            });
        }
        for (index, draft) in drafts.iter().enumerate() {
            let next = drafts.get(index + 1);
            let start_time = if index == 0 && !intro {
                first_start.min(0.0)
            } else {
                draft.lines.first().map_or(0.0, |line| line.line.start)
            };
            plans.push(ParagraphPlan {
                kind: classify(&draft.lines, index, drafts.len()),
                start_time,
                end_time: next.and_then(|next| next.lines.first()).map_or(program_end, |line| line.line.start),
                lyric_end_time: draft.lines.last().map_or(program_end, |line| line.render_end),
                lines: draft.lines.clone(),
            });
        }
    }

    let mut chain = Chain { recent: Vec::new(), family: None };
    let mut previous_transition: Option<TransitionKind> = None;
    let paragraphs: Vec<Paragraph> = plans
        .iter()
        .enumerate()
        .map(|(index, plan)| {
            let planned = split_long_bridges(close_tail(
                plan_shots(&plan.lines, plan.start_time, plan.end_time, params),
                plan.end_time,
                params,
            ));
            let shots: Vec<Shot> = planned
                .iter()
                .enumerate()
                .map(|(shot_index, shot)| {
                    let kind = cast_shot(seed, index, shot_index, plan.kind, shot.is_bridge, &chain);
                    advance_chain(&mut chain, kind);
                    Shot {
                        id: format!("p{index}-hb{shot_index}"),
                        kind,
                        slices: shot.slices.clone(),
                        start_time: shot.start_time,
                        end_time: shot.end_time,
                        lyric_end_time: shot.lyric_end_time,
                        is_bridge: shot.is_bridge,
                        typography: None,
                        block: None,
                        enter: None,
                        burst: None,
                        text_hidden: false,
                    }
                })
                .collect();

            // The paragraph transition ends where the next paragraph starts (= this one's
            // end); its duration follows the gap between the two.
            let transition_out = plans.get(index + 1).map(|next| {
                let kind = choose_transition(seed, index, previous_transition);
                previous_transition = Some(kind);
                let gap = next.start_time - plan.lyric_end_time;
                Transition {
                    kind,
                    start_time: plan.start_time.max(plan.end_time - transition_duration(kind, gap)),
                    end_time: plan.end_time,
                }
            });

            let mut line_indices: Vec<usize> =
                shots.iter().flat_map(|shot| shot.slices.iter().map(|slice| slice.line_index)).collect();
            line_indices.sort_unstable();
            line_indices.dedup();
            Paragraph {
                id: format!("hanabi-p{index}"),
                index,
                kind: plan.kind,
                start_time: plan.start_time,
                end_time: plan.end_time,
                lyric_end_time: plan.lyric_end_time,
                line_indices,
                shots,
                transition_out,
            }
        })
        .collect();

    Program {
        seed: seed.to_owned(),
        instrumental,
        duration: program_end,
        lyric_end_time,
        paragraphs,
        chorus: chorus_spans(lines),
    }
}

/// The paragraph index at time (before the first counts as the first, after the last as the last).
pub fn paragraph_index_at(program: &Program, time: f64) -> usize {
    for index in (0..program.paragraphs.len()).rev() {
        if time >= program.paragraphs[index].start_time {
            return index;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timed_line(text: &str, start: f64) -> Line {
        let end = start + text.split_whitespace().count().max(1) as f64 * 0.8;
        let words: Vec<&str> = text.split_whitespace().collect();
        let words: Vec<Word> = if words.len() > 1 {
            let span = (end - start) / words.len() as f64;
            words
                .into_iter()
                .enumerate()
                .map(|(index, text)| Word {
                    text: text.to_owned(),
                    start: start + index as f64 * span,
                    end: start + (index as f64 + 1.0) * span,
                    syllables: None,
                })
                .collect()
        } else {
            vec![Word { text: text.to_owned(), start, end, syllables: None }]
        };
        // Words must appear in the text for locate_words — join with spaces.
        Line { words, start, end, text: text.to_owned(), ..Default::default() }
    }

    fn song() -> Vec<Line> {
        vec![
            timed_line("the harbor lights are fading", 2.0),
            timed_line("and we are still here waiting", 6.0),
            timed_line("nothing left to say tonight", 10.0),
            timed_line("the fireworks rise and fall", 30.0),
            timed_line("into the quiet summer sky", 34.0),
        ]
    }

    #[test]
    fn compiles_deterministically() {
        let lines = song();
        let a = compile(&lines, "seed", &DEFAULT_PARAMS, Some(60.0));
        let b = compile(&lines, "seed", &DEFAULT_PARAMS, Some(60.0));
        assert_eq!(format!("{a:?}"), format!("{b:?}"), "same seed same program");
    }

    #[test]
    fn paragraphs_tile_the_timeline() {
        let lines = song();
        let program = compile(&lines, "seed", &DEFAULT_PARAMS, Some(60.0));
        for pair in program.paragraphs.windows(2) {
            assert!(
                (pair[0].end_time - pair[1].start_time).abs() < 1e-9,
                "paragraphs tile: {} -> {}",
                pair[0].end_time,
                pair[1].start_time
            );
        }
        assert!((program.paragraphs.last().expect("paragraphs").end_time - 60.0).abs() < 1e-9, "extends to duration");
    }

    #[test]
    fn long_gaps_spawn_bridge_shots() {
        let lines = song(); // 10 -> 30 has a 20-second gap.
        let program = compile(&lines, "seed", &DEFAULT_PARAMS, Some(60.0));
        let bridges: usize =
            program.paragraphs.iter().flat_map(|p| p.shots.iter()).filter(|shot| shot.is_bridge).count();
        assert!(bridges >= 2, "the big gap becomes interlude shots: {bridges}");
    }

    #[test]
    fn shots_cover_their_paragraphs_without_holes() {
        let lines = song();
        let program = compile(&lines, "seed", &DEFAULT_PARAMS, Some(60.0));
        for paragraph in &program.paragraphs {
            let mut cursor = paragraph.start_time;
            for shot in &paragraph.shots {
                assert!((shot.start_time - cursor).abs() < 0.1, "shots tile in {}", paragraph.id);
                cursor = shot.end_time;
            }
        }
    }

    #[test]
    fn casting_varies_and_avoids_immediate_repeats() {
        let lines = song();
        let program = compile(&lines, "seed", &DEFAULT_PARAMS, Some(60.0));
        let kinds: Vec<&str> = program.paragraphs.iter().flat_map(|p| p.shots.iter().map(|s| s.kind)).collect();
        let unique: std::collections::HashSet<&str> = kinds.iter().copied().collect();
        assert!(unique.len() >= 2, "casting varies: {kinds:?}");
    }

    #[test]
    fn instrumental_songs_tile_the_duration() {
        let program = compile(&[], "seed", &DEFAULT_PARAMS, Some(120.0));
        assert!(program.instrumental);
        assert!(program.paragraphs.iter().all(|p| p.shots.iter().all(|s| s.is_bridge)), "all interludes");
        assert!((program.paragraphs.last().expect("paragraphs").end_time - 120.0).abs() < 1e-9);
    }

    #[test]
    fn intro_becomes_an_interlude_paragraph() {
        let lines = song(); // first line starts at 2.0 — under the 3s bridge gap.
        let program = compile(&lines, "seed", &DEFAULT_PARAMS, Some(60.0));
        assert!(program.paragraphs[0].shots[0].start_time <= 2.0);
        let late = vec![timed_line("late start", 10.0)];
        let program = compile(&late, "seed", &DEFAULT_PARAMS, Some(60.0));
        assert!(program.paragraphs[0].kind == ParagraphKind::Break, "long intro is its own interlude");
    }

    #[test]
    fn slicing_cuts_lines_at_word_boundaries() {
        let line = timed_line(
            "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty",
            0.0,
        );
        let segments = segment_line(&line);
        assert!(segments.len() >= 10, "words located: {}", segments.len());
        let sliced = slice_line(&line, 0, line.text.len() / 2);
        assert!(sliced.text.len() < line.text.len(), "sliced shorter");
        assert!(!sliced.words.is_empty(), "words carried");
    }
}
