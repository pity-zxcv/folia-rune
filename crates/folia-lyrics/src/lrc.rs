// LRC and enhanced LRC (per-word `<mm:ss.xx>` or inline `[mm:ss.xx]` tags), plus LRC alternate tracks.

use folia_core::{Line, Lyrics, Word};

use crate::align::{self, Entry};
use crate::clock::{self, Tag};
use crate::{text_lines, words};

struct DraftWord {
    text: String,
    start: f64,
    end: Option<f64>,
}

struct Draft {
    words: Vec<DraftWord>,
    start: f64,
    end: Option<f64>,
    text: String,
}

/// Reads an LRC-style alternate track; word tags are dropped and only line text and times are kept.
pub fn entries(content: &str) -> Vec<Entry> {
    let mut offset = 0.0;
    let mut entries = Vec::new();
    for line in text_lines(content).map(str::trim).filter(|line| !line.is_empty()) {
        if let Some((key, value)) = metadata(line) {
            if key == "offset" {
                offset = parse_offset(value).unwrap_or(offset);
            }
        } else {
            entries.extend(timed_drafts(line).into_iter().filter(|draft| !draft.text.is_empty()).map(|draft| Entry {
                start: draft.start,
                end: draft.end,
                text: draft.text,
            }));
        }
    }
    shift_entries(&mut entries, offset);
    align::sorted(entries)
}

/// Plain LRC: repeated times become repeated lines, and word times are estimated from the text.
pub fn parse(content: &str, translation: &str, romanization: &str) -> Lyrics {
    let mut offset = 0.0;
    let mut entries = Vec::new();
    for line in text_lines(content) {
        if let Some((key, value)) = metadata(line.trim()) {
            if key == "offset" {
                offset = parse_offset(value).unwrap_or(offset);
            }
        } else {
            entries.extend(simple_entries(line));
        }
    }
    shift_entries(&mut entries, offset);
    let entries = align::sorted(entries);
    let lines = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let mut duration = entries.get(index + 1).map_or(5.0, |next| next.start - entry.start);
            let reading = entry.text.chars().count() as f64 * 0.5;
            if duration > reading + 2.0 && duration > 5.0 {
                duration = reading + 2.0;
            }
            let end = entry.start + duration;
            timed_line(&entry.text, entry.start, end, words::spread(&entry.text, entry.start, end))
        })
        .collect();

    Lyrics { lines: align::finish(lines, &entries_of(translation), &entries_of(romanization)), ..Lyrics::default() }
}

/// Enhanced LRC: lines may carry word tags; untagged lines get estimated word times.
pub fn parse_enhanced(content: &str, translation: &str, romanization: &str) -> Lyrics {
    let mut lyrics = Lyrics::default();
    let mut drafts = Vec::new();
    let mut offset = 0.0;
    for line in text_lines(content).map(str::trim).filter(|line| !line.is_empty()) {
        if let Some((key, value)) = metadata(line) {
            if key == "offset" {
                offset = parse_offset(value).unwrap_or(offset);
            } else {
                let slot = if key == "ti" { &mut lyrics.title } else { &mut lyrics.artist };
                if !value.is_empty() {
                    *slot = Some(value.to_owned());
                }
            }
        } else {
            drafts.extend(timed_drafts(line));
        }
    }
    shift_drafts(&mut drafts, offset);
    drafts.sort_by(|a, b| a.start.total_cmp(&b.start));
    lyrics.word_timed = drafts.iter().any(|draft| !draft.words.is_empty());

    let lines = drafts
        .iter()
        .enumerate()
        .map(|(index, draft)| {
            let next_start = drafts.get(index + 1).map(|next| next.start);
            let mut end = draft.end.or(next_start).unwrap_or(draft.start + 5.0).max(draft.start + 0.001);
            let words = if draft.words.is_empty() {
                words::spread(&draft.text, draft.start, end)
            } else {
                draft
                    .words
                    .iter()
                    .enumerate()
                    .map(|(i, word)| {
                        let fallback = draft.words.get(i + 1).map_or(end, |next| next.start);
                        let word_end = word.end.unwrap_or(fallback).max(word.start + 0.001);
                        Word { text: word.text.clone(), start: word.start, end: word_end, syllables: None }
                    })
                    .collect()
            };
            if let Some(last) = words.last() {
                end = end.max(last.end);
            }
            timed_line(&draft.text, draft.start, end, words)
        })
        .collect();

    lyrics.lines = align::finish(lines, &entries_of(translation), &entries_of(romanization));
    lyrics
}

fn entries_of(track: &str) -> Vec<Entry> {
    if track.trim().is_empty() { Vec::new() } else { entries(track) }
}

fn timed_line(text: &str, start: f64, end: f64, words: Vec<Word>) -> Line {
    Line { words, start, end, text: text.to_owned(), ..Line::default() }
}

/// Every timed line a source row means: enhanced rows are one draft, while repeated plain
/// timestamps are one draft each.
fn timed_drafts(line: &str) -> Vec<Draft> {
    if let Some(draft) = enhanced_draft(line) {
        return vec![draft];
    }
    simple_entries(line)
        .into_iter()
        .map(|entry| Draft { words: Vec::new(), start: entry.start, end: None, text: entry.text })
        .collect()
}

/// Angle word tags first, then inline bracket tags. Consecutive leading bracket tags are repeated
/// line times, not word times, even when another row makes the file enhanced.
fn enhanced_draft(line: &str) -> Option<Draft> {
    let body = strip_first_tag(line);
    if body.contains('<')
        && let Some(draft) = precise(body, &clock::scan(body, '<', '>'))
    {
        return Some(draft);
    }
    let repeated_line_times = clock::leading(line).is_some_and(|(times, _)| times.len() > 1);
    if !repeated_line_times
        && line.get(1..).is_some_and(|rest| rest.contains('['))
        && let Some(draft) = precise(line, &clock::scan(line, '[', ']'))
    {
        return Some(draft);
    }
    None
}

fn precise(content: &str, tags: &[Tag]) -> Option<Draft> {
    if tags.len() < 2 {
        return None;
    }
    let mut words = Vec::new();
    let mut text = String::new();
    let mut push = |segment: &str, start: f64, end: Option<f64>| {
        text.push_str(segment);
        if !segment.trim().is_empty() {
            words.push(DraftWord { text: segment.to_owned(), start, end });
        }
    };
    for pair in tags.windows(2) {
        push(&content[pair[0].end..pair[1].start], pair[0].time, Some(pair[1].time));
    }
    let last = &tags[tags.len() - 1];
    push(&content[last.end..], last.time, None);

    if text.trim().is_empty() {
        return None;
    }
    let start = words.first().map_or(tags[0].time, |word| word.start);
    let end = words.last().and_then(|word| word.end);
    Some(Draft { words, start, end, text })
}

fn simple_entries(line: &str) -> Vec<Entry> {
    let Some((times, text)) = clock::leading(line) else { return Vec::new() };
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    times.into_iter().map(|start| Entry { start, end: None, text: text.to_owned() }).collect()
}

fn strip_first_tag(line: &str) -> &str {
    line.strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .filter(|(clock, _)| clock::parse_clock(clock).is_some())
        .map_or(line, |(_, rest)| rest)
}

/// `[ti:Title]`/`[offset:+ms]` style metadata; returns the lower-cased key and the trimmed value.
fn metadata(line: &str) -> Option<(String, &str)> {
    let body = line.strip_prefix('[')?.strip_suffix(']')?;
    let (key, value) = body.split_once(':')?;
    let key = key.to_ascii_lowercase();
    (matches!(key.as_str(), "ti" | "ar" | "offset") && !value.contains(']')).then_some((key, value.trim()))
}

/// LRC offsets are milliseconds; a positive value moves lyrics earlier, so it is subtracted.
fn parse_offset(value: &str) -> Option<f64> {
    let milliseconds = value.parse::<f64>().ok()?;
    milliseconds.is_finite().then_some(milliseconds / 1000.0)
}

fn shifted(time: f64, offset: f64) -> f64 {
    (time - offset).max(0.0)
}

fn shift_entries(entries: &mut [Entry], offset: f64) {
    if offset == 0.0 {
        return;
    }
    for entry in entries {
        entry.start = shifted(entry.start, offset);
        entry.end = entry.end.map(|end| shifted(end, offset));
    }
}

fn shift_drafts(drafts: &mut [Draft], offset: f64) {
    if offset == 0.0 {
        return;
    }
    for draft in drafts {
        draft.start = shifted(draft.start, offset);
        draft.end = draft.end.map(|end| shifted(end, offset));
        for word in &mut draft.words {
            word.start = shifted(word.start, offset);
            word.end = word.end.map(|end| shifted(end, offset));
        }
    }
}
