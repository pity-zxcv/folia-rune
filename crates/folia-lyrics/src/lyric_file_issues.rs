//! Sidecar-LRC structural issue detection from upstream `lyricFileIssues.ts`.

use crate::has_cjk_script;

const MIN_BILINGUAL_PAIRS: usize = 3;
const MIN_SHIFTED_PAIR_RATIO: f64 = 0.8;

fn read_timed_lines(content: &str) -> Vec<(String, String)> {
    let pattern = regex::Regex::new(r"^((?:\[\d{1,3}:\d{2}(?:[.:]\d{1,3})?\])+)(.*)$").unwrap();
    content.trim_start_matches('\u{feff}').split('\n').filter_map(|raw| {
        let raw = raw.trim_end_matches('\r').trim();
        let captures = pattern.captures(raw)?;
        Some((captures[1].to_string(), captures[2].trim().to_string()))
    }).collect()
}

fn is_translation_shifted_to_end_time(content: &str) -> bool {
    let lines = read_timed_lines(content);
    let mut pairs: Vec<(&str, &str)> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let end = if index + 1 < lines.len() && lines[index + 1].0 == lines[index].0 { index + 2 } else { index + 1 };
        if end - index == 2 { pairs.push((lines[index].1.as_str(), lines[index + 1].1.as_str())); }
        index = end;
    }
    let blank_led: Vec<_> = pairs.iter().filter(|(first, second)| first.is_empty() && !second.is_empty()).collect();
    if blank_led.is_empty() { return false; }
    let cjk_originals = blank_led.iter().filter(|(_, original)| has_cjk_script(original)).count();
    let original_is_cjk = cjk_originals * 2 > blank_led.len();
    let bilingual: Vec<_> = pairs.iter().filter(|(first, second)| !first.is_empty() && !second.is_empty()).collect();
    if bilingual.len() < MIN_BILINGUAL_PAIRS { return false; }
    let shifted = bilingual.iter().filter(|(first, second)| {
        has_cjk_script(second) == original_is_cjk && has_cjk_script(first) != original_is_cjk
    }).count();
    shifted as f64 / bilingual.len() as f64 >= MIN_SHIFTED_PAIR_RATIO
}

pub fn detect_lyric_file_issues(content: Option<&str>, format: Option<&str>) -> Vec<&'static str> {
    let Some(content) = content else { return Vec::new() };
    if content.is_empty() || format.is_some_and(|format| format != "lrc") { return Vec::new(); }
    if is_translation_shifted_to_end_time(content) { vec!["translation-shifted-to-end-time"] } else { Vec::new() }
}
