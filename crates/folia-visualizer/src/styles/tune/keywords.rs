// Theme keyword colours (wordColors) on the pixel lyrics, matched as the other styles match them.

use std::collections::HashMap;

use folia_core::{Theme, parse_color};

use super::lyrics::Banner;

const MIN_CONTRAST: f64 = 3.0;

pub fn hex(rgb: [f64; 3]) -> u32 {
    ((rgb[0] * 255.0).round() as u32) << 16 | ((rgb[1] * 255.0).round() as u32) << 8 | (rgb[2] * 255.0).round() as u32
}

fn linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn luminance(rgb: [f64; 3]) -> f64 {
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

pub fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let la = luminance(a);
    let lb = luminance(b);
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[derive(Clone, Copy, Debug)]
struct Oklab {
    l: f64,
    a: f64,
    b: f64,
}

#[derive(Clone, Copy, Debug)]
struct Oklch {
    l: f64,
    c: f64,
    h: f64,
}

fn srgb_to_oklab(rgb: [f64; 3]) -> Oklab {
    let linear = |channel: f64| if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) };
    let red = linear(rgb[0]);
    let green = linear(rgb[1]);
    let blue = linear(rgb[2]);
    let l = (0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue).cbrt();
    let m = (0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue).cbrt();
    let s = (0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue).cbrt();
    Oklab {
        l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    }
}

fn oklch_to_oklab(color: Oklch) -> Oklab {
    let radians = color.h * std::f64::consts::PI / 180.0;
    Oklab { l: color.l, a: color.c * radians.cos(), b: color.c * radians.sin() }
}

fn linear_from_oklab(lab: Oklab) -> [f64; 3] {
    let l = (lab.l + 0.3963377774 * lab.a + 0.2158037573 * lab.b).powi(3);
    let m = (lab.l - 0.1055613458 * lab.a - 0.0638541728 * lab.b).powi(3);
    let s = (lab.l - 0.0894841775 * lab.a - 1.2914855480 * lab.b).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
}

fn in_gamut(lab: Oklab) -> bool {
    linear_from_oklab(lab).iter().all(|v| *v >= -1e-4 && *v <= 1.0 + 1e-4)
}

fn fit_oklch_to_srgb(color: Oklch) -> Oklch {
    let l = color.l.clamp(0.0, 1.0);
    let target = Oklch { l, c: color.c.max(0.0), h: color.h };
    if in_gamut(oklch_to_oklab(target)) {
        return target;
    }
    let mut low = 0.0;
    let mut high = target.c;
    for _ in 0..16 {
        let middle = (low + high) / 2.0;
        if in_gamut(oklch_to_oklab(Oklch { l, c: middle, h: color.h })) {
            low = middle;
        } else {
            high = middle;
        }
    }
    Oklch { l, c: low, h: color.h }
}

fn from_linear(value: f64) -> f64 {
    255.0 * if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

fn oklch_to_rgb(color: Oklch) -> [f64; 3] {
    let fitted = fit_oklch_to_srgb(color);
    linear_from_oklab(oklch_to_oklab(fitted)).map(|v| from_linear(v.clamp(0.0, 1.0)) / 255.0)
}

fn quantized(rgb: [f64; 3]) -> [f64; 3] {
    rgb.map(|channel| (channel * 255.0).round().clamp(0.0, 255.0) / 255.0)
}

fn theme_linear(c: f64) -> f64 {
    if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn theme_luminance(rgb: [f64; 3]) -> f64 {
    0.2126 * theme_linear(rgb[0]) + 0.7152 * theme_linear(rgb[1]) + 0.0722 * theme_linear(rgb[2])
}

fn theme_contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let la = theme_luminance(a);
    let lb = theme_luminance(b);
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/** The colour itself when it reads on the paper; otherwise the nearest lightness of its hue that does. */
pub fn readable(color: [f64; 3], paper: [f64; 3]) -> [f64; 3] {
    if contrast(color, paper) >= MIN_CONTRAST {
        return color;
    }
    // Upstream round-trips every candidate through the CSS hex string. That
    // 8-bit quantization is part of the result and of each contrast decision.
    let color = quantized(color);
    let paper = quantized(paper);
    let lab = srgb_to_oklab(color);
    let hue = lab.b.atan2(lab.a) * 180.0 / std::f64::consts::PI;
    let oklch = Oklch { l: lab.l, c: lab.a.hypot(lab.b), h: if hue < 0.0 { hue + 360.0 } else { hue } };
    let direction = if theme_luminance(paper) > 0.35 { -1.0 } else { 1.0 };
    let mut best = color;
    let mut best_ratio = theme_contrast(color, paper);
    for index in 0..=100 {
        let lightness = (oklch.l + direction * 0.01 * index as f64).clamp(0.0, 1.0);
        let candidate = quantized(oklch_to_rgb(Oklch { l: lightness, ..oklch }));
        let ratio = theme_contrast(candidate, paper);
        if ratio > best_ratio {
            best_ratio = ratio;
            best = candidate;
        }
        if ratio >= MIN_CONTRAST {
            return candidate;
        }
        if index > 0 && (lightness == 0.0 || lightness == 1.0) {
            break;
        }
    }
    best
}

#[derive(Clone, Debug)]
pub struct Matcher {
    pub color: String,
    pub cjk_phrases: Vec<String>,
    pub english_words: Vec<String>,
    pub priority: usize,
}

#[derive(Clone, Debug)]
pub struct Range {
    pub start: usize,
    pub end: usize,
    pub color: String,
    pub priority: usize,
}

fn is_cjk(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{4e00}'..='\u{9fa5}' | '\u{3040}'..='\u{30ff}' | '\u{ac00}'..='\u{d7af}'))
}

fn normalize(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect()
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub fn prepare_word_color_matchers(theme: &Theme, enabled: bool) -> Vec<Matcher> {
    if !enabled {
        return Vec::new();
    }
    let mut out = Vec::new();
    for entry in &theme.word_colors {
        let target = entry.word.trim();
        if target.is_empty() || entry.color.is_empty() {
            continue;
        }
        if is_cjk(target) {
            out.push(Matcher {
                color: entry.color.clone(),
                cjk_phrases: vec![target.to_string()],
                english_words: Vec::new(),
                priority: utf16_len(target),
            });
        } else {
            let english: Vec<_> = target.split_whitespace().map(normalize).filter(|word| !word.is_empty()).collect();
            if !english.is_empty() {
                out.push(Matcher {
                    color: entry.color.clone(),
                    cjk_phrases: Vec::new(),
                    priority: english.iter().map(String::len).max().unwrap_or(0),
                    english_words: english,
                });
            }
        }
    }
    out
}

fn overlaps(a: &Range, b: &Range) -> bool {
    a.start < b.end && b.start < a.end
}

pub fn build_word_color_ranges(line_text: &str, matchers: &[Matcher]) -> Vec<Range> {
    if line_text.is_empty() || matchers.is_empty() {
        return Vec::new();
    }
    let utf16: Vec<u16> = line_text.encode_utf16().collect();
    let mut ranges = Vec::new();
    let mut english_colors: HashMap<String, (String, usize)> = HashMap::new();
    for matcher in matchers {
        for target in &matcher.cjk_phrases {
            let needle: Vec<u16> = target.encode_utf16().collect();
            if needle.is_empty() || needle.len() > utf16.len() {
                continue;
            }
            let mut cursor = 0usize;
            while cursor < utf16.len() {
                let mut found = None;
                for index in cursor..=utf16.len() - needle.len() {
                    if utf16[index..index + needle.len()] == needle[..] {
                        found = Some(index);
                        break;
                    }
                }
                let Some(start) = found else { break };
                ranges.push(Range { start, end: start + needle.len(), color: matcher.color.clone(), priority: matcher.priority });
                cursor = start + needle.len().max(1);
            }
        }
        for word in &matcher.english_words {
            let replace = match english_colors.get(word) {
                Some((_, priority)) => matcher.priority > *priority,
                None => true,
            };
            if replace {
                english_colors.insert(word.clone(), (matcher.color.clone(), matcher.priority));
            }
        }
    }
    if !english_colors.is_empty() {
        let mut start = None;
        for (index, unit) in utf16.iter().copied().chain(std::iter::once(0)).enumerate() {
            let ch = char::from_u32(u32::from(unit)).unwrap_or('\0');
            let word_char = ch.is_ascii_alphanumeric() || ch == '_';
            if word_char && start.is_none() {
                start = Some(index);
            } else if !word_char && let Some(begin) = start.take() {
                if index == utf16.len() + 1 {
                    break;
                }
                let word: String = char::decode_utf16(utf16[begin..index].iter().copied()).map(|r| r.unwrap_or('\0')).collect();
                let key = normalize(&word);
                if let Some((color, priority)) = english_colors.get(&key) {
                    ranges.push(Range { start: begin, end: index, color: color.clone(), priority: *priority });
                }
            }
        }
    }
    ranges.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.start.cmp(&b.start)).then(a.end.cmp(&b.end)));
    let mut selected: Vec<Range> = Vec::new();
    for range in ranges {
        if selected.iter().all(|held| !overlaps(held, &range)) {
            selected.push(range);
        }
    }
    selected.sort_by(|a, b| a.start.cmp(&b.start).then(a.end.cmp(&b.end)));
    selected
}

#[derive(Clone, Debug)]
pub struct Tones {
    pub key: String,
    pub ink: u32,
    matchers: Vec<Matcher>,
    lines: Vec<String>,
    paper: [f64; 3],
    ranges: HashMap<usize, Vec<Range>>,
    colors: HashMap<String, u32>,
}

impl Tones {
    pub fn plain(ink: u32) -> Self {
        Self { key: ink.to_string(), ink, matchers: Vec::new(), lines: Vec::new(), paper: [0.0; 3], ranges: HashMap::new(), colors: HashMap::new() }
    }

    /** One colour per letter, or None for a banner all in ink. */
    pub fn of(&mut self, item: &Banner) -> Option<Vec<u32>> {
        if self.matchers.is_empty() {
            return None;
        }
        let index = item.index();
        if !self.ranges.contains_key(&index) {
            let text = self.lines.get(index).cloned().unwrap_or_default();
            self.ranges.insert(index, build_word_color_ranges(&text, &self.matchers));
        }
        let found = self.ranges.get(&index)?;
        if found.is_empty() {
            return None;
        }
        let mut out = Vec::new();
        for letter in item.letters() {
            let at = letter.at;
            let range = if at < 0 { None } else { found.iter().find(|range| at as usize >= range.start && (at as usize) < range.end) };
            let color = if let Some(range) = range {
                let paper = self.paper;
                let ink = self.ink;
                *self.colors.entry(range.color.clone()).or_insert_with(|| {
                    parse_color(&range.color)
                        .map(|rgb| readable([f64::from(rgb.r) / 255.0, f64::from(rgb.g) / 255.0, f64::from(rgb.b) / 255.0], paper))
                        .map(hex)
                        .unwrap_or(ink)
                })
            } else {
                self.ink
            };
            out.push(color);
        }
        Some(out)
    }
}

/** `enabled` false leaves every banner in ink. */
pub fn keyword_tones(theme: &Theme, lines: &[folia_core::Line], paper: [f64; 3], ink: [f64; 3], enabled: bool) -> Tones {
    let matchers = prepare_word_color_matchers(theme, enabled);
    let ink_hex = hex(ink);
    let mut key_parts = vec![ink_hex.to_string(), hex(paper).to_string()];
    key_parts.extend(matchers.iter().map(|m| format!("{}:{}{}", m.color, m.cjk_phrases.join("/"), m.english_words.join("/"))));
    let key = key_parts.join("|");
    Tones {
        key,
        ink: ink_hex,
        matchers,
        lines: lines.iter().map(|line| line.text.clone()).collect(),
        paper,
        ranges: HashMap::new(),
        colors: HashMap::new(),
    }
}
