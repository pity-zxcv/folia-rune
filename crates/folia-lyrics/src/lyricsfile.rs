// Lyricsfile YAML 1.0, the word-timed document LRCLIB serves beside its LRC text.

use folia_core::{Line, Lyrics, Word};
use yaml_rust2::{Yaml, YamlLoader};

use crate::align;
use crate::words;

struct FileWord {
    text: String,
    start: f64,
    end: Option<f64>,
}

struct FileLine {
    text: String,
    start: f64,
    end: Option<f64>,
    words: Option<Vec<FileWord>>,
}

/// Parses a Lyricsfile YAML 1.0 document. Malformed documents and unsupported versions return `None`.
pub fn parse(content: &str) -> Option<Lyrics> {
    let documents = YamlLoader::load_from_str(content).ok()?;
    let root = documents.first()?;
    if root["version"].as_str() != Some("1.0") {
        return None;
    }
    let rows = root["lines"].as_vec()?;
    let metadata = &root["metadata"];
    let duration = number(&metadata["duration_ms"]).and_then(milliseconds);

    let mut drafts = Vec::new();
    for row in rows {
        let text = row["text"].as_str()?.to_owned();
        let start = milliseconds(number(&row["start_ms"])?)?;
        let end = number(&row["end_ms"]).and_then(milliseconds).filter(|end| *end > start);
        if text.trim().is_empty() {
            continue;
        }
        let words = row["words"].as_vec().and_then(|words| parse_words(words, &text));
        drafts.push(FileLine { text, start, end, words });
    }
    drafts.sort_by(|a, b| a.start.total_cmp(&b.start));

    let mut word_timed = false;
    let lines = drafts
        .iter()
        .enumerate()
        .map(|(index, draft)| {
            let next_start = drafts.get(index + 1).map(|next| next.start);
            let fallback_end = duration.unwrap_or(draft.start + 5.0).max(draft.start + 5.0);
            let mut end = draft.end.or(next_start).unwrap_or(fallback_end).max(draft.start + 0.001);
            let words = match draft.words.as_ref().filter(|words| valid_words(words, draft.start, end)) {
                Some(words) => {
                    word_timed = true;
                    words
                        .iter()
                        .enumerate()
                        .map(|(word_index, word)| {
                            let fallback = words.get(word_index + 1).map_or(end, |next| next.start);
                            let word_end = word.end.unwrap_or(fallback).min(end).max(word.start + 0.001);
                            Word { text: word.text.clone(), start: word.start, end: word_end, syllables: None }
                        })
                        .collect()
                }
                None => words::spread(&draft.text, draft.start, end),
            };
            if let Some(last) = words.last() {
                end = end.max(last.end);
            }
            Line { words, start: draft.start, end, text: draft.text.clone(), ..Line::default() }
        })
        .collect();

    let mut lyrics = Lyrics {
        lines: align::finish(lines, &[], &[]),
        title: metadata["title"].as_str().filter(|title| !title.trim().is_empty()).map(str::to_owned),
        artist: metadata["artist"].as_str().filter(|artist| !artist.trim().is_empty()).map(str::to_owned),
        word_timed,
    };
    if lyrics.lines.is_empty() {
        lyrics.word_timed = false;
    }
    crate::romanize_lyrics(&mut lyrics);
    Some(lyrics)
}

fn number(value: &Yaml) -> Option<f64> {
    match value {
        Yaml::Integer(integer) => Some(*integer as f64),
        Yaml::Real(_) => value.as_f64(),
        _ => None,
    }
}

fn milliseconds(value: f64) -> Option<f64> {
    (value.is_finite() && value >= 0.0).then_some(value / 1000.0)
}

fn parse_words(rows: &[Yaml], line_text: &str) -> Option<Vec<FileWord>> {
    if rows.is_empty() {
        return None;
    }
    let mut words = Vec::new();
    let mut joined = String::new();
    for row in rows {
        let text = row["text"].as_str()?.to_owned();
        let start = milliseconds(number(&row["start_ms"])?)?;
        let end = number(&row["end_ms"]).and_then(milliseconds);
        joined.push_str(&text);
        words.push(FileWord { text, start, end });
    }
    (joined == line_text).then_some(words)
}

fn valid_words(words: &[FileWord], line_start: f64, line_end: f64) -> bool {
    const TOLERANCE: f64 = 0.01;
    !words.is_empty()
        && words.iter().all(|word| {
            !word.text.is_empty()
                && word.start + TOLERANCE >= line_start
                && word.start <= line_end + TOLERANCE
                && word.end.is_none_or(|end| end > word.start && end <= line_end + TOLERANCE)
        })
        && words.windows(2).all(|pair| pair[0].start <= pair[1].start)
}
