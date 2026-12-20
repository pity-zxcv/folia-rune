use folia_core::{Line, LyricAlternateText, LyricSyllable, Lyrics};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RomanizationScript {
    Japanese,
    Korean,
    Cyrillic,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Romanization {
    pub script: RomanizationScript,
    pub language: String,
    pub lines: Vec<String>,
    pub japanese_readings: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RomanizationSummary {
    pub script: RomanizationScript,
    pub applied_lines: usize,
    pub japanese_readings: bool,
}

fn is_hangul(c: char) -> bool {
    ('\u{ac00}'..='\u{d7a3}').contains(&c)
}

fn is_hiragana(c: char) -> bool {
    ('\u{3041}'..='\u{3096}').contains(&c)
}

fn is_katakana(c: char) -> bool {
    ('\u{30a1}'..='\u{30fa}').contains(&c) || ('\u{31f0}'..='\u{31ff}').contains(&c)
}

fn is_kana_mark(c: char) -> bool {
    c == '\u{30fc}' || c == '\u{ff70}'
}

fn is_kana(c: char) -> bool {
    is_hiragana(c) || is_katakana(c) || is_kana_mark(c)
}

fn is_han(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c)
        || ('\u{3400}'..='\u{4dbf}').contains(&c)
        || ('\u{f900}'..='\u{faff}').contains(&c)
        || c == '\u{3005}'
        || c == '\u{3006}'
}

fn is_cyrillic(c: char) -> bool {
    ('\u{0400}'..='\u{04ff}').contains(&c)
}

pub fn romanizable_script(lines: &[Line]) -> Option<RomanizationScript> {
    let mut kana = 0usize;
    let mut han = 0usize;
    let mut hangul = 0usize;
    let mut cyrillic = 0usize;
    for line in lines {
        for c in line.text.chars() {
            if is_kana(c) {
                kana += 1;
            } else if is_han(c) {
                han += 1;
            } else if is_hangul(c) {
                hangul += 1;
            } else if is_cyrillic(c) {
                cyrillic += 1;
            }
        }
    }
    let japanese = if kana > 0 { kana + han } else { 0 };
    let best = japanese.max(hangul).max(cyrillic);
    if best < 3 {
        return None;
    }
    if best == japanese {
        Some(RomanizationScript::Japanese)
    } else if best == hangul {
        Some(RomanizationScript::Korean)
    } else {
        Some(RomanizationScript::Cyrillic)
    }
}

const INI: [&str; 19] =
    ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
const VOWEL: [&str; 21] = [
    "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu",
    "ui", "i",
];
const VOWEL_I: usize = 20;

const G: usize = 0;
const KK: usize = 1;
const N: usize = 2;
const D: usize = 3;
const R: usize = 5;
const M: usize = 6;
const B: usize = 7;
const S: usize = 9;
const SS: usize = 10;
const IEUNG: usize = 11;
const J: usize = 12;
const CH: usize = 14;
const K: usize = 15;
const T: usize = 16;
const P: usize = 17;
const H: usize = 18;

const F_NONE: usize = 0;
const F_G: usize = 1;
const F_KK: usize = 2;
const F_GS: usize = 3;
const F_N: usize = 4;
const F_NJ: usize = 5;
const F_NH: usize = 6;
const F_D: usize = 7;
const F_L: usize = 8;
const F_LG: usize = 9;
const F_LM: usize = 10;
const F_LB: usize = 11;
const F_LS: usize = 12;
const F_LT: usize = 13;
const F_LP: usize = 14;
const F_LH: usize = 15;
const F_M: usize = 16;
const F_B: usize = 17;
const F_BS: usize = 18;
const F_S: usize = 19;
const F_SS: usize = 20;
const F_NG: usize = 21;
const F_J: usize = 22;
const F_CH: usize = 23;
const F_K: usize = 24;
const F_T: usize = 25;
const F_P: usize = 26;
const F_H: usize = 27;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sound {
    None,
    K,
    N,
    T,
    L,
    M,
    P,
    Ng,
}

impl Sound {
    fn text(self) -> &'static str {
        match self {
            Sound::None => "",
            Sound::K => "k",
            Sound::N => "n",
            Sound::T => "t",
            Sound::L => "l",
            Sound::M => "m",
            Sound::P => "p",
            Sound::Ng => "ng",
        }
    }
}

#[derive(Clone, Copy)]
struct HangulSyllable {
    initial: usize,
    vowel: usize,
    final_: usize,
}

fn final_as_initial(final_: usize) -> Option<usize> {
    match final_ {
        F_G => Some(G),
        F_KK => Some(KK),
        F_N => Some(N),
        F_D => Some(D),
        F_L => Some(R),
        F_M => Some(M),
        F_B => Some(B),
        F_S => Some(S),
        F_SS => Some(SS),
        F_J => Some(J),
        F_CH => Some(CH),
        F_K => Some(K),
        F_T => Some(T),
        F_P => Some(P),
        _ => None,
    }
}

fn split_cluster(final_: usize) -> Option<(usize, usize)> {
    match final_ {
        F_GS => Some((F_G, S)),
        F_NJ => Some((F_N, J)),
        F_NH => Some((F_N, H)),
        F_LG => Some((F_L, G)),
        F_LM => Some((F_L, M)),
        F_LB => Some((F_L, B)),
        F_LS => Some((F_L, S)),
        F_LT => Some((F_L, T)),
        F_LP => Some((F_L, P)),
        F_LH => Some((F_L, H)),
        F_BS => Some((F_B, S)),
        _ => None,
    }
}

fn neutral(final_: usize, next_initial: Option<usize>) -> Sound {
    match final_ {
        F_G | F_KK | F_K | F_GS => Sound::K,
        F_LG if next_initial == Some(G) => Sound::L,
        F_LG => Sound::K,
        F_N | F_NJ | F_NH => Sound::N,
        F_D | F_S | F_SS | F_J | F_CH | F_T | F_H => Sound::T,
        F_L | F_LB | F_LS | F_LT | F_LH => Sound::L,
        F_M | F_LM => Sound::M,
        F_B | F_P | F_BS | F_LP => Sound::P,
        F_NG => Sound::Ng,
        _ => Sound::None,
    }
}

fn romanize_hangul_word(input: &[HangulSyllable]) -> String {
    let mut syllables = input.to_vec();
    let len = syllables.len();
    for i in 0..len.saturating_sub(1) {
        let mut final_ = syllables[i].final_;
        let mut next = syllables[i + 1].initial;
        let to_i = syllables[i + 1].vowel == VOWEL_I;
        if final_ != F_NONE {
            if next == IEUNG {
                if final_ != F_NG {
                    if final_ == F_H {
                        final_ = F_NONE;
                    } else if let Some((first, second)) = split_cluster(final_) {
                        final_ = first;
                        if second != H {
                            next = second;
                        }
                    } else {
                        next = final_as_initial(final_).unwrap_or(next);
                        final_ = F_NONE;
                    }
                    if to_i && next == D {
                        next = J;
                    } else if to_i && next == T {
                        next = CH;
                    }
                }
            } else if next == H {
                let mut keep = F_NONE;
                let mut final2 = final_;
                if let Some((first, second)) = split_cluster(final_)
                    && second != H
                {
                    keep = first;
                    final2 = if second == G {
                        F_G
                    } else if second == B {
                        F_B
                    } else if second == J {
                        F_J
                    } else {
                        F_NONE
                    };
                }
                match final2 {
                    F_G | F_KK | F_K => {
                        next = K;
                        final_ = keep;
                    }
                    F_B | F_P => {
                        next = P;
                        final_ = keep;
                    }
                    F_J => {
                        next = CH;
                        final_ = keep;
                    }
                    F_D | F_S | F_SS | F_CH | F_T => {
                        next = if to_i { CH } else { T };
                        final_ = keep;
                    }
                    F_H => final_ = F_NONE,
                    _ => {
                        if final_ == F_NH {
                            final_ = F_N;
                        } else if final_ == F_LH {
                            final_ = F_L;
                        }
                    }
                }
            } else if matches!(final_, F_H | F_NH | F_LH) {
                let rest = if final_ == F_NH {
                    F_N
                } else if final_ == F_LH {
                    F_L
                } else {
                    F_NONE
                };
                if next == G {
                    next = K;
                    final_ = rest;
                } else if next == D {
                    next = T;
                    final_ = rest;
                } else if next == J {
                    next = CH;
                    final_ = rest;
                } else if next == S {
                    final_ = rest;
                } else if next == N {
                    final_ = if rest == F_NONE { F_N } else { rest };
                }
            }
            syllables[i].final_ = final_;
            syllables[i + 1].initial = next;
        }
    }

    let mut sounds: Vec<Sound> = syllables
        .iter()
        .enumerate()
        .map(|(i, syllable)| neutral(syllable.final_, syllables.get(i + 1).map(|next| next.initial)))
        .collect();
    for i in 0..len.saturating_sub(1) {
        let mut final_sound = sounds[i];
        let mut next = syllables[i + 1].initial;
        if next == R {
            if final_sound == Sound::N {
                final_sound = Sound::L;
            } else if matches!(final_sound, Sound::M | Sound::Ng | Sound::K | Sound::P | Sound::T) {
                next = N;
            }
        } else if next == N && final_sound == Sound::L {
            next = R;
        }
        if next == N || next == M {
            if final_sound == Sound::K {
                final_sound = Sound::Ng;
            } else if final_sound == Sound::T {
                final_sound = Sound::N;
            } else if final_sound == Sound::P {
                final_sound = Sound::M;
            }
        }
        sounds[i] = final_sound;
        syllables[i + 1].initial = next;
    }

    let mut out = String::new();
    for (i, syllable) in syllables.iter().enumerate() {
        let l_after_l = syllable.initial == R && i > 0 && sounds[i - 1] == Sound::L;
        out.push_str(if l_after_l { "l" } else { INI[syllable.initial] });
        out.push_str(VOWEL[syllable.vowel]);
        out.push_str(sounds[i].text());
    }
    out
}

pub fn romanize_korean(text: &str) -> String {
    let mut out = String::new();
    let mut word = Vec::new();
    for c in text.chars() {
        if is_hangul(c) {
            let code = c as u32 - 0xac00;
            word.push(HangulSyllable {
                initial: (code / 588) as usize,
                vowel: ((code % 588) / 28) as usize,
                final_: (code % 28) as usize,
            });
        } else {
            if !word.is_empty() {
                out.push_str(&romanize_hangul_word(&word));
                word.clear();
            }
            out.push(c);
        }
    }
    if !word.is_empty() {
        out.push_str(&romanize_hangul_word(&word));
    }
    out
}

const KANA: [&str; 86] = [
    "a", "a", "i", "i", "u", "u", "e", "e", "o", "o", "ka", "ga", "ki", "gi", "ku", "gu", "ke", "ge", "ko", "go", "sa",
    "za", "shi", "ji", "su", "zu", "se", "ze", "so", "zo", "ta", "da", "chi", "ji", "", "tsu", "zu", "te", "de", "to",
    "do", "na", "ni", "nu", "ne", "no", "ha", "ba", "pa", "hi", "bi", "pi", "fu", "bu", "pu", "he", "be", "pe", "ho",
    "bo", "po", "ma", "mi", "mu", "me", "mo", "ya", "ya", "yu", "yu", "yo", "yo", "ra", "ri", "ru", "re", "ro", "wa",
    "wa", "i", "e", "o", "n", "vu", "ka", "ke",
];

fn to_hiragana(c: char) -> char {
    if ('\u{30a1}'..='\u{30f6}').contains(&c) { char::from_u32(c as u32 - 0x60).unwrap_or(c) } else { c }
}

fn is_small_y(c: char) -> bool {
    matches!(c, '\u{3083}' | '\u{3085}' | '\u{3087}')
}

fn is_small_vowel(c: char) -> bool {
    matches!(c, '\u{3041}' | '\u{3043}' | '\u{3045}' | '\u{3047}' | '\u{3049}')
}

fn is_latin_vowel(c: char) -> bool {
    matches!(c, 'a' | 'i' | 'u' | 'e' | 'o')
}

fn japanese_punctuation(c: char) -> Option<&'static str> {
    match c {
        '\u{3001}' => Some(", "),
        '\u{3002}' => Some(". "),
        '\u{300c}' | '\u{300e}' | '\u{201c}' | '\u{300d}' | '\u{300f}' | '\u{201d}' => Some("\""),
        '\u{30fb}' | '\u{3000}' => Some(" "),
        '\u{301c}' | '\u{ff5e}' => Some("~"),
        '\u{2026}' => Some("..."),
        _ => None,
    }
}

fn kana_index(c: char) -> Option<usize> {
    is_hiragana(c).then(|| c as usize - 0x3041).filter(|index| *index < KANA.len())
}

pub fn romanize_kana(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut latin = String::new();
    let mut out = String::new();
    let mut sokuon = false;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if is_kana_mark(c) {
            if latin.chars().last().is_some_and(is_latin_vowel) {
                let last = latin.chars().last().unwrap_or_default();
                latin.push(last);
            }
            i += 1;
            continue;
        }
        let h = to_hiragana(c);
        let Some(index) = kana_index(h) else {
            sokuon = false;
            out.push_str(&latin);
            latin.clear();
            if let Some(punctuation) = japanese_punctuation(c) {
                out.push_str(punctuation);
            } else if ('\u{ff01}'..='\u{ff5e}').contains(&c) {
                if let Some(ascii) = char::from_u32(c as u32 - 0xfee0) {
                    out.push(ascii);
                }
            } else {
                out.push(c);
            }
            i += 1;
            continue;
        };
        if h == '\u{3063}' {
            sokuon = true;
            i += 1;
            continue;
        }
        if h == '\u{3093}' {
            latin.push('n');
            if let Some(next) = chars.get(i + 1).map(|c| to_hiragana(*c)) {
                let romanized = kana_index(next).map(|index| KANA[index]).unwrap_or("");
                if !romanized.is_empty()
                    && next != '\u{3093}'
                    && next != '\u{3063}'
                    && romanized.chars().next().is_some_and(|first| is_latin_vowel(first) || first == 'y')
                {
                    latin.push('\'');
                }
            }
            i += 1;
            continue;
        }
        let mut syllable = KANA[index].to_owned();
        let next = chars.get(i + 1).map(|c| to_hiragana(*c));
        let small_kana = is_small_y(h) || is_small_vowel(h);
        if !small_kana && next.is_some_and(is_small_y) && syllable.len() >= 2 && syllable.ends_with('i') {
            let next = next.unwrap_or_default();
            let vowel = if next == '\u{3083}' {
                'a'
            } else if next == '\u{3085}' {
                'u'
            } else {
                'o'
            };
            syllable.pop();
            if syllable != "sh" && syllable != "ch" && syllable != "j" {
                syllable.push('y');
            }
            syllable.push(vowel);
            i += 1;
        } else if !small_kana && next.is_some_and(is_small_vowel) {
            let next = next.unwrap_or_default();
            let vowel = kana_index(next).and_then(|index| KANA[index].chars().next()).unwrap_or('a');
            if h == '\u{3046}' {
                syllable = format!("w{vowel}");
            } else if h == '\u{3044}' && vowel == 'e' {
                syllable = "ye".to_owned();
            } else if syllable == "ku" || syllable == "gu" {
                syllable = format!("{}w{vowel}", &syllable[..1]);
            } else if syllable.len() >= 2 {
                syllable = format!("{}{vowel}", &syllable[..syllable.len() - 1]);
            } else {
                syllable.push(vowel);
            }
            i += 1;
        }
        if sokuon && !syllable.is_empty() && !syllable.chars().next().is_some_and(is_latin_vowel) {
            latin.push(if syllable.starts_with("ch") { 't' } else { syllable.chars().next().unwrap_or_default() });
        }
        sokuon = false;
        latin.push_str(&syllable);
        i += 1;
    }
    out.push_str(&latin);

    let mut tidy = String::new();
    for c in out.chars() {
        if c == ' ' && (tidy.is_empty() || tidy.ends_with(' ')) {
            continue;
        }
        tidy.push(c);
    }
    while tidy.ends_with(' ') {
        tidy.pop();
    }
    tidy
}

/// Kana-only Hepburn conversion in the shape of upstream `wanakana.toRomaji`: non-kana text is
/// preserved byte-for-byte rather than normalized as display punctuation.
pub fn romanize_kana_preserve_non_kana(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut latin = String::new();
    let mut out = String::new();
    let mut sokuon = false;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if is_kana_mark(c) {
            if latin.chars().last().is_some_and(is_latin_vowel) {
                let last = latin.chars().last().unwrap_or_default();
                latin.push(last);
            }
            i += 1;
            continue;
        }
        let h = to_hiragana(c);
        let Some(index) = kana_index(h) else {
            sokuon = false;
            out.push_str(&latin);
            latin.clear();
            out.push(c);
            i += 1;
            continue;
        };
        if h == '\u{3063}' {
            sokuon = true;
            i += 1;
            continue;
        }
        if h == '\u{3093}' {
            latin.push('n');
            if let Some(next) = chars.get(i + 1).map(|c| to_hiragana(*c)) {
                let romanized = kana_index(next).map(|index| KANA[index]).unwrap_or("");
                if !romanized.is_empty()
                    && next != '\u{3093}'
                    && next != '\u{3063}'
                    && romanized.chars().next().is_some_and(|first| is_latin_vowel(first) || first == 'y')
                {
                    latin.push('\'');
                }
            }
            i += 1;
            continue;
        }
        let mut syllable = KANA[index].to_owned();
        let next = chars.get(i + 1).map(|c| to_hiragana(*c));
        let small_kana = is_small_y(h) || is_small_vowel(h);
        if !small_kana && next.is_some_and(is_small_y) && syllable.len() >= 2 && syllable.ends_with('i') {
            let next = next.unwrap_or_default();
            let vowel = if next == '\u{3083}' {
                'a'
            } else if next == '\u{3085}' {
                'u'
            } else {
                'o'
            };
            syllable.pop();
            if syllable != "sh" && syllable != "ch" && syllable != "j" {
                syllable.push('y');
            }
            syllable.push(vowel);
            i += 1;
        } else if !small_kana && next.is_some_and(is_small_vowel) {
            let next = next.unwrap_or_default();
            let vowel = kana_index(next).and_then(|index| KANA[index].chars().next()).unwrap_or('a');
            if h == '\u{3046}' {
                syllable = format!("w{vowel}");
            } else if h == '\u{3044}' && vowel == 'e' {
                syllable = "ye".to_owned();
            } else if syllable == "ku" || syllable == "gu" {
                syllable = format!("{}w{vowel}", &syllable[..1]);
            } else if syllable.len() >= 2 {
                syllable = format!("{}{vowel}", &syllable[..syllable.len() - 1]);
            } else {
                syllable.push(vowel);
            }
            i += 1;
        }
        if sokuon && !syllable.is_empty() && !syllable.chars().next().is_some_and(is_latin_vowel) {
            latin.push(if syllable.starts_with("ch") { 't' } else { syllable.chars().next().unwrap_or_default() });
        }
        sokuon = false;
        latin.push_str(&syllable);
        i += 1;
    }
    out.push_str(&latin);
    out
}

fn spacing_punctuation(c: char) -> bool {
    c.is_ascii_punctuation() || matches!(c, '，' | '。' | '！' | '？' | '、' | '：' | '；')
}

pub fn romanize_japanese_kana_only(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        let han = is_han(chars[i]);
        let mut j = i;
        while j < chars.len() && is_han(chars[j]) == han {
            j += 1;
        }
        let source: String = chars[i..j].iter().collect();
        let part = if han { source } else { romanize_kana(&source) };
        if !part.is_empty() {
            if !out.is_empty()
                && !out.ends_with(' ')
                && !part.starts_with(' ')
                && !part.chars().next().is_some_and(spacing_punctuation)
            {
                out.push(' ');
            }
            out.push_str(&part);
        }
        i = j;
    }
    out
}

fn ruby_reading(syllable: &LyricSyllable) -> Option<String> {
    let reading =
        syllable.ruby.as_ref()?.iter().map(|ruby| ruby.text.trim()).filter(|text| !text.is_empty()).collect::<String>();
    (!reading.is_empty()).then_some(reading)
}

fn ruby_augmented_text(line: &Line) -> Option<String> {
    let mut source = String::new();
    let mut augmented = String::new();
    let mut any_ruby = false;
    let mut any_syllables = false;
    for word in &line.words {
        let syllables = word.syllables.as_deref()?;
        for syllable in syllables {
            any_syllables = true;
            source.push_str(&syllable.text);
            if let Some(reading) = ruby_reading(syllable) {
                any_ruby = true;
                augmented.push_str(&reading);
            } else {
                augmented.push_str(&syllable.text);
            }
            if syllable.ends_with_space == Some(true) {
                source.push(' ');
                augmented.push(' ');
            }
        }
    }
    (any_syllables && any_ruby && source.trim() == line.text.trim()).then_some(augmented)
}

fn romanize_japanese_line(line: &Line) -> (String, bool) {
    let text = ruby_augmented_text(line).unwrap_or_else(|| line.text.clone());
    (romanize_japanese_kana_only(&text), !text.chars().any(is_han))
}

fn lower_cyrillic(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn upper_cyrillic(c: char) -> bool {
    is_cyrillic(c) && lower_cyrillic(c) != c
}

fn cyrillic_vowel(c: char) -> bool {
    matches!(c, 'а' | 'е' | 'ё' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я' | 'і' | 'ї' | 'є')
}

fn cyrillic_latin(c: char, ukrainian: bool, initial: bool, previous: Option<char>) -> &'static str {
    if ukrainian {
        match c {
            'г' => return if previous == Some('з') { "gh" } else { "h" },
            'ґ' => return "g",
            'е' => return "e",
            'є' => return if initial { "ye" } else { "ie" },
            'и' => return "y",
            'і' => return "i",
            'ї' => return if initial { "yi" } else { "i" },
            'й' => return if initial { "y" } else { "i" },
            'ю' => return if initial { "yu" } else { "iu" },
            'я' => return if initial { "ya" } else { "ia" },
            'х' => return "kh",
            'щ' => return "shch",
            'ь' => return "",
            _ => {}
        }
    } else {
        match c {
            'е' => {
                return if initial || previous.is_some_and(cyrillic_vowel) || matches!(previous, Some('ъ' | 'ь')) {
                    "ye"
                } else {
                    "e"
                };
            }
            'ё' => return "yo",
            'и' => return "i",
            'й' | 'ы' => return "y",
            'э' => return "e",
            'ю' => return "yu",
            'я' => return "ya",
            'ъ' | 'ь' => return "",
            'х' => return "kh",
            'щ' => return "shch",
            'г' => return "g",
            _ => {}
        }
    }
    match c {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' => "e",
        'ж' => "zh",
        'з' => "z",
        'и' => "i",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'х' => "kh",
        'щ' => "shch",
        'й' => "y",
        'ю' => "yu",
        'я' => "ya",
        'ы' => "y",
        'э' => "e",
        'ё' => "yo",
        'ъ' | 'ь' => "",
        'і' => "i",
        'ї' => "yi",
        'є' => "ye",
        'ґ' => "g",
        'ў' => "w",
        'ђ' => "dj",
        'ј' => "j",
        'љ' => "lj",
        'њ' => "nj",
        'ћ' => "c",
        'џ' | 'ѕ' => "dz",
        'ѓ' => "gj",
        'ќ' => "kj",
        _ => "",
    }
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '\u{02bc}')
}

fn line_cyrillic_language(text: &str, song: &str) -> String {
    for c in text.chars().map(lower_cyrillic) {
        if matches!(c, 'і' | 'ї' | 'є' | 'ґ') {
            return "uk".to_owned();
        }
        if matches!(c, 'ы' | 'э' | 'ё' | 'ъ') {
            return "ru".to_owned();
        }
    }
    song.to_owned()
}

pub fn romanize_cyrillic(text: &str, language: &str) -> String {
    let ukrainian = language.starts_with("uk");
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !is_cyrillic(c) {
            if is_apostrophe(c)
                && i > 0
                && i + 1 < chars.len()
                && is_cyrillic(chars[i - 1])
                && is_cyrillic(chars[i + 1])
            {
                continue;
            }
            out.push(c);
            continue;
        }
        let lower = lower_cyrillic(c);
        let mut previous_index = i;
        if previous_index > 0
            && is_apostrophe(chars[previous_index - 1])
            && previous_index > 1
            && is_cyrillic(chars[previous_index - 2])
        {
            previous_index -= 1;
        }
        let initial = previous_index == 0 || !is_cyrillic(chars[previous_index - 1]);
        let previous = (!initial).then(|| lower_cyrillic(chars[previous_index - 1]));
        let latin = cyrillic_latin(lower, ukrainian, initial, previous);
        if latin.is_empty() {
            continue;
        }
        let neighbour_upper = chars.get(i + 1).is_some_and(|next| upper_cyrillic(*next))
            || (!initial && i > 0 && upper_cyrillic(chars[i - 1]));
        if upper_cyrillic(c) {
            if neighbour_upper {
                out.push_str(&latin.to_uppercase());
            } else {
                let mut chars = latin.chars();
                if let Some(first) = chars.next() {
                    out.extend(first.to_uppercase());
                    out.push_str(chars.as_str());
                }
            }
        } else {
            out.push_str(latin);
        }
    }
    out
}

fn cyrillic_language(lines: &[Line]) -> String {
    let mut ukrainian = 0usize;
    let mut russian = 0usize;
    for line in lines {
        match line_cyrillic_language(&line.text, "").as_str() {
            "uk" => ukrainian += 1,
            "ru" => russian += 1,
            _ => {}
        }
    }
    if ukrainian != russian && ukrainian.max(russian) > 0 {
        if ukrainian > russian { "uk" } else { "ru" }.to_owned()
    } else {
        "ru".to_owned()
    }
}

pub fn romanize_lines(lines: &[Line]) -> Option<Romanization> {
    let script = romanizable_script(lines)?;
    let language = match script {
        RomanizationScript::Japanese => "ja".to_owned(),
        RomanizationScript::Korean => "ko".to_owned(),
        RomanizationScript::Cyrillic => cyrillic_language(lines),
    };
    let mut japanese_readings = true;
    let mut romanized_lines = Vec::with_capacity(lines.len());
    for line in lines {
        let mut romanized = String::new();
        match script {
            RomanizationScript::Japanese => {
                if line.text.chars().any(|c| is_kana(c) || is_han(c)) {
                    let (text, readings) = romanize_japanese_line(line);
                    romanized = text;
                    japanese_readings = japanese_readings && readings;
                }
            }
            RomanizationScript::Korean => {
                if line.text.chars().any(is_hangul) {
                    romanized = romanize_korean(&line.text);
                }
            }
            RomanizationScript::Cyrillic => {
                if line.text.chars().any(is_cyrillic) {
                    romanized = romanize_cyrillic(&line.text, &line_cyrillic_language(&line.text, &language));
                }
            }
        }
        if romanized == line.text {
            romanized.clear();
        }
        romanized_lines.push(romanized);
    }
    Some(Romanization { script, language, lines: romanized_lines, japanese_readings })
}

pub fn romanize_lyrics(lyrics: &mut Lyrics) -> Option<RomanizationSummary> {
    let romanization = romanize_lines(&lyrics.lines)?;
    let language = format!("{}-Latn", romanization.language);
    let mut applied_lines = 0;
    for (line, text) in lyrics.lines.iter_mut().zip(&romanization.lines) {
        if text.trim().is_empty() || line.alternate_text("romanization").is_some() {
            continue;
        }
        line.romanization = Some(text.clone());
        let alternates = line.alternate_texts.get_or_insert_with(Vec::new);
        if !alternates.iter().any(|entry| entry.role == "romanization" && !entry.text.trim().is_empty()) {
            alternates.push(LyricAlternateText {
                role: "romanization".to_owned(),
                language: Some(language.clone()),
                text: text.clone(),
                syllables: None,
            });
        }
        applied_lines += 1;
    }
    Some(RomanizationSummary {
        script: romanization.script,
        applied_lines,
        japanese_readings: romanization.japanese_readings,
    })
}
