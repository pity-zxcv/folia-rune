// Original hanabi/text/glyphs.ts: the pure-logic parts — upright-in-vertical detection,
// fallback advance estimation, the scramble glyph tables. The original's canvas atlas
// (fill/fat/glow variants, halves, lazy paint) has no counterpart here: glyph rasterisation
// goes through the shared shaping pipeline, and outline/shadow variants are drawn as
// separate tinted copies at emission time.

/// CJK ideographs, kana, hangul, fullwidth forms and vertical punctuation — these stand
/// upright in vertical writing; everything else (latin, digits) turns sideways 90°.
pub fn is_upright_glyph(char: &str) -> bool {
    char.chars().next().is_some_and(|c| {
        matches!(c,
            '\u{1100}'..='\u{11ff}'   // hangul jamo
            | '\u{2e80}'..='\u{2fff}' // CJK radicals, kangxi
            | '\u{3000}'..='\u{303f}' // CJK symbols and punctuation
            | '\u{3040}'..='\u{30ff}' // hiragana, katakana
            | '\u{3100}'..='\u{312f}' // bopomofo
            | '\u{3200}'..='\u{32ff}' // enclosed CJK
            | '\u{3300}'..='\u{4dbf}' // CJK compatibility + ext A + unified start
            | '\u{4e00}'..='\u{9fff}' // CJK unified ideographs
            | '\u{a000}'..='\u{a4cf}' // yi
            | '\u{ac00}'..='\u{d7af}' // hangul syllables
            | '\u{f900}'..='\u{faff}' // CJK compatibility ideographs
            | '\u{fe30}'..='\u{fe4f}' // CJK compatibility forms
            | '\u{ff00}'..='\u{ffef}' // fullwidth forms
        ) || ('\u{20000}'..='\u{3134f}').contains(&c) // CJK ext B-H
    })
}

/// Whether the text contains CJK — picks katakana vs latin for the scramble table.
pub fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| is_upright_glyph(&c.to_string()))
}

/// Estimate without a font: fullwidth 1, space 0.3, halfwidth 0.6 (narrow and wide letters
/// refined). Used in tests; production measurement comes from real shaping.
pub fn estimate_advance(char: &str) -> f64 {
    if char.trim().is_empty() {
        return 0.3;
    }
    if is_upright_glyph(char) {
        return 1.0;
    }
    if char.chars().next().is_some_and(|c| "ilI.,:;'!|".contains(c)) {
        return 0.34;
    }
    if char.chars().next().is_some_and(|c| "mwMW@".contains(c)) {
        return 0.85;
    }
    0.6
}

const SCRAMBLE_KANA: &str =
    "アイウエオカキクケコサシスセソタチツテトナニヌネハヒフヘホマミムメモヤユヨラリルレロワヲン＃％＆＊？！◆※";
const SCRAMBLE_LATIN: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ0123456789#%&*?!<>/+=";

/// The scramble table: katakana and symbols for CJK lines, alphanumerics for latin; pick
/// count entries without replacement by the random source.
pub fn pick_scramble_chars(text: &str, count: usize, random: &mut dyn FnMut() -> f64) -> Vec<String> {
    let mut pool: Vec<String> =
        if has_cjk(text) { SCRAMBLE_KANA } else { SCRAMBLE_LATIN }.chars().map(|c| c.to_string()).collect();
    let mut picked = Vec::new();
    while picked.len() < count && !pool.is_empty() {
        let index = (random() * pool.len() as f64).floor() as usize;
        picked.push(pool.remove(index.min(pool.len() - 1)));
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upright_detection_covers_cjk_and_fullwidth() {
        assert!(is_upright_glyph("桜"));
        assert!(is_upright_glyph("あ"));
        assert!(is_upright_glyph("ア"));
        assert!(is_upright_glyph("。"));
        assert!(is_upright_glyph("Ａ"), "fullwidth latin is upright");
        assert!(!is_upright_glyph("a"));
        assert!(!is_upright_glyph("5"));
    }

    #[test]
    fn scramble_table_matches_script() {
        let mut rng = crate::seed_hash::Rng::from_str("t");
        let kana = pick_scramble_chars("桜が咲く", 8, &mut || rng.next());
        assert_eq!(kana.len(), 8);
        let latin = pick_scramble_chars("hello world", 8, &mut || rng.next());
        assert!(latin.iter().all(|c| c.chars().next().is_some_and(|ch| ch.is_ascii())), "latin pool for latin text");
    }

    #[test]
    fn estimates_are_reasonable() {
        assert_eq!(estimate_advance(" "), 0.3);
        assert_eq!(estimate_advance("桜"), 1.0);
        assert_eq!(estimate_advance("i"), 0.34);
        assert_eq!(estimate_advance("W"), 0.85);
    }
}
