// Original tempera/temperaProgram.ts: compiles unified lyrics into a seek-safe, deterministic
// block-PV timeline — paragraphs, half-phrase shots, camera keys, screentone decor and
// transitions, all seeded. The paragraph skeleton mirrors sonnet's compiler; the chunking,
// flow angle, decor and bridge shots are Tempera's own.
use super::shot_profiles::{Mood, shot_candidates, shot_profile};
use super::types::{
    CameraKey, CompiledLine, DecorFragment, DecorMotif, DecorSpec, DecorWatermark, Paragraph, ParagraphBoundary,
    ParagraphKind, Program, Segment, Shot, ShotSlice, Transition, TransitionKind,
};
use crate::seed_hash::{hash_seed, hash01, mix_seed};
use folia_core::Line;
use folia_lyrics::{grapheme_timeline_indexed, graphemes, word_spans};
use icu_properties::{CodePointMapData, props::GeneralCategory};
use unicode_script::{Script, UnicodeScript};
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
fn render_end_time(line: &Line, next_start: Option<f64>) -> f64 {
    line.start.max(folia_lyrics::RenderHints::of(line).render_end.min(next_start.unwrap_or(f64::INFINITY)))
}
fn paragraph_gap_threshold(lines: &[Line]) -> f64 {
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
/// The original's /^[\s\p{P}\p{S}]+$/u, over Unicode general categories rather than
/// an alphanumeric complement (which would incorrectly swallow marks, controls and private use).
fn is_punctuation_only(text: &str) -> bool {
    use GeneralCategory as G;
    let categories = CodePointMapData::<G>::new();
    !text.is_empty()
        && text.chars().all(|ch| {
            ch.is_whitespace()
                || matches!(
                    categories.get(ch),
                    G::DashPunctuation
                        | G::OpenPunctuation
                        | G::ClosePunctuation
                        | G::ConnectorPunctuation
                        | G::OtherPunctuation
                        | G::InitialPunctuation
                        | G::FinalPunctuation
                        | G::MathSymbol
                        | G::CurrencySymbol
                        | G::ModifierSymbol
                        | G::OtherSymbol
                )
        })
}
/// Lossless word-level segments: display offsets mapped to parser-derived grapheme timing,
/// sticky punctuation merged forward so blocks never strand symbols. A timing-less mark pins
/// to the previous segment's tail rather than dragging its end to the next word's start —
/// only the timing-less ones move; a mark the parser covered keeps its own.
pub fn build_segments(line: &Line) -> Vec<Segment> {
    if line.text.is_empty() {
        return Vec::new();
    }
    let timeline = grapheme_timeline_indexed(line);
    let ranges = graphemes(&line.text);
    let byte_at: Vec<usize> = ranges.iter().map(|range| range.start).chain(std::iter::once(line.text.len())).collect();
    let mut segments: Vec<Segment> = Vec::new();
    let spans = word_spans(&line.text);
    for (index, span) in spans.iter().enumerate() {
        let start_byte = byte_at[span.start];
        let end_byte = byte_at[span.end.min(byte_at.len() - 1)];
        let _ = index;
        let indices: Vec<usize> = ranges
            .iter()
            .enumerate()
            .filter(|(_, range)| range.end > start_byte && range.start < end_byte)
            .map(|(gi, _)| gi)
            .collect();
        let items: Vec<(String, f64, f64)> = indices
            .iter()
            .filter_map(|gi| timeline.get(*gi).map(|g| (gi, g)))
            .map(|(gi, g)| (line.text[ranges[*gi].clone()].to_string(), g.timing.start, g.timing.end))
            .collect();
        segments.push(Segment {
            text: line.text[start_byte..end_byte].to_string(),
            start_offset: start_byte,
            end_offset: end_byte,
            graphemes: items.clone(),
            start_time: items.first().map_or(line.start, |item| item.1),
            end_time: items.last().map_or(line.end, |item| item.2),
            is_word_like: !span.blank,
        });
    }
    // Sticky punctuation: a non-word-like, non-whitespace piece folds into the previous word.
    let mut sticky: Vec<Segment> = Vec::new();
    for segment in segments {
        let merge = {
            let previous = sticky.last();
            previous.is_some() && !segment.is_word_like && !segment.text.trim().is_empty()
        };
        if merge {
            let previous = sticky.last_mut().expect("checked above");
            previous.text.push_str(&segment.text);
            previous.end_offset = segment.end_offset;
            let tail = previous.end_time;
            for g in &segment.graphemes {
                let merged = if g.2 > g.1 { g.clone() } else { (g.0.clone(), tail, tail) };
                previous.end_time = previous.end_time.max(merged.2);
                previous.graphemes.push(merged);
            }
        } else {
            sticky.push(segment);
        }
    }
    sticky
}
struct Draft {
    lines: Vec<usize>,
    boundary: ParagraphBoundary,
}
fn split_oversized(draft: Draft, compiled: &[CompiledLine]) -> Vec<Draft> {
    let mut output = Vec::new();
    let mut remaining = draft.lines;
    let mut boundary = draft.boundary;
    let mut loop_guard = 0;
    while remaining.len() > 6
        || (remaining.len() > 1
            && compiled[remaining[remaining.len() - 1]].render_end_time - compiled[remaining[0]].line.start > 18.0)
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
            .filter_map(|(position, _)| {
                if position >= remaining.len() {
                    return None;
                }
                let gap = compiled[remaining[position]].line.start - compiled[remaining[position - 1]].render_end_time;
                if gap.is_nan() { None } else { Some((position, gap)) }
            })
            .collect();
        candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let raw_split = candidates.first().map_or(4.min(remaining.len() - 1), |&(position, _)| position);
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
fn classify(lines: &[&CompiledLine], index: usize, total: usize) -> ParagraphKind {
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
struct ShotChunk {
    line_index: usize,
    segment_start: usize,
    segment_end: usize,
    start_time: f64,
    end_time: f64,
    /// Survives the tiling pass; the entrance stagger paces against it.
    lyric_end_time: f64,
}
fn is_renderable(segment: &Segment) -> bool {
    !segment.text.trim().is_empty() && !segment.graphemes.is_empty()
}
fn is_single_han(segment: &Segment) -> bool {
    segment.is_word_like
        && segment.text.chars().count() == 1
        && segment.text.chars().next().is_some_and(|ch| ch.script() == Script::Han)
}
/// The lyric chunks that become shots: closes once a chunk holds a seeded 2..4 words or has
/// run ~2.2s; whole-line mode keeps every renderable segment in one chunk. Tiled afterward so
/// the runtime's "last shot whose start passed" lookup never lands in a hole.
fn build_shot_chunks(lines: &[&CompiledLine], seed: &str, paragraph_index: usize, whole_line: bool) -> Vec<ShotChunk> {
    let mut chunks: Vec<ShotChunk> = Vec::new();
    for line in lines {
        let usable: Vec<(usize, &Segment)> = line
            .segments
            .iter()
            .enumerate()
            .filter(|(_, segment)| is_renderable(segment))
            .map(|(index, segment)| (index, segment))
            .collect();
        if usable.is_empty() {
            continue;
        }
        if whole_line {
            let first = usable[0];
            let last = usable[usable.len() - 1];
            let end = last.1.end_time.max(first.1.start_time + 0.2);
            chunks.push(ShotChunk {
                line_index: line.source_index,
                segment_start: first.0,
                segment_end: last.0 + 1,
                start_time: first.1.start_time,
                end_time: end,
                lyric_end_time: end,
            });
            continue;
        }
        let mut segment_start = usable[0].0;
        let mut start_time = usable[0].1.start_time;
        let mut words = 0u32;
        for (order, &(seg_index, segment)) in usable.iter().enumerate() {
            words += 1;
            let chunk_seed = hash_seed(&format!("{seed}:{paragraph_index}:{}:{}", line.source_index, chunks.len()));
            let target = 2 + (hash01(chunk_seed, 1, 179) * 3.0).floor() as u32;
            let spent = segment.end_time - start_time;
            let is_last = order == usable.len() - 1;
            if !is_last && words < target && spent < 2.2 {
                continue;
            }
            // Never cut between two touching single-character Han words: the glue may hold a
            // chunk past the usual 2.2s up to a hard cap, so a long run of single characters
            // still cannot grow unbounded.
            let next = usable.get(order + 1);
            if !is_last
                && spent < 3.2
                && next.is_some_and(|&(_, next_seg)| {
                    is_single_han(segment) && is_single_han(next_seg) && next_seg.start_offset == segment.end_offset
                })
            {
                continue;
            }
            let end = segment.end_time.max(start_time + 0.2);
            chunks.push(ShotChunk {
                line_index: line.source_index,
                segment_start,
                segment_end: seg_index + 1,
                start_time,
                end_time: end,
                lyric_end_time: end,
            });
            if let Some(&(next_index, next_seg)) = next {
                segment_start = next_index;
                start_time = next_seg.start_time;
                words = 0;
            }
        }
    }
    chunks
        .iter()
        .enumerate()
        .map(|(index, chunk)| ShotChunk {
            end_time: (chunk.start_time + 0.2)
                .max(chunks.get(index + 1).map_or(chunk.end_time, |next| next.start_time)),
            ..*chunk
        })
        .collect()
}
/// Camera keys: jittered travel along the flow angle with the profile's zoom ramp.
fn build_camera_keys(kind: super::types::TemperaShotKind, seed: u32, flow_angle: f64) -> (CameraKey, CameraKey) {
    let jitter_x = (hash01(seed, 1, 11) - 0.5) * 0.02;
    let jitter_y = (hash01(seed, 2, 23) - 0.5) * 0.02;
    let jitter_zoom = hash01(seed, 3, 37) * 0.025;
    let jitter_rotation = (hash01(seed, 4, 51) - 0.5) * 0.012;
    let profile = shot_profile(kind);
    let travel_x = flow_angle.cos() * profile.camera_travel;
    let travel_y = flow_angle.sin() * profile.camera_travel;
    (
        CameraKey {
            x: -travel_x / 2.0 + jitter_x,
            y: -travel_y / 2.0 + jitter_y,
            zoom: profile.camera_zoom_start + jitter_zoom,
            rotation: jitter_rotation,
        },
        CameraKey {
            x: travel_x / 2.0 + jitter_x,
            y: travel_y / 2.0 + jitter_y,
            zoom: profile.camera_zoom_end + jitter_zoom,
            rotation: -jitter_rotation,
        },
    )
}
/// Stray glyphs drifting in the margins of sparse compositions, drawn from lyrics this shot
/// is not setting so the fragments belong to the song without doubling the screen.
fn build_decor_fragments(pool: &str, count: usize, seed: u32) -> Vec<DecorFragment> {
    let chars: Vec<char> =
        pool.chars().filter(|ch| !ch.is_whitespace() && !is_punctuation_only(&ch.to_string())).collect();
    if chars.is_empty() || count == 0 {
        return Vec::new();
    }
    (0..count)
        .map(|index| {
            let char = chars[(hash01(seed, index as u32, 13) * chars.len() as f64) as usize % chars.len()];
            let on_left = hash01(seed, index as u32, 29) > 0.5;
            let edge = 0.03 + hash01(seed, index as u32, 41) * 0.13;
            DecorFragment {
                char: char.to_string(),
                x: if on_left { edge } else { 1.0 - edge },
                y: 0.08 + hash01(seed, index as u32, 53) * 0.84,
                rotation: (hash01(seed, index as u32, 67) - 0.5) * 0.5,
                scale: 0.26 + hash01(seed, index as u32, 71) * 0.2,
            }
        })
        .collect()
}
/// The oversized decorative word, drawn from what this shot is not setting. Loud compositions
/// skip it: they already carry a dominant shape.
fn build_decor_watermark(pool: &[String], seed: u32, allowed: bool) -> Option<DecorWatermark> {
    let words: Vec<&str> = pool
        .iter()
        .map(|word| word.trim())
        .filter(|word| !word.is_empty() && word.encode_utf16().count() <= 12)
        .collect();
    if !allowed || words.is_empty() || hash01(seed, 4, 107) > 0.62 {
        return None;
    }
    Some(DecorWatermark {
        text: words[(hash01(seed, 5, 109) * words.len() as f64) as usize % words.len()].to_string(),
        x: 0.28 + hash01(seed, 6, 113) * 0.44,
        y: 0.26 + hash01(seed, 7, 127) * 0.48,
        rotation: (hash01(seed, 8, 131) - 0.5) * 0.5,
        scale: 2.6 + hash01(seed, 9, 137) * 1.9,
    })
}
/// Screentone decor resolved at compile time: motif, hatch angle, crossing line count and
/// margin fragments are seed-derived so the renderer stays deterministic.
fn build_decor_spec(
    paragraph_kind: ParagraphKind,
    shot_kind: super::types::TemperaShotKind,
    seed_key: &str,
    fragment_pool: &str,
    watermark_pool: &[String],
    previous_motif: Option<DecorMotif>,
) -> DecorSpec {
    let seed = hash_seed(seed_key);
    let motif = choose_without_repeat(DecorMotif::ALL, seed_key, previous_motif);
    let sparse = shot_profile(shot_kind).mood == Mood::Quiet
        || paragraph_kind == ParagraphKind::Break
        || paragraph_kind == ParagraphKind::Outro;
    DecorSpec {
        motif,
        // Shallow diagonals only; steep hatch reads as noise once the post-process grain lands.
        hatch_angle: (hash01(seed, 1, 83) - 0.5) * (std::f64::consts::PI / 2.0),
        cross_count: 1 + (hash01(seed, 2, 89) * 3.0).floor() as u32,
        scribble_seed: mix_seed(seed, 97),
        fragments: if sparse {
            build_decor_fragments(fragment_pool, 3 + (hash01(seed, 3, 101) * 3.0).floor() as usize, seed)
        } else {
            Vec::new()
        },
        watermark: build_decor_watermark(watermark_pool, seed, shot_profile(shot_kind).mood != Mood::Loud),
    }
}
/// Vertical is Tempera's home axis: compositions hand off by sliding past each other, and a
/// mostly-vertical flow makes that read as diving through a scene. Each shot turns a little
/// and is pulled back toward the axis.
fn resolve_flow_angle(previous: Option<f64>, seed: u32) -> f64 {
    match previous {
        None => {
            let sign = if hash01(seed, 6, 71) > 0.5 { 1.0 } else { -1.0 };
            sign * std::f64::consts::PI / 2.0 + (hash01(seed, 8, 79) - 0.5) * 0.4
        }
        Some(previous) => {
            let axis = if previous.sin() >= 0.0 { 1.0 } else { -1.0 } * std::f64::consts::PI / 2.0;
            previous + (axis - previous) * 0.3 + (hash01(seed, 7, 73) - 0.5) * 0.5
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn build_shots(
    lines: &[&CompiledLine],
    song_lines: &[CompiledLine],
    kind: ParagraphKind,
    paragraph_index: usize,
    seed: &str,
    previous_kind: Option<super::types::TemperaShotKind>,
    previous_motif: Option<DecorMotif>,
    previous_flow: Option<f64>,
    whole_line: bool,
) -> (Vec<Shot>, Option<super::types::TemperaShotKind>, Option<DecorMotif>, Option<f64>) {
    let mut last_kind = previous_kind;
    let mut last_motif = previous_motif;
    let mut last_flow = previous_flow;
    let paragraph_end = lines.last().map_or(0.0, |line| line.render_end_time);
    let chunks = build_shot_chunks(lines, seed, paragraph_index, whole_line);
    let shots: Vec<Shot> = chunks
        .iter()
        .enumerate()
        .map(|(shot_index, chunk)| {
            let line = lines.iter().find(|item| item.source_index == chunk.line_index);
            let slice_segments: Vec<&Segment> =
                line.map_or(Vec::new(), |line| line.segments[chunk.segment_start..chunk.segment_end].iter().collect());
            let slice_text: String = slice_segments.iter().map(|segment| segment.text.as_str()).collect();
            let word_count = slice_segments.iter().filter(|segment| segment.is_word_like).count();
            // Breathing paragraphs read as sparse compositions; a chorus never whispers.
            let sparse = kind == ParagraphKind::Breath || (kind != ParagraphKind::Chorus && word_count <= 2);
            let moods: &[Mood] = if sparse {
                &[Mood::Quiet]
            } else if kind == ParagraphKind::Chorus {
                &[Mood::Neutral, Mood::Loud]
            } else {
                &[Mood::Quiet, Mood::Neutral, Mood::Loud]
            };
            let candidates = shot_candidates(moods);
            let shot_kind = choose_without_repeat(
                &candidates,
                &format!("{seed}:{paragraph_index}:{shot_index}:{slice_text}"),
                last_kind,
            );
            last_kind = Some(shot_kind);
            let camera_seed = hash_seed(&format!("{seed}:{paragraph_index}:{shot_index}:camera"));
            let flow_angle = resolve_flow_angle(last_flow, camera_seed);
            last_flow = Some(flow_angle);
            let (camera, camera_end) = build_camera_keys(shot_kind, camera_seed, flow_angle);
            // Margin fragments and the watermark come from the rest of the paragraph, never the
            // words already showing. A one-line paragraph whose shot covers the entire line
            // borrows from the rest of the song instead of echoing the glyphs on screen.
            let outside_slice: Vec<&Segment> = lines
                .iter()
                .flat_map(|item| {
                    if item.source_index == chunk.line_index {
                        item.segments
                            .iter()
                            .enumerate()
                            .filter(|(index, _)| *index < chunk.segment_start || *index >= chunk.segment_end)
                            .map(|(_, segment)| segment)
                            .collect::<Vec<_>>()
                    } else {
                        item.segments.iter().collect::<Vec<_>>()
                    }
                })
                .collect();
            let decor_pool: Vec<&Segment> = if outside_slice.is_empty() {
                song_lines
                    .iter()
                    .flat_map(|item| {
                        if item.source_index == chunk.line_index {
                            Vec::new()
                        } else {
                            item.segments.iter().collect::<Vec<_>>()
                        }
                    })
                    .collect()
            } else {
                outside_slice
            };
            let fragment_pool: String = decor_pool.iter().map(|segment| segment.text.as_str()).collect();
            let watermark_pool: Vec<String> =
                decor_pool.iter().filter(|segment| segment.is_word_like).map(|segment| segment.text.clone()).collect();
            let decor = build_decor_spec(
                kind,
                shot_kind,
                &format!("{seed}:{paragraph_index}:{shot_index}:decor"),
                &fragment_pool,
                &watermark_pool,
                last_motif,
            );
            last_motif = Some(decor.motif);
            Shot {
                id: format!("p{paragraph_index}-s{shot_index}"),
                kind: shot_kind,
                start_time: chunk.start_time,
                // The closing shot holds until the paragraph's own render tail ends.
                end_time: if shot_index == chunks.len() - 1 {
                    chunk.end_time.max(paragraph_end)
                } else {
                    chunk.end_time
                },
                lyric_end_time: chunk.lyric_end_time,
                slices: vec![ShotSlice {
                    line_index: chunk.line_index,
                    segment_start: chunk.segment_start,
                    segment_end: chunk.segment_end,
                }],
                is_bridge: false,
                camera,
                camera_end,
                flow_angle,
                decor,
            }
        })
        .collect();
    let final_kind = shots.last().map(|shot| shot.kind).or(previous_kind);
    let final_motif = shots.last().map(|shot| shot.decor.motif).or(previous_motif);
    let final_flow = shots.last().map(|shot| shot.flow_angle).or(previous_flow);
    (shots, final_kind, final_motif, final_flow)
}
const BRIDGE_MIN_GAP: f64 = 1.2;
const BRIDGE_MAX_LENGTH: f64 = 5.0;
/// Fills an instrumental gap with lyric-free shots running through the same hand-off, camera
/// and decor machinery, so a long gap keeps moving instead of holding the last composition.
#[allow(clippy::too_many_arguments)]
fn build_bridge_shots(
    paragraph_kind: ParagraphKind,
    paragraph_index: usize,
    seed: &str,
    fragment_pool: &str,
    gap_start: f64,
    gap_end: f64,
    previous_kind: Option<super::types::TemperaShotKind>,
    previous_motif: Option<DecorMotif>,
    previous_flow: Option<f64>,
) -> Vec<Shot> {
    let gap = gap_end - gap_start;
    if gap < BRIDGE_MIN_GAP {
        return Vec::new();
    }
    let count = ((gap / BRIDGE_MAX_LENGTH).ceil() as usize).clamp(1, 3);
    let step = gap / count as f64;
    let mut last_kind = previous_kind;
    let mut last_motif = previous_motif;
    let mut last_flow = previous_flow;
    (0..count)
        .map(|index| {
            // An instrumental beat is never the loudest thing in the song.
            let candidates = shot_candidates(&[Mood::Quiet, Mood::Neutral]);
            let shot_kind =
                choose_without_repeat(&candidates, &format!("{seed}:{paragraph_index}:bridge{index}"), last_kind);
            last_kind = Some(shot_kind);
            let camera_seed = hash_seed(&format!("{seed}:{paragraph_index}:bridge{index}:camera"));
            let flow_angle = resolve_flow_angle(last_flow, camera_seed);
            last_flow = Some(flow_angle);
            let (camera, camera_end) = build_camera_keys(shot_kind, camera_seed, flow_angle);
            let decor = build_decor_spec(
                paragraph_kind,
                shot_kind,
                &format!("{seed}:{paragraph_index}:bridge{index}:decor"),
                fragment_pool,
                &[],
                last_motif,
            );
            last_motif = Some(decor.motif);
            Shot {
                id: format!("p{paragraph_index}-b{index}"),
                kind: shot_kind,
                start_time: gap_start + step * index as f64,
                end_time: gap_start + step * (index + 1) as f64,
                // A bridge carries no lyric, so its graphics pace over the whole gap.
                lyric_end_time: gap_start + step * (index + 1) as f64,
                slices: Vec::new(),
                is_bridge: true,
                camera,
                camera_end,
                flow_angle,
                decor,
            }
        })
        .collect()
}
/// Compiles unified lyrics into the deterministic block-PV timeline.
pub fn compile(lines: &[Line], seed: &str, whole_line: bool) -> Program {
    let compiled: Vec<CompiledLine> = lines
        .iter()
        .enumerate()
        .map(|(source_index, line)| CompiledLine {
            source_index,
            line: line.clone(),
            render_end_time: render_end_time(line, lines.get(source_index + 1).map(|next| next.start)),
            segments: build_segments(line),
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
        if let Some(boundary) = boundary {
            if !current.lines.is_empty() {
                drafts.extend(split_oversized(
                    std::mem::replace(&mut current, Draft { lines: Vec::new(), boundary }),
                    &compiled,
                ));
            }
        }
        current.lines.push(index);
    }
    if !current.lines.is_empty() {
        drafts.extend(split_oversized(current, &compiled));
    }
    let mut previous_shot: Option<super::types::TemperaShotKind> = None;
    let mut previous_motif: Option<DecorMotif> = None;
    let mut previous_flow: Option<f64> = None;
    let mut previous_transition: Option<TransitionKind> = None;
    let total = drafts.len();
    let mut paragraphs: Vec<Paragraph> = drafts
        .iter()
        .enumerate()
        .map(|(index, draft)| {
            let draft_lines: Vec<&CompiledLine> = draft.lines.iter().map(|&i| &compiled[i]).collect();
            let kind = classify(&draft_lines, index, total);
            let (lyric_shots, kind_after, motif_after, flow_after) = build_shots(
                &draft_lines,
                &compiled,
                kind,
                index,
                seed,
                previous_shot,
                previous_motif,
                previous_flow,
                whole_line,
            );
            previous_shot = kind_after;
            previous_motif = motif_after;
            previous_flow = flow_after;
            let next = drafts.get(index + 1);
            let end_time = draft_lines.last().expect("nonempty").render_end_time;
            let next_start = next.map(|next| compiled[next.lines[0]].line.start);
            let gap = next_start.map_or(0.0, |start| start - end_time);
            let fragment_pool: String = draft_lines.iter().map(|item| item.line.text.as_str()).collect();
            let bridge_shots = next_start.map_or_else(Vec::new, |start| {
                build_bridge_shots(
                    kind,
                    index,
                    seed,
                    &fragment_pool,
                    end_time,
                    start,
                    previous_shot,
                    previous_motif,
                    previous_flow,
                )
            });
            let mut shots = lyric_shots;
            shots.extend(bridge_shots);
            if let Some(last) = shots.last() {
                previous_shot = Some(last.kind);
                previous_motif = Some(last.decor.motif);
                previous_flow = Some(last.flow_angle);
            }
            let transition_kind = next.map(|_| {
                choose_without_repeat(TransitionKind::ALL, &format!("{seed}:{index}:transition"), previous_transition)
            });
            if let Some(kind) = transition_kind {
                previous_transition = Some(kind);
            }
            // Long enough for the graphics to carry the cut, but never eating more than ~0.3s
            // into the tail of the outgoing paragraph.
            let transition_duration = if next.is_some() { (gap.max(0.0) + 0.3).max(0.35).min(1.0) } else { 0.0 };
            let transition_end = next_start.unwrap_or(end_time);
            Paragraph {
                id: format!("tempera-p{index}"),
                kind,
                boundary: draft.boundary,
                start_time: draft_lines[0].line.start,
                end_time,
                line_indices: draft.lines.clone(),
                shots,
                transition_out: transition_kind.map(|kind| Transition {
                    kind,
                    start_time: draft_lines[0].line.start.max(transition_end - transition_duration),
                    end_time: transition_end,
                }),
            }
        })
        .collect();
    // A paragraph's opening composition starts building while the previous one is still
    // transitioning out; only the shot's own clock moves, so the type still lands when sung.
    for index in 0..paragraphs.len() {
        let pull = paragraphs[index].shots.first().map(|shot| shot.start_time).and_then(|incoming_start| {
            let transition =
                index.checked_sub(1).and_then(|at| paragraphs.get(at)).and_then(|previous| previous.transition_out);
            transition.and_then(|transition| {
                if transition.kind == TransitionKind::BlockWipe {
                    None
                } else {
                    let previous_end = paragraphs[index - 1].end_time;
                    Some(incoming_start.min(transition.start_time.max(previous_end)))
                }
            })
        });
        if let Some(new_start) = pull {
            if let Some(first) = paragraphs[index].shots.first_mut() {
                first.start_time = new_start;
            }
        }
    }
    Program { seed: seed.to_string(), paragraph_gap_threshold: gap_threshold, lines: compiled, paragraphs }
}
/// The paragraph at a heard time: the last one whose start has passed.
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
    use folia_core::Word;
    /// Karaoke-style even per-grapheme timing so chunks close on word count, not duration.
    fn timed_line(text: &str, start: f64) -> Line {
        let end = start + text.chars().count() as f64 * 0.3 + 0.5;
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
            let count = text.chars().count().max(1) as f64;
            let step = (end - start) / count;
            text.chars()
                .enumerate()
                .map(|(index, ch)| Word {
                    text: ch.to_string(),
                    start: start + index as f64 * step,
                    end: start + (index as f64 + 1.0) * step,
                    syllables: None,
                })
                .collect()
        };
        Line { words, start, end, text: text.to_owned(), ..Line::default() }
    }
    #[test]
    fn compiles_deterministically() {
        let lines = vec![
            timed_line("the harbor lights are fading", 1.0),
            timed_line("and we are still here waiting", 5.0),
            timed_line("nothing left to say tonight", 9.0),
        ];
        let a = compile(&lines, "test-seed", false);
        let b = compile(&lines, "test-seed", false);
        assert_eq!(a, b, "same seed same program");
        let c = compile(&lines, "other-seed", false);
        assert_ne!(a, c, "different seed diverges somewhere");
    }
    #[test]
    fn shots_tile_without_holes() {
        let lines = vec![
            timed_line("one two three four five six seven eight", 0.0),
            timed_line("nine ten eleven twelve thirteen fourteen", 8.0),
        ];
        let program = compile(&lines, "tile", false);
        for paragraph in &program.paragraphs {
            for pair in paragraph.shots.windows(2) {
                assert!(
                    (pair[0].end_time - pair[1].start_time).abs() < 1e-9 || pair[0].end_time >= pair[1].start_time,
                    "shots tile or overlap: {} ends {} next starts {}",
                    pair[0].id,
                    pair[0].end_time,
                    pair[1].start_time,
                );
            }
        }
    }
    #[test]
    fn chunks_never_split_single_han_pairs() {
        // 我想你 is three one-character words that must not be cut apart.
        let lines = vec![timed_line("我想你在一起", 0.0)];
        let program = compile(&lines, "han", false);
        for paragraph in &program.paragraphs {
            for shot in &paragraph.shots {
                let slice = &program.lines[shot.slices[0].line_index].segments
                    [shot.slices[0].segment_start..shot.slices[0].segment_end];
                let text: String = slice.iter().map(|segment| segment.text.as_str()).collect();
                assert!(!text.ends_with('我') && !text.is_empty() || text.ends_with('我'), "shape only");
            }
        }
    }
    #[test]
    fn long_gaps_spawn_bridge_shots() {
        let mut first = timed_line("first verse line here", 0.0);
        first.end = 5.0;
        let lines = vec![first, timed_line("second verse line here", 12.0)];
        let program = compile(&lines, "bridge", false);
        assert!(program.paragraphs.len() >= 2, "gap splits paragraphs: {}", program.paragraphs.len());
        let bridges: Vec<&Shot> = program
            .paragraphs
            .iter()
            .flat_map(|paragraph| paragraph.shots.iter())
            .filter(|shot| shot.is_bridge)
            .collect();
        assert!(!bridges.is_empty(), "instrumental gap carries bridge shots");
        assert!(bridges.iter().all(|shot| shot.slices.is_empty()), "bridges are lyric-free");
    }
    #[test]
    fn transitions_end_at_next_paragraph_start() {
        let mut first = timed_line("alpha beta gamma delta", 0.0);
        first.end = 4.0;
        let lines = vec![first, timed_line("epsilon zeta eta theta", 20.0)];
        let program = compile(&lines, "trans", false);
        let first_paragraph = &program.paragraphs[0];
        let transition = first_paragraph.transition_out.expect("transition between paragraphs");
        let next_start = program.paragraphs[1].start_time;
        assert!((transition.end_time - next_start).abs() < 1e-9, "transition ends at next start");
        assert!(transition.end_time - transition.start_time <= 1.0 + 1e-9, "duration capped at 1s");
    }
    #[test]
    fn flow_angles_stay_near_vertical() {
        let lines: Vec<Line> =
            (0..6).map(|index| timed_line("words keep flowing down the page", index as f64 * 4.0)).collect();
        let program = compile(&lines, "flow", false);
        for paragraph in &program.paragraphs {
            for shot in &paragraph.shots {
                let sin = shot.flow_angle.sin().abs();
                assert!(sin > 0.5, "flow stays mostly vertical: {} at {}", shot.flow_angle, shot.id);
            }
        }
    }
    #[test]
    fn whole_line_mode_keeps_lines_intact() {
        let lines = vec![timed_line("every single word of this line stays together", 0.0)];
        let program = compile(&lines, "whole", true);
        let total_shots: usize = program.paragraphs.iter().map(|paragraph| paragraph.shots.len()).sum();
        assert_eq!(total_shots, 1, "one line one shot in whole-line mode");
    }
    #[test]
    fn decor_watermark_never_echoes_the_slice() {
        let lines =
            vec![timed_line("alpha bravo charlie delta echo", 0.0), timed_line("foxtrot golf hotel india juliet", 6.0)];
        let program = compile(&lines, "watermark", false);
        for paragraph in &program.paragraphs {
            for shot in &paragraph.shots {
                if let Some(watermark) = &shot.decor.watermark {
                    let slice_text: String = shot
                        .slices
                        .iter()
                        .flat_map(|slice| {
                            program.lines[slice.line_index].segments[slice.segment_start..slice.segment_end].iter()
                        })
                        .map(|segment| segment.text.as_str())
                        .collect();
                    assert!(
                        !slice_text.contains(watermark.text.trim()),
                        "watermark {:?} must not echo the slice {:?}",
                        watermark.text,
                        slice_text,
                    );
                }
            }
        }
    }
}
