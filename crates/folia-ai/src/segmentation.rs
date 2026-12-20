//! `shared/lyricSegmentationPrompt.mjs`: lyric word-segmentation prompt, schemas and response
//! parser, verbatim. Indexing and slicing follow JavaScript's UTF-16 code units, since a lyric
//! line can carry astral characters and the diagnostics count in them.

use serde_json::{Value, json};

/// The word boundary marker in the plain-text exchange format.
pub const SEGMENTATION_DELIMITER: &str = "/";
pub const SEGMENTATION_SCHEMA_NAME: &str = "lyric_word_segmentation";
/// Ceiling the batch size is chosen against: output runs at roughly 18 tokens per line.
pub const SEGMENTATION_MAX_OUTPUT_TOKENS: u64 = 8192;

const MAX_DIAGNOSTIC_CHARS: usize = 160;

/// Structured-output schema for the OpenAI path. Only `openai` itself accepts json_schema; every
/// other OpenAI-compatible provider gets `{ type: 'json_object' }` and is held to the same shape
/// by the parser instead.
pub fn segmentation_json_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "lines": { "type": "array", "items": { "type": "array", "items": { "type": "string" } } }
        },
        "required": ["lines"]
    })
}

/// Gemini's schema dialect, which is not JSON Schema: uppercase type names, no additionalProperties.
pub fn segmentation_gemini_schema() -> Value {
    json!({
        "type": "OBJECT",
        "properties": {
            "lines": {
                "type": "ARRAY",
                "description": "One entry per input line, in order; each is that line split into words.",
                "items": {
                    "type": "ARRAY",
                    "description": "The segments of one lyric line, which concatenate back to it exactly.",
                    "items": { "type": "STRING" }
                }
            }
        },
        "required": ["lines"]
    })
}

/// The complete Gemini generationConfig for segmentation. `thinkingBudget: 0` is the load-bearing
/// part — splitting text at word boundaries is mechanical; there is nothing to reason about.
pub fn segmentation_gemini_generation_config() -> Value {
    json!({
        "responseMimeType": "application/json",
        "responseSchema": segmentation_gemini_schema(),
        "maxOutputTokens": SEGMENTATION_MAX_OUTPUT_TOKENS,
        "thinkingConfig": { "thinkingBudget": 0 }
    })
}

/// How to ask an OpenAI-compatible endpoint not to think, in the order to try. Not a lookup table
/// of providers — the URL and model are free text — but a ladder the client walks until something
/// works, then remembers. The last rung sends nothing and is the correct answer for a model that
/// has no reasoning to disable, which is why the ladder always terminates.
pub fn reasoning_suppression_attempts() -> Vec<Value> {
    vec![
        json!({ "params": { "reasoning_effort": "none" } }),
        json!({ "params": { "chat_template_kwargs": { "enable_thinking": false } } }),
        json!({ "params": {} }),
    ]
}

/// The system prompt, verbatim. Rules 4 and 5 and the Japanese half of the example block are
/// load-bearing for weaker models; the bracket clause in rule 7 pays for itself.
pub fn segmentation_system_prompt() -> String {
    [
        "You segment song lyrics into words for a typography engine.",
        "",
        "You receive numbered lyric lines. For each line, split it into the units a human reader would",
        "treat as single words, and return them in order.",
        "",
        "Hard rules, in priority order:",
        "1. Lossless. Concatenating one line’s segments must reproduce that line character for character,",
        "   including every space, punctuation mark and symbol. Never add, drop, reorder or normalise a",
        "   character. Never translate, romanise, or correct spelling.",
        "2. Same count. Return exactly one segment array per input line, in the same order.",
        "3. Split at meaning, not at characters. For Chinese, Japanese and Korean, group characters into",
        "   real words and set phrases (不知道 / 孤独的 / キラキラ), not one character per segment.",
        "   Keep verb–complement and noun–suffix pairs together when they read as one word.",
        "4. One word per segment. A segment carries a single content word plus the grammatical tail glued",
        "   to it. If a segment still holds a second noun, verb or adjective, split it again. Spaces are",
        "   not the only split points: a Japanese or Chinese line usually has none and still needs one",
        "   segment per word. Returning a whole clause, or a whole line, as one segment is a failure.",
        "5. Japanese specifically: split before every content word, and keep each content word together",
        "   with the okurigana, auxiliaries and particles that follow it (見えない / ように / 集めたい /",
        "   けど). Sentence-final particles (よ / ね / さ) attach to what precedes them.",
        "6. Keep space-delimited words whole for Latin scripts, and keep contractions such as it’s or",
        "   don’t in one segment.",
        "7. Attach trailing punctuation to the segment it follows (世界。 not 世界 + 。). A bracket or quote",
        "   stays in one segment with the text it wraps ((拼图女孩) not ( + 拼图女孩 + )). A space belongs",
        "   to the segment that precedes it.",
        "8. The \"N. \" prefix on each input line is numbering added by this request. It is NOT part of the",
        "   lyric. Never include it in a segment.",
        "",
        "Examples. Given:",
        "  1. 把回忆拼好给你",
        "  2. It’s unbelievable, isn’t it?",
        "  3. いっぱいあるんだよ欲しいもの",
        "  4. 見えないようにさ 隠しても",
        "answer exactly:",
        "  {\"lines\": [[\"把\", \"回忆\", \"拼好\", \"给\", \"你\"], [\"It’s \", \"unbelievable, \", \"isn’t \", \"it?\"], [\"いっぱい\", \"あるんだよ\", \"欲しい\", \"もの\"], [\"見えない\", \"ように\", \"さ \", \"隠しても\"]]}",
        "",
        "Respond with JSON only: {\"lines\": [[\"seg\", \"seg\"], [\"seg\"]]}. No prose, no code fence.",
    ]
    .join("\n")
}

/// The numbered lyric block. Numbering makes a dropped line visible in the model's own output.
pub fn build_segmentation_source_prompt(lines: &[String]) -> String {
    let numbered = lines
        .iter()
        .enumerate()
        .map(|(index, text)| format!("{}. {}", index + 1, text))
        .collect::<Vec<_>>()
        .join("\n");
    format!("Segment these {} lyric lines.\n\n{numbered}", lines.len())
}

/// What the user copies to a model site: the rules, the lines, and the fallback text format.
pub fn build_segmentation_manual_prompt(lines: &[String]) -> String {
    [
        segmentation_system_prompt(),
        String::new(),
        format!(
            "If you cannot produce JSON, answer with {} plain lines instead, separating words",
            lines.len()
        ),
        format!("with \"{SEGMENTATION_DELIMITER}\" and nothing else."),
        String::new(),
        build_segmentation_source_prompt(lines),
    ]
    .join("\n")
}

fn strip_code_fence(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.starts_with("```") {
        return trimmed.to_owned();
    }
    // ^```(?:json)?\s*\n? then \n?```$ — the opening line's whitespace run is part of the fence.
    let open = regex::Regex::new("^```(?:json)?\\s*\n?").unwrap();
    let close = regex::Regex::new("\n?```$").unwrap();
    close.replace(&open.replace(trimmed, "").into_owned(), "").into_owned()
}

/// JS's `\s` — Unicode White_Space plus FEFF, which the Unicode property does not carry.
fn is_js_whitespace(unit: u16) -> bool {
    unit == 0xFEFF || char::from_u32(u32::from(unit)).is_some_and(|ch| ch.is_whitespace())
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn from_utf16(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn clip(text: &str) -> String {
    let units = utf16(text);
    if units.len() > MAX_DIAGNOSTIC_CHARS {
        format!("{}…", from_utf16(&units[..MAX_DIAGNOSTIC_CHARS]))
    } else {
        text.to_owned()
    }
}

/// First UTF-16 index where two strings diverge, or -1 when they are equal.
fn first_difference(expected: &str, got: &str) -> i64 {
    let (expected, got) = (utf16(expected), utf16(got));
    let limit = expected.len().min(got.len());
    for index in 0..limit {
        if expected[index] != got[index] {
            return index as i64;
        }
    }
    if expected.len() == got.len() { -1 } else { limit as i64 }
}

/// Rebuilds the model's split points as slices of the original line.
///
/// Models reliably get the *split points* right and just as reliably normalise whitespace on the
/// way back. So instead of trusting the returned text, only its boundaries are trusted: walk the
/// original, consume each segment's non-whitespace characters from it, and let the original's own
/// whitespace fall wherever it actually is. Every emitted segment is therefore a slice of `text`,
/// and their concatenation is `text` by construction. Returns None when the non-whitespace content
/// genuinely differs — the case that must still fail.
pub fn realign_segments_to_text(boundaries: &[String], text: &str) -> Option<Vec<String>> {
    if boundaries.concat() == text {
        return Some(boundaries.to_vec());
    }

    let text_units = utf16(text);
    let mut slices: Vec<Vec<u16>> = Vec::new();
    let mut cursor = 0usize;

    for boundary in boundaries {
        let wanted: Vec<u16> = utf16(boundary).into_iter().filter(|unit| !is_js_whitespace(*unit)).collect();
        // A whitespace-only segment carries no content of its own; the surrounding slices pick up
        // whatever whitespace the original actually has at that position.
        if wanted.is_empty() {
            continue;
        }

        let start = cursor;
        let mut matched = 0usize;
        while cursor < text_units.len() && matched < wanted.len() {
            let unit = text_units[cursor];
            if is_js_whitespace(unit) {
                cursor += 1;
                continue;
            }
            if unit != wanted[matched] {
                return None;
            }
            matched += 1;
            cursor += 1;
        }

        if matched < wanted.len() {
            return None;
        }
        slices.push(text_units[start..cursor].to_vec());
    }

    if slices.is_empty() {
        return None;
    }

    // Whatever is left must be whitespace; it belongs to the final segment.
    let tail = &text_units[cursor..];
    if tail.iter().any(|unit| !is_js_whitespace(*unit)) {
        return None;
    }
    let last = slices.last_mut().unwrap();
    last.extend_from_slice(tail);

    Some(slices.iter().map(|units| from_utf16(units)).collect())
}

/// What one row's rejection says, for the diagnostics.
#[derive(Debug)]
pub struct ParsedSegmentation {
    /// One entry per input line; None for a row the model got wrong (the line keeps the default split).
    pub boundaries: Vec<Option<Vec<String>>>,
    pub rejections: Vec<String>,
}

/// JS `String(segment)` coercion for the segment values a model may return.
fn coerce_segment(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_owned(),
        other => other.to_string(),
    }
}

/// Turns a model response into boundary rows, one per input line. Rows the model got wrong come
/// back as None rather than throwing: one mangled line out of forty-three killing the whole song
/// is the wrong trade. What still throws is anything structural — not JSON, no `lines` array, the
/// wrong number of rows — because then the row-to-line mapping is unknown.
pub fn parse_segmentation_response(raw: &str, lines: &[String]) -> Result<ParsedSegmentation, String> {
    let text = strip_code_fence(raw);
    if text.is_empty() {
        return Err("Empty segmentation response".to_owned());
    }

    let parsed: Value = serde_json::from_str(&text)
        .map_err(|_| format!("Segmentation response was not valid JSON: {}", clip(&text)))?;

    let rows = if parsed.is_array() {
        parsed.as_array().unwrap().clone()
    } else {
        match parsed.get("lines").and_then(Value::as_array) {
            Some(rows) => rows.clone(),
            None => return Err("Segmentation response had no \"lines\" array".to_owned()),
        }
    };
    if rows.len() != lines.len() {
        return Err(format!("Segmentation response had {} lines, expected {}", rows.len(), lines.len()));
    }

    let mut boundaries = Vec::new();
    let mut rejections = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let Some(row) = row.as_array() else {
            boundaries.push(None);
            rejections.push(format!("line {} was not an array", index + 1));
            continue;
        };

        let row_strings: Vec<String> = row.iter().map(coerce_segment).collect();
        if let Some(realigned) = realign_segments_to_text(&row_strings, &lines[index]) {
            boundaries.push(Some(realigned));
            continue;
        }

        let got = row_strings.concat();
        let at = first_difference(&lines[index], &got);
        boundaries.push(None);
        rejections.push(format!(
            "line {} does not reproduce the original text (first difference at character {}); expected {:?} got {:?}",
            index + 1,
            at + 1,
            clip(&lines[index]),
            clip(&got)
        ));
    }

    if rejections.len() == rows.len() {
        return Err(format!("Segmentation reproduced none of the lines. First problem: {}", rejections[0]));
    }

    Ok(ParsedSegmentation { boundaries, rejections })
}
