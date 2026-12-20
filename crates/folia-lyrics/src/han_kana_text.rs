//! Han/hiragana/katakana detection from upstream `hanKanaText.ts`.

pub fn has_han_or_kana(text: &str) -> bool {
    regex::Regex::new(r"[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]").unwrap().is_match(text)
}
