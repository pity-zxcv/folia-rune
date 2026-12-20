// Original sonnet/sonnetTypographyRoles.ts: which segments carry the composition — the hero
// word scored by visible length and sung duration, semi-heroes picked off to the sides.
use super::types::SemanticSegment;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentRole {
    Hero,
    SemiHero,
    Support,
    Decoration,
}

pub fn is_emphasis(role: SegmentRole) -> bool {
    matches!(role, SegmentRole::Hero | SegmentRole::SemiHero)
}

/// Sonnet's designed role weights in auto mode, or the user's manual override.
pub fn role_font_weight(manual: Option<u16>, role: SegmentRole) -> u16 {
    if let Some(weight) = manual {
        return weight;
    }
    if is_emphasis(role) {
        return 900;
    }
    match role {
        SegmentRole::Decoration => 300,
        _ => 700,
    }
}

/// Visible graphemes: those whose text is not pure whitespace.
pub fn visible_length(segment: &SemanticSegment) -> usize {
    // The upstream counts grapheme entries whose text is not pure whitespace — graphemes, not
    // scalar values: a combining-mark or ZWJ sequence is one visible glyph.
    folia_lyrics::graphemes(&segment.text)
        .iter()
        .filter(|range| segment.text[range.start..range.end].chars().any(|ch| !ch.is_whitespace()))
        .count()
}

pub fn hero_score(segment: &SemanticSegment) -> f64 {
    let length_score = visible_length(segment).min(8) as f64 * 14.0;
    let duration_score = (segment.end_time - segment.start_time).clamp(0.0, 2.5) * 18.0;
    length_score + duration_score
}

pub fn hero_index(segments: &[SemanticSegment]) -> usize {
    let mut best_index = segments.iter().position(|segment| segment.is_word_like).unwrap_or(0);
    let mut best_score = f64::NEG_INFINITY;
    for (index, segment) in segments.iter().enumerate() {
        if !segment.is_word_like || visible_length(segment) == 0 {
            continue;
        }
        let score = hero_score(segment);
        if score > best_score {
            best_score = score;
            best_index = index;
        }
    }
    best_index
}

const SEMI_HERO_MIN_GAP: usize = 2;
const SEMI_HERO_MIN_VISIBLE_LENGTH: usize = 2;
const SEMI_HERO_MIN_LINE_WORDS: usize = 4;
const SEMI_HERO_SCORE_RATIO: f64 = 0.35;
const SEMI_HERO_MULTI_WORD_COUNT: usize = 9;

pub fn semi_hero_indices(segments: &[SemanticSegment], hero: usize) -> Vec<usize> {
    let Some(hero_segment) = segments.get(hero) else { return Vec::new() };
    let word_like_count = segments.iter().filter(|segment| segment.is_word_like && visible_length(segment) > 0).count();
    if word_like_count < SEMI_HERO_MIN_LINE_WORDS {
        return Vec::new();
    }
    let threshold = hero_score(hero_segment) * SEMI_HERO_SCORE_RATIO;
    let candidates: Vec<usize> = segments
        .iter()
        .enumerate()
        .filter(|(index, segment)| {
            *index != hero
                && segment.is_word_like
                && visible_length(segment) >= SEMI_HERO_MIN_VISIBLE_LENGTH
                && index.abs_diff(hero) >= SEMI_HERO_MIN_GAP
                && hero_score(segment) >= threshold
        })
        .map(|(index, _)| index)
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    // Upstream `reduce` keeps the FIRST strict maximum; rust's `max_by` would keep the last.
    let best_of = |list: &[usize]| {
        let mut best: Option<usize> = None;
        for &index in list {
            if best.is_none_or(|current| hero_score(&segments[index]) > hero_score(&segments[current])) {
                best = Some(index);
            }
        }
        best
    };
    let hero_leans_early = hero <= (segments.len() - 1) / 2;
    let primary_side: Vec<usize> = candidates
        .iter()
        .copied()
        .filter(|index| if hero_leans_early { *index > hero } else { *index < hero })
        .collect();
    let secondary_side: Vec<usize> = candidates
        .iter()
        .copied()
        .filter(|index| if hero_leans_early { *index < hero } else { *index > hero })
        .collect();
    let mut picks = Vec::new();
    let primary = best_of(&primary_side).or(best_of(&secondary_side));
    if let Some(primary) = primary {
        picks.push(primary);
        if word_like_count >= SEMI_HERO_MULTI_WORD_COUNT {
            let secondary_candidates: Vec<usize> =
                secondary_side.into_iter().filter(|index| index.abs_diff(primary) >= SEMI_HERO_MIN_GAP).collect();
            if let Some(secondary) = best_of(&secondary_candidates) {
                picks.push(secondary);
            }
        }
    }
    picks.sort_unstable();
    picks
}
