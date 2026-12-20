//! The lattice lyric model — the pure half of the expanded poster's lyric
//! canvas (upstream `lyrics/latticeLyricLayout.ts` + `latticeLyricTimeline.ts`
//! + the positioning math of `createLatticeLyricRuntime.ts`'s draw loop).
//! Measurement is injected, so the fixture harness replays upstream canvas
//! measurements exactly and production wires the shaping pipeline's.
//!
//! The GPU half (raster/sweep scene/edge filter, upstream latticeLyricScene
//! + latticeLyricRaster + latticeLyricFilters) consumes this model and is
//! the follow-up slice.

/// Upstream `MeasureText`: width/height of one string in one font. The font
/// is an opaque key — the fixture replays upstream's canvas numbers, the
/// production implementation measures with the real face.
pub type Measure<'a> = dyn Fn(&str, &str) -> (f64, f64) + 'a;

/// `showsLatticeTranslation`.
pub fn shows_translation(show_subtitle: bool, hide_translation: bool, content_mode_none: bool) -> bool {
    show_subtitle && !hide_translation && !content_mode_none
}

/// The typography probe (upstream `resolveLatticeTypography`): the largest
/// size of 24–64 whose fixed lyric budget fits, by bisection — never the
/// current sentence, so line changes cannot pump the font size.
#[derive(Debug, Clone)]
pub struct Typography {
    pub font_px: f64,
    pub font: String,
    pub translation_px: f64,
    pub translation_font: String,
    pub line_height: f64,
    pub translation_line_height: f64,
    pub padding: f64,
    pub show_translation: bool,
}

/// JS `String(number)` for the font-size interpolations: integers print
/// without a fraction, everything else in shortest form.
pub fn js_number(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// `resolveLatticeTypography` — weight/family inputs stand in for the
/// upstream theme resolution; the font keys are exactly upstream's canvas
/// font spec strings so measurements replay across the fixture boundary.
pub fn resolve_typography(
    width: f64,
    height: f64,
    show_translation: bool,
    weight: u32,
    family: &str,
    translation_weight: u32,
    translation_family: &str,
    measure: &Measure,
) -> Typography {
    let key = |w: u32, px: f64, fam: &str| format!("{} {}px {}", w, js_number(px), fam);
    let fits = |size: f64| {
        let main = measure("国Agyp", &key(weight, size, family));
        let sub = measure("国Agyp", &key(translation_weight, size * 0.5, translation_family));
        let line_height = (size * 1.18).max(main.1 + 2.0);
        let budget = line_height * (3.0 + 2.0 * 0.72) + size * 0.49 * 2.0 + size * 1.2
            + if show_translation {
                (size * 0.5 * 1.35).max(sub.1 + 2.0) * 2.0 + size * 0.3
            } else {
                0.0
            };
        budget <= height && main.0 * 3.0 <= (width - size * 1.2).max(0.0)
    };
    // Bisection exactly as upstream: largest of 24–64 that fits, else 24.
    let mut font_px = 24.0;
    let (mut low, mut high) = (24i32, 64i32);
    while low <= high {
        let size = (low + high) >> 1;
        if fits(size as f64) {
            font_px = size as f64;
            low = size + 1;
        } else {
            high = size - 1;
        }
    }
    let font = key(weight, font_px, family);
    let translation_px = font_px * 0.5;
    let translation_font = key(translation_weight, translation_px, translation_family);
    Typography {
        font_px,
        font: font.clone(),
        translation_px,
        translation_font: translation_font.clone(),
        line_height: (font_px * 1.18).max(measure("国Agyp", &font).1 + 2.0),
        translation_line_height: (translation_px * 1.35).max(measure("国Agyp", &translation_font).1 + 2.0),
        padding: (font_px * 0.6).ceil(),
        show_translation,
    }
}

/// One timed token of a display line (upstream `MonetDisplayToken` as the
/// lattice layout consumes it): text plus the optional timing sweep.
#[derive(Debug, Clone, PartialEq)]
pub struct LyricToken {
    pub text: String,
    pub timed: bool,
    pub start_time: Option<f64>,
    pub end_time: Option<f64>,
    pub key: String,
    /// Grapheme boundary byte offsets inside `text` — upstream
    /// `graphemeTimings` carry the per-grapheme clock; the lattice layout
    /// only needs the offsets structure to split oversized tokens at
    /// grapheme boundaries.
    /// Per-grapheme clocks (upstream `graphemeTimings`).
    pub grapheme_timings: Vec<(f64, f64)>,
    /// Byte offsets into the line's full text — upstream carries UTF-16
    /// units because JS strings index that way; the port's
    /// `word_color_ranges` is byte-based throughout, so the token spans
    /// are bytes here (the matching semantics are identical either way).
    pub start_offset: usize,
    pub end_offset: usize,
}

/// `resolveLyricTextDirection` — first-strong-letter rule: the first
/// Unicode letter decides; rtl scripts are Arabic/Hebrew/Syriac/Thaana/Nko/
/// Samaritan/Mandaic/Adlam/Hanifi_Rohingya/Yezidi. Rust char has no script
/// property — the port matches the same scripts by their primary Unicode
/// ranges (documented: covers the blocks these scripts actually use).
pub fn text_direction_rtl(text: &str) -> bool {
    fn is_rtl_script(c: char) -> bool {
        matches!(c as u32,
            0x0590..=0x05FF  // Hebrew
            | 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF  // Arabic + supplements
            | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF  // Arabic presentation forms
            | 0x0700..=0x074F  // Syriac
            | 0x0780..=0x07BF  // Thaana
            | 0x07C0..=0x07FF  // Nko
            | 0x0800..=0x083F  // Samaritan
            | 0x0840..=0x085F  // Mandaic
            | 0x1E900..=0x1E95F  // Adlam
            | 0x10D00..=0x10D3F  // Hanifi Rohingya
            | 0x10E80..=0x10EBF  // Yezidi
        )
    }
    for c in text.chars() {
        if !c.is_alphabetic() {
            continue;
        }
        return is_rtl_script(c);
    }
    false
}

/// `splitMonetGraphemes` — upstream splits with Intl.Segmenter; the rust
/// port uses unicode segmentation, the same grapheme definition.
pub fn split_graphemes(text: &str) -> Vec<String> {
    folia_lyrics::graphemes(text).into_iter().map(|range| text[range].to_string()).collect()
}

/// A wrapped piece of a line (upstream `LyricPiece`).
#[derive(Debug, Clone, PartialEq)]
pub struct LyricPiece {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub row: usize,
    pub token_index: usize,
    /// Per-grapheme-prefix widths of the whole token (upstream `offsets`).
    pub offsets: Vec<f64>,
    pub token_offset: f64,
    pub translation: bool,
    pub rtl: bool,
    pub token: LyricToken,
}

/// `wrapLatticeTokens`: wraps at token boundaries; oversized tokens split
/// only at grapheme boundaries, preserving their clock offsets. RTL fills
/// each row from the right edge.
pub fn wrap_tokens(
    tokens: &[LyricToken],
    width: f64,
    font: &str,
    line_height: f64,
    measure: &Measure,
    translation: bool,
    rtl: bool,
) -> Vec<LyricPiece> {
    let mut pieces = Vec::new();
    let mut x = 0.0;
    let mut row = 0usize;
    for (token_index, token) in tokens.iter().enumerate() {
        let glyphs = split_graphemes(&token.text);
        // Per-prefix widths of the token: offsets[i] = width of the first i
        // graphemes — upstream measures the joined prefix each time.
        let mut offsets = vec![0.0];
        for i in 1..=glyphs.len() {
            offsets.push(measure(&glyphs[..i].concat(), font).0);
        }
        let full_width = offsets.last().copied().unwrap_or(0.0);
        if !token.text.contains('\n') && x > 0.0 && x + full_width > width {
            row += 1;
            x = 0.0;
        }
        let mut first = 0usize;
        while first < glyphs.len() {
            if glyphs[first] == "\n" {
                row += 1;
                x = 0.0;
                first += 1;
                continue;
            }
            let mut last = first + 1;
            while last < glyphs.len()
                && glyphs[last] != "\n"
                && measure(&glyphs[first..=last].concat(), font).0 + x <= width
            {
                last += 1;
            }
            let text: String = glyphs[first..last].concat();
            let piece_width = measure(&text, font).0;
            pieces.push(LyricPiece {
                x: if rtl { width - x - piece_width } else { x },
                y: row as f64 * line_height,
                width: piece_width,
                row,
                token_index,
                offsets: offsets.clone(),
                token_offset: offsets[first],
                translation,
                rtl,
                token: token.clone(),
                text,
            });
            x += piece_width;
            first = last;
            if first < glyphs.len() && glyphs[first] != "\n" {
                row += 1;
                x = 0.0;
            }
        }
    }
    pieces
}

/// The laid-out line (upstream `layoutLatticeLine`'s return).
#[derive(Debug, Clone)]
pub struct LineLayout {
    pub pieces: Vec<LyricPiece>,
    pub rows: usize,
    pub text_height: f64,
    pub width: f64,
    pub rtl: bool,
    pub height: f64,
}

/// `layoutLatticeLine` — main pieces plus at most two rows of the
/// translation/romanization subtitle, flush on the lyric's reading side.
pub fn layout_line(
    tokens: &[LyricToken],
    full_text_rtl: bool,
    translation: &str,
    translation_rtl: bool,
    typography: &Typography,
    width: f64,
    measure: &Measure,
) -> LineLayout {
    let pieces = wrap_tokens(tokens, width, &typography.font, typography.line_height, measure, false, full_text_rtl);
    let rows = pieces.last().map(|piece| piece.row).unwrap_or(0) + 1;
    let sub: Vec<LyricPiece> = if typography.show_translation && !translation.is_empty() {
        let sub_token = LyricToken {
            text: translation.to_string(),
            timed: false,
            start_time: None,
            end_time: None,
            key: "translation".to_string(),
            grapheme_timings: Vec::new(),
            // Untimed — resolveTokenColorMap never reads these.
            start_offset: 0,
            end_offset: 0,
        };
        wrap_tokens(&[sub_token], width, &typography.translation_font, typography.translation_line_height, measure, true, translation_rtl)
            .into_iter()
            .filter(|piece| piece.row < 2)
            .collect()
    } else {
        Vec::new()
    };
    let text_height = rows as f64 * typography.line_height;
    let mut sub = sub;
    for piece in &mut sub {
        piece.y += text_height + typography.font_px * 0.3;
    }
    // A translation of the other direction keeps its own reading order but
    // sits flush on the lyric's side.
    let rtl = full_text_rtl;
    let mut row_starts: std::collections::HashMap<usize, f64> = std::collections::HashMap::new();
    let mut row_ends: std::collections::HashMap<usize, f64> = std::collections::HashMap::new();
    for piece in &sub {
        if piece.rtl == rtl {
            continue;
        }
        let start = row_starts.entry(piece.row).or_insert(f64::INFINITY);
        *start = start.min(piece.x);
        let end = row_ends.entry(piece.row).or_insert(0.0);
        *end = end.max(piece.x + piece.width);
    }
    for piece in &mut sub {
        if piece.rtl == rtl {
            continue;
        }
        piece.x += if rtl {
            width - row_ends.get(&piece.row).copied().unwrap_or(width)
        } else {
            -row_starts.get(&piece.row).copied().unwrap_or(0.0)
        };
    }
    let height = text_height
        + if sub.is_empty() {
            0.0
        } else {
            typography.font_px * 0.3 + (sub.last().map(|piece| piece.row).unwrap_or(0) + 1) as f64 * typography.translation_line_height
        };
    let mut all = pieces;
    all.extend(sub);
    LineLayout { pieces: all, rows, text_height, width, rtl, height }
}

/// `resolveMonetFillWidth` replica for the long-line follow — the lattice
/// layout reads the fill front of the active token. Ported here rather than
/// imported so the model crate stays independent of the visualizer.
/// Upstream: linear in time across the token, interpolating the grapheme
/// prefix offsets.
pub fn resolve_fill_width(time: f64, start: f64, end: f64, offsets: &[f64], timings: &[(f64, f64)]) -> f64 {
    let width = offsets.last().copied().unwrap_or(0.0);
    if time <= start {
        return 0.0;
    }
    if time >= end {
        return width;
    }
    let count = timings.len().min(offsets.len().saturating_sub(1));
    if count > 0 {
        for i in 0..count {
            let timing = timings[i];
            let timing_start = start.max(timing.0);
            let timing_end = timing_start.max(timing.1);
            if time < timing_start {
                return offsets[i];
            }
            if time <= timing_end {
                let progress = (time - timing_start) / (timing_end - timing_start).max(0.001);
                return offsets[i] + (offsets[i + 1] - offsets[i]) * progress;
            }
        }
        return offsets.get(count).copied().unwrap_or(width);
    }
    let index = ((time - start) / (end - start).max(0.001)).clamp(0.0, 1.0) * (offsets.len() - 1) as f64;
    let whole = index.floor() as usize;
    let at = |i: usize| offsets.get(i).copied().unwrap_or(width);
    at(whole) + (at(whole + 1) - at(whole)) * (index - whole as f64)
}

/// `resolveLatticeLongLineOffset` — follows the timed row in an oversized
/// active block without changing font size or dropping text.
pub fn resolve_long_line_offset(
    layout: &LineLayout,
    time: f64,
    available: f64,
    line_height: f64,
) -> f64 {
    if layout.height <= available {
        return 0.0;
    }
    let timed: Vec<&LyricPiece> = layout.pieces.iter().filter(|piece| !piece.translation && piece.token.timed).collect();
    let mut active: Option<&LyricPiece> = timed.first().copied();
    for piece in &timed {
        let start = piece.token.start_time.unwrap_or(f64::INFINITY);
        let end = piece.token.end_time.unwrap_or(f64::INFINITY);
        if time < start {
            break;
        }
        let front = resolve_fill_width(time, start, end, &piece.offsets, &piece.token.grapheme_timings);
        if front >= piece.token_offset {
            active = Some(piece);
        }
        if time <= end && front < piece.token_offset + piece.width {
            break;
        }
    }
    let slack = (layout.height - available).max(0.0);
    let target = (active.map(|piece| piece.y).unwrap_or(0.0) - available * 0.46 + line_height / 2.0).max(0.0);
    slack.min(target)
}

/// `stepLatticeSpring` — small fixed substeps keep the spring stable even
/// when a frame arrives late.
pub fn step_spring(value: f64, velocity: f64, target: f64, delta: f64, stiffness: f64, damping: f64, mass: f64) -> (f64, f64, bool) {
    let steps = (delta * 120.0).ceil().max(1.0) as usize;
    let dt = delta / steps as f64;
    let mut value = value;
    let mut velocity = velocity;
    for _ in 0..steps {
        velocity += ((target - value) * stiffness - velocity * damping) / mass * dt;
        value += velocity * dt;
    }
    let settled = (value - target).abs() < 0.01 && velocity.abs() < 0.01;
    if settled {
        (target, 0.0, true)
    } else {
        (value, velocity, false)
    }
}

/// The monet springs the lattice tracks reuse (upstream MONET_SCROLL_SPRING
/// / MONET_SCALE_SPRING).
pub const SCROLL_SPRING: (f64, f64, f64) = (142.0, 28.0, 0.82);
pub const SCALE_SPRING: (f64, f64, f64) = (150.0, 30.0, 0.78);

/// The track positioning math of the runtime's draw loop, extracted pure:
/// targetY per track from the anchor geometry (upstream `draw`'s
/// anchorY/targetY chain).
pub struct TrackPlacement {
    pub target_y: f64,
    pub scale: f64,
    pub alpha: f64,
    pub blur: f64,
}

/// tone table replica of `resolveMonetTone` — upstream monetLyricMotion.
/// keyed by (status, offset): (scale, alpha, blur, base_alpha).
pub fn monet_tone(status: &str, offset: i32) -> (f64, f64, f64, f64) {
    if status == "active" {
        return (1.0, 1.0, 0.0, 0.34);
    }
    let distance = offset.abs().max(1) as f64;
    let waiting = status == "waiting";
    let alpha = if waiting {
        (0.72 - (distance - 1.0) * 0.18).max(0.36)
    } else {
        (0.52 - (distance - 1.0) * 0.12).max(0.28)
    };
    let scale = (0.72 * 0.9f64.powf(distance - 1.0)).max(0.68);
    let blur = if waiting {
        if distance == 1.0 { 0.7 } else { 1.8 + (distance - 2.0) * 0.8 }
    } else {
        1.1 + (distance - 1.0) * 0.7
    };
    let base_alpha = if waiting { 0.46 } else { 0.36 };
    (alpha, scale, blur, base_alpha)
}

// ---------------------------------------------------------------------------
// Token construction — `resolveMonetSweepWords` + `buildMonetDisplayTokens`
// verbatim (the same functions the monet rail consumes; duplicated here
// because the rail keeps its copies private).

fn cjk(c: char) -> bool {
    matches!(c, '\u{4e00}'..='\u{9fa5}' | '\u{3040}'..='\u{30ff}' | '\u{ac00}'..='\u{d7af}')
}
fn cjk_punctuation(c: char) -> bool {
    matches!(c, '，' | '。' | '！' | '？' | '、' | '：' | '；' | '"' | '\'' | '）')
}
/// `buildTimedWords`: evenly weighted CJK graphemes and length-weighted Latin whitespace tokens.
fn timed_words(text: &str, start: f64, end: f64) -> Vec<(String, f64, f64)> {
    let mut tokens: Vec<(String, f64)> = Vec::new();
    for token in text.split_whitespace() {
        if token.chars().any(cjk) {
            for range in folia_lyrics::graphemes(token) {
                let piece = &token[range];
                let weight = if piece.chars().next().is_some_and(cjk_punctuation) { 0.0 } else { 1.0 };
                tokens.push((piece.to_owned(), weight));
            }
        } else {
            tokens.push((token.to_owned(), 1.0 + token.encode_utf16().count() as f64 * 0.15));
        }
    }
    let total = tokens.iter().map(|(_, weight)| weight).sum::<f64>().max(1.0);
    let per_weight = (end - start).max(0.1) * 0.9 / total;
    let mut cursor = start;
    let mut words: Vec<(String, f64, f64)> = tokens
        .into_iter()
        .map(|(text, weight)| {
            let duration = weight * per_weight;
            let word = (text, cursor, cursor + duration.max(0.05));
            cursor += if weight > 0.0 { duration } else { 0.05 };
            word
        })
        .collect();
    if let Some(last_end) = words.last().map(|word| word.2)
        && last_end > end
    {
        let scale = (end - start) / (last_end - start);
        for word in &mut words {
            word.1 = start + (word.1 - start) * scale;
            word.2 = start + (word.2 - start) * scale;
        }
    }
    words
}

fn sweep_word(text: String, start: f64, end: f64) -> (String, f64, f64, Vec<folia_lyrics::GraphemeTiming>) {
    let word = folia_core::Word { text: text.clone(), start, end, syllables: None };
    let timings = folia_lyrics::word_grapheme_timings(&word);
    (text, start, end, timings)
}

/// `resolveMonetSweepWords` verbatim.
fn sweep_words(line: &folia_core::Line) -> Vec<(String, f64, f64, Vec<folia_lyrics::GraphemeTiming>)> {
    if line.words.is_empty() {
        return timed_words(&line.text, line.start, folia_lyrics::RenderHints::of(line).render_end)
            .into_iter()
            .map(|(text, start, end)| sweep_word(text, start, end))
            .collect();
    }
    if line.words.len() == 1 {
        let only = &line.words[0];
        if only.syllables.as_ref().is_none_or(|syllables| syllables.is_empty()) && only.text.trim() == line.text.trim()
        {
            let estimated = timed_words(&only.text, only.start, only.end);
            let span = estimated.last().map_or(only.start, |word| word.2) - only.start;
            if estimated.len() > 1 && span > 0.0 {
                let scale = (only.end - only.start) / span;
                return estimated
                    .into_iter()
                    .map(|(text, start, end)| {
                        sweep_word(
                            text,
                            only.start + (start - only.start) * scale,
                            only.start + (end - only.start) * scale,
                        )
                    })
                    .collect();
            }
        }
    }
    line.words
        .iter()
        .map(|word| (word.text.clone(), word.start, word.end, folia_lyrics::word_grapheme_timings(word)))
        .collect()
}

/// `buildMonetDisplayTokens`: timed words with the untimed text between them.
pub fn display_tokens(line: &folia_core::Line) -> Vec<LyricToken> {
    let words = sweep_words(line);
    let whole = || {
        vec![LyricToken {
            text: line.text.clone(),
            timed: true,
            start_time: Some(line.start),
            end_time: Some(folia_lyrics::RenderHints::of(line).render_end),
            key: format!("{}-fallback-full", line.start),
            grapheme_timings: folia_lyrics::grapheme_timeline(line)
                .into_iter()
                .map(|t| (t.start, t.end))
                .collect(),
            start_offset: 0,
            end_offset: line.text.len(),
        }]
    };
    if words.is_empty() {
        return whole();
    }
    let mut tokens = Vec::new();
    let mut cursor = 0usize;
    for (index, (word, start, end, timings)) in words.iter().enumerate() {
        let Some(found) = line.text.get(cursor..).and_then(|rest| rest.find(word)) else { continue };
        let at = cursor + found;
        if at > cursor {
            tokens.push(LyricToken {
                text: line.text[cursor..at].to_string(),
                timed: false,
                start_time: None,
                end_time: None,
                key: format!("{}-static-{}", line.start, cursor),
                grapheme_timings: Vec::new(),
                start_offset: cursor,
                end_offset: at,
            });
        }
        cursor = at + word.len();
        tokens.push(LyricToken {
            text: word.clone(),
            timed: true,
            start_time: Some(*start),
            end_time: Some(*end),
            key: format!("{}-{}-{}", line.start, index, start),
            grapheme_timings: timings.iter().map(|t| (t.start, t.end)).collect(),
            start_offset: at,
            end_offset: at + word.len(),
        });
    }
    if cursor < line.text.len() {
        tokens.push(LyricToken {
            text: line.text[cursor..].to_string(),
            timed: false,
            start_time: None,
            end_time: None,
            key: format!("{}-tail-{}", line.start, cursor),
            grapheme_timings: Vec::new(),
            start_offset: cursor,
            end_offset: line.text.len(),
        });
    }
    if tokens.is_empty() { whole() } else { tokens }
}

// ---------------------------------------------------------------------------
// Track positioning — the draw loop's anchor/target chain of
// `createLatticeLyricRuntime`, extracted pure: given each visible entry's
/// status/offset/layout plus the clock, compute the spring target of every
/// track. Springs, fades and the leaving lifecycle then run on top.

/// One visible entry as the monet model reports it.
pub struct TrackInput<'a> {
    pub key: &'a str,
    pub status: &'a str,
    pub offset: i32,
    pub layout: &'a LineLayout,
    pub leaving: bool,
}

/// `draw`'s positioning chain verbatim: anchor room/height, per-track
/// targetY (long-line follow on the active, ±38 exit drift for leavers).
pub fn track_targets(
    tracks: &[TrackInput],
    typography: &Typography,
    height: f64,
    time: f64,
) -> Vec<(f64, f64, f64, f64, f64)> {
    let room = typography.line_height.max(height - typography.padding * 2.0);
    let anchor = tracks.iter().find(|track| track.offset == 0);
    let anchor_height = anchor.map_or(0.0, |track| {
        let inner = if track.status == "active" {
            track.layout.height
        } else {
            let (_, scale, _, _) = monet_tone(track.status, 0);
            track.layout.text_height.min(typography.line_height * 2.0) * scale
        };
        room.min(inner)
    });
    let anchor_y = typography.padding.max(height * 0.46 - anchor_height / 2.0);
    let mut out = Vec::new();
    for track in tracks {
        let (alpha, scale, blur, base_alpha) = monet_tone(track.status, track.offset);
        let context_height = track.layout.text_height.min(typography.line_height * 2.0);
        let gap = 18f64.max(typography.font_px * 0.49);
        let mut target_y = if track.offset < 0 {
            anchor_y - context_height * scale - gap
        } else if track.offset > 0 {
            anchor_y + anchor_height + gap
        } else {
            anchor_y
        };
        if track.offset == 0 && track.status == "active" {
            target_y -= resolve_long_line_offset(track.layout, time, room, typography.line_height);
        }
        if track.leaving {
            target_y += if track.offset < 0 || track.status == "passed" { -38.0 } else { 38.0 };
        }
        out.push((target_y, scale, alpha, blur, base_alpha));
    }
    out
}

// ── Timeline: latticeLyricTimeline.ts + the monet visible-entry chain ──
//
// `buildMonetVisibleLineEntries`/`resolveMonetLineStatus` ported verbatim
// (before/after 1 in the lattice runtime), plus the runtime helpers they
// resolve through: findLatestActiveLineIndex (appPlaybackHelpers), and
// getRecentCompletedLine/getUpcomingLine (visualizer/runtime). Indices
// replace upstream's reference lookups — findLineIndex is identity over
// distinct line objects, so the first-match index IS the line's index.

/// `findLatestActiveLineIndex`: the last line whose render window
/// (start..=renderEnd) holds `time`; -1 mirrors upstream's not-found.
pub fn find_latest_active_line_index(lines: &[folia_core::Line], time: f64) -> isize {
    for index in (0..lines.len()).rev() {
        let line = &lines[index];
        if time < line.start {
            continue;
        }
        if time <= folia_lyrics::RenderHints::of(line).render_end {
            return index as isize;
        }
    }
    -1
}

/// `getRecentCompletedLine` — only consulted when nothing is active: the
/// nearest line whose render end has passed.
pub fn recent_completed_index(lines: &[folia_core::Line], current_line_index: isize, time: f64) -> isize {
    if current_line_index != -1 || lines.is_empty() {
        return -1;
    }
    for index in (0..lines.len()).rev() {
        if time > folia_lyrics::RenderHints::of(&lines[index]).render_end {
            return index as isize;
        }
    }
    -1
}

/// `getUpcomingLine` — with an active line the very next entry; otherwise
/// the first line still ahead.
pub fn upcoming_index(lines: &[folia_core::Line], current_line_index: isize, time: f64) -> isize {
    if current_line_index >= 0 && (current_line_index as usize) < lines.len() {
        let next = current_line_index as usize + 1;
        return if next < lines.len() { next as isize } else { -1 };
    }
    for (index, line) in lines.iter().enumerate() {
        if line.start > time {
            return index as isize;
        }
    }
    -1
}

/// `resolveMonetLineStatus` verbatim.
pub fn monet_line_status(line: &folia_core::Line, index: usize, active_index: isize, time: f64) -> &'static str {
    let index = index as isize;
    if index == active_index || (active_index < 0 && time >= line.start && time <= line.end) {
        return "active";
    }
    if time > line.end || (active_index >= 0 && index < active_index) {
        return "passed";
    }
    "waiting"
}

/// One visible entry — `MonetVisibleLineEntry` minus the line reference
/// (the index addresses it).
#[derive(Clone, Debug)]
pub struct VisibleEntry {
    pub key: String,
    pub index: usize,
    pub offset: i32,
    pub status: &'static str,
}

/// `buildMonetVisibleLineEntries` verbatim. `current_line_index` is the
/// resolver's answer with upstream's -1 sentinel. Keys reproduce the
/// upstream `{index}-{startTime}-{fullText}` shape with the JS number
/// formatting the model's keys already rely on.
pub fn build_monet_visible_line_entries(
    lines: &[folia_core::Line],
    current_line_index: isize,
    time: f64,
    before: usize,
    after: usize,
) -> Vec<VisibleEntry> {
    if lines.is_empty() {
        return Vec::new();
    }
    let active_index = if current_line_index >= 0 && (current_line_index as usize) < lines.len() {
        current_line_index
    } else {
        -1
    };
    let upcoming = upcoming_index(lines, current_line_index, time);
    let recent = recent_completed_index(lines, current_line_index, time);
    let anchor_index = if active_index >= 0 {
        active_index
    } else if upcoming >= 0 {
        upcoming
    } else {
        recent
    };
    if anchor_index < 0 {
        return Vec::new();
    }
    let start_index = (anchor_index as usize).saturating_sub(before);
    let end_index = (lines.len() - 1).min(anchor_index as usize + after);
    let mut entries = Vec::new();
    for index in start_index..=end_index {
        let line = &lines[index];
        entries.push(VisibleEntry {
            key: format!("{}-{}-{}", index, js_number(line.start), line.text),
            index,
            offset: (index as isize - anchor_index) as i32,
            status: monet_line_status(line, index, active_index, time),
        });
    }
    entries
}

/// `createLatticeTimeline`: the boundary-stamped rebuilder — entries are
/// only recomputed when the clock crosses any line's start/end/renderEnd
/// boundary, so keys and ordering are stable within a boundary span.
pub struct LatticeTimeline {
    boundaries: Vec<f64>,
    previous_stamp: i64,
    entries: Vec<VisibleEntry>,
    /// Incremented on every rebuild — the lifecycle machine's refresh
    /// trigger (upstream's object-identity check on the entries array).
    pub version: u64,
    /// Lattice passes before 1 / after 1.
    before: usize,
    after: usize,
}

impl LatticeTimeline {
    pub fn new(lines: &[folia_core::Line]) -> Self {
        let mut boundaries: Vec<f64> = lines
            .iter()
            .flat_map(|line| {
                [
                    line.start,
                    line.end,
                    folia_lyrics::RenderHints::of(line).render_end,
                ]
            })
            .collect();
        boundaries.sort_by(f64::total_cmp);
        boundaries.dedup();
        // JS sort is numeric here because the upstream supply is finite
        // lyric times; total_cmp orders the same for finite values.
        LatticeTimeline { boundaries, previous_stamp: -1, entries: Vec::new(), version: 0, before: 1, after: 1 }
    }

    /// The timeline's entries at `time` — rebuilt only at stamp changes,
    /// exactly as upstream (the stamp encodes the boundary count below
    /// `time` plus the exact-hit bit).
    pub fn entries_at(&mut self, lines: &[folia_core::Line], time: f64) -> &[VisibleEntry] {
        let mut low = 0usize;
        let mut high = self.boundaries.len();
        while low < high {
            let mid = (low + high) / 2;
            if self.boundaries[mid] <= time {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        let exact = low > 0 && self.boundaries[low - 1] == time;
        let stamp = low as i64 * 2 + if exact { 1 } else { 0 };
        if stamp != self.previous_stamp {
            self.previous_stamp = stamp;
            self.version += 1;
            let current_line_index = find_latest_active_line_index(lines, time);
            self.entries = build_monet_visible_line_entries(lines, current_line_index, time, self.before, self.after);
        }
        &self.entries
    }
}

// ── Runtime track lifecycle: createLatticeLyricRuntime.ts ────────────
//
// The draw-loop's arithmetic extracted pure: spawn/leaving/cull lifecycle,
// spring stepping, fade eases, anchor geometry. Views (GPU piece scenes)
// are the producer's concern; this machine tracks the per-line state and
// answers, per frame, each track's y/scale/alpha/blur plus its z-index.

/// `cubicBezier(0.32, 0.72, 0, 1)` — the leaving/entering fade ease.
pub fn lifecycle_ease(progress: f64) -> f64 {
    { let e = crate::tokens_upstream::motion::LATTICE_LYRIC_LIFECYCLE_EASE; crate::collection::framer_cubic_bezier(e[0], e[1], e[2], e[3], progress) }
}

/// One lyric line's lifecycle state (upstream `Track`, minus the view).
#[derive(Clone, Debug)]
pub struct LyricTrack {
    pub y: f64,
    pub vy: f64,
    pub scale: f64,
    pub vs: f64,
    pub alpha: f64,
    pub blur: f64,
    pub from_alpha: f64,
    pub from_blur: f64,
    pub elapsed: f64,
    pub status: &'static str,
    pub offset: i32,
    pub leaving: bool,
}

/// One track's resolved frame state, in the machine's iteration order
/// (upstream Map insertion order — the GPU side re-sorts by z-index).
pub struct TrackFrame {
    pub key: String,
    pub y: f64,
    pub scale: f64,
    pub alpha: f64,
    pub blur: f64,
    pub blur_enabled: bool,
    pub z_index: i32,
    pub status: &'static str,
    pub base_alpha: f64,
}

/// The lifecycle machine. Entries arrive from the boundary-stamped
/// timeline; the machine owns the springs and fades over them.
pub struct LyricLifecycle {
    /// Insertion-ordered (key, track) — upstream's Map semantics.
    pub tracks: Vec<(String, LyricTrack)>,
    last_time: f64,
    started: bool,
    /// Upstream compares entries object identity; the port versions the
    /// timeline's rebuilds — refresh runs only when the version moves.
    last_version: Option<u64>,
}

impl Default for LyricLifecycle {
    fn default() -> Self {
        Self::new()
    }
}

impl LyricLifecycle {
    pub fn new() -> Self {
        LyricLifecycle { tracks: Vec::new(), last_time: 0.0, started: false, last_version: None }
    }

    /// `clear` — every track destroyed (time regress or a jump past 0.75s).
    pub fn clear(&mut self) {
        self.tracks.clear();
        self.last_version = None;
    }

    fn position_of(&self, key: &str) -> Option<usize> {
        self.tracks.iter().position(|(k, _)| k == key)
    }

    /// One frame of the upstream draw loop. `layout_heights` resolves an
    /// entry key to (layout.height, layout.textHeight); `long_line_offset`
    /// resolves the active line's follow shift — both precomputed by the
    /// producer's layout cache so the machine itself only reads numbers.
    ///
    /// Returns (moving, frames) — `moving` is upstream's keep-animating.
    pub fn step(
        &mut self,
        delta: f64,
        time: f64,
        quiet: bool,
        height: f64,
        typography: &Typography,
        entries: &[VisibleEntry],
        entries_version: u64,
        layout_heights: &dyn Fn(&str) -> (f64, f64),
        long_line_offset: &dyn Fn(&str) -> f64,
    ) -> (bool, Vec<TrackFrame>) {
        if !self.started {
            self.last_time = time;
            self.started = true;
        }
        if time < self.last_time || (time - self.last_time).abs() > 0.75 {
            self.clear();
        }
        self.last_time = time;

        // refreshEntries runs only when the entries changed (upstream's
        // object-identity check; here the timeline's rebuild version). The
        // fade restart therefore happens once per boundary span, not per
        // frame — elapsed keeps accumulating inside a span.
        let refreshing = self.last_version != Some(entries_version);
        if refreshing {
            self.last_version = Some(entries_version);
            for (_, track) in self.tracks.iter_mut() {
                track.leaving = true;
                track.from_alpha = track.alpha;
                track.from_blur = track.blur;
                track.elapsed = 0.0;
            }
        }
        for entry in if refreshing { entries } else { &[][..] } {
            let index = match self.position_of(&entry.key) {
                Some(index) => index,
                None => {
                    let track = LyricTrack {
                        y: height * 0.46 + if entry.offset >= 0 { 34.0 } else { -34.0 },
                        vy: 0.0,
                        scale: 0.7,
                        vs: 0.0,
                        alpha: 0.0,
                        blur: 5.0,
                        from_alpha: 0.0,
                        from_blur: 5.0,
                        elapsed: 0.0,
                        status: entry.status,
                        offset: entry.offset,
                        leaving: false,
                    };
                    self.tracks.push((entry.key.clone(), track));
                    self.tracks.len() - 1
                }
            };
            let track = &mut self.tracks[index].1;
            track.status = entry.status;
            track.offset = entry.offset;
            track.leaving = false;
        }
        // Rapid-seek cull: with more than 5 tracks the leaving ones die at
        // once (upstream iterates the Map and deletes as it goes — the same
        // set survives either way since only leavers are removed).
        if refreshing && self.tracks.len() > 5 {
            let mut index = 0;
            while index < self.tracks.len() {
                if self.tracks[index].1.leaving {
                    self.tracks.remove(index);
                } else {
                    index += 1;
                }
            }
        }

        // The anchor geometry, verbatim from draw().
        let anchor = entries.iter().find(|entry| entry.offset == 0);
        let room = typography.line_height.max(height - typography.padding * 2.0);
        let anchor_height = anchor.map_or(0.0, |entry| {
            if self.position_of(&entry.key).is_none() {
                return 0.0;
            }
            let (layout_height, text_height) = layout_heights(&entry.key);
            if entry.status == "active" {
                room.min(layout_height)
            } else {
                let (_, scale, _, _) = monet_tone(entry.status, 0);
                room.min(text_height.min(typography.line_height * 2.0) * scale)
            }
        });
        let anchor_y = typography.padding.max(height * 0.46 - anchor_height / 2.0);

        let mut moving = false;
        let mut frames: Vec<TrackFrame> = Vec::new();
        let mut index = 0;
        while index < self.tracks.len() {
            let key = self.tracks[index].0.clone();
            let track = &mut self.tracks[index].1;
            let (alpha_t, scale_t, blur_t, base_alpha) = monet_tone(track.status, track.offset);
            let (_, text_height) = layout_heights(&key);
            let context_height = text_height.min(typography.line_height * 2.0);
            let gap = 18f64.max(typography.font_px * 0.49);
            let mut target_y = if track.offset < 0 {
                anchor_y - context_height * scale_t - gap
            } else if track.offset > 0 {
                anchor_y + anchor_height + gap
            } else {
                anchor_y
            };
            if track.offset == 0 && track.status == "active" {
                target_y -= long_line_offset(&key);
            }
            if track.leaving {
                target_y += if track.offset < 0 || track.status == "passed" { -38.0 } else { 38.0 };
            }
            let (sy_value, sy_velocity, sy_settled) = step_spring(
                track.y, track.vy, target_y, delta, SCROLL_SPRING.0, SCROLL_SPRING.1, SCROLL_SPRING.2,
            );
            let (ss_value, ss_velocity, ss_settled) = step_spring(
                track.scale, track.vs, scale_t, delta, SCALE_SPRING.0, SCALE_SPRING.1, SCALE_SPRING.2,
            );
            track.y = if quiet { target_y } else { sy_value };
            track.vy = if quiet { 0.0 } else { sy_velocity };
            track.scale = if quiet { scale_t } else { ss_value };
            track.vs = if quiet { 0.0 } else { ss_velocity };
            track.elapsed += delta;
            let target_alpha = if track.leaving { 0.0 } else { alpha_t };
            let fade = if quiet { 1.0 } else { lifecycle_ease((track.elapsed / crate::tokens_upstream::motion::LATTICE_LYRIC_FADE_S).min(1.0)) };
            let blur_fade = if quiet { 1.0 } else { lifecycle_ease((track.elapsed / crate::tokens_upstream::motion::LATTICE_LYRIC_BLUR_FADE_S).min(1.0)) };
            track.alpha = track.from_alpha + (target_alpha - track.from_alpha) * fade;
            track.blur = track.from_blur + (blur_t - track.from_blur) * blur_fade;
            let gone = track.leaving && fade == 1.0;
            let frame = TrackFrame {
                key,
                y: track.y,
                scale: track.scale,
                alpha: track.alpha,
                blur: track.blur,
                blur_enabled: !quiet && track.blur > 0.05,
                z_index: if track.status == "active" { 4 } else if track.status == "waiting" { 2 } else { 1 },
                status: track.status,
                base_alpha,
            };
            if gone {
                self.tracks.remove(index);
                continue;
            }
            moving = moving || (!quiet && (!sy_settled || !ss_settled || track.elapsed < crate::tokens_upstream::motion::LATTICE_LYRIC_BLUR_FADE_S));
            frames.push(frame);
            index += 1;
        }
        (moving, frames)
    }
}

// ── Per-piece update chain: latticeLyricScene.ts update() ────────────

/// `clampMonetProgress`.
pub fn clamp_monet_progress(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// `resolveMonetGlow` verbatim — smoothstep rise over 1.18x the word's
/// span, smoothstep decay into max(lineEnd, end + 1.05).
pub fn monet_glow(time: f64, start: f64, end: f64, line_end: f64) -> f64 {
    if time <= start {
        return 0.0;
    }
    let rise = (end - start).max(0.001) * 1.18;
    let peak = start + rise;
    let tail = line_end.max(end + 1.05);
    if time <= peak {
        let progress = clamp_monet_progress((time - start) / rise);
        progress * progress * (3.0 - 2.0 * progress)
    } else {
        let remaining = 1.0 - clamp_monet_progress((time - peak) / (tail - peak).max(0.18));
        remaining * remaining * (3.0 - 2.0 * remaining)
    }
}

/// `resolveMonetSweepEdgeSoftness`.
pub fn sweep_edge_softness(font_px: f64) -> f64 {
    (font_px * 0.45).min(16.0).max(6.0)
}

/// `resolveMonetSweepEnd` — the front extends past the fill so the soft
/// trailing edge has cleared the word at its end.
pub fn sweep_end(filled_width: f64, full_width: f64, edge_softness: f64) -> f64 {
    if full_width <= 0.0 {
        return 0.0;
    }
    let progress = (filled_width / full_width).clamp(0.0, 1.0);
    filled_width + edge_softness * progress
}

/// `resolveGlowColorStrength` — HSV-value gated smoothstep over 110..160.
pub fn glow_color_strength(r: f64, g: f64, b: f64) -> f64 {
    let value = r.max(g).max(b);
    let progress = ((value - 110.0) / 50.0).clamp(0.0, 1.0);
    progress * progress * (3.0 - 2.0 * progress)
}

/// Everything the GPU side needs for one piece in one frame — the
/// sweep uniforms plus the glow sprite state. `None` when the piece is
/// culled this frame (upstream destroys its texture).
pub struct PieceFrame {
    /// Piece y in line-layout space (translation rows re-anchor for
    /// non-active statuses).
    pub y: f64,
    pub progress: f64,
    pub passed: bool,
    /// uFront/uSoftness normalized by the raster width.
    pub front_norm: f64,
    pub softness_norm: f64,
    pub vertical_fade: (f64, f64),
    /// Translation pieces draw uBase = uWord at alpha 0.68.
    pub translation: bool,
    pub glow_alpha: f64,
    pub glow_rgb: (u8, u8, u8),
}

/// latticeLyricScene update() per piece, extracted pure. The raster
/// dimensions/pad are the piece texture's; `base_rgb`/`word_rgb` are the
/// 0-1 channel arrays of the theme primary and the piece colour.
#[allow(clippy::too_many_arguments)]
pub fn update_piece_frame(
    piece_row: u32,
    piece_y: f64,
    translation: bool,
    timed: bool,
    token_start: f64,
    token_end: f64,
    offsets: &[f64],
    timings: &[(f64, f64)],
    token_offset: f64,
    time: f64,
    status: &str,
    line_height: f64,
    translation_line_height: f64,
    font_px: f64,
    text_height: f64,
    rows: u32,
    viewport_height: f64,
    top: f64,
    scale: f64,
    quiet: bool,
    raster_width: f64,
    raster_height: f64,
    pad: f64,
    chorus: bool,
    base_rgb: [f64; 3],
    word_rgb: [f64; 3],
    line_render_end: f64,
) -> Option<PieceFrame> {
    let max_text = if status == "active" { f64::INFINITY } else { line_height * 2.0 };
    let y = if translation && status != "active" {
        text_height.min(max_text) + font_px * 0.3 + piece_row as f64 * translation_line_height
    } else {
        piece_y
    };
    let visible = (if translation { status == "active" } else { piece_y < max_text })
        && (top + y * scale > -line_height * 2.0)
        && (top + y * scale < viewport_height + line_height * 2.0);
    if !visible {
        return None;
    }
    let start = if timed { token_start } else { f64::INFINITY };
    let end = if timed { token_end } else { f64::INFINITY };
    let passed = timed && (status == "passed" || (status == "active" && time > end));
    let progress = if status == "active" && timed {
        clamp_monet_progress((time - start) / (end - start).max(0.001))
    } else {
        0.0
    };
    let width = if status == "active" {
        resolve_fill_width(time, start, end, offsets, timings)
    } else {
        0.0
    };
    let softness = sweep_edge_softness(font_px);
    let full = offsets.last().copied().unwrap_or(0.0);
    let front = sweep_end(width, full, softness);
    let clipped = status != "active" && piece_row == 1 && rows > 2;
    let vertical_fade = if clipped {
        ((pad + line_height * 0.55) / raster_height, (pad + line_height) / raster_height)
    } else {
        (2.0, 3.0)
    };
    let glow = if !quiet && !translation && timed && status != "waiting" {
        monet_glow(time, start, end, line_render_end)
    } else {
        0.0
    };
    let mix = |base: f64, word: f64| ((base + (word - base) * glow) * 255.0).round().clamp(0.0, 255.0) as u8;
    let rgb = (
        mix(base_rgb[0], word_rgb[0]),
        mix(base_rgb[1], word_rgb[1]),
        mix(base_rgb[2], word_rgb[2]),
    );
    let glow_alpha = glow
        * if chorus { 1.0 } else { 0.88 }
        * glow_color_strength(rgb.0 as f64, rgb.1 as f64, rgb.2 as f64);
    Some(PieceFrame {
        y,
        progress,
        passed,
        front_norm: (front - token_offset + pad) / raster_width,
        softness_norm: softness / raster_width,
        vertical_fade,
        translation,
        glow_alpha,
        glow_rgb: rgb,
    })
}
