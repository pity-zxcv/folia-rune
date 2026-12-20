//! resolve_word_color audited against Electron wordColoring.ts branch for branch.

use folia_core::{CjkMatchMode, Rgb, WordColor, resolve_word_color};

const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };
const BLUE: Rgb = Rgb { r: 0, g: 0, b: 255 };
const FALLBACK: Rgb = Rgb { r: 128, g: 128, b: 128 };

fn entry(word: &str, color: &str) -> WordColor {
    WordColor { word: word.to_owned(), color: color.to_owned() }
}

#[test]
fn cjk_exact_mode_requires_identity() {
    let colors = vec![entry("愛してる", "#ff0000")];
    // Exact: the whole token must equal the target.
    assert_eq!(resolve_word_color("愛してる", &colors, FALLBACK, CjkMatchMode::Exact), RED);
    assert_eq!(resolve_word_color("愛", &colors, FALLBACK, CjkMatchMode::Exact), FALLBACK);
    // Default mode: target contains the token.
    assert_eq!(resolve_word_color("愛", &colors, FALLBACK, CjkMatchMode::TargetContainsToken), RED);
    // Bidirectional: either contains either.
    assert_eq!(resolve_word_color("愛してるよ", &colors, FALLBACK, CjkMatchMode::BidirectionalContains), RED);
    assert_eq!(resolve_word_color("愛してるよ", &colors, FALLBACK, CjkMatchMode::TargetContainsToken), FALLBACK);
}

#[test]
fn non_cjk_normalized_word_inclusion() {
    let colors = vec![entry("love hate", "#ff0000")];
    // The entry's word list includes 'love' — a punctuated lyric word
    // normalizes before comparison ("LOVE!" → "love").
    assert_eq!(resolve_word_color("LOVE!", &colors, FALLBACK, CjkMatchMode::Exact), RED);
    assert_eq!(resolve_word_color("hate", &colors, FALLBACK, CjkMatchMode::Exact), RED);
    assert_eq!(resolve_word_color("lovely", &colors, FALLBACK, CjkMatchMode::Exact), FALLBACK);
}

#[test]
fn first_matching_entry_wins_even_with_bad_color() {
    // Electron: resolveWordColorEntryColor(matched) || fallback — the first
    // match decides; an unparseable colour falls back WITHOUT searching on.
    let colors = vec![entry("love", "not-a-color"), entry("love", "#ff0000")];
    assert_eq!(resolve_word_color("love", &colors, FALLBACK, CjkMatchMode::Exact), FALLBACK);
    let colors = vec![entry("love", "#0000ff"), entry("love", "#ff0000")];
    assert_eq!(resolve_word_color("love", &colors, FALLBACK, CjkMatchMode::Exact), BLUE);
}

#[test]
fn empty_and_whitespace_tokens_never_match() {
    let colors = vec![entry("love", "#ff0000")];
    assert_eq!(resolve_word_color("", &colors, FALLBACK, CjkMatchMode::Exact), FALLBACK);
    assert_eq!(resolve_word_color("   ", &colors, FALLBACK, CjkMatchMode::Exact), FALLBACK);
}
