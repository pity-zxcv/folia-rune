//! Port of `folia-major/src/components/modal/lyric-filter/buildLyricFilterPreviewModel.ts`.
//!
//! Combines general line-filter rules and leading staff-credit policy into a unified preview model,
//! running line rules first and staff policy on the survivors (matching playback order).

use std::collections::{HashMap, HashSet};

use folia_core::{Line, Lyrics};

use crate::line_rules::{CompiledRule, LineRule, is_mid_song_line, match_lyric_lines};
use crate::staff_policy::{
    AbsorbMode, StaffDecision, StaffPolicy, StaffVerdict, apply_lyric_staff_policy, build_lyric_staff_preview,
};

/// Preview displays timestamps to 0.1s; shifts smaller than half a step do not count as moved.
pub const MOVED_TIME_THRESHOLD_SECONDS: f64 = 0.05;

#[derive(Debug, Clone)]
pub struct LyricFilterPreviewRow {
    pub line: Line,
    pub index: usize,
    pub removed_by_filter: bool,
    pub rule: Option<LineRule>,
    pub mid_song: bool,
    pub in_staff_block: bool,
    pub removed_by_staff: bool,
    pub start_time: f64,
    pub time_moved: bool,
}

#[derive(Debug, Clone)]
pub struct LyricFilterPreviewModel {
    pub rows: Vec<LyricFilterPreviewRow>,
    pub total_count: usize,
    pub removed_count: usize,
    pub staff: StaffDecision,
}

fn read_retimed_start_times(
    lyrics: &Lyrics,
    policy: StaffPolicy,
    absorb_mode: AbsorbMode,
    min_dwell_seconds: f64,
    decision: &StaffDecision,
) -> HashMap<usize, f64> {
    let applied = apply_lyric_staff_policy(lyrics, policy, absorb_mode, min_dwell_seconds);
    let applied_lines: Vec<Line> = applied.lines.into_iter().filter(|line| !line.is_interlude()).collect();
    let mut spread_indexes: Vec<usize> =
        decision.staff_indexes.iter().chain(decision.absorbed_indexes.iter()).copied().collect();
    spread_indexes.sort_unstable();

    let mut start_times = HashMap::new();
    let Some(&block_start) = decision.member_indexes.first() else {
        return start_times;
    };
    for (order, line_index) in spread_indexes.into_iter().enumerate() {
        let start = applied_lines
            .get(block_start + order)
            .map(|line| line.start)
            .unwrap_or_else(|| lyrics.lines[line_index].start);
        start_times.insert(line_index, start);
    }
    start_times
}

/// Exact port of `buildLyricFilterPreviewModel`.
pub fn build_lyric_filter_preview_model(
    lyrics: Option<&Lyrics>,
    line_rules: &[CompiledRule],
    policy: StaffPolicy,
    absorb_mode: AbsorbMode,
    min_dwell_seconds: f64,
) -> LyricFilterPreviewModel {
    let base_lines: Vec<Line> = lyrics
        .map(|data| data.lines.iter().filter(|line| !line.is_interlude()).cloned().collect())
        .unwrap_or_default();
    let hits = match_lyric_lines(&base_lines, line_rules);
    let removed_by_filter: Vec<bool> = hits.iter().map(Option::is_some).collect();
    let survivors: Vec<Line> = base_lines
        .iter()
        .enumerate()
        .filter(|(index, _)| !removed_by_filter[*index])
        .map(|(_, line)| line.clone())
        .collect();
    let survivor_lyrics = lyrics.map(|data| Lyrics {
        lines: survivors,
        title: data.title.clone(),
        artist: data.artist.clone(),
        word_timed: data.word_timed,
    });
    let staff_preview = build_lyric_staff_preview(survivor_lyrics.as_ref(), policy, absorb_mode, min_dwell_seconds);
    let member_indexes: HashSet<usize> = staff_preview.decision.member_indexes.iter().copied().collect();
    let retimed_start_times = if staff_preview.decision.verdict == StaffVerdict::Retime {
        survivor_lyrics
            .as_ref()
            .map(|data| read_retimed_start_times(data, policy, absorb_mode, min_dwell_seconds, &staff_preview.decision))
    } else {
        None
    };

    let total = base_lines.len();
    let mut survivor_cursor = 0usize;
    let mut rows = Vec::with_capacity(total);
    for (index, line) in base_lines.into_iter().enumerate() {
        if removed_by_filter[index] {
            let orig_start = line.start;
            rows.push(LyricFilterPreviewRow {
                line,
                index,
                removed_by_filter: true,
                rule: hits[index].clone(),
                mid_song: is_mid_song_line(index, total),
                in_staff_block: false,
                removed_by_staff: false,
                start_time: orig_start,
                time_moved: false,
            });
            continue;
        }

        let survivor_index = survivor_cursor;
        survivor_cursor += 1;
        let in_staff_block = member_indexes.contains(&survivor_index);
        let orig_start = line.start;
        let start_time = retimed_start_times
            .as_ref()
            .and_then(|map| map.get(&survivor_index).copied())
            .unwrap_or(orig_start);
        let removed_by_staff = staff_preview.lines.get(survivor_index).is_some_and(|l| l.removed)
            || (retimed_start_times.as_ref().is_some_and(|map| in_staff_block && !map.contains_key(&survivor_index)));

        rows.push(LyricFilterPreviewRow {
            line,
            index,
            removed_by_filter: false,
            rule: None,
            mid_song: is_mid_song_line(index, total),
            in_staff_block,
            removed_by_staff,
            start_time,
            time_moved: (start_time - orig_start).abs() >= MOVED_TIME_THRESHOLD_SECONDS,
        });
    }

    let total_count = rows.len();
    let removed_count = rows.iter().filter(|row| row.removed_by_filter || row.removed_by_staff).count();
    LyricFilterPreviewModel {
        rows,
        total_count,
        removed_count,
        staff: staff_preview.decision,
    }
}
