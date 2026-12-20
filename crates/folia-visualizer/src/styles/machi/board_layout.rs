// Port of machi/engine/boardLayout.ts — the rooftop ad tower's lyric typesetting and the
// per-glyph karaoke reveal: wrap one lyric line into 1–3 rows (picking the arrangement with
// the biggest type, rows past one slightly penalised), record each glyph's [x0, x1] plus its
// sung interval, and each frame resolve how far along x every row is lit. Glyph times come
// from the grapheme timeline (parser word times split to graphemes) — never string guessing.
// The measure function is injected (the raster engine's metrics in production, a fake in tests).

use folia_core::Line;
use folia_lyrics::{grapheme_timeline, graphemes};

/// Width of a text at the reference font size, in pixels.
pub type MachiMeasure<'a> = &'a dyn Fn(&str) -> f64;

#[derive(Debug, Clone)]
pub struct BoardGlyph {
    pub text: String,
    /// Byte offset into the line text (keyword colouring matches character ranges).
    pub offset: usize,
    pub x0: f64,
    pub x1: f64,
    pub start_time: f64,
    pub end_time: f64,
}

#[derive(Debug, Clone)]
pub struct BoardRow {
    pub glyphs: Vec<BoardGlyph>,
    /// This row's font size in pixels (the title card's two rows differ).
    pub font_px: f64,
    /// Baseline centre y, pixels from the top of the board texture.
    pub center_y: f64,
    /// The row's vertical bounds — the shader tests row membership against them.
    pub top: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone)]
pub struct BoardLayout {
    pub font_px: f64,
    pub rows: Vec<BoardRow>,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct BoardBox {
    pub width: f64,
    pub height: f64,
    /// Horizontal padding as a fraction of the width.
    pub padding_x: f64,
    /// The reference font size measurement happens at.
    pub reference_px: f64,
}

const MAX_ROWS: usize = 3;
/// A single row never fills the board height completely.
const SINGLE_ROW_FILL: f64 = 0.56;
const LINE_GAP: f64 = 1.22;
/// More rows cost a little: same size type reads better on fewer rows.
const ROW_PENALTY: [f64; 3] = [1.0, 0.94, 0.84];

/// CJK glyphs break one per token.
fn is_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c,
            '\u{2e80}'..='\u{9fff}'   // CJK radicals, ext A, unified ideographs
            | '\u{f900}'..='\u{faff}' // compatibility ideographs
            | '\u{3040}'..='\u{30ff}' // hiragana + katakana
            | '\u{ac00}'..='\u{d7af}' // hangul syllables
        )
    })
}

/// Punctuation that must not open a row: merges into the previous token.
fn is_sticky_punctuation(text: &str) -> bool {
    text.chars().all(|c| {
        matches!(
            c,
            '，' | '。'
                | '、'
                | '！'
                | '？'
                | '；'
                | '：'
                | ','
                | '.'
                | '!'
                | '?'
                | ';'
                | ':'
                | '」'
                | '』'
                | '）'
                | ')'
                | ']'
                | '】'
                | '〉'
                | '》'
                | '…'
                | '~'
                | '～'
                | 'ー'
        )
    })
}

struct TokenGlyph {
    text: String,
    offset: usize,
    start_time: f64,
    end_time: f64,
}

struct Token {
    glyphs: Vec<TokenGlyph>,
}

/// One lyric line → break units: CJK one glyph per unit, latin words together with their
/// trailing space, leading-row punctuation merged backward.
fn tokenize(line: &Line) -> Vec<Token> {
    let ranges = graphemes(&line.text);
    let timings = grapheme_timeline(line);
    let mut tokens: Vec<Token> = Vec::new();
    let mut current: Option<Token> = None;
    for (range, timing) in ranges.iter().zip(timings.iter()) {
        let text = line.text[range.clone()].to_string();
        let glyph =
            TokenGlyph { text: text.clone(), offset: range.start, start_time: timing.start, end_time: timing.end };
        let is_space = text.trim().is_empty();
        if is_sticky_punctuation(&text) && !tokens.is_empty() && current.is_none() {
            tokens.last_mut().unwrap().glyphs.push(glyph);
            continue;
        }
        if is_cjk(&text) {
            if let Some(done) = current.take() {
                tokens.push(done);
            }
            tokens.push(Token { glyphs: vec![glyph] });
            continue;
        }
        let token = current.get_or_insert(Token { glyphs: Vec::new() });
        token.glyphs.push(glyph);
        if is_space {
            tokens.push(current.take().unwrap());
        }
    }
    if let Some(done) = current.take() {
        tokens.push(done);
    }
    tokens.retain(|token| !token.glyphs.is_empty());
    tokens
}

fn token_text(token: &Token) -> String {
    token.glyphs.iter().map(|glyph| glyph.text.as_str()).collect()
}

/// Width with trailing whitespace trimmed — trailing space takes no layout room.
fn row_width(tokens: &[Token], measure: MachiMeasure) -> f64 {
    let text: String = tokens.iter().map(token_text).collect();
    measure(text.trim_end())
}

/// Split units into `rows` rows as evenly wide as greedily possible.
fn split_rows(tokens: &[Token], rows: usize, measure: MachiMeasure) -> Vec<Vec<Token>> {
    if rows <= 1 || tokens.len() <= 1 {
        return vec![tokens.to_vec()];
    }
    let total = row_width(tokens, measure);
    let target = total / rows as f64;
    let mut result: Vec<Vec<Token>> = Vec::new();
    let mut current: Vec<Token> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let remaining_rows = rows - result.len();
        let remaining_tokens = tokens.len() - index;
        let mut next = current.clone();
        next.push(token.clone());
        if !current.is_empty()
            && remaining_rows > 1
            && row_width(&next, measure) > target * 1.04
            && remaining_tokens >= remaining_rows - 1
        {
            // Adding overshoots: whichever of adding/not lands closer to the target.
            let without = row_width(&current, measure);
            let with_it = row_width(&next, measure);
            if (with_it - target).abs() < (without - target).abs() && remaining_tokens > remaining_rows - 1 {
                result.push(next);
                current = Vec::new();
                continue;
            }
            result.push(std::mem::take(&mut current));
            current = vec![token.clone()];
            continue;
        }
        current = next;
    }
    if !current.is_empty() {
        result.push(current);
    }
    result
}

impl Clone for Token {
    fn clone(&self) -> Self {
        Token { glyphs: self.glyphs.clone() }
    }
}

impl Clone for TokenGlyph {
    fn clone(&self) -> Self {
        TokenGlyph {
            text: self.text.clone(),
            offset: self.offset,
            start_time: self.start_time,
            end_time: self.end_time,
        }
    }
}

/// A lyric line typeset on the board: pick the biggest-font arrangement among 1–3 rows.
pub fn layout_board_line(line: &Line, board: BoardBox, measure: MachiMeasure) -> BoardLayout {
    let tokens = tokenize(line);
    let usable_width = board.width * (1.0 - board.padding_x * 2.0);
    let mut best: Option<(Vec<Vec<Token>>, f64, f64)> = None;
    for rows in 1..=MAX_ROWS {
        if rows > tokens.len() {
            break;
        }
        let split = split_rows(&tokens, rows, measure);
        let widest = split.iter().map(|row| row_width(row, measure)).fold(1.0f64, f64::max);
        let by_width = (usable_width / widest) * board.reference_px;
        let by_height = if rows == 1 {
            board.height * SINGLE_ROW_FILL
        } else {
            board.height * 0.86 / (split.len() as f64 * LINE_GAP)
        };
        let font_px = by_width.min(by_height);
        let score = font_px * ROW_PENALTY[split.len() - 1];
        if best.as_ref().map(|(_, _, best_score)| score > *best_score).unwrap_or(true) {
            best = Some((split, font_px, score));
        }
    }
    let Some((rows, font_px, _)) = best else {
        return BoardLayout { font_px: board.height * 0.4, rows: Vec::new(), width: board.width, height: board.height };
    };
    place_rows(&rows, font_px, board, measure)
}

/// Centre each row at the chosen font size and measure every glyph's x span.
fn place_rows(rows: &[Vec<Token>], font_px: f64, board: BoardBox, measure: MachiMeasure) -> BoardLayout {
    let scale = font_px / board.reference_px;
    let line_height = font_px * LINE_GAP;
    let block_height = line_height * rows.len() as f64;
    let first_center = board.height / 2.0 - block_height / 2.0 + line_height / 2.0;
    BoardLayout {
        font_px,
        width: board.width,
        height: board.height,
        rows: rows
            .iter()
            .enumerate()
            .map(|(row_index, tokens)| {
                let glyphs: Vec<&TokenGlyph> = tokens.iter().flat_map(|token| token.glyphs.iter()).collect();
                let text: String = glyphs.iter().map(|glyph| glyph.text.as_str()).collect();
                let width = measure(text.trim_end()) * scale;
                let left = (board.width - width) / 2.0;
                let mut prefix = String::new();
                let placed = glyphs
                    .iter()
                    .map(|glyph| {
                        let x0 = left + measure(&prefix) * scale;
                        prefix.push_str(&glyph.text);
                        let x1 = left + measure(&prefix) * scale;
                        BoardGlyph {
                            text: glyph.text.clone(),
                            offset: glyph.offset,
                            x0,
                            x1,
                            start_time: glyph.start_time,
                            end_time: glyph.end_time,
                        }
                    })
                    .collect();
                let center_y = first_center + row_index as f64 * line_height;
                BoardRow {
                    glyphs: placed,
                    font_px,
                    center_y,
                    top: center_y - line_height / 2.0,
                    bottom: center_y + line_height / 2.0,
                }
            })
            .collect(),
    }
}

/// The title card (instrumental breaks, instrumental songs, lyrics hidden): the title on one
/// row (shrinking to fit), the subtitle a size below.
pub fn layout_board_card(title: &str, subtitle: &str, board: BoardBox, measure: MachiMeasure) -> BoardLayout {
    let usable_width = board.width * (1.0 - board.padding_x * 2.0);
    let title_font = (board.height * if subtitle.is_empty() { 0.5 } else { 0.4 })
        .min((usable_width / measure(title).max(1.0)) * board.reference_px);
    let subtitle_font = if subtitle.is_empty() {
        0.0
    } else {
        (title_font * 0.52).min((usable_width / measure(subtitle).max(1.0)) * board.reference_px)
    };
    let mut rows: Vec<BoardRow> = Vec::new();
    let total_height = title_font * 1.15 + if subtitle.is_empty() { 0.0 } else { subtitle_font * 1.4 };
    let mut y = board.height / 2.0 - total_height / 2.0;
    let mut row = |text: &str, font_px: f64| {
        let scale = font_px / board.reference_px;
        let width = measure(text) * scale;
        let left = (board.width - width) / 2.0;
        let height = font_px * if rows.is_empty() { 1.15 } else { 1.4 };
        let center_y = y + height / 2.0;
        rows.push(BoardRow {
            glyphs: vec![BoardGlyph {
                text: text.to_string(),
                offset: 0,
                x0: left,
                x1: left + width,
                start_time: f64::NEG_INFINITY,
                end_time: f64::NEG_INFINITY,
            }],
            font_px,
            center_y,
            top: y,
            bottom: y + height,
        });
        y += height;
    };
    row(title, title_font);
    if !subtitle.is_empty() {
        row(subtitle, subtitle_font);
    }
    BoardLayout { font_px: title_font, rows, width: board.width, height: board.height }
}

/// How far along x every row is lit at `time` (pixels). Glyphs sweep left-to-right inside
/// [start, end]; sung glyphs are fully lit; the scan stops at the first unstarted glyph.
/// The result is monotonically non-decreasing in time.
pub fn resolve_board_reveal(layout: &BoardLayout, time: f64) -> Vec<f64> {
    layout
        .rows
        .iter()
        .map(|row| {
            let mut lit = row.glyphs.first().map(|glyph| glyph.x0).unwrap_or(0.0);
            for glyph in &row.glyphs {
                if time >= glyph.end_time {
                    lit = glyph.x1;
                    continue;
                }
                if time > glyph.start_time {
                    let span = (glyph.end_time - glyph.start_time).max(1e-3);
                    lit = glyph.x0 + (glyph.x1 - glyph.x0) * ((time - glyph.start_time) / span).min(1.0);
                }
                break;
            }
            lit
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: BoardBox = BoardBox { width: 512.0, height: 192.0, padding_x: 0.06, reference_px: 64.0 };

    /// A fake measure: every glyph is half the reference size wide, CJK full width.
    fn fake_measure(text: &str) -> f64 {
        text.chars().map(|c| if is_cjk(&c.to_string()) { 64.0 } else { 32.0 }).sum()
    }

    fn timed_line(text: &str, start: f64, end: f64) -> Line {
        Line { text: text.to_string(), start, end, ..Default::default() }
    }

    #[test]
    fn cjk_glyphs_each_get_their_own_token() {
        let line = timed_line("夜の歌", 0.0, 3.0);
        let layout = layout_board_line(&line, BOX, &fake_measure);
        let glyphs: Vec<&str> = layout.rows[0].glyphs.iter().map(|glyph| glyph.text.as_str()).collect();
        assert_eq!(glyphs, vec!["夜", "の", "歌"]);
    }

    #[test]
    fn latin_words_stay_whole() {
        let line = timed_line("hello world", 0.0, 3.0);
        let layout = layout_board_line(&line, BOX, &fake_measure);
        // Never breaks inside a word: glyphs are consecutive and ordered.
        let x0s: Vec<f64> = layout.rows.iter().flat_map(|row| row.glyphs.iter().map(|glyph| glyph.x0)).collect();
        for pair in x0s.windows(2) {
            assert!(pair[1] >= pair[0], "glyph order is monotonic");
        }
    }

    #[test]
    fn sticky_punctuation_never_opens_a_row() {
        let line = timed_line("あ。い。う。え。お。か。き。く。け。こ。さ。し", 0.0, 6.0);
        let layout = layout_board_line(&line, BOX, &fake_measure);
        for row in &layout.rows {
            let first = &row.glyphs.first().unwrap().text;
            assert!(!is_sticky_punctuation(first), "row never opens with punctuation: {first}");
        }
    }

    #[test]
    fn long_lines_wrap_into_multiple_rows() {
        let long = "あ".repeat(30);
        let line = timed_line(&long, 0.0, 9.0);
        let layout = layout_board_line(&line, BOX, &fake_measure);
        assert!(layout.rows.len() >= 2, "wraps: {} rows", layout.rows.len());
        assert!(layout.rows.len() <= MAX_ROWS);
    }

    #[test]
    fn reveal_is_monotonic_and_reaches_the_end() {
        let line = timed_line("夜の歌を歌う", 1.0, 4.0);
        let layout = layout_board_line(&line, BOX, &fake_measure);
        let mut previous = resolve_board_reveal(&layout, 0.0);
        for step in 1..=20 {
            let time = step as f64 * 0.25;
            let current = resolve_board_reveal(&layout, time);
            for (before, after) in previous.iter().zip(&current) {
                assert!(after >= before, "reveal never retreats");
            }
            previous = current;
        }
        // Fully sung: every row lit to its last glyph's right edge.
        let final_reveal = resolve_board_reveal(&layout, 4.5);
        for (row, lit) in layout.rows.iter().zip(&final_reveal) {
            let end = row.glyphs.last().unwrap().x1;
            assert!((lit - end).abs() < 1e-9, "fully lit at the end");
        }
    }

    #[test]
    fn title_card_centres_both_rows() {
        let layout = layout_board_card("夜の歌", "よるのうた", BOX, &fake_measure);
        assert_eq!(layout.rows.len(), 2);
        assert!(layout.rows[0].font_px > layout.rows[1].font_px, "title larger than subtitle");
        // Title is centred horizontally.
        let glyph = &layout.rows[0].glyphs[0];
        let margin_left = glyph.x0;
        let margin_right = BOX.width - glyph.x1;
        assert!((margin_left - margin_right).abs() < 1.0, "centred");
    }
}
