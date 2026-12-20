// Text wrapping and per-grapheme placement inside bubbles.
// The original lets the DOM lay text out (`overflowWrap: anywhere`); measurement there matches
// drawing by construction. Here the same greedy wrapper feeds both, so the measured bubble size
// and the drawn glyphs can never disagree.

use folia_visualizer_core::core::Font;

use crate::measure;

/// A grapheme placed in the bubble: its line, x offset within the text block, and the text itself.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedGrapheme {
    pub line: usize,
    pub x: f32,
    pub grapheme: String,
}

/// Wrapped text: the line strings and every grapheme's place inside them.
#[derive(Debug, Clone, PartialEq)]
pub struct WrappedText {
    pub lines: Vec<String>,
    /// x offset of each line inside the text block (always zero; the block is as wide as the widest line).
    pub width: f32,
    pub graphemes: Vec<PlacedGrapheme>,
}

fn graphemes_of(text: &str) -> Vec<&str> {
    folia_lyrics::graphemes(text).iter().map(|range| &text[range.clone()]).collect()
}

/// Whether a line break is allowed between two graphemes: after whitespace, between wide
/// (CJK/emoji) characters, anywhere a word overflows — but not inside a Latin word.
fn breakable_after(grapheme: &str) -> bool {
    let mut chars = grapheme.chars();
    match chars.next() {
        None => false,
        Some(c) if c.is_whitespace() => true,
        Some(c) if c.is_alphabetic() && c.is_ascii() => false,
        Some(c) if c.is_ascii_digit() => false,
        Some(_) => true,
    }
}

/// Greedy wrapping: add graphemes until the line exceeds `max_width`, then break at the last
/// breakable opportunity on the line (or exactly at the overflow when there is none, matching
/// `overflowWrap: anywhere`).
pub fn wrap_text(text: &str, font: Font, font_size: f32, max_width: f32) -> WrappedText {
    let graphemes = graphemes_of(text);
    if graphemes.is_empty() {
        return WrappedText { lines: vec![String::new()], width: 0.0, graphemes: Vec::new() };
    }

    let max_width = max_width.max(1.0);
    let measure_width = |content: &str| measure(content, font_size, font, f32::INFINITY).width;

    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    // Grapheme index within the current line after which a break is allowed, with the line
    // string length up to that point.
    let mut last_break: Option<usize> = None;
    let mut width = 0.0_f32;
    // Per-grapheme placement, filled alongside the wrapping so positions match exactly.
    let mut placed: Vec<(usize, String)> = Vec::new(); // (line_index, grapheme), x resolved later
    let mut line_graphemes: Vec<String> = Vec::new();

    let flush_line = |line: &mut String,
                      lines: &mut Vec<String>,
                      placed: &mut Vec<(usize, String)>,
                      line_graphemes: &mut Vec<String>| {
        lines.push(std::mem::take(line));
        let index = lines.len() - 1;
        for grapheme in line_graphemes.drain(..) {
            placed.push((index, grapheme));
        }
    };

    for grapheme in &graphemes {
        let trial = format!("{line}{grapheme}");
        let trial_width = measure_width(&trial);
        if trial_width <= max_width || line.is_empty() {
            line = trial;
            width = trial_width;
            line_graphemes.push((*grapheme).to_owned());
            if breakable_after(grapheme) {
                last_break = Some(line_graphemes.len());
            }
            continue;
        }

        // Overflow: prefer breaking after the last breakable grapheme, if it leaves the line non-empty.
        if let Some(count) = last_break.filter(|count| *count > 0 && *count < line_graphemes.len()) {
            let split_at: usize = line_graphemes[..count].iter().map(|g| g.len()).sum();
            let overflow_graphemes: Vec<String> = line_graphemes.split_off(count);
            let remainder: String = overflow_graphemes.concat();
            line.truncate(split_at);
            flush_line(&mut line, &mut lines, &mut placed, &mut line_graphemes);
            line = remainder;
            line_graphemes = overflow_graphemes;
        } else {
            flush_line(&mut line, &mut lines, &mut placed, &mut line_graphemes);
            line.clear();
        }
        line.push_str(grapheme);
        line_graphemes.push((*grapheme).to_owned());
        width = measure_width(&line);
        last_break = if breakable_after(grapheme) { Some(line_graphemes.len()) } else { None };
    }
    if !line.is_empty() || lines.is_empty() {
        flush_line(&mut line, &mut lines, &mut placed, &mut line_graphemes);
    }
    let _ = width;

    // Resolve x positions by measuring cumulative prefixes per line.
    let max_line_width = lines.iter().map(|content| measure_width(content)).fold(0.0_f32, f32::max);
    let mut graphemes_out = Vec::with_capacity(placed.len());
    for (line_index, grapheme) in placed {
        // x of this grapheme = width of the line's prefix before it. The prefix is the line's
        // content up to the first occurrence position of this grapheme in placement order.
        let before: usize =
            graphemes_out.iter().filter(|p: &&PlacedGrapheme| p.line == line_index).map(|p| p.grapheme.len()).sum();
        let content = &lines[line_index];
        let prefix = &content[..before.min(content.len())];
        let x = measure_width(prefix);
        graphemes_out.push(PlacedGrapheme { line: line_index, x, grapheme });
    }

    WrappedText { lines, width: max_line_width, graphemes: graphemes_out }
}

/// Bubble measurement on top of the shared wrapper: the width of the widest line plus padding,
/// the line count times the line height plus padding — the original's `measureBubbleText`.
pub fn measure_wrapped(
    text: &str,
    font: Font,
    font_size: f32,
    line_height_px: f32,
    max_text_width: f32,
    padding_x: f32,
    padding_y: f32,
) -> (super::layout::BubbleSize, WrappedText) {
    const BORDER: f32 = 1.0;
    let safe = if text.is_empty() { " " } else { text };
    let wrapped = wrap_text(safe, font, font_size, max_text_width.max(1.0));
    let text_width = wrapped.width.max(font_size);
    let text_height = wrapped.lines.len().max(1) as f32 * line_height_px;
    let size = super::layout::BubbleSize {
        width: (text_width.min(max_text_width) + padding_x * 2.0 + BORDER * 2.0).ceil(),
        height: (text_height + padding_y * 2.0 + BORDER * 2.0).ceil(),
    };
    (size, wrapped)
}
