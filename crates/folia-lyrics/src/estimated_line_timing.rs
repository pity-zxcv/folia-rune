//! Placeholder word timing for line-synced lyrics from upstream `estimatedLineTiming.ts`.

use crate::graphemes;
use folia_core::Word;

fn is_cjk_timing_char(ch: char) -> bool {
    matches!(ch, '\u{4e00}'..='\u{9fa5}' | '\u{3040}'..='\u{30ff}' | '\u{ac00}'..='\u{d7af}')
}

fn is_zero_weight_punctuation(text: &str) -> bool {
    text.chars().next().is_some_and(|ch| matches!(ch, '，' | '。' | '！' | '？' | '、' | '：' | '；' | '"' | '\'' | '）'))
}

pub fn build_timed_words(text: &str, start_time: f64, end_time: f64) -> Vec<Word> {
    let duration = (end_time - start_time).max(0.1);
    let raw_tokens: Vec<&str> = text.split_whitespace().collect();
    let mut tokens: Vec<(String, f64)> = Vec::new();
    let mut total_weight = 0.0;
    for token in raw_tokens {
        if token.chars().any(is_cjk_timing_char) {
            for range in graphemes(token) {
                let char_text = &token[range];
                let weight = if is_zero_weight_punctuation(char_text) { 0.0 } else { 1.0 };
                tokens.push((char_text.to_string(), weight));
                total_weight += weight;
            }
        } else {
            let weight = 1.0 + token.encode_utf16().count() as f64 * 0.15;
            tokens.push((token.to_string(), weight));
            total_weight += weight;
        }
    }
    if total_weight == 0.0 { total_weight = 1.0; }
    let active_duration = duration * 0.9;
    let time_per_weight = active_duration / total_weight;
    let mut current_word_start = start_time;
    let mut words = Vec::new();
    for (text, weight) in tokens {
        let word_duration = weight * time_per_weight;
        let final_duration = word_duration.max(0.05);
        words.push(Word { text, start: current_word_start, end: current_word_start + final_duration, syllables: None });
        current_word_start += if weight > 0.0 { word_duration } else { 0.05 };
    }
    if let Some(last) = words.last() {
        if last.end > end_time {
            let scale = (end_time - start_time) / (last.end - start_time);
            for word in &mut words {
                word.start = start_time + (word.start - start_time) * scale;
                word.end = start_time + (word.end - start_time) * scale;
            }
        }
    }
    words
}

pub fn estimate_lrc_line_end_time(text: &str, start_time: f64, next_start_time: Option<f64>) -> f64 {
    let mut duration = next_start_time.map(|next| next - start_time).unwrap_or(5.0);
    let estimated_reading_time = text.encode_utf16().count() as f64 * 0.5;
    if duration > estimated_reading_time + 2.0 && duration > 5.0 {
        duration = duration.min(estimated_reading_time + 2.0);
    }
    start_time + duration
}
