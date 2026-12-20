// Original sonnet/sonnetProgram.ts: compiles unified lyrics into a seek-safe, deterministic
// PV timeline — paragraphs, shots, animation cues and transitions, all seeded.
use super::semantic::build_semantic_segments;
use super::types::{
    AnimationCue, CompiledLine, CueKind, Paragraph, ParagraphBoundary, ParagraphKind, Program, SHOT_KINDS, Shot,
    ShotCamera, ShotKind, TRANSITION_KINDS, Transition, TransitionKind,
};
use crate::seed_hash::hash_seed;
use folia_core::Line;
use folia_lyrics::RenderHints;
fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.clamp(min, max)
}
fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.5;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let middle = sorted.len() / 2;
    if sorted.len() % 2 == 0 { (sorted[middle - 1] + sorted[middle]) / 2.0 } else { sorted[middle] }
}
/// The visual tail may extend beyond authored timing, but never into the next line.
pub fn render_end_time(line: &Line, next_start: Option<f64>) -> f64 {
    line.start.max(RenderHints::of(line).render_end.min(next_start.unwrap_or(f64::INFINITY)))
}
pub fn paragraph_gap_threshold(lines: &[Line]) -> f64 {
    let gaps: Vec<f64> = lines
        .iter()
        .zip(lines.iter().skip(1))
        .map(|(line, next)| next.start - render_end_time(line, Some(next.start)).min(next.start))
        .filter(|gap| *gap > 0.0)
        .collect();
    clamp(median(&gaps) * 2.5, 1.25, 3.5)
}
fn metadata_changed(previous: &Line, next: &Line) -> bool {
    (previous.block_index.is_some() && next.block_index.is_some() && previous.block_index != next.block_index)
        || (previous.song_part.is_some() && next.song_part.is_some() && previous.song_part != next.song_part)
}
struct Draft {
    lines: Vec<CompiledLine>,
    boundary: ParagraphBoundary,
}
fn split_oversized(draft: Draft) -> Vec<Draft> {
    let mut output = Vec::new();
    let mut remaining = draft.lines;
    let mut boundary = draft.boundary;
    let mut loop_guard = 0;
    while remaining.len() > 6
        || (remaining.len() > 1 && remaining.last().expect("nonempty").render_end_time - remaining[0].line.start > 18.0)
    {
        if loop_guard > 1000 {
            break;
        }
        loop_guard += 1;
        let mut candidates: Vec<(usize, f64)> = remaining
            .iter()
            .enumerate()
            .skip(2)
            .take(remaining.len().saturating_sub(3))
            .filter_map(|(index, line)| {
                if index >= remaining.len() {
                    return None;
                }
                let gap = line.line.start - remaining[index - 1].render_end_time;
                if gap.is_nan() { None } else { Some((index, gap)) }
            })
            .collect();
        candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let raw_split = candidates.first().map_or(4.min(remaining.len() - 1), |&(index, _)| index);
        let split = raw_split.max(1);
        let rest = remaining.split_off(split);
        let lines_len = remaining.len();
        output.push(Draft { lines: remaining, boundary });
        remaining = rest;
        boundary = if lines_len >= 6 { ParagraphBoundary::LineCap } else { ParagraphBoundary::DurationCap };
    }
    output.push(Draft { lines: remaining, boundary });
    output
}
fn classify(lines: &[CompiledLine], index: usize, total: usize) -> ParagraphKind {
    if lines.iter().any(|item| {
        item.line.is_chorus
            || item
                .line
                .song_part
                .as_deref()
                .is_some_and(|part| part.to_lowercase().contains("chorus") || part.contains("副歌"))
    }) {
        return ParagraphKind::Chorus;
    }
    if lines.iter().any(|item| {
        item.line.song_part.as_deref().is_some_and(|part| {
            let lower = part.to_lowercase();
            lower.contains("bridge") || lower.contains("break") || part.contains("間奏") || part.contains("ブリッジ")
        })
    }) {
        return ParagraphKind::Break;
    }
    if index == total - 1 {
        return ParagraphKind::Outro;
    }
    let duration = lines.last().expect("nonempty").render_end_time - lines[0].line.start;
    let segment_count: usize =
        lines.iter().map(|line| line.segments.iter().filter(|segment| segment.is_word_like).count()).sum();
    let punctuation_count: usize =
        lines.iter().map(|line| line.line.text.matches(['!', '?', '！', '？', '…']).count()).sum();
    if duration <= 3.5 || segment_count <= 3 {
        return ParagraphKind::Breath;
    }
    if punctuation_count >= 2 || segment_count as f64 / duration.max(1.0) > 2.5 {
        return ParagraphKind::Lift;
    }
    ParagraphKind::Verse
}
/// Seed-ordered pick that avoids repeating the previous choice.
fn choose_without_repeat<T: Copy + PartialEq>(choices: &[T], seed: &str, previous: Option<T>) -> T {
    let start = (hash_seed(seed) as usize) % choices.len();
    for offset in 0..choices.len() {
        let candidate = choices[(start + offset) % choices.len()];
        if Some(candidate) != previous {
            return candidate;
        }
    }
    choices[start]
}
fn build_cues(lines: &[CompiledLine]) -> Vec<AnimationCue> {
    let segments: Vec<&super::types::SemanticSegment> =
        lines.iter().flat_map(|line| line.segments.iter()).filter(|segment| !segment.text.is_empty()).collect();
    let count = segments.len();
    segments
        .iter()
        .enumerate()
        .map(|(index, segment)| AnimationCue {
            at: segment.start_time,
            duration: (segment.end_time - segment.start_time).max(0.08),
            kind: if index + 1 == count { CueKind::Accent } else { CueKind::Enter },
            segment_start: index,
            segment_end: index + 1,
        })
        .collect()
}
/// Groups up to 4 lines, at most 6 seconds total, so shots reuse background motion graphics.
fn group_shot_lines(lines: &[CompiledLine]) -> Vec<Vec<CompiledLine>> {
    let mut groups: Vec<Vec<CompiledLine>> = Vec::new();
    let mut current: Vec<CompiledLine> = Vec::new();
    let mut group_start = 0.0;
    for line in lines {
        if current.is_empty() {
            group_start = line.line.start;
            current.push(line.clone());
        } else {
            let duration_so_far = line.render_end_time - group_start;
            if current.len() < 4 && duration_so_far <= 6.0 {
                current.push(line.clone());
            } else {
                groups.push(std::mem::take(&mut current));
                group_start = line.line.start;
                current.push(line.clone());
            }
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}
fn build_shots(
    lines: &[CompiledLine],
    kind: ParagraphKind,
    paragraph_index: usize,
    seed: &str,
    previous_kind: Option<ShotKind>,
) -> Vec<Shot> {
    let mut last_kind = previous_kind;
    group_shot_lines(lines)
        .into_iter()
        .enumerate()
        .map(|(shot_index, group)| {
            let signature = group.iter().map(|item| item.line.text.as_str()).collect::<Vec<_>>().join("|");
            let mut shot_kind = choose_without_repeat(
                &SHOT_KINDS,
                &format!("{seed}:{paragraph_index}:{shot_index}:{signature}"),
                last_kind,
            );
            let word_count: usize =
                group.iter().map(|item| item.segments.iter().filter(|segment| segment.is_word_like).count()).sum();
            if kind == ParagraphKind::Breath && shot_index == 0 && word_count <= 2 {
                shot_kind = ShotKind::QuietTableau;
            }
            if kind == ParagraphKind::Chorus && shot_kind == ShotKind::QuietTableau {
                shot_kind = ShotKind::TypeImpact;
            }
            last_kind = Some(shot_kind);
            let random = hash_seed(&format!("{seed}:{paragraph_index}:{shot_index}:camera"));
            let zoom_random = ((random >> 16) & 255) as f64 / 255.0;
            // Medium close-up bias: framing should feel intimate with the current word; only
            // composition-first layouts stay wider.
            let zoom_base = match shot_kind {
                ShotKind::PosterBlocks => 1.02,
                ShotKind::QuietTableau => 1.12,
                _ => 1.22,
            };
            let zoom_span = match shot_kind {
                ShotKind::PosterBlocks => 0.16,
                ShotKind::QuietTableau => 0.2,
                _ => 0.26,
            };
            Shot {
                id: format!("p{paragraph_index}-s{shot_index}"),
                kind: shot_kind,
                start_time: group[0].line.start,
                end_time: group.last().expect("nonempty").render_end_time,
                line_indices: group.iter().map(|item| item.source_index).collect(),
                cues: build_cues(&group),
                camera: ShotCamera {
                    x: ((random & 255) as f64 / 255.0 - 0.5) * 0.18,
                    y: (((random >> 8) & 255) as f64 / 255.0 - 0.5) * 0.14,
                    zoom: zoom_base + zoom_random * zoom_span,
                    rotation: (((random >> 24) & 255) as f64 / 255.0 - 0.5) * 0.08,
                },
            }
        })
        .collect()
}
/// Compiles unified lyrics into the deterministic PV timeline.
pub fn compile(lines: &[Line], seed: &str) -> Program {
    let compiled: Vec<CompiledLine> = lines
        .iter()
        .enumerate()
        .map(|(source_index, line)| CompiledLine {
            source_index,
            line: line.clone(),
            render_end_time: render_end_time(line, lines.get(source_index + 1).map(|next| next.start)),
            segments: build_semantic_segments(line),
        })
        .collect();
    let gap_threshold = paragraph_gap_threshold(lines);
    let mut drafts: Vec<Draft> = Vec::new();
    let mut current = Draft { lines: Vec::new(), boundary: ParagraphBoundary::SongStart };
    for (index, line) in compiled.iter().enumerate() {
        let previous = index.checked_sub(1).and_then(|at| compiled.get(at));
        let gap = previous.map_or(0.0, |previous| line.line.start - previous.render_end_time);
        let boundary = if previous.is_some_and(|previous| metadata_changed(&previous.line, &line.line)) {
            Some(ParagraphBoundary::Metadata)
        } else if previous.is_some() && gap >= gap_threshold {
            Some(ParagraphBoundary::TimeGap)
        } else {
            None
        };
        if boundary.is_some() && !current.lines.is_empty() {
            drafts.extend(split_oversized(std::mem::replace(
                &mut current,
                Draft { lines: Vec::new(), boundary: boundary.unwrap() },
            )));
        }
        current.lines.push(line.clone());
    }
    if !current.lines.is_empty() {
        drafts.extend(split_oversized(current));
    }
    let mut previous_shot: Option<ShotKind> = None;
    let mut previous_transition: Option<TransitionKind> = None;
    let total = drafts.len();
    let paragraphs: Vec<Paragraph> = drafts
        .into_iter()
        .enumerate()
        .map(|(index, draft)| {
            let kind = classify(&draft.lines, index, total);
            let shots = build_shots(&draft.lines, kind, index, seed, previous_shot);
            previous_shot = shots.last().map(|shot| shot.kind).or(previous_shot);
            let end_time = draft.lines.last().expect("nonempty").render_end_time;
            let transition_kind = if index + 1 < total {
                Some(choose_without_repeat(
                    &TRANSITION_KINDS,
                    &format!("{seed}:{index}:transition"),
                    previous_transition,
                ))
            } else {
                None
            };
            if let Some(kind) = transition_kind {
                previous_transition = Some(kind);
            }
            Paragraph {
                id: format!("sonnet-p{index}"),
                kind,
                boundary: draft.boundary,
                start_time: draft.lines[0].line.start,
                end_time,
                lines: draft.lines,
                shots,
                transition_out: transition_kind.map(|kind| Transition { kind, start_time: 0.0, end_time: 0.0 }),
            }
        })
        .collect();
    // Transition times need the next paragraph's first line start; resolve in a second pass.
    let mut paragraphs = paragraphs;
    for index in 0..paragraphs.len() {
        let Some(mut transition) = paragraphs[index].transition_out else { continue };
        let end_time = paragraphs[index].end_time;
        let transition_end = paragraphs.get(index + 1).map_or(end_time, |next| next.start_time);
        let gap = transition_end - end_time;
        let duration = (if gap > 0.0 { gap * 0.5 } else { 0.2 }).clamp(0.16, 0.3);
        transition.end_time = transition_end;
        transition.start_time = paragraphs[index].start_time.max(transition_end - duration);
        paragraphs[index].transition_out = Some(transition);
    }
    Program { version: 1, seed: seed.to_owned(), paragraph_gap_threshold: gap_threshold, paragraphs }
}
pub fn paragraph_index_at(program: &Program, time: f64) -> usize {
    let mut found = 0;
    for (index, paragraph) in program.paragraphs.iter().enumerate() {
        if time >= paragraph.start_time {
            found = index;
        } else {
            break;
        }
    }
    found
}
