//! Staff credit block policy, ported from upstream
//! `src/utils/lyrics/staffCredits{,Absorb,Decision,Rewrite,Policy}.ts`.
//! The leading staff block of a song is detected, short neighbouring lines
//! optionally absorbed, then a time-budget decision keeps / retimes /
//! hides the whole block. Constants and branches match upstream exactly.

use folia_core::{BackgroundVocal, Line, LyricAlternateText, LyricSyllable, Lyrics, Word};

use crate::staff::{is_colon_shaped, is_filler_line, is_header_line, is_staff_credit_line};

pub const TAIL_MARGIN_SECONDS: f64 = 1.0;
pub const DEFAULT_MIN_DWELL_SECONDS: f64 = 1.5;
pub const MIN_DWELL_RANGE: (f64, f64) = (0.6, 4.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StaffPolicy {
    Keep,
    #[default]
    Smart,
    Hide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AbsorbMode {
    #[default]
    Off,
    Before,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaffVerdict {
    None,
    Keep,
    Retime,
    Hide,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StaffCreditBlock {
    pub staff_indexes: Vec<usize>,
    pub member_indexes: Vec<usize>,
    pub first_lyric_index: Option<usize>,
    pub header_line_count: usize,
    pub absorbed_indexes: Vec<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct StaffDecision {
    pub verdict: StaffVerdict,
    pub block_line_count: usize,
    pub window_seconds: f64,
    pub required_seconds: f64,
    pub staff_indexes: Vec<usize>,
    pub member_indexes: Vec<usize>,
    pub absorbed_line_count: usize,
    pub absorbed_indexes: Vec<usize>,
}

impl Default for StaffVerdict {
    fn default() -> Self {
        StaffVerdict::None
    }
}

fn line_text(line: &Line) -> &str {
    line.text.trim()
}

fn filler(line: &Line) -> bool {
    is_filler_line(line_text(line))
}

fn header_like(line: &Line, title: Option<&str>, artist: Option<&str>) -> bool {
    let text = line_text(line);
    if text.is_empty() {
        return true;
    }
    if is_header_line(text) {
        return true;
    }
    title.is_some_and(|t| !t.trim().is_empty() && text.contains(t.trim()))
        || artist.is_some_and(|a| !a.trim().is_empty() && text.contains(a.trim()))
}

struct Accepted {
    index: usize,
    from_dictionary: bool,
    leading_filler: Vec<usize>,
}

/// Upstream detectLeadingStaffBlock with its default options
/// (maxHeaderLines 2, minStaffLines 2, minDictionaryHits 2,
/// minTrailingStructuralRun 2). Custom user patterns are not yet wired.
pub fn detect_leading_staff_block(lines: &[Line], title: Option<&str>, artist: Option<&str>) -> Option<StaffCreditBlock> {
    const MAX_HEADER_LINES: usize = 2;
    const MIN_STAFF_LINES: usize = 2;
    const MIN_DICTIONARY_HITS: usize = 2;
    const MIN_TRAILING_STRUCTURAL_RUN: usize = 2;

    let mut cursor = 0;
    let mut header_line_count = 0;
    while cursor < lines.len() && !is_staff_credit_line(line_text(&lines[cursor])) {
        if filler(&lines[cursor]) {
            cursor += 1;
            continue;
        }
        if header_line_count >= MAX_HEADER_LINES || !header_like(&lines[cursor], title, artist) {
            return None;
        }
        header_line_count += 1;
        cursor += 1;
    }
    if cursor >= lines.len() {
        return None;
    }

    let mut accepted: Vec<Accepted> = Vec::new();
    let mut dictionary_hits = 0;
    let mut pending_filler: Vec<usize> = Vec::new();
    let mut scan = cursor;
    while scan < lines.len() {
        let line = &lines[scan];
        if filler(line) {
            pending_filler.push(scan);
            scan += 1;
            continue;
        }
        let from_dictionary = is_staff_credit_line(line_text(line));
        let structural = dictionary_hits >= MIN_DICTIONARY_HITS && is_colon_shaped(line_text(line));
        if !from_dictionary && !structural {
            break;
        }
        if from_dictionary {
            dictionary_hits += 1;
        }
        accepted.push(Accepted { index: scan, from_dictionary, leading_filler: std::mem::take(&mut pending_filler) });
        scan += 1;
    }

    let mut trailing_structural = 0;
    while trailing_structural < accepted.len() && !accepted[accepted.len() - 1 - trailing_structural].from_dictionary {
        trailing_structural += 1;
    }
    if trailing_structural > 0 && trailing_structural < MIN_TRAILING_STRUCTURAL_RUN {
        accepted.truncate(accepted.len() - trailing_structural);
        pending_filler.clear();
    }

    if accepted.len() < MIN_STAFF_LINES {
        return None;
    }

    let staff_indexes: Vec<usize> = accepted.iter().map(|entry| entry.index).collect();
    let mut member_indexes: Vec<usize> = accepted
        .iter()
        .flat_map(|entry| entry.leading_filler.iter().copied().chain(std::iter::once(entry.index)))
        .collect();
    member_indexes.extend(pending_filler.iter().copied());

    let last_member = *member_indexes.last()?;
    let mut first_lyric_index = None;
    for index in last_member + 1..lines.len() {
        if !filler(&lines[index]) {
            first_lyric_index = Some(index);
            break;
        }
    }

    Some(StaffCreditBlock {
        staff_indexes,
        member_indexes,
        first_lyric_index,
        header_line_count,
        absorbed_indexes: Vec::new(),
    })
}

fn is_short_line(line: &Line, max_duration: f64) -> bool {
    !filler(line) && line.end - line.start < max_duration
}

fn collect_short_run(lines: &[Line], start: isize, step: isize, members: &std::collections::HashSet<usize>, max_duration: f64) -> Vec<usize> {
    let mut taken = Vec::new();
    let mut index = start;
    while index >= 0 && (index as usize) < lines.len() {
        if members.contains(&(index as usize)) || !is_short_line(&lines[index as usize], max_duration) {
            break;
        }
        taken.push(index as usize);
        index += step;
    }
    taken
}

/// Upstream absorbAdjacentLines: pull neighbouring too-short lines into the
/// block; `before` scans backwards only, `both` also forward (never taking
/// the final line).
pub fn absorb_adjacent_lines(lines: &[Line], block: &StaffCreditBlock, mode: AbsorbMode, max_duration: f64) -> StaffCreditBlock {
    if mode == AbsorbMode::Off || block.staff_indexes.is_empty() {
        return block.clone();
    }
    let members: std::collections::HashSet<usize> = block.member_indexes.iter().copied().collect();
    let block_start = block.member_indexes[0];
    let last_member = *block.member_indexes.last().unwrap();

    let mut absorbed = collect_short_run(lines, block_start as isize - 1, -1, &members, max_duration);
    if mode == AbsorbMode::Both {
        let last_index = lines.len() - 1;
        let forward = collect_short_run(lines, (last_member + 1).min(last_index) as isize, 1, &members, max_duration);
        absorbed.extend(forward.into_iter().filter(|index| *index < last_index));
    }
    if absorbed.is_empty() {
        return block.clone();
    }

    let mut absorbed_indexes = absorbed;
    absorbed_indexes.sort_unstable();
    let mut member_indexes: Vec<usize> = block.member_indexes.iter().copied().chain(absorbed_indexes.iter().copied()).collect();
    member_indexes.sort_unstable();

    let mut index = *member_indexes.last().unwrap() + 1;
    while index < lines.len() {
        if !filler(&lines[index]) {
            break;
        }
        member_indexes.push(index);
        index += 1;
    }

    let next = *member_indexes.last().unwrap() + 1;
    let first_lyric_index = if next < lines.len() { Some(next) } else { None };

    StaffCreditBlock {
        staff_indexes: block.staff_indexes.clone(),
        member_indexes,
        first_lyric_index,
        header_line_count: block.header_line_count,
        absorbed_indexes,
    }
}

fn needs_retime(lines: &[Line], display: &[usize], window_end: f64, min_dwell: f64) -> bool {
    for (position, index) in display.iter().enumerate() {
        let next_start = if position + 1 < display.len() { lines[display[position + 1]].start } else { window_end };
        if next_start - lines[*index].start < min_dwell {
            return true;
        }
    }
    false
}

/// Upstream resolveStaffDecision: the intro time budget decides keep /
/// retime / hide for the whole block. No middle state.
pub fn resolve_staff_decision(lines: &[Line], block: &StaffCreditBlock, min_dwell: f64) -> StaffDecision {
    let mut display_indexes: Vec<usize> = block.staff_indexes.iter().chain(block.absorbed_indexes.iter()).copied().collect();
    display_indexes.sort_unstable();
    let window_start = lines[block.member_indexes[0]].start;
    let first_lyric = block.first_lyric_index.map(|index| &lines[index]);

    let base = StaffDecision {
        verdict: StaffVerdict::None,
        block_line_count: block.staff_indexes.len(),
        required_seconds: display_indexes.len() as f64 * min_dwell + TAIL_MARGIN_SECONDS,
        staff_indexes: block.staff_indexes.clone(),
        member_indexes: block.member_indexes.clone(),
        absorbed_line_count: block.absorbed_indexes.len(),
        absorbed_indexes: block.absorbed_indexes.clone(),
        window_seconds: 0.0,
    };

    let Some(first_lyric) = first_lyric else {
        let last = lines.last().map(|line| line.end).unwrap_or(window_start);
        return StaffDecision { verdict: StaffVerdict::Keep, window_seconds: (last - window_start).max(0.0), ..base };
    };

    let window_seconds = (first_lyric.start - window_start).max(0.0);
    if window_seconds >= base.required_seconds {
        let verdict = if needs_retime(lines, &display_indexes, first_lyric.start - TAIL_MARGIN_SECONDS, min_dwell) {
            StaffVerdict::Retime
        } else {
            StaffVerdict::Keep
        };
        return StaffDecision { verdict, window_seconds, ..base };
    }
    StaffDecision { verdict: StaffVerdict::Hide, window_seconds, ..base }
}

fn shift_syllables(syllables: &mut Option<Vec<LyricSyllable>>, line_start: f64, start: f64, scale: f64) {
    if let Some(syllables) = syllables {
        for syllable in syllables.iter_mut() {
            syllable.start = start + (syllable.start - line_start) * scale;
            syllable.end = start + (syllable.end - line_start) * scale;
            if let Some(ruby) = &mut syllable.ruby {
                for ruby in ruby.iter_mut() {
                    ruby.start = start + (ruby.start - line_start) * scale;
                    ruby.end = start + (ruby.end - line_start) * scale;
                }
            }
        }
    }
}

fn shift_words(words: &mut [Word], line_start: f64, start: f64, scale: f64) {
    for word in words.iter_mut() {
        word.start = start + (word.start - line_start) * scale;
        word.end = start + (word.end - line_start) * scale;
        shift_syllables(&mut word.syllables, line_start, start, scale);
    }
}

fn shift_alternate(alternate: &mut Option<Vec<LyricAlternateText>>, line_start: f64, start: f64, scale: f64) {
    if let Some(tracks) = alternate {
        for track in tracks.iter_mut() {
            shift_syllables(&mut track.syllables, line_start, start, scale);
        }
    }
}

fn shift_vocal(vocal: &mut BackgroundVocal, line_start: f64, start: f64, scale: f64) {
    vocal.start = start + (vocal.start - line_start) * scale;
    vocal.end = start + (vocal.end - line_start) * scale;
    shift_words(&mut vocal.words, line_start, start, scale);
    shift_alternate(&mut vocal.alternate_texts, line_start, start, scale);
}

/// Upstream retimeLine: linear rescale of every timing layer (words,
/// syllables, ruby, alternate tracks, background vocals).
pub fn retime_line(line: &Line, start: f64, end: f64) -> Line {
    let span = (line.end - line.start).max(0.001);
    let scale = (end - start) / span;
    let mut next = line.clone();
    next.start = start;
    next.end = end;
    shift_words(&mut next.words, line.start, start, scale);
    shift_alternate(&mut next.alternate_texts, line.start, start, scale);
    for vocal in next.background_vocals.iter_mut() {
        shift_vocal(vocal, line.start, start, scale);
    }
    next
}

/// Upstream rebuildStaffLines: spread the display lines evenly across the
/// intro window (retime) or drop the whole block (hide).
pub fn rebuild_staff_lines(lines: &[Line], block: &StaffCreditBlock, decision: &StaffDecision, min_dwell: f64) -> Vec<Line> {
    let members: std::collections::HashSet<usize> = block.member_indexes.iter().copied().collect();
    let mut spread_indexes: Vec<usize> = block.staff_indexes.iter().chain(block.absorbed_indexes.iter()).copied().collect();
    spread_indexes.sort_unstable();
    let window_start = lines[block.member_indexes[0]].start;
    let first_lyric = block.first_lyric_index.map(|index| &lines[index]);
    let window_end = first_lyric.map_or_else(
        || spread_indexes.last().map(|index| lines[*index].end).unwrap_or(window_start),
        |line| line.start - TAIL_MARGIN_SECONDS,
    );

    let replacement: Vec<Line> = if decision.verdict == StaffVerdict::Retime {
        let slot = ((window_end - window_start) / spread_indexes.len() as f64).max(min_dwell);
        spread_indexes
            .iter()
            .enumerate()
            .map(|(index, line_index)| {
                retime_line(&lines[*line_index], window_start + index as f64 * slot, window_start + (index as f64 + 1.0) * slot)
            })
            .collect()
    } else {
        Vec::new()
    };

    let mut next = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        if !members.contains(&index) {
            next.push(line.clone());
        } else if index == block.member_indexes[0] {
            next.extend(replacement.iter().cloned());
        }
    }
    next
}

fn clamp_min_dwell(value: f64) -> f64 {
    if !value.is_finite() {
        return DEFAULT_MIN_DWELL_SECONDS;
    }
    value.clamp(MIN_DWELL_RANGE.0, MIN_DWELL_RANGE.1)
}

/// Upstream applyLyricStaffPolicy. Interludes are stripped before analysis
/// and rebuilt afterwards, like upstream's stripInterludes +
/// finalizeParsedLyricLines(includeInterludes).
pub fn apply_lyric_staff_policy(lyrics: &Lyrics, policy: StaffPolicy, absorb_mode: AbsorbMode, min_dwell_seconds: f64) -> Lyrics {
    if policy == StaffPolicy::Keep {
        return lyrics.clone();
    }
    let min_dwell = clamp_min_dwell(min_dwell_seconds);
    let lines: Vec<Line> = lyrics.lines.iter().filter(|line| !line.is_interlude()).cloned().collect();

    let detected = detect_leading_staff_block(&lines, lyrics.title.as_deref(), lyrics.artist.as_deref());
    let block = detected.map(|block| {
        if policy == StaffPolicy::Hide {
            block
        } else {
            absorb_adjacent_lines(&lines, &block, absorb_mode, min_dwell)
        }
    });

    let Some(block) = block else {
        return lyrics.clone();
    };

    let decision = if policy == StaffPolicy::Hide {
        StaffDecision {
            verdict: StaffVerdict::Hide,
            block_line_count: block.staff_indexes.len(),
            staff_indexes: block.staff_indexes.clone(),
            member_indexes: block.member_indexes.clone(),
            absorbed_line_count: block.absorbed_indexes.len(),
            absorbed_indexes: block.absorbed_indexes.clone(),
            ..StaffDecision::default()
        }
    } else {
        resolve_staff_decision(&lines, &block, min_dwell)
    };

    if matches!(decision.verdict, StaffVerdict::None | StaffVerdict::Keep) {
        return lyrics.clone();
    }

    let rebuilt = rebuild_staff_lines(&lines, &block, &decision, min_dwell);
    let mut result = lyrics.clone();
    result.lines = crate::words::insert_interludes(rebuilt);
    result
}

#[derive(Debug, Clone)]
pub struct StaffPreviewLine {
    pub line: Line,
    pub index: usize,
    pub is_staff: bool,
    pub removed: bool,
}

#[derive(Debug, Clone)]
pub struct StaffPreviewResult {
    pub decision: StaffDecision,
    pub lines: Vec<StaffPreviewLine>,
}

/// Upstream `buildLyricStaffPreview`.
pub fn build_lyric_staff_preview(
    lyrics: Option<&Lyrics>,
    policy: StaffPolicy,
    absorb_mode: AbsorbMode,
    min_dwell_seconds: f64,
) -> StaffPreviewResult {
    let Some(lyrics) = lyrics else {
        return StaffPreviewResult { decision: StaffDecision::default(), lines: Vec::new() };
    };
    let lines: Vec<Line> = lyrics.lines.iter().filter(|line| !line.is_interlude()).cloned().collect();
    if policy == StaffPolicy::Keep {
        return StaffPreviewResult {
            decision: StaffDecision::default(),
            lines: lines
                .into_iter()
                .enumerate()
                .map(|(index, line)| StaffPreviewLine { line, index, is_staff: false, removed: false })
                .collect(),
        };
    }

    let min_dwell = clamp_min_dwell(min_dwell_seconds);
    let detected = detect_leading_staff_block(&lines, lyrics.title.as_deref(), lyrics.artist.as_deref());
    let block = detected.map(|block| {
        if policy == StaffPolicy::Hide {
            block
        } else {
            absorb_adjacent_lines(&lines, &block, absorb_mode, min_dwell)
        }
    });

    let decision = match block {
        None => StaffDecision::default(),
        Some(ref block) if policy == StaffPolicy::Hide => StaffDecision {
            verdict: StaffVerdict::Hide,
            block_line_count: block.staff_indexes.len(),
            staff_indexes: block.staff_indexes.clone(),
            member_indexes: block.member_indexes.clone(),
            absorbed_line_count: block.absorbed_indexes.len(),
            absorbed_indexes: block.absorbed_indexes.clone(),
            ..StaffDecision::default()
        },
        Some(ref block) => resolve_staff_decision(&lines, block, min_dwell),
    };

    let staff_set: std::collections::HashSet<usize> = decision.staff_indexes.iter().copied().collect();
    let member_set: std::collections::HashSet<usize> = decision.member_indexes.iter().copied().collect();
    let preview_lines = lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| StaffPreviewLine {
            line,
            index,
            is_staff: staff_set.contains(&index),
            removed: decision.verdict == StaffVerdict::Hide && member_set.contains(&index),
        })
        .collect();

    StaffPreviewResult { decision, lines: preview_lines }
}
