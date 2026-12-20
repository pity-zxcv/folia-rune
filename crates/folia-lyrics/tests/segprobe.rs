//! Regression fixture for the USABILITY.md "ICU4X: No segmentation model for complex
//! script: Chinese/Japanese" console noise. The cjdict payload must be compiled in:
//! without it every ideograph breaks individually (UAX#29 fallback), with it real
//! dictionary words group together — which is also what Chromium's line breaker does
//! upstream in the Electron original.

use icu_segmenter::WordSegmenter;
use icu_segmenter::options::WordBreakInvariantOptions;

fn boundaries(text: &str) -> Vec<usize> {
    WordSegmenter::new_auto(WordBreakInvariantOptions::default())
        .segment_str(text)
        .collect()
}

#[test]
fn japanese_dictionary_words_group_together() {
    // 今日 (2 chars, 6 bytes) and 天気 (2 chars, 6 bytes) are single dictionary
    // words; a fallback segmenter would emit a boundary inside each.
    let b = boundaries("今日はいい天気ですね");
    assert!(b.contains(&6), "今日 must not split internally: {b:?}");
    let kyou = &b[1..];
    assert!(
        !kyou.contains(&3),
        "no boundary inside 今日 (byte 3): {b:?}"
    );
    // 私は猫です: 猫です — the dictionary groups the hiragana tail です.
    let b2 = boundaries("私は猫です");
    assert_eq!(b2.len(), 5, "私|は|猫|です — 4 words: {b2:?}");
}

#[test]
fn chinese_text_does_not_explode_per_character() {
    // 我喜欢音乐 — with the dictionary at least one multi-character group
    // exists; per-character fallback yields one boundary every 3 bytes.
    let b = boundaries("我喜欢音乐");
    let width = b.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0);
    assert!(width > 3, "some multi-character word must survive: {b:?}");
}
