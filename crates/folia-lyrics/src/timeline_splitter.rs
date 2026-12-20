//! Combined-timeline splitting, ported line-by-line from upstream
//! `src/utils/lyrics/timelineSplitter.ts`: translation/romanization tracks
//! glued into one LRC file as repeated-timestamp lines are separated back
//! into main/trans/romanization before the format parsers run.

/// Upstream `hasCjkScript`.
pub fn has_cjk_script(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(ch,
            '\u{3400}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{3040}'..='\u{30ff}'
            | '\u{ac00}'..='\u{d7af}')
    })
}

/// Upstream `isRomanizationCandidate`: at least two latin letters making up
/// 45%+ of the non-whitespace text, and no CJK anywhere.
pub fn is_romanization_candidate(text: &str) -> bool {
    let stripped = strip_tags(text);
    let letters = stripped.chars().filter(|ch| ch.is_ascii_alphabetic() || ('\u{00c0}'..='\u{024f}').contains(ch)).count();
    let non_whitespace = stripped.chars().filter(|ch| !ch.is_whitespace()).count();
    letters >= 2 && (letters as f64) / non_whitespace.max(1) as f64 >= 0.45 && !has_cjk_script(text)
}

/// `[…]` and `<…>` tags removed — upstream's `/\[[^\]]*\]|<[^>]*>/gu` strip.
fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0u8;
    let mut bracket = ' ';
    for ch in text.chars() {
        if depth == 0 {
            if ch == '[' || ch == '<' {
                depth = 1;
                bracket = ch;
                continue;
            }
            out.push(ch);
        } else if (bracket == '[' && ch == ']') || (bracket == '<' && ch == '>') {
            depth = 0;
        }
    }
    out
}

/// A `[mm:ss.xx]` timestamp matched at `pos`, returning (match_end, matched text).
fn scan_bracket_timestamps(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(end) = match_timestamp(&line[i..], '[', ']') {
                spans.push((i, i + end));
                i += end;
                continue;
            }
        }
        i += 1;
    }
    spans
}

fn scan_angle_timestamps(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(end) = match_timestamp(&line[i..], '<', '>') {
                spans.push((i, i + end));
                i += end;
                continue;
            }
        }
        i += 1;
    }
    spans
}

/// `(\d{2,3}):(\d{2})[.:](\d{2,3})` starting at the opener — the shared shape
/// of both bracket and angle timestamps in the upstream regexes.
fn match_timestamp(text: &str, open: char, close: char) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes[0] != open as u8 {
        return None;
    }
    let mut pos = 1;
    let minutes = count_digits(bytes, pos, 2, 3);
    if minutes == 0 {
        return None;
    }
    pos += minutes;
    if bytes.get(pos) != Some(&b':') {
        return None;
    }
    pos += 1;
    let seconds = count_digits(bytes, pos, 2, 2);
    if seconds != 2 {
        return None;
    }
    pos += seconds;
    if !matches!(bytes.get(pos), Some(b'.') | Some(b':')) {
        return None;
    }
    pos += 1;
    let fraction = count_digits(bytes, pos, 2, 3);
    if !(2..=3).contains(&fraction) {
        return None;
    }
    pos += fraction;
    if bytes.get(pos) != Some(&(close as u8)) {
        return None;
    }
    pos += 1;
    Some(pos)
}

fn count_digits(bytes: &[u8], start: usize, min: usize, max: usize) -> usize {
    let mut count = 0;
    while count < max && bytes.get(start + count).is_some_and(u8::is_ascii_digit) {
        count += 1;
    }
    if count < min { 0 } else { count }
}

struct Extracted {
    raw: String,
    timestamp_signature: String,
    start_timestamp: String,
    enhanced_like: bool,
    blank: bool,
}

/// Whether a line carries enhanced-LRC shape: an angle timestamp anywhere,
/// or the inline bracket pattern
/// `^\s*\[ts\][^\[\]\n]+(?:\[ts\][^\[\]\n]*)+$` of upstream's enhancedBracketRegex.
fn is_enhanced_like(line: &str, bracket_spans: &[(usize, usize)]) -> bool {
    if !scan_angle_timestamps(line).is_empty() {
        return true;
    }
    // Upstream only checks the inline bracket form when the line holds more
    // than one `[`.
    if line[1..].find('[').is_none() {
        return false;
    }
    let trimmed_start = line.len() - line.trim_start().len();
    if bracket_spans.len() < 2 || bracket_spans.first().map(|(start, _)| *start) != Some(trimmed_start) {
        return false;
    }
    // Between consecutive timestamps there must be non-tag text after the
    // first timestamp's text run: mirror of the regex's required `[^\[\]\n]+`.
    let mut covered_end = bracket_spans[0].1;
    for (index, &(start, end)) in bracket_spans.iter().enumerate().skip(1) {
        let between = &line[covered_end..start];
        if between.contains(['[', ']', '\n']) {
            return false;
        }
        if index == 1 && between.is_empty() {
            return false;
        }
        covered_end = end;
    }
    // Text after the first timestamp before the second must be nonempty,
    // which the loop above enforced for index == 1; trailing content may be empty.
    !line[covered_end..].contains(['[', ']', '\n'])
}

/// The split result: main text, translation track, romanization track.
pub struct SplitTimeline {
    pub main: String,
    pub trans: String,
    pub romanization: String,
}

/// Upstream `splitCombinedTimeline`.
pub fn split_combined_timeline(raw_text: &str) -> SplitTimeline {
    if raw_text.is_empty() {
        return SplitTimeline { main: String::new(), trans: String::new(), romanization: String::new() };
    }
    let lines: Vec<String> =
        raw_text.split('\n').map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect();

    let mut extracted: Vec<Extracted> = Vec::with_capacity(lines.len());
    for line in lines {
        let brackets = scan_bracket_timestamps(&line);
        if brackets.is_empty() {
            let angles = scan_angle_timestamps(&line);
            let signature = angles.iter().map(|&(s, e)| line[s..e].to_owned()).collect::<String>();
            let start = angles.first().map(|&(s, e)| line[s..e].to_owned()).unwrap_or_default();
            extracted.push(Extracted {
                timestamp_signature: signature.clone(),
                start_timestamp: start,
                enhanced_like: is_enhanced_like(&line, &angles),
                blank: strip_tags(&line).trim().is_empty() && !signature.is_empty(),
                raw: line,
            });
        } else {
            let signature = brackets.iter().map(|&(s, e)| line[s..e].to_owned()).collect::<String>();
            let start = brackets.first().map(|&(s, e)| line[s..e].to_owned()).unwrap_or_default();
            let enhanced_like = is_enhanced_like(&line, &brackets);
            extracted.push(Extracted {
                timestamp_signature: signature.clone(),
                start_timestamp: start,
                enhanced_like,
                blank: strip_tags(&line).trim().is_empty() && !signature.is_empty(),
                raw: line,
            });
        }
    }

    let shares_timeline = |left: &Extracted, right: &Extracted| {
        (!left.timestamp_signature.is_empty() && left.timestamp_signature == right.timestamp_signature)
            || (!left.start_timestamp.is_empty()
                && left.start_timestamp == right.start_timestamp
                && (left.enhanced_like || right.enhanced_like))
    };

    let mut main_lines: Vec<String> = Vec::new();
    let mut trans_lines: Vec<String> = Vec::new();
    let mut romanization_lines: Vec<String> = Vec::new();
    let mut combined = false;

    let mut i = 0;
    while i < extracted.len() {
        let mut group_indices = vec![i];
        while i + 1 < extracted.len() && shares_timeline(&extracted[group_indices[0]], &extracted[i + 1]) {
            i += 1;
            group_indices.push(i);
        }
        // A blank timed line only marks where the previous line ends; it must
        // not take the original's slot when sharing a timestamp.
        let members: Vec<usize> = if group_indices.len() > 1 {
            let kept: Vec<usize> = group_indices.iter().copied().filter(|&idx| !extracted[idx].blank).collect();
            if kept.is_empty() { group_indices.clone() } else { kept }
        } else {
            group_indices.clone()
        };

        if members.len() > 1 {
            let main = members[0];
            let alternates: Vec<usize> = members[1..].to_vec();
            let romanization_candidates: Vec<usize> = if has_cjk_script(&extracted[main].raw) {
                alternates.iter().copied().filter(|&idx| is_romanization_candidate(&extracted[idx].raw)).collect()
            } else {
                Vec::new()
            };
            let romanization = if romanization_candidates.len() == 1 { Some(romanization_candidates[0]) } else { None };
            let translation = alternates.iter().copied().find(|&idx| Some(idx) != romanization);

            main_lines.push(extracted[main].raw.clone());
            if let Some(idx) = translation {
                trans_lines.push(extracted[idx].raw.clone());
            }
            if let Some(idx) = romanization {
                romanization_lines.push(extracted[idx].raw.clone());
            }
            combined = true;
        } else {
            main_lines.push(extracted[members.first().copied().unwrap_or(group_indices[0])].raw.clone());
        }
        i += 1;
    }

    if combined {
        SplitTimeline {
            main: main_lines.join("\n"),
            trans: trans_lines.join("\n"),
            romanization: romanization_lines.join("\n"),
        }
    } else {
        SplitTimeline { main: raw_text.to_owned(), trans: String::new(), romanization: String::new() }
    }
}
