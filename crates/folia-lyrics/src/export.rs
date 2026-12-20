//! Lyric export serializers, ported from upstream
//! `src/utils/lyrics/enhancedLrcSerializer.ts` and the write half of
//! `src/utils/lyrics/foliaLyricDocument.ts`.

use folia_core::{Line, Lyrics, Word};

/// `[mm:ss.xx]` for a time in milliseconds — negative clamps to zero,
/// hundredths are cut not rounded, minutes past 99 take three digits
/// (upstream formatLrcTimestamp).
pub fn format_lrc_timestamp(timestamp_ms: f64) -> String {
    let total_ms = timestamp_ms.max(0.0).floor() as u64;
    let minutes = total_ms / 60000;
    let seconds = (total_ms % 60000) / 1000;
    let centiseconds = (total_ms % 1000) / 10;
    format!("[{:02}:{:02}.{:02}]", minutes, seconds, centiseconds)
}

const MAX_TIMESTAMP_MS: u64 = (99 * 60 + 59) * 1000 + 999;

fn clamp_timestamp_ms(seconds: f64) -> u64 {
    (seconds * 1000.0).round().max(0.0).min(MAX_TIMESTAMP_MS as f64) as u64
}

/// 行首标签 `[mm:ss.xx]`: two-digit fraction, widest compatibility.
pub fn format_lrc_line_timestamp(seconds: f64) -> String {
    format_lrc_timestamp(clamp_timestamp_ms(seconds) as f64)
}

/// 逐字标签 `<mm:ss.xxx>`: three-digit fraction.
pub fn format_lrc_word_timestamp(seconds: f64) -> String {
    let total_ms = clamp_timestamp_ms(seconds);
    let minutes = total_ms / 60000;
    let secs = (total_ms % 60000) / 1000;
    let millis = total_ms % 1000;
    format!("<{:02}:{:02}.{:03}>", minutes, secs, millis)
}

/// Upstream alignWordSegments: align the words back onto the line text to
/// recover the spaces and punctuation between them; falls back to the words'
/// own text when alignment fails.
fn align_word_segments(line: &Line) -> Vec<(usize, String)> {
    // Returns (word index, text to write) pairs.
    let segments: Vec<(usize, String)> = line.words.iter().enumerate().map(|(i, w)| (i, w.text.clone())).collect();
    if segments.iter().map(|(_, t)| t.as_str()).collect::<String>() == line.text {
        return segments;
    }
    let mut aligned: Vec<(usize, String)> = Vec::new();
    let mut leading = String::new();
    let mut cursor = 0usize;
    let text = line.text.as_str();
    for (i, word) in line.words.iter().enumerate() {
        let needle = word.text.trim();
        let index = if needle.is_empty() { None } else { text[cursor.min(text.len())..].find(needle).map(|p| p + cursor.min(text.len())) };
        let Some(index) = index else { return segments };
        let gap = &text[cursor.min(text.len())..index];
        if let Some(last) = aligned.last_mut() {
            let last: &mut (usize, String) = last;
            last.1.push_str(gap);
        } else {
            leading = gap.to_owned();
        }
        aligned.push((i, needle.to_owned()));
        cursor = index + needle.len();
    }
    if !aligned.is_empty() {
        aligned[0].1 = format!("{}{}", leading, aligned[0].1);
        let last = aligned.len() - 1;
        aligned[last].1.push_str(&text[cursor.min(text.len())..]);
    }
    aligned
}

fn serialize_word_timed_body(line: &Line) -> String {
    let segments = align_word_segments(line);
    let mut body = String::new();
    let mut previous_end: Option<f64> = None;
    for (word_index, text) in &segments {
        let word: &Word = &line.words[*word_index];
        // A gap between words writes an empty segment marker first.
        if let Some(prev) = previous_end {
            if word.start - prev > 0.0005 {
                body.push_str(&format_lrc_word_timestamp(prev));
            }
        }
        body.push_str(&format_lrc_word_timestamp(word.start));
        body.push_str(text);
        previous_end = Some(word.end);
    }
    let line_end = previous_end.unwrap_or(line.end).max(line.start);
    body.push_str(&format_lrc_word_timestamp(line_end));
    body
}

fn format_length_tag(duration_ms: f64) -> String {
    let total_seconds = (duration_ms / 1000.0).round() as u64;
    format!("{:02}:{:02}", total_seconds / 60, total_seconds % 60)
}

fn sanitize_tag_value(value: &str) -> String {
    value.replace([']', '\r', '\n'], " ").trim().to_owned()
}

fn one_line(text: &str) -> String {
    // Upstream whitespace-newline runs collapse to one space; boundary
    // whitespace goes with them, so segments trim at the split and empty
    // middle pieces must not join into double spaces.
    let segments: Vec<&str> = text
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|piece| !piece.is_empty())
        .collect();
    segments.join(" ").trim().to_owned()
}
pub struct EnhancedLrcMetadata<'a> {
    pub title: Option<&'a str>,
    pub artist: Option<&'a str>,
    pub album: Option<&'a str>,
    pub duration_ms: Option<f64>,
}

impl<'a> Default for EnhancedLrcMetadata<'a> {
    fn default() -> Self {
        Self { title: None, artist: None, album: None, duration_ms: None }
    }
}

/// Upstream serializeEnhancedLrc with includeTranslation/includeRomanization
/// on and wordTiming 'auto' — the options the export commands always pass.
pub fn serialize_enhanced_lrc(lyrics: &Lyrics, metadata: &EnhancedLrcMetadata) -> String {
    let timing_word = lyrics.word_timed;
    let mut output: Vec<String> = Vec::new();

    let title = metadata.title.map(str::to_owned).or_else(|| lyrics.title.clone());
    let artist = metadata.artist.map(str::to_owned).or_else(|| lyrics.artist.clone());
    if let Some(title) = title.filter(|t| !t.is_empty()) {
        output.push(format!("[ti:{}]", sanitize_tag_value(&title)));
    }
    if let Some(artist) = artist.filter(|a| !a.is_empty()) {
        output.push(format!("[ar:{}]", sanitize_tag_value(&artist)));
    }
    if let Some(album) = metadata.album.filter(|a| !a.is_empty()) {
        output.push(format!("[al:{}]", sanitize_tag_value(album)));
    }
    if let Some(duration_ms) = metadata.duration_ms.filter(|d| *d > 0.0) {
        output.push(format!("[length:{}]", format_length_tag(duration_ms)));
    }
    output.push("[re:Folia]".to_owned());

    let mut previous_tag_ms: i64 = i64::MIN;
    for line in &lyrics.lines {
        if line.is_interlude() {
            continue;
        }
        let text = one_line(&line.text);
        if text.is_empty() {
            continue;
        }
        // Ten-ms precision on the line tag: bump collisions 10ms forward so
        // the read-back never swallows a second line as a translation.
        let raw_ms = ((line.start.max(0.0) * 1000.0).round() / 10.0).floor() as i64 * 10;
        let tag_ms = raw_ms.max(previous_tag_ms + 10);
        if tag_ms as u64 > MAX_TIMESTAMP_MS {
            break;
        }
        previous_tag_ms = tag_ms;
        let line_tag = format_lrc_line_timestamp(tag_ms as f64 / 1000.0);
        let use_word_timing = timing_word && !line.words.is_empty();
        if use_word_timing {
            let mut owned = line.clone();
            owned.text = text.clone();
            output.push(format!("{}{}", line_tag, serialize_word_timed_body(&owned)));
        } else {
            output.push(format!("{}{}", line_tag, text));
        }
        if let Some(translation) = line.translation.as_deref().map(one_line).filter(|t| !t.is_empty()) {
            output.push(format!("{}{}", line_tag, translation));
        }
        if let Some(romanization) = line.romanization.as_deref().map(one_line).filter(|t| !t.is_empty()) {
            output.push(format!("{}{}", line_tag, romanization));
        }
    }
    format!("{}\n", output.join("\n"))
}

// ---------- .fia document writer ----------

/// JS JSON.stringify string escaping: quote/backslash/control escapes, no
/// unicode escaping beyond control characters.
fn js_escape_string(value: &str, out: &mut String) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// JS number formatting for finite lyric times: integral values print
/// without a fraction, the rest in shortest round-trip form (Rust Display
/// for f64 matches both rules at lyric magnitudes).
fn js_format_number(value: f64) -> String {
    format!("{}", value)
}

fn indent(depth: usize) -> String {
    "  ".repeat(depth)
}

fn write_fia_word_fields(text: &str, start: f64, end: f64, depth: usize, out: &mut String) {
    let inner = indent(depth);
    out.push_str(&inner);
    out.push_str("\"text\": ");
    js_escape_string(text, out);
    out.push_str(",\n");
    out.push_str(&inner);
    out.push_str(&format!("\"startTime\": {},\n", js_format_number(start)));
    out.push_str(&inner);
    out.push_str(&format!("\"endTime\": {}", js_format_number(end)));
}

fn write_fia_word(word: &folia_core::Word, depth: usize, out: &mut String) {
    out.push_str(&indent(depth));
    out.push_str("{\n");
    write_fia_word_fields(&word.text, word.start, word.end, depth + 1, out);
    if let Some(syllables) = &word.syllables {
        out.push_str(",\n");
        out.push_str(&indent(depth + 1));
        out.push_str("\"syllables\": [\n");
        for (index, syllable) in syllables.iter().enumerate() {
            out.push_str(&indent(depth + 2));
            out.push_str("{\n");
            write_fia_word_fields(&syllable.text, syllable.start, syllable.end, depth + 3, out);
            out.push('\n');
            out.push_str(&indent(depth + 2));
            out.push('}');
            if index + 1 < syllables.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str(&indent(depth + 1));
        out.push(']');
    }
    out.push('\n');
    out.push_str(&indent(depth));
    out.push('}');
}

fn write_word_list(words: &[folia_core::Word], depth: usize, out: &mut String) {
    out.push_str(&indent(depth));
    if words.is_empty() {
        out.push_str("\"words\": []");
        return;
    }
    out.push_str("\"words\": [\n");
    for (index, word) in words.iter().enumerate() {
        write_fia_word(word, depth + 1, out);
        if index + 1 < words.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str(&indent(depth));
    out.push(']');
}

fn write_fia_line(line: &Line, depth: usize, out: &mut String) {
    // Canonical upstream key order: structural first, optional annotations
    // after. renderHints and autoWordSegments are derived data — never written.
    out.push_str(&indent(depth));
    out.push_str("{\n");
    let inner = indent(depth + 1);
    write_word_list(&line.words, depth + 1, out);
    out.push_str(",\n");
    out.push_str(&inner);
    out.push_str(&format!("\"startTime\": {},\n", js_format_number(line.start)));
    out.push_str(&inner);
    out.push_str(&format!("\"endTime\": {},\n", js_format_number(line.end)));
    out.push_str(&inner);
    out.push_str("\"fullText\": ");
    js_escape_string(&line.text, out);
    if let Some(translation) = &line.translation {
        out.push_str(",\n");
        out.push_str(&inner);
        out.push_str("\"translation\": ");
        js_escape_string(translation, out);
    }
    if let Some(romanization) = &line.romanization {
        out.push_str(",\n");
        out.push_str(&inner);
        out.push_str("\"romanization\": ");
        js_escape_string(romanization, out);
    }
    if let Some(word_segments) = &line.word_segments {
        out.push_str(",\n");
        out.push_str(&inner);
        out.push_str("\"wordSegments\": [\n");
        for (index, segment) in word_segments.iter().enumerate() {
            out.push_str(&indent(depth + 2));
            js_escape_string(segment, out);
            if index + 1 < word_segments.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str(&inner);
        out.push(']');
    }
    if let Some(song_part) = &line.song_part {
        out.push_str(",\n");
        out.push_str(&inner);
        out.push_str("\"songPart\": ");
        js_escape_string(song_part, out);
    }
    if let Some(block_index) = line.block_index {
        out.push_str(",\n");
        out.push_str(&inner);
        out.push_str(&format!("\"blockIndex\": {}", block_index));
    }
    if line.is_chorus {
        out.push_str(",\n");
        out.push_str(&inner);
        out.push_str("\"isChorus\": true");
    }
    if let Some(agent_id) = &line.agent_id {
        out.push_str(",\n");
        out.push_str(&inner);
        out.push_str("\"agentId\": ");
        js_escape_string(agent_id, out);
    }
    if !line.background_vocals.is_empty() {
        out.push_str(",\n");
        out.push_str(&inner);
        out.push_str("\"backgroundVocals\": [\n");
        for (index, vocal) in line.background_vocals.iter().enumerate() {
            out.push_str(&indent(depth + 2));
            out.push_str("{\n");
            write_word_list(&vocal.words, depth + 3, out);
            out.push_str(",\n");
            let vinner = indent(depth + 3);
            out.push_str(&vinner);
            out.push_str(&format!("\"startTime\": {},\n", js_format_number(vocal.start)));
            out.push_str(&vinner);
            out.push_str(&format!("\"endTime\": {},\n", js_format_number(vocal.end)));
            out.push_str(&vinner);
            out.push_str("\"text\": ");
            js_escape_string(&vocal.text, out);
            out.push('\n');
            out.push_str(&indent(depth + 2));
            out.push('}');
            if index + 1 < line.background_vocals.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str(&inner);
        out.push(']');
    }
    out.push('\n');
    out.push_str(&indent(depth));
    out.push('}');
}

pub struct FiaDocumentMeta<'a> {
    pub key: Option<&'a str>,
    pub title: Option<&'a str>,
    pub artist: Option<&'a str>,
    pub album: Option<&'a str>,
    pub duration_ms: Option<f64>,
    pub source: Option<&'a str>,
    pub offset_ms: Option<f64>,
    /// ISO 8601 timestamp; the export commands pass the current time.
    pub exported_at: &'a str,
}

impl<'a> Default for FiaDocumentMeta<'a> {
    fn default() -> Self {
        Self {
            key: None,
            title: None,
            artist: None,
            album: None,
            duration_ms: None,
            source: None,
            offset_ms: None,
            exported_at: "",
        }
    }
}

fn push_json_string(out: &mut String, value: &str) {
    js_escape_string(value, out);
}

/// Upstream buildFoliaLyricDocument + serializeFoliaLyricDocument:
/// `JSON.stringify(document, null, 2)` plus a trailing newline.
pub fn serialize_fia_document(lyrics: &Lyrics, meta: &FiaDocumentMeta) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"format\": \"folia-lyricdata\",\n");
    out.push_str("  \"version\": 1,\n");
    out.push_str("  \"exportedAt\": ");
    push_json_string(&mut out, meta.exported_at);
    out.push_str(",\n");

    // compactSong: only nonempty fields, insertion order key/title/artist/album/durationMs.
    let mut song_fields: Vec<(&str, String)> = Vec::new();
    for (key, value) in [("key", meta.key), ("title", meta.title), ("artist", meta.artist), ("album", meta.album)] {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            let mut encoded = String::new();
            push_json_string(&mut encoded, value);
            song_fields.push((key, encoded));
        }
    }
    if let Some(duration_ms) = meta.duration_ms.filter(|d| d.is_finite() && *d > 0.0) {
        song_fields.push(("durationMs", format!("{}", duration_ms.round() as u64)));
    }
    if song_fields.is_empty() {
        out.push_str("  \"song\": {},\n");
    } else {
        out.push_str("  \"song\": {\n");
        for (index, (key, value)) in song_fields.iter().enumerate() {
            out.push_str(&format!("    \"{}\": {}", key, value));
            if index + 1 < song_fields.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("  },\n");
    }
    out.push_str("  \"lyrics\": {\n");
    let mut wrote_field = false;
    for (key, value) in [("title", lyrics.title.as_deref()), ("artist", lyrics.artist.as_deref())] {
        if let Some(value) = value {
            if wrote_field {
                out.push_str(",\n");
            }
            out.push_str(&format!("    \"{}\": ", key));
            push_json_string(&mut out, value);
            wrote_field = true;
        }
    }
    if lyrics.word_timed {
        if wrote_field {
            out.push_str(",\n");
        }
        out.push_str("    \"isWordByWord\": true");
        wrote_field = true;
    }
    if wrote_field {
        out.push_str(",\n");
    }
    if lyrics.lines.is_empty() {
        out.push_str("    \"lines\": []\n");
    } else {
        out.push_str("    \"lines\": [\n");
        for (index, line) in lyrics.lines.iter().enumerate() {
            write_fia_line(line, 3, &mut out);
            if index + 1 < lyrics.lines.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("    ]\n");
    }
    // Upstream appends source/offsetMs after the lyrics key — property
    // insertion order is the JSON key order.
    out.push_str("  }");
    if let Some(source) = meta.source {
        out.push_str(",\n  \"source\": ");
        push_json_string(&mut out, source);
    }
    if let Some(offset_ms) = meta.offset_ms.filter(|o| o.is_finite() && *o != 0.0) {
        out.push_str(&format!(",\n  \"offsetMs\": {}", offset_ms.round() as i64));
    }
    out.push_str("\n}\n");
    out
}

/// Upstream sanitizeDownloadFileName: strips the characters Windows, macOS
/// and Linux all refuse, collapses whitespace runs, drops trailing dots and
/// spaces, prefixes reserved device names.
pub fn sanitize_download_file_name(name: &str, fallback: &str) -> String {
    let mut cleaned = String::with_capacity(name.len());
    for ch in name.chars() {
        match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => cleaned.push('_'),
            c if (c as u32) < 0x20 => cleaned.push('_'),
            c => cleaned.push(c),
        }
    }
    let mut collapsed = String::with_capacity(cleaned.len());
    let mut last_was_space = true;
    for ch in cleaned.chars() {
        if ch.is_whitespace() {
            if !last_was_space {
                collapsed.push(' ');
            }
            last_was_space = true;
        } else {
            collapsed.push(ch);
            last_was_space = false;
        }
    }
    let trimmed = collapsed.trim_end_matches(['.', ' ']).trim().to_owned();
    if trimmed.is_empty() {
        return fallback.to_owned();
    }
    let stem = trimmed.split('.').next().unwrap_or("");
    if matches!(stem.to_ascii_lowercase().as_str(), "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4 && stem[..3].eq_ignore_ascii_case("com") && stem[3..].parse::<u32>().map(|n| (1..=9).contains(&n)).unwrap_or(false))
        || (stem.len() == 4 && stem[..3].eq_ignore_ascii_case("lpt") && stem[3..].parse::<u32>().map(|n| (1..=9).contains(&n)).unwrap_or(false))
    {
        return format!("_{}", trimmed);
    }
    trimmed
}

/// Upstream hasExportableLyrics: at least one real (non-interlude,
/// non-blank) line.
pub fn has_exportable_lyrics(lyrics: &Lyrics) -> bool {
    lyrics.lines.iter().any(|line| !line.is_interlude() && !line.text.trim().is_empty())
}

/// Upstream judgeLyricsForExport with the generic pure-music rule.
pub fn judge_lyrics_for_export(lyrics: &Lyrics) -> bool {
    if !has_exportable_lyrics(lyrics) {
        return false;
    }
    let text: String = lyrics.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n");
    !crate::is_pure_music_lyric_text(&text)
}

/// Upstream buildLyricFileBaseName. `local_file_name` is the audio file's
/// own name for a local song (kept whole, extension included).
pub fn build_lyric_file_base_name(local_file_name: Option<&str>, title: Option<&str>, artist: Option<&str>, song_key: &str) -> String {
    const MAX_BASE_NAME_LENGTH: usize = 80;
    if let Some(file_name) = local_file_name {
        return sanitize_download_file_name(file_name, "lyrics");
    }
    let readable = match (title, artist) {
        (Some(title), Some(artist)) if !title.is_empty() && !artist.is_empty() => format!("{} - {}", title, artist),
        (Some(title), _) if !title.is_empty() => title.to_owned(),
        _ => song_key.replace(':', "_"),
    };
    let sanitized = sanitize_download_file_name(&readable, "lyrics");
    if sanitized.len() > MAX_BASE_NAME_LENGTH {
        sanitized[..MAX_BASE_NAME_LENGTH].trim().to_owned()
    } else {
        sanitized
    }
}
