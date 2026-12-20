//! `utils/lyrics/matchSimilarity.ts`: text and artist-name similarity used by match scoring.

use ferrous_opencc::{OpenCC, config::BuiltinConfig};
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

fn t2s_converter() -> &'static OpenCC {
    static CONVERTER: OnceLock<OpenCC> = OnceLock::new();
    CONVERTER.get_or_init(|| OpenCC::from_config(BuiltinConfig::T2s).expect("OpenCC t2s"))
}
fn jp2t_converter() -> &'static OpenCC {
    static CONVERTER: OnceLock<OpenCC> = OnceLock::new();
    CONVERTER.get_or_init(|| OpenCC::from_config(BuiltinConfig::Jp2t).expect("OpenCC jp2t"))
}

/// Traditional Chinese as simplified; Japanese forms are first read to traditional ones.
pub fn traditional_to_simplified(text: &str) -> String {
    t2s_converter().convert(text)
}
fn japanese_to_simplified(text: &str) -> String {
    traditional_to_simplified(&jp2t_converter().convert(text))
}

fn script(pattern: &str, c: char) -> bool {
    Regex::new(pattern).unwrap().is_match(&c.to_string())
}
fn han(c: char) -> bool {
    script(r"^\p{Script=Han}$", c)
}
fn hangul(c: char) -> bool {
    script(r"^\p{Script=Hangul}$", c)
}
fn hiragana(c: char) -> bool {
    script(r"^\p{Script=Hiragana}$", c)
}
fn katakana(c: char) -> bool {
    script(r"^\p{Script=Katakana}$", c)
}
fn syllabic(c: char) -> bool {
    han(c) || hangul(c) || hiragana(c) || katakana(c)
}
fn alphabet_letter_number(c: char) -> bool {
    c.is_alphanumeric() && !syllabic(c)
}

fn whitespace_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").unwrap())
}

fn similarity_parts(text: &str) -> HashSet<String> {
    let compact = whitespace_re().replace_all(text, "");
    let mut parts = HashSet::new();
    let chars: Vec<char> = compact.chars().collect();
    let mut index = 0usize;
    while index < chars.len() {
        let syllable_run = syllabic(chars[index]);
        let start = index;
        while index < chars.len() && syllabic(chars[index]) == syllable_run {
            index += 1;
        }
        let run = &chars[start..index];
        if syllable_run {
            for c in run {
                parts.insert(c.to_string());
            }
        } else if run.len() == 1 {
            parts.insert(run.iter().collect::<String>());
        } else {
            for pair in run.windows(2) {
                parts.insert(pair.iter().collect::<String>());
            }
        }
    }
    parts
}

fn contains_whole(text: &str, part: &str) -> bool {
    if part.is_empty() {
        return false;
    }
    let mut from = 0usize;
    while let Some(relative) = text[from..].find(part) {
        let index = from + relative;
        let before = text[..index].chars().last().is_some_and(alphabet_letter_number);
        let part_first = part.chars().next().is_some_and(alphabet_letter_number);
        let after = text[index + part.len()..].chars().next().is_some_and(alphabet_letter_number);
        let part_last = part.chars().last().is_some_and(alphabet_letter_number);
        let joins_before = before && part_first;
        let joins_after = after && part_last;
        if !joins_before && !joins_after {
            return true;
        }
        // Upstream advances one UTF-16 code unit, always a valid slice position in JS; here the
        // advance must be the char at `index` or the byte slice cuts a multibyte char in two.
        from = index + text[index..].chars().next().map_or(1, |ch| ch.len_utf8());
    }
    false
}

/// Jaccard/whole-containment similarity of already normalized text, exactly as upstream.
pub fn normalized_text_similarity(n1: &str, n2: &str) -> f64 {
    if n1.is_empty() || n2.is_empty() {
        return 0.0;
    }
    if n1 == n2 {
        return 1.0;
    }
    if contains_whole(n1, n2) || contains_whole(n2, n1) {
        let a = n1.chars().count() as f64;
        let b = n2.chars().count() as f64;
        return a.min(b) / a.max(b);
    }
    let parts1 = similarity_parts(n1);
    let parts2 = similarity_parts(n2);
    let intersection = parts1.intersection(&parts2).count() as f64;
    let union = parts1.len() as f64 + parts2.len() as f64 - intersection;
    if union > 0.0 { intersection / union } else { 0.0 }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtistNameForMatch {
    pub written: String,
    pub normalized: String,
    pub key: String,
    pub han: HashSet<char>,
    pub characters: Option<HashSet<char>>,
    pub has_kana: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtistCreditForMatch {
    pub names: Vec<ArtistNameForMatch>,
    pub whole: ArtistNameForMatch,
}

fn combining_mark_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\p{M}+").unwrap())
}
fn space_re() -> &'static Regex {
    whitespace_re()
}

fn cyrillic(c: char) -> bool {
    ('\u{0400}'..='\u{04ff}').contains(&c) || ('\u{0500}'..='\u{052f}').contains(&c)
}

fn latin_without_marks(c: char) -> String {
    if !c.is_ascii_alphabetic()
        && !(c.is_alphabetic()
            && !han(c)
            && !hangul(c)
            && !hiragana(c)
            && !katakana(c)
            && !cyrillic(c)
            && !('\u{0370}'..='\u{03ff}').contains(&c)
            && !('\u{0e00}'..='\u{0e7f}').contains(&c)
            && !('\u{0600}'..='\u{06ff}').contains(&c)
            && !('\u{0590}'..='\u{05ff}').contains(&c))
    {
        return c.to_string();
    }
    combining_mark_re().replace_all(&c.nfkd().collect::<String>(), "").to_string()
}

fn name_key(name: &str) -> String {
    let simplified = if name.chars().any(han) { japanese_to_simplified(name) } else { name.to_string() };
    let nfc = simplified.nfc().collect::<String>();
    let mut latin_folded = String::new();
    for c in nfc.chars() {
        latin_folded.push_str(&latin_without_marks(c));
    }
    let ou = latin_folded.replace("ou", "o");
    let mut folded = String::new();
    let mut last = '\0';
    for c in ou.chars() {
        if !(matches!(c, 'a' | 'e' | 'i' | 'o' | 'u') && c == last) {
            folded.push(c);
        }
        last = c;
    }
    folded
}

fn han_and_kana_only(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| han(c) || hiragana(c) || katakana(c) || c == 'ー' || c == '・' || c == '･' || c.is_whitespace())
}

pub fn read_artist_name(written: &str, normalized: &str) -> ArtistNameForMatch {
    let folded = if written.chars().any(han) { japanese_to_simplified(written) } else { written.to_string() };
    let characters = if han_and_kana_only(written) {
        Some(folded.chars().filter(|c| !matches!(c, '・' | '･') && !c.is_whitespace()).collect())
    } else {
        None
    };
    ArtistNameForMatch {
        written: written.to_string(),
        normalized: normalized.to_string(),
        key: name_key(normalized),
        han: folded.chars().filter(|c| han(*c)).collect(),
        characters,
        has_kana: written.chars().any(|c| hiragana(c) || katakana(c)),
    }
}

fn sorted_words(name: &str) -> String {
    let mut words = name.split(' ').collect::<Vec<_>>();
    words.sort_unstable();
    words.join(" ")
}
fn shared_count_chars(a: &HashSet<char>, b: &HashSet<char>) -> usize {
    a.intersection(b).count()
}

fn is_same_han_name(a: &ArtistNameForMatch, b: &ArtistNameForMatch) -> bool {
    let (Some(ac), Some(bc)) = (&a.characters, &b.characters) else { return false };
    if a.han.len() < 3 || b.han.len() < 3 {
        return false;
    }
    let shared = ac.intersection(bc).count() as f64;
    shared / ((ac.len() + bc.len()) as f64 - shared) >= 0.6
}

pub fn is_same_artist_credit(a: &ArtistNameForMatch, b: &ArtistNameForMatch) -> bool {
    let strip = |s: &str| space_re().replace_all(s, "").to_string();
    if strip(&a.key) == strip(&b.key) || sorted_words(&a.key) == sorted_words(&b.key) {
        return true;
    }
    is_same_han_name(a, b)
}

pub fn is_same_artist_name(a: &ArtistNameForMatch, b: &ArtistNameForMatch) -> bool {
    is_same_artist_credit(a, b)
        || (a.key.chars().count() >= 3 && contains_whole(&b.key, &a.key))
        || (b.key.chars().count() >= 3 && contains_whole(&a.key, &b.key))
}

fn writing_systems(text: &str) -> HashSet<&'static str> {
    let mut out = HashSet::new();
    for c in text.chars() {
        if c.is_ascii_alphabetic() || ('\u{00c0}'..='\u{024f}').contains(&c) || ('\u{1e00}'..='\u{1eff}').contains(&c) {
            out.insert("latin");
        }
        if han(c) || hiragana(c) || katakana(c) {
            out.insert("cjk");
        }
        if hangul(c) {
            out.insert("hangul");
        }
        if cyrillic(c) {
            out.insert("cyrillic");
        }
        if ('\u{0370}'..='\u{03ff}').contains(&c) {
            out.insert("greek");
        }
        if ('\u{0e00}'..='\u{0e7f}').contains(&c) {
            out.insert("thai");
        }
        if ('\u{0600}'..='\u{06ff}').contains(&c) {
            out.insert("arabic");
        }
        if ('\u{0590}'..='\u{05ff}').contains(&c) {
            out.insert("hebrew");
        }
    }
    out
}

fn name_annotations_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(?:cv|vo|ch|feat|featuring|ft)\b\.?").unwrap())
}

fn shared_count(a: &HashSet<char>, b: &HashSet<char>) -> usize {
    a.intersection(b).count()
}
fn is_han_writing_of_kana_name(a: &ArtistNameForMatch, b: &ArtistNameForMatch) -> bool {
    if a.has_kana == b.has_kana {
        return false;
    }
    shared_count(&a.han, &b.han) * 2 > a.han.len().min(b.han.len())
}

pub fn are_written_alike(a: &ArtistCreditForMatch, b: &ArtistCreditForMatch) -> bool {
    let name_a = name_annotations_re().replace_all(&a.whole.written, "");
    let name_b = name_annotations_re().replace_all(&b.whole.written, "");
    let systems_a = writing_systems(&name_a);
    let systems_b = writing_systems(&name_b);
    systems_a.intersection(&systems_b).any(|system| {
        !(*system == "cjk" && a.names.iter().any(|x| b.names.iter().any(|y| is_han_writing_of_kana_name(x, y))))
    })
}
