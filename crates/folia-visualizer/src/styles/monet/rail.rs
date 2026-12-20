// Monet's lyric rail (`MonetLyricsRail`, `MonetRailLine`, `MonetRailTokens`, `monetRailLayout`, `monetRailMasks`):
// a window of lines on fixed tracks, the sweep and glow on sung words, the translation under the active line, and
// wheel paging through the lyrics.
use super::ink::{self, Mask};
use super::layout::{Layout, SEMIBOLD};
use super::motion::{self, SWAP};
use super::presence::{Presence, Status, Visual};
use super::text::{self, Shaped};
use crate::anim::{Ease, tween};
use crate::{Place, Scene, color};
use folia_core::Line;
use folia_lyrics::{GraphemeTiming, RenderHints, active_line, grapheme_timeline, word_grapheme_timings};
use folia_visualizer_core::canvas::Frame;
use folia_visualizer_core::core::{Color, Point, Rectangle};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc as Rc;
use std::time::{Duration, Instant};
const MEDIUM: folia_visualizer_core::core::Font = folia_visualizer_core::core::Font { weight: folia_visualizer_core::core::font::Weight::Medium, ..folia_visualizer_core::core::Font::DEFAULT };
const IDLE_RESET: Duration = Duration::from_millis(1800);
const SCROLL_STEP: f32 = 72.0;
const TOUCH_STEP: f32 = 52.0;
/// Pixels Chromium reports for one wheel notch on Windows.
const WHEEL_NOTCH: f32 = 100.0;
const ACTIVE_ROWS: usize = 14;
const INACTIVE_ROWS: usize = 2;
const TRACK_ROWS: usize = 2;
/// How much of a word's em box its glyphs cover: a text-shadow halo is about this dense next to the word, which the
/// soft box under it stands in for.
const GLYPH_INK: f32 = 0.4;
const CHORUS: [(f32, f32); 7] =
    [(0.14, 0.0), (0.12, 0.15), (0.085, 0.35), (0.05, 0.55), (0.022, 0.72), (0.007, 0.87), (0.0, 1.0)];
#[derive(Debug, Clone, Copy, PartialEq)]
struct Entry {
    index: usize,
    offset: i32,
    status: Status,
}
struct Token {
    start: usize,
    end: usize,
    timing: Option<(f64, f64)>,
    timings: Vec<GraphemeTiming>,
}
#[derive(Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
}
struct Track {
    text: String,
    rows: Vec<Span>,
    px: f32,
    line_height: f32,
    pad_top: f32,
    height: f32,
    clipped: bool,
    font: folia_visualizer_core::core::Font,
    opacity: f32,
}
/// A line's reserved box, measured once per layout (`measureMonetLineLayout`).
struct Measured {
    keywords: Vec<folia_core::WordColorRange>,
    shaped: Shaped,
    /// Each glyph's ink, `(top, bottom)` from the baseline, for the glow halo.
    ink: Vec<(f32, f32)>,
    tokens: Vec<Token>,
    rows: Vec<Span>,
    visible: usize,
    clipped: bool,
    line_height: f32,
    pad_top: f32,
    text_height: f32,
    tracks: Vec<Track>,
    height: f32,
}
/// Wheel paging: the line the rail is held on, and the idle clock that releases it.
#[derive(Debug, Default)]
struct Scroll {
    anchor: Option<usize>,
    input: Option<Instant>,
    wheel: f32,
    direction: f32,
}
/// The rail's measurements, wheel state and keyed component motion, kept across frames by the canvas.
#[derive(Default)]
pub struct Rail {
    card_font: Option<(folia_visualizer_core::core::Size, u64, f32)>,
    measured: Vec<(u64, Rc<Measured>)>,
    scroll: Scroll,
    touch_y: Option<f32>,
    touch: f32,
    touch_direction: f32,
    /// The line boxes drawn last frame, in stage coordinates, with the line each one shows.
    hits: Vec<(usize, Rectangle)>,
    presence: Presence,
    /// The poster intro generation whose keyed rail this state belongs to.
    generation: Option<u64>,
}
struct Ctx<'a> {
    card: bool,
    theme: &'a folia_core::Theme,
    keywords: bool,
    typography: crate::Typography,
    lines: &'a [Line],
    lyric_px: f32,
    translation_px: f32,
    inactive_scale: f32,
    width: f32,
    height: f32,
}
impl<'a> Ctx<'a> {
    fn new(scene: &'a Scene<'_>, layout: &Layout) -> Self {
        Ctx {
            card: false,
            theme: scene.theme,
            keywords: scene.tuning.flag(super::tuning::manifest(), "keywordColoringEnabled"),
            typography: scene.typography,
            lines: &scene.lyrics.lines,
            lyric_px: layout.lyric_px,
            translation_px: layout.translation_px,
            inactive_scale: (layout.inactive_px / layout.lyric_px.max(1.0)).clamp(0.72, 0.92),
            width: (layout.rail.width.round() - layout.glow * 2.0 - 8.0).max(0.0),
            height: layout.rail.height.round(),
        }
    }
}
fn line_status(line: &Line, index: usize, active: Option<usize>, time: f64) -> Status {
    if Some(index) == active || (active.is_none() && time >= line.start && time <= line.end) {
        Status::Active
    } else if time > line.end || active.is_some_and(|active| index < active) {
        Status::Passed
    } else {
        Status::Waiting
    }
}
/// `buildMonetVisibleLineEntries` with two lines either side of the active, upcoming or last finished line.
fn auto_entries(lines: &[Line], time: f64) -> Vec<Entry> {
    let active = active_line(lines, time);
    let upcoming = || lines.iter().position(|line| line.start > time);
    let recent = || lines.iter().rposition(|line| RenderHints::of(line).render_end < time);
    let Some(anchor) = active.or_else(upcoming).or_else(recent) else { return Vec::new() };
    let last = lines.len().saturating_sub(1);
    (anchor.saturating_sub(2)..=(anchor + 2).min(last))
        .map(|index| Entry {
            index,
            offset: index as i32 - anchor as i32,
            status: line_status(&lines[index], index, active, time),
        })
        .collect()
}
/// `buildScrollableRailEntries`: four lines either side of the held anchor.
fn manual_entries(lines: &[Line], anchor: usize, active: Option<usize>) -> Vec<Entry> {
    let last = lines.len().saturating_sub(1);
    let anchor = anchor.min(last);
    (anchor.saturating_sub(4)..=(anchor + 4).min(last))
        .map(|index| Entry {
            index,
            offset: index as i32 - anchor as i32,
            status: if Some(index) == active {
                Status::Active
            } else if active.is_some_and(|active| index < active) {
                Status::Passed
            } else {
                Status::Waiting
            },
        })
        .collect()
}
/// `resolveLineTone`: opacity, scale, blur, base alpha and stacking of a line by status and distance.
fn tone(entry: Entry, inactive_scale: f32) -> (f32, f32, f32, f32, i32) {
    if entry.status == Status::Active {
        return (1.0, 1.0, 0.0, 0.34, 4);
    }
    let distance = entry.offset.unsigned_abs().max(1) as f32;
    let waiting = entry.status == Status::Waiting;
    let scale = (inactive_scale * 0.9_f32.powf(distance - 1.0)).clamp(0.68, 0.92);
    let opacity = if waiting {
        (0.72 - (distance - 1.0) * 0.18).clamp(0.36, 0.72)
    } else {
        (0.52 - (distance - 1.0) * 0.12).clamp(0.28, 0.52)
    };
    let blur = match (waiting, distance as i32) {
        (true, 1) => 0.7,
        (true, _) => 1.8 + (distance - 2.0) * 0.8,
        (false, _) => 1.1 + (distance - 1.0) * 0.7,
    };
    let z = if waiting { 3 - distance as i32 } else { 2 - distance as i32 };
    (opacity, scale, blur, if waiting { 0.46 } else { 0.36 }, z)
}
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
/// `resolveMonetSweepWords`: line-only lyrics get estimated word timing; a single whole-line word is
/// subdivided inside its own span. Rust `Word` does not retain TTML syllables, so this follows the
/// no-syllable branch (the remaining shared-contract approximation).
fn sweep_word(text: String, start: f64, end: f64) -> (String, f64, f64, Vec<GraphemeTiming>) {
    let word = folia_core::Word { text: text.clone(), start, end, syllables: None };
    let timings = word_grapheme_timings(&word);
    (text, start, end, timings)
}
fn sweep_words(line: &Line) -> Vec<(String, f64, f64, Vec<GraphemeTiming>)> {
    if line.words.is_empty() {
        return timed_words(&line.text, line.start, RenderHints::of(line).render_end)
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
    line.words.iter().map(|word| (word.text.clone(), word.start, word.end, word_grapheme_timings(word))).collect()
}
/// `buildMonetDisplayTokens`: timed words with the untimed text between them; an unsplit line is one timed token.
fn tokens(line: &Line) -> Vec<Token> {
    let whole = || {
        vec![Token {
            start: 0,
            end: line.text.len(),
            timing: Some((line.start, RenderHints::of(line).render_end)),
            timings: grapheme_timeline(line),
        }]
    };
    let words = sweep_words(line);
    if words.is_empty() {
        return whole();
    }
    let mut tokens = Vec::new();
    let mut cursor = 0;
    for (word, start, end, timings) in words {
        let Some(found) = line.text.get(cursor..).and_then(|rest| rest.find(&word)) else { continue };
        let at = cursor + found;
        if at > cursor {
            tokens.push(Token { start: cursor, end: at, timing: None, timings: Vec::new() });
        }
        cursor = at + word.len();
        tokens.push(Token { start: at, end: cursor, timing: Some((start, end)), timings });
    }
    if cursor < line.text.len() {
        tokens.push(Token { start: cursor, end: line.text.len(), timing: None, timings: Vec::new() });
    }
    if tokens.is_empty() { whole() } else { tokens }
}
/// Rows the way the DOM sets the tokens: each is an `inline-block`, so a row only breaks between them, and a token
/// wider than the column wraps inside itself.
fn wrap_tokens(text: &str, shaped: &Shaped, tokens: &[Token], px: f32, width: f32, font: folia_visualizer_core::core::Font) -> Vec<Span> {
    let mut rows = Vec::new();
    let mut open: Option<(usize, f32)> = None;
    for token in tokens {
        let advance = shaped.span(token.start, token.end);
        if advance > width {
            if let Some((start, _)) = open.take() {
                rows.push(Span { start, end: token.start });
            }
            let piece = text.get(token.start..token.end).unwrap_or_default();
            rows.extend(
                text::wrap(piece, px, font, width)
                    .into_iter()
                    .map(|row| Span { start: token.start + row.start, end: token.start + row.end }),
            );
            continue;
        }
        open = match open {
            Some((start, used)) if used + advance > width + 0.5 => {
                rows.push(Span { start, end: token.start });
                Some((token.start, advance))
            }
            Some((start, used)) => Some((start, used + advance)),
            None => Some((token.start, advance)),
        };
    }
    if let Some((start, _)) = open {
        rows.push(Span { start, end: text.len() });
    }
    if rows.is_empty() {
        rows.push(Span { start: 0, end: text.len() });
    }
    rows
}
/// A subtitle row is shown only if it holds a letter or digit (`isReadableSubtitleText`).
fn readable(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}
fn measure(line: &Line, active: bool, ctx: &Ctx<'_>) -> Measured {
    let px = ctx.lyric_px;
    let shaped = text::shape(&line.text, px, ctx.typography.font(SEMIBOLD));
    if shaped.missing > 0 {
        tracing::warn!(missing = shaped.missing, "monet lyric has glyphs no font covers");
    }
    let tokens = tokens(line);
    let rows = wrap_tokens(&line.text, &shaped, &tokens, px, ctx.width, ctx.typography.font(SEMIBOLD));
    let limit = if active && ctx.card {
        usize::MAX
    } else if active {
        ACTIVE_ROWS
    } else {
        INACTIVE_ROWS
    };
    let visible = rows.len().min(limit);
    let line_height = px * 1.18;
    let pad_top = if ctx.card { 0.0 } else { (px * 0.16).max(8.0) };
    let pad_bottom = if ctx.card { 0.0 } else { (px * 0.34).max(14.0) };
    let text_height = visible as f32 * line_height + pad_top + pad_bottom;
    let mode = ctx.typography.subtitle_mode;
    let romanization = line.alternate_text("romanization").filter(|text| readable(text));
    let translation = line.alternate_text("translation").filter(|text| readable(text));
    let subtitle_texts: Vec<&str> = match mode {
        folia_core::SubtitleContentMode::None => Vec::new(),
        folia_core::SubtitleContentMode::Romanization => romanization.into_iter().collect(),
        folia_core::SubtitleContentMode::Translation => translation.into_iter().collect(),
        folia_core::SubtitleContentMode::Both => {
            romanization.into_iter().chain(translation.filter(|text| Some(*text) != romanization)).collect()
        }
    };
    let first_font = ctx.typography.subtitle_font(MEDIUM);
    let tracks: Vec<Track> = if active && !ctx.typography.hide_subtitle {
        subtitle_texts
            .into_iter()
            .enumerate()
            .map(|(index, translation)| {
                let secondary = index > 0;
                let px = ctx.translation_px * ctx.typography.subtitle_scale * if secondary { 0.88 } else { 1.0 };
                let font = if secondary {
                    ctx.typography.subtitle_font(folia_visualizer_core::core::Font { weight: folia_visualizer_core::core::font::Weight::Normal, ..MEDIUM })
                } else {
                    first_font
                };
                let rows: Vec<Span> = text::wrap(translation, px, font, ctx.width)
                    .into_iter()
                    .map(|row| Span { start: row.start, end: row.end })
                    .collect();
                let shown = rows.len().clamp(1, TRACK_ROWS);
                let line_height = px * if ctx.card { 1.35 } else { 1.28 };
                let pad_top = if ctx.card {
                    if secondary { px * 0.25 } else { ctx.lyric_px * 0.3 }
                } else if secondary {
                    px * 0.25
                } else {
                    (px * 0.45).max(7.0)
                };
                let height = shown as f32 * line_height + pad_top + if ctx.card { 0.0 } else { (px * 0.18).max(5.0) };
                Track {
                    text: translation.to_owned(),
                    clipped: rows.len() > shown,
                    rows: rows.into_iter().take(shown).collect(),
                    px,
                    line_height,
                    pad_top,
                    height,
                    font,
                    opacity: if secondary { 0.82 } else { 1.0 },
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    let height = text_height + tracks.iter().map(|track| track.height).sum::<f32>();
    let ink = text::ink(&shaped);
    Measured {
        keywords: if ctx.keywords {
            folia_core::word_color_ranges(&line.text, &ctx.theme.word_colors)
        } else {
            Vec::new()
        },
        shaped,
        ink,
        tokens,
        clipped: rows.len() > visible,
        rows,
        visible,
        line_height,
        pad_top,
        text_height,
        tracks,
        height,
    }
}
impl Rail {
    fn measured(&mut self, ctx: &Ctx<'_>, index: usize, active: bool) -> Rc<Measured> {
        let line = &ctx.lines[index];
        let mut hasher = DefaultHasher::new();
        ctx.typography.fingerprint().hash(&mut hasher);
        ctx.card.hash(&mut hasher);
        (&ctx.theme.word_colors, ctx.keywords).hash(&mut hasher);
        (
            index,
            line.start.to_bits(),
            line.end.to_bits(),
            &line.text,
            line.alternate_text("translation"),
            line.alternate_text("romanization"),
            active,
        )
            .hash(&mut hasher);
        (ctx.lyric_px.to_bits(), ctx.translation_px.to_bits(), ctx.width.to_bits()).hash(&mut hasher);
        let key = hasher.finish();
        if let Some((_, measured)) = self.measured.iter().find(|(held, _)| *held == key) {
            return measured.clone();
        }
        let measured = Rc::new(measure(line, active, ctx));
        if self.measured.len() >= 240 {
            self.measured.remove(0);
        }
        self.measured.push((key, measured.clone()));
        measured
    }
    /// `buildPositionedEntries`: the anchor centred at 46% of the rail, neighbours stacked with status gaps.
    fn targets(&mut self, ctx: &Ctx<'_>, entries: &[Entry]) -> Vec<Visual> {
        let mut visuals: Vec<(Visual, f32)> = entries
            .iter()
            .map(|entry| {
                let (opacity, scale, blur, base, z) = tone(*entry, ctx.inactive_scale);
                let height = self.measured(ctx, entry.index, entry.status == Status::Active).height * scale;
                let height = if ctx.card { height.min(ctx.height - (ctx.lyric_px * 0.6).ceil() * 2.0) } else { height };
                let visual = Visual {
                    index: entry.index,
                    offset: entry.offset,
                    status: entry.status,
                    y: 0.0,
                    scale,
                    opacity,
                    blur,
                    base,
                    z,
                };
                (visual, height)
            })
            .collect();
        if visuals.is_empty() {
            return Vec::new();
        }
        let gap = |a: Status, b: Status| {
            if a == Status::Active || b == Status::Active {
                (ctx.lyric_px * 0.49).max(18.0)
            } else {
                (ctx.lyric_px * 0.38).max(14.0)
            }
        };
        let anchor = visuals.iter().position(|(visual, _)| visual.offset == 0).unwrap_or(0);
        visuals[anchor].0.y = ctx.height * 0.46 - visuals[anchor].1 / 2.0;
        if ctx.card {
            visuals[anchor].0.y = visuals[anchor].0.y.max((ctx.lyric_px * 0.6).ceil());
        }
        for index in anchor + 1..visuals.len() {
            let (previous, height) = visuals[index - 1];
            visuals[index].0.y = previous.y + height + gap(previous.status, visuals[index].0.status);
        }
        for index in (0..anchor).rev() {
            let next = visuals[index + 1].0;
            let (current, height) = visuals[index];
            visuals[index].0.y = next.y - height - gap(current.status, next.status);
        }
        visuals.into_iter().map(|(visual, _)| visual).collect()
    }
    /// The target window at `time`, without historical reconstruction.
    fn visuals(&mut self, ctx: &Ctx<'_>, time: f64) -> Vec<Visual> {
        let mut entries = auto_entries(ctx.lines, time);
        if ctx.card {
            entries.retain(|entry| entry.offset.abs() <= 1);
        }
        self.targets(ctx, &entries)
    }

    /// The automatic rail as the DOM runtime shows it: playback time chooses the target window,
    /// while the keyed component state runs that retarget on the wall clock through pause. A seek
    /// is observed as one new target at the next frame; skipped lyric boundaries are not replayed.
    fn visuals_live(&mut self, ctx: &Ctx<'_>, time: f64, now: Instant) -> Vec<Visual> {
        let target = self.visuals(ctx, time);
        let keyed = keyed_targets(ctx.lines, target);
        self.presence.sync(&keyed, false, ctx.card.then_some(ctx.height), now)
    }

    /// The DOM rail is keyed by the poster intro, so a song/restart remount drops component motion,
    /// manual scrolling and hit boxes with it. Measurement caches are content-addressed and may stay.
    fn remount(&mut self) {
        self.presence.reset();
        self.scroll = Scroll::default();
        self.touch_y = None;
        self.touch = 0.0;
        self.touch_direction = 0.0;
        self.hits.clear();
    }

    fn sync_generation(&mut self, generation: u64) {
        if self.generation != Some(generation) {
            self.generation = Some(generation);
            self.remount();
        }
    }
}
/// React's component key for one rail row: `index-start-fullText`.
fn component_key(lines: &[Line], index: usize) -> String {
    let line = &lines[index];
    format!("{}-{}-{}", index, line.start, line.text)
}
fn keyed_targets(lines: &[Line], visuals: Vec<Visual>) -> Vec<(String, Visual)> {
    visuals.into_iter().map(|visual| (component_key(lines, visual.index), visual)).collect()
}
/// One wheel event over the rail (`handleRailWheel`): 72px of travel per line, one line per event at most.
pub fn wheel(rail: &mut Rail, scene: &Scene<'_>, lines_down: f32, pixels_down: f32, now: Instant) -> bool {
    let lines = &scene.lyrics.lines;
    if lines.is_empty() {
        return false;
    }
    release(rail, now);
    let scroll = &mut rail.scroll;
    let delta = lines_down * WHEEL_NOTCH + pixels_down;
    let direction = if delta == 0.0 { 0.0 } else { delta.signum() };
    if direction != 0.0 && scroll.direction != 0.0 && direction != scroll.direction {
        scroll.wheel = 0.0;
    }
    if direction != 0.0 {
        scroll.direction = direction;
    }
    scroll.wheel += delta;
    scroll.input = Some(now);
    let steps = (scroll.wheel / SCROLL_STEP).trunc().clamp(-1.0, 1.0) as i64;
    if steps != 0 {
        scroll.wheel = 0.0;
        move_anchor(scroll, lines, scene.time, steps, now);
    }
    true
}
fn fallback_anchor(lines: &[Line], time: f64) -> usize {
    active_line(lines, time)
        .or_else(|| auto_entries(lines, time).iter().find(|entry| entry.offset == 0).map(|entry| entry.index))
        .unwrap_or(0)
}
fn move_anchor(scroll: &mut Scroll, lines: &[Line], time: f64, steps: i64, now: Instant) {
    let base = scroll.anchor.unwrap_or_else(|| fallback_anchor(lines, time));
    let next = (base as i64 + steps).clamp(0, lines.len() as i64 - 1) as usize;
    scroll.anchor = Some(next);
    scroll.input = Some(now);
}
/// A finger on the rail holds the manual anchor immediately (`handleRailTouchStart`).
pub fn touch_start(rail: &mut Rail, scene: &Scene<'_>, y: f32, now: Instant) -> bool {
    let lines = &scene.lyrics.lines;
    if lines.is_empty() {
        return false;
    }
    release(rail, now);
    rail.touch_y = Some(y);
    rail.touch = 0.0;
    rail.touch_direction = 0.0;
    move_anchor(&mut rail.scroll, lines, scene.time, 0, now);
    rail.scroll.input = Some(now);
    true
}
/// Vertical touch travel pages one line per 52px (`handleRailTouchMove`).
pub fn touch_move(rail: &mut Rail, scene: &Scene<'_>, y: f32, now: Instant) -> bool {
    let lines = &scene.lyrics.lines;
    let Some(last) = rail.touch_y else { return false };
    if lines.is_empty() {
        return false;
    }
    release(rail, now);
    let delta = last - y;
    rail.touch_y = Some(y);
    let direction = if delta == 0.0 { 0.0 } else { delta.signum() };
    if direction != 0.0 && rail.touch_direction != 0.0 && direction != rail.touch_direction {
        rail.touch = 0.0;
    }
    if direction != 0.0 {
        rail.touch_direction = direction;
    }
    rail.touch += delta;
    rail.scroll.input = Some(now);
    let steps = (rail.touch / TOUCH_STEP).trunc().clamp(-1.0, 1.0) as i64;
    if steps != 0 {
        rail.touch = 0.0;
        move_anchor(&mut rail.scroll, lines, scene.time, steps, now);
    }
    true
}
/// `handleRailTouchEnd`: travel stops, while the idle clock still releases the held anchor.
pub fn touch_end(rail: &mut Rail, now: Instant) -> bool {
    if rail.touch_y.take().is_none() {
        return false;
    }
    rail.touch = 0.0;
    rail.touch_direction = 0.0;
    rail.scroll.input = Some(now);
    true
}
/// When a held anchor lets go, if one is held.
pub fn release_due(rail: &Rail) -> Option<Instant> {
    rail.scroll.anchor.and(rail.scroll.input).map(|input| input + IDLE_RESET)
}
/// Lets the held anchor go once the wheel has been idle for 1.8s (`MONET_SCROLL_IDLE_RESET_MS`).
fn release(rail: &mut Rail, now: Instant) {
    let scroll = &mut rail.scroll;
    if let (Some(_), Some(input)) = (scroll.anchor, scroll.input)
        && now >= input + IDLE_RESET
    {
        scroll.anchor = None;
        scroll.wheel = 0.0;
        scroll.direction = 0.0;
    }
}
/// Whether the rail still moves on the wall clock and needs another frame.
pub fn settling(rail: &Rail, now: Instant) -> bool {
    rail.presence.animating(now)
}
/// The rail at `scene.time`, faded by the intro (`alpha`, `dy`).
pub fn draw(
    frame: &mut Frame,
    place: Place,
    scene: &Scene<'_>,
    layout: &Layout,
    rail: &mut Rail,
    alpha: f32,
    dy: f32,
    generation: u64,
) {
    let lines = &scene.lyrics.lines;
    if lines.is_empty() {
        rail.remount();
        if !scene.preview && scene.stage.is_none() {
            crate::hits::clear();
        }
        return;
    }
    rail.sync_generation(generation);
    let ctx = Ctx::new(scene, layout);
    let now = crate::clock::now();
    release(rail, now);
    let active = active_line(lines, scene.time);
    let manual = rail.scroll.anchor;
    let visuals_unsorted = match manual {
        Some(anchor) => {
            let target = rail.targets(&ctx, &manual_entries(lines, anchor, active));
            let keyed = keyed_targets(lines, target);
            rail.presence.sync(&keyed, true, None, now)
        }
        None => rail.visuals_live(&ctx, scene.time, now),
    };
    let mut visuals = visuals_unsorted;
    visuals.sort_by_key(|visual| visual.z);
    if alpha <= 0.0 {
        // The DOM rows exist and their clocks run while the poster intro fades in, but the old
        // interaction contract did not expose invisible hit boxes.
        rail.hits.clear();
        if !scene.preview && scene.stage.is_none() {
            crate::hits::publish_monet(&rail.hits, place);
        }
        return;
    }
    let box_ = Rectangle { y: layout.rail.y + dy, ..layout.rail };
    let fade = move |y: f32| {
        let at = (y - box_.y) / box_.height.max(1.0);
        if at <= 0.0 || at >= 1.0 {
            0.0
        } else if at < 0.11 {
            at / 0.11
        } else if at <= 0.88 {
            1.0
        } else {
            (1.0 - at) / 0.12
        }
    };
    let paint = Paint {
        place,
        scene,
        glow: layout.glow,
        mirrored: layout.mirrored,
        ctx: &ctx,
        rail: box_,
        fade: &fade,
        alpha,
        manual: manual.is_some(),
    };
    rail.hits.clear();
    for visual in &visuals {
        let measured = rail.measured(&ctx, visual.index, visual.status == Status::Active);
        let hit = clip_to(
            Rectangle { x: box_.x, y: box_.y + visual.y, width: box_.width, height: measured.height * visual.scale },
            box_,
        );
        if hit.height > 0.0 {
            rail.hits.push((visual.index, hit));
        }
        paint.line(frame, visual, &measured, None);
    }
    if !scene.preview && scene.stage.is_none() {
        crate::hits::publish_monet(&rail.hits, place);
    }
}
/// Lattice keeps three lines and fits a fixed lyric budget independently of the current sentence.
pub(super) fn draw_card(
    frame: &mut Frame,
    place: Place,
    scene: &Scene<'_>,
    rail: &mut Rail,
    size: folia_visualizer_core::core::Size,
    glows: &mut Vec<folia_render::glyphs::Sprite>,
) {
    let fingerprint = scene.typography.fingerprint();
    let px = match rail.card_font {
        Some((old_size, old_font, px)) if old_size == size && old_font == fingerprint => px,
        _ => {
            let px = card_font(scene.typography, size);
            rail.card_font = Some((size, fingerprint, px));
            px
        }
    };
    let padding = (px * 0.6).ceil();
    let ctx = Ctx {
        card: true,
        theme: scene.theme,
        keywords: scene.tuning.flag(super::tuning::manifest(), "keywordColoringEnabled"),
        typography: scene.typography,
        lines: &scene.lyrics.lines,
        lyric_px: px,
        translation_px: px * 0.5,
        inactive_scale: 0.72,
        width: (size.width - padding * 2.0).max(1.0),
        height: size.height,
    };
    let mut visuals = if scene.static_mode {
        // Static lattice cards do not mount the animated presence tree at all.
        rail.presence.reset();
        rail.visuals(&ctx, scene.time)
    } else {
        rail.visuals_live(&ctx, scene.time, crate::clock::now())
    };
    visuals.sort_by_key(|visual| visual.z);
    let fade = |y: f32| {
        let edge = (y / size.height.max(1.0)).min(1.0 - y / size.height.max(1.0));
        let t = (edge / 0.09).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    for mut visual in visuals {
        let measured = rail.measured(&ctx, visual.index, visual.status == Status::Active);
        if visual.status == Status::Active {
            visual.y -= card_scroll(&measured, scene.time, size.height - padding * 2.0);
        }
        if scene.static_mode {
            visual.blur = 0.0;
        }
        let paint = Paint {
            place,
            scene,
            glow: padding,
            mirrored: false,
            ctx: &ctx,
            rail: Rectangle::with_size(size),
            fade: &fade,
            alpha: 1.0,
            manual: false,
        };
        paint.line(frame, &visual, &measured, Some(glows));
    }
}
fn card_font(typography: crate::Typography, size: folia_visualizer_core::core::Size) -> f32 {
    let mut chosen = 24.0;
    let (mut low, mut high) = (24, 64);
    while low <= high {
        let px = (low + high) / 2;
        let font = px as f32;
        let main = text::shape("国Agyp", font, typography.font(SEMIBOLD));
        let main_height = text::ink(&main).iter().fold((0.0_f32, 0.0_f32), |(lo, hi), &(a, b)| (lo.min(a), hi.max(b)));
        let line = (font * 1.18).max(main_height.1 - main_height.0 + 2.0);
        let translated = !typography.hide_subtitle && typography.subtitle_mode != folia_core::SubtitleContentMode::None;
        let budget = line * (3.0 + 2.0 * 0.72)
            + font * 0.49 * 2.0
            + font * 1.2
            + if translated { font * 0.5 * 1.35 * 2.0 + font * 0.3 } else { 0.0 };
        if budget <= size.height && main.width * 3.0 <= size.width - font * 1.2 {
            chosen = font;
            low = px + 1;
        } else {
            high = px - 1;
        }
    }
    chosen
}
fn card_scroll(measured: &Measured, time: f64, room: f32) -> f32 {
    if measured.height <= room {
        return 0.0;
    }
    let token = measured.tokens.iter().rfind(|token| token.timing.is_some_and(|(start, _)| start <= time));
    let front = token.map_or(0.0, |token| {
        let progress =
            token.timing.map_or(0.0, |(start, end)| ((time - start) / (end - start).max(0.001)).clamp(0.0, 1.0) as f32);
        measured.shaped.x_at(token.start) + measured.shaped.span(token.start, token.end) * progress
    });
    let row = measured
        .rows
        .iter()
        .position(|row| measured.shaped.x_at(row.end) >= front)
        .unwrap_or_else(|| measured.rows.len().saturating_sub(1));
    (row as f32 * measured.line_height - room * 0.46 + measured.line_height / 2.0)
        .max(0.0)
        .min((measured.height - room).max(0.0))
}
/// One row of a line as drawn: its pen, where its bytes sit, the clip band and the colours.
#[derive(Clone, Copy)]
struct RowInk<'a> {
    pen: ink::Line<'a>,
    measured: &'a Measured,
    span: Span,
    to_x: &'a dyn Fn(usize) -> f32,
    band: Rectangle,
    base: Color,
    word: Color,
    opacity: f32,
}
fn keyword_ink(measured: &Measured, token: &Token, fallback: Color) -> Color {
    measured
        .keywords
        .iter()
        .find(|entry| entry.range.start < token.end && token.start < entry.range.end)
        .map_or(fallback, |entry| color(entry.color, fallback.a))
}
/// A line placed on the rail this frame.
#[derive(Clone, Copy)]
struct Placed<'a> {
    line: &'a Line,
    visual: &'a Visual,
    origin: Point,
    scale: f32,
    opacity: f32,
}
struct Paint<'a> {
    place: Place,
    scene: &'a Scene<'a>,
    glow: f32,
    mirrored: bool,
    ctx: &'a Ctx<'a>,
    rail: Rectangle,
    fade: Mask<'a>,
    alpha: f32,
    manual: bool,
}
impl Paint<'_> {
    fn line(
        &self,
        frame: &mut Frame,
        visual: &Visual,
        measured: &Measured,
        mut glows: Option<&mut Vec<folia_render::glyphs::Sprite>>,
    ) {
        let Some(line) = self.ctx.lines.get(visual.index) else { return };
        let scale = snap_scale(self.ctx.lyric_px, visual.scale);
        let opacity = visual.opacity * self.alpha;
        if opacity <= 0.002 {
            return;
        }
        let glow = self.glow;
        let width = (self.rail.width - glow * 2.0) * scale;
        let x = if self.mirrored { self.rail.x + self.rail.width - glow - width } else { self.rail.x + glow };
        let origin = Point::new(x, self.rail.y + visual.y);
        let theme = self.scene.theme;
        let active = visual.status == Status::Active;
        let placed = Placed { line, visual, origin, scale, opacity };
        if line.is_chorus && !self.ctx.card {
            self.chorus(frame, &placed, width, measured.height * scale);
        }
        let mut word = color(theme.primary, 0.98);
        if line.is_chorus {
            word = ink::mix(word, color(theme.accent, 1.0), 0.48);
        }
        let base = color(theme.primary, visual.base);
        let line_height = measured.line_height * scale;
        let px = self.ctx.lyric_px * scale;
        let content_bottom = origin.y + (measured.pad_top + measured.visible as f32 * measured.line_height) * scale;
        let fade_px = (self.ctx.lyric_px * 0.55).max(12.0) * scale;
        let clipped = !active && measured.clipped;
        let rail_fade = self.fade;
        let mask = move |y: f32| {
            let cut = if clipped { ((content_bottom - y) / fade_px).clamp(0.0, 1.0) } else { 1.0 };
            rail_fade(y) * cut
        };
        let bleed = glow * scale;
        let block = Rectangle {
            x: origin.x - bleed,
            y: origin.y - bleed,
            width: width + bleed * 2.0,
            height: if active { f32::INFINITY } else { measured.text_height * scale + bleed * 2.0 },
        };
        let block = clip_to(block, self.rail);
        let render_end = RenderHints::of(line).render_end;
        let still = self.manual && !active;
        for (row_index, row) in measured.rows.iter().take(measured.visible).enumerate() {
            let content = line.text.get(row.start..row.end).unwrap_or_default();
            let row_width = measured.shaped.x_at(row.end) - measured.shaped.x_at(row.start);
            let x = if self.mirrored { origin.x + width - row_width * scale } else { origin.x };
            let at = Point::new(x, origin.y + (measured.pad_top + row_index as f32 * measured.line_height) * scale);
            let pen = ink::Line { content, at, px, line_height, font: self.scene.typography.font(SEMIBOLD) };
            let band = clip_to(
                Rectangle { x: block.x, y: at.y - line_height * 0.3, width: block.width, height: line_height * 1.6 },
                block,
            );
            let row_x = measured.shaped.x_at(row.start);
            let to_x = |byte: usize| at.x + (measured.shaped.x_at(byte) - row_x) * scale;
            let ink_row = RowInk { pen, measured, span: *row, to_x: &to_x, band, base, word, opacity };
            if active && !self.ctx.card {
                let shadow = ink::blur_offsets(17.0 * scale, (0.0, 14.0 * scale));
                let tint = color(theme.background, ink::split_alpha(0.22 * opacity, shadow.len()));
                ink::masked_copies(frame, self.place, pen, tint, band, &mask, &shadow);
            }
            if !still && visual.status != Status::Waiting {
                if let Some(glows) = glows.as_deref_mut() {
                    self.glyph_glow(glows, &ink_row, line.is_chorus, render_end);
                } else {
                    self.glow(frame, &ink_row, line.is_chorus, render_end);
                }
            }
            let segments = self.segments(&ink_row, visual.status, still);
            let offsets = if visual.blur * scale >= 0.6 {
                ink::blur_offsets(visual.blur * scale, (0.0, 0.0))
            } else {
                vec![(0.0, 0.0)]
            };
            for (x0, x1, ink_color) in segments {
                let tint = Color { a: ink::split_alpha(ink_color.a * opacity, offsets.len()), ..ink_color };
                let clip = Rectangle { x: x0, width: (x1 - x0).max(0.0), ..band };
                ink::masked_copies(frame, self.place, pen, tint, clip, &mask, &offsets);
            }
            if active && !self.manual {
                self.sweep(frame, &ink_row, &mask);
            }
        }
        let mut top = measured.text_height * scale;
        for (index, track) in measured.tracks.iter().enumerate() {
            self.track(frame, &placed, track, top, index);
            top += track.height * scale;
        }
    }
    /// Colour runs of one row: passed words in the word colour, the rest in the base colour (`MonetTimedTokenSpan`).
    fn segments(&self, ink_row: &RowInk<'_>, status: Status, still: bool) -> Vec<(f32, f32, Color)> {
        let RowInk { measured, span: row, to_x, band, base, word, .. } = *ink_row;
        let time = self.scene.time;
        let mut runs: Vec<(f32, f32, Color)> = Vec::new();
        for token in measured.tokens.iter().filter(|token| token.end > row.start && token.start < row.end) {
            let word = keyword_ink(measured, token, word);
            let tint = match (token.timing, status) {
                (Some(_), _) if still => word,
                (Some(_), Status::Passed) => word,
                (Some((_, end)), Status::Active) if time > end => word,
                _ => base,
            };
            let x0 = to_x(token.start.max(row.start));
            let x1 = to_x(token.end.min(row.end));
            match runs.last_mut() {
                Some(last) if last.2 == tint => last.1 = x1,
                _ => runs.push((x0, x1, tint)),
            }
        }
        if let Some(first) = runs.first_mut() {
            first.0 = band.x;
        }
        if let Some(last) = runs.last_mut() {
            last.1 = band.x + band.width;
        }
        runs
    }
    fn glyph_glow(
        &self,
        sprites: &mut Vec<folia_render::glyphs::Sprite>,
        ink_row: &RowInk<'_>,
        chorus: bool,
        render_end: f64,
    ) {
        use folia_render::glyphs::{Mark, Sprite};
        let RowInk { pen, measured, span: row, to_x, word, opacity, band, .. } = *ink_row;
        if band.height <= 0.0 {
            return;
        }
        let scale = pen.px / self.ctx.lyric_px.max(1.0);
        let baseline = pen.at.y + pen.line_height / 2.0 + measured.shaped.baseline * scale;
        let axes = scale * self.place.scale;
        for token in measured.tokens.iter().filter(|token| token.end > row.start && token.start < row.end) {
            let Some((start, end)) = token.timing else { continue };
            let lit = motion::glow(self.scene.time, start, end, render_end);
            let tint = ink::mix(color(self.scene.theme.primary, 1.0), keyword_ink(measured, token, word), lit);
            let strength = ((tint.r.max(tint.g).max(tint.b) * 255.0 - 110.0) / 50.0).clamp(0.0, 1.0);
            let alpha = lit * opacity * if chorus { 1.0 } else { 0.88 } * strength * strength * (3.0 - 2.0 * strength);
            if alpha < 0.002 {
                continue;
            }
            for (glyph, ink) in measured
                .shaped
                .glyphs
                .iter()
                .zip(&measured.ink)
                .filter(|(g, _)| g.start >= token.start.max(row.start) && g.start < token.end.min(row.end))
            {
                if ink.0 >= ink.1 {
                    continue;
                }
                let alpha = alpha * (self.fade)(baseline + (ink.0 + ink.1) * 0.5 * scale);
                for reach in if chorus { [0.45, 0.9] } else { [0.28, 0.65] } {
                    sprites.push(Sprite {
                        mark: Mark::BlurredGlyph {
                            glyph: glyph.render,
                            size: self.ctx.lyric_px,
                            outline: 0.0,
                            max_scale: 2.0,
                            sigma: (self.ctx.lyric_px * reach).round(),
                        },
                        anchor: [
                            to_x(glyph.start) * self.place.scale + self.place.offset.x,
                            baseline * self.place.scale + self.place.offset.y,
                        ],
                        pen: [glyph.render.x - measured.shaped.x_at(glyph.start), glyph.render.y],
                        axes: [axes, 0.0, 0.0, axes],
                        color: [tint.r, tint.g, tint.b, alpha],
                    });
                }
            }
        }
    }
    /// The glow halo under sung words (`resolveMonetGlow`, two text-shadows of 0.28/0.65 em, 0.45/0.9 on a chorus).
    fn glow(&self, frame: &mut Frame, ink_row: &RowInk<'_>, chorus: bool, render_end: f64) {
        let RowInk { pen, measured, span: row, to_x, word, opacity, .. } = *ink_row;
        let time = self.scene.time;
        let scale = pen.px / self.ctx.lyric_px.max(1.0);
        let (near, far) = if chorus { (0.45, 0.9) } else { (0.28, 0.65) };
        let tint = Color { a: if chorus { 1.0 } else { 0.88 }, ..word };
        for token in measured.tokens.iter().filter(|token| token.end > row.start && token.start < row.end) {
            let Some((start, end)) = token.timing else { continue };
            let tint = keyword_ink(measured, token, tint);
            let lit = motion::glow(time, start, end, render_end) * opacity;
            if lit <= 0.01 {
                continue;
            }
            let (from, to) = (token.start.max(row.start), token.end.min(row.end));
            let (top, bottom) = measured
                .shaped
                .glyphs
                .iter()
                .zip(&measured.ink)
                .filter(|(glyph, _)| glyph.start >= from && glyph.start < to)
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(top, bottom), (_, ink)| {
                    (top.min(ink.0), bottom.max(ink.1))
                });
            if top >= bottom {
                continue;
            }
            let baseline = pen.at.y + pen.line_height / 2.0 + measured.shaped.baseline * scale;
            let (x0, x1) = (to_x(from), to_x(to));
            let ink_box =
                Rectangle { x: x0, y: baseline + top * scale, width: x1 - x0, height: (bottom - top) * scale };
            let fade = (self.fade)(ink_box.center_y());
            for reach in [near, far] {
                let radius = (self.ctx.lyric_px * reach).round() * scale;
                let halo = Color { a: tint.a * lit * GLYPH_INK * fade, ..tint };
                // Meshes cannot go through `Place::clip`: a draft's meshes land under the root frame's.
                ink::box_shadow(frame, ink_box, (pen.px * 0.12).min(ink_box.height / 2.0), 0.0, radius, halo);
            }
        }
    }
    /// The fill sweeping across the word being sung, with its soft front edge (`MonetWordSweep`).
    fn sweep(&self, frame: &mut Frame, ink_row: &RowInk<'_>, mask: Mask<'_>) {
        let RowInk { pen, measured, span: row, to_x, band, base, word, opacity } = *ink_row;
        let time = self.scene.time;
        let scale = pen.px / self.ctx.lyric_px.max(1.0);
        for token in measured.tokens.iter().filter(|token| token.end > row.start && token.start < row.end) {
            let Some((start, end)) = token.timing else { continue };
            let word = keyword_ink(measured, token, word);
            if time <= start || time >= end {
                continue;
            }
            let token_x = measured.shaped.x_at(token.start);
            let marks: Vec<f32> = token_marks(measured, token).into_iter().map(|x| x - token_x).collect();
            let full = marks.last().copied().unwrap_or(0.0);
            if full <= 0.0 {
                continue;
            }
            let fill = fill_width(time, start, end, &marks, &token.timings);
            let progress = (fill / full).clamp(0.0, 1.0);
            let soft = (self.ctx.lyric_px * 0.45).clamp(6.0, 16.0);
            let front = fill + soft * (fill / full).clamp(0.0, 1.0);
            let solid = (front - soft).max(0.0);
            let feather = (front - soft * 0.55).max(0.0);
            let tint = ink::mix(base, word, progress);
            let gradient = |x: f32| {
                let at = x / full;
                if at <= 0.68 { 1.0 - 0.08 * at / 0.68 } else { 0.92 - 0.2 * (at - 0.68) / 0.32 }
            };
            let token_left =
                to_x(token.start.max(row.start)) - (measured.shaped.x_at(token.start.max(row.start)) - token_x) * scale;
            let pieces = [
                (0.0, solid * 0.5, 1.0),
                (solid * 0.5, solid, 1.0),
                (solid, feather, 0.96),
                (feather, (feather + front) / 2.0, 0.6),
                ((feather + front) / 2.0, front, 0.22),
            ];
            for (from, to, strength) in pieces {
                if to <= from {
                    continue;
                }
                let x0 = token_left + from * scale;
                let x1 = token_left + to * scale;
                let clip = Rectangle { x: x0, width: x1 - x0, ..band };
                let clip = clip_to(
                    clip,
                    Rectangle {
                        x: to_x(token.start.max(row.start)),
                        width: to_x(token.end.min(row.end)) - to_x(token.start.max(row.start)),
                        ..band
                    },
                );
                let alpha = tint.a * opacity * strength * gradient((from + to) / 2.0);
                ink::masked(frame, self.place, pen, Color { a: alpha, ..tint }, clip, mask);
            }
        }
    }
    /// The translation row(s) under the active line, fading up 8px over 0.28s.
    fn track(&self, frame: &mut Frame, placed: &Placed<'_>, track: &Track, top: f32, index: usize) {
        let Placed { line, origin, scale, opacity, .. } = *placed;
        let since = self.scene.time - line.start - index as f64 * 0.04;
        let enter = if self.ctx.card { 1.0 } else { tween(0.0, 1.0, since, 0.28, SWAP) as f32 };
        let rise = 8.0 * (1.0 - enter) * scale;
        let theme = self.scene.theme;
        let tint = color(theme.primary, 0.68 * track.opacity * opacity * enter);
        let glow = self.glow * scale;
        let box_top = origin.y + top + rise;
        let bottom = box_top + track.height * scale;
        let fade_px = (track.px * 0.65).max(10.0) * scale;
        let clipped = track.clipped;
        let rail_fade = self.fade;
        let mask = move |y: f32| {
            let cut = if clipped { ((bottom - y) / fade_px).clamp(0.0, 1.0) } else { 1.0 };
            rail_fade(y) * cut
        };
        let region = clip_to(
            Rectangle {
                x: origin.x - glow,
                y: box_top,
                width: (self.rail.width - self.glow * 2.0) * scale + glow * 2.0,
                height: track.height * scale,
            },
            self.rail,
        );
        for (index, row) in track.rows.iter().enumerate() {
            let content = track.text.get(row.start..row.end).unwrap_or_default();
            let font = track.font;
            let x = if self.mirrored {
                self.rail.x + self.rail.width - self.glow - text::shape(content, track.px, font).width * scale
            } else {
                origin.x
            };
            let at = Point::new(x, box_top + (track.pad_top + index as f32 * track.line_height) * scale);
            let pen = ink::Line { content, at, px: track.px * scale, line_height: track.line_height * scale, font };
            ink::masked(frame, self.place, pen, tint, region, &mask);
        }
    }
    /// The accent ellipse behind an active chorus line, past the lines above and below.
    fn chorus(&self, frame: &mut Frame, placed: &Placed<'_>, width: f32, height: f32) {
        let Placed { line, visual, origin, opacity, .. } = *placed;
        let time = self.scene.time;
        let active = visual.status == Status::Active;
        let shown = if active {
            tween(0.0, 1.0, time - line.start, 0.45, Ease::OUT) as f32
        } else {
            tween(1.0, 0.0, time - RenderHints::of(line).render_end, 0.45, Ease::OUT) as f32
        };
        if shown <= 0.0 {
            return;
        }
        let grow = if active { 1.02 } else { 0.96 };
        let reach = 56.0 * visual.scale;
        let center = Point::new(origin.x + width / 2.0, origin.y + height / 2.0);
        let (w, h) = (width * grow, (height + reach * 2.0) * grow);
        let rect = Rectangle { x: center.x - w / 2.0, y: center.y - h / 2.0, width: w, height: h };
        let tint = color(self.scene.theme.accent, shown * opacity * (self.fade)(center.y));
        ink::radial(frame, rect, tint, &CHORUS);
    }
}
/// `resolveMonetFillWidth`: timed grapheme interpolation, with the proportional fallback for untimed glyphs.
fn fill_width(time: f64, start: f64, end: f64, offsets: &[f32], timings: &[GraphemeTiming]) -> f32 {
    let width = offsets.last().copied().unwrap_or(0.0);
    if time <= start {
        return 0.0;
    }
    if time >= end {
        return width;
    }
    let count = timings.len().min(offsets.len().saturating_sub(1));
    if count > 0 {
        for index in 0..count {
            let timing = timings[index];
            let timing_start = start.max(timing.start);
            let timing_end = timing_start.max(timing.end);
            if time < timing_start {
                return offsets[index];
            }
            if time <= timing_end {
                let progress = ((time - timing_start) / (timing_end - timing_start).max(0.001)) as f32;
                return offsets[index] + (offsets[index + 1] - offsets[index]) * progress;
            }
        }
        return offsets.get(count).copied().unwrap_or(width);
    }
    let at = ((time - start) / (end - start).max(0.001)).clamp(0.0, 1.0) as f32 * (offsets.len() - 1) as f32;
    let whole = at.floor() as usize;
    let low = offsets.get(whole).copied().unwrap_or(width);
    let high = offsets.get(whole + 1).copied().unwrap_or(width);
    low + (high - low) * (at - whole as f32)
}
/// Pen positions of the token's character boundaries, its start through its end.
fn token_marks(measured: &Measured, token: &Token) -> Vec<f32> {
    let mut marks: Vec<f32> = measured
        .shaped
        .glyphs
        .iter()
        .filter(|glyph| glyph.start >= token.start && glyph.start < token.end)
        .map(|glyph| glyph.x)
        .collect();
    marks.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    marks.push(measured.shaped.x_at(token.end));
    marks
}
fn clip_to(rect: Rectangle, bounds: Rectangle) -> Rectangle {
    let x0 = rect.x.max(bounds.x);
    let y0 = rect.y.max(bounds.y);
    let x1 = (rect.x + rect.width).min(bounds.x + bounds.width);
    let y1 = (rect.y + rect.height).min(bounds.y + bounds.height);
    Rectangle { x: x0, y: y0, width: (x1 - x0).max(0.0), height: (y1 - y0).max(0.0) }
}
/// Whether `at` is over the rail, where the wheel pages the lyrics.
pub fn over(layout: &Layout, at: Point) -> bool {
    layout.rail.contains(at)
}
/// The line drawn under `at` in the last frame, when a press there should play from it.
pub fn hit(rail: &Rail, at: Point) -> Option<usize> {
    rail.hits.iter().rev().find(|(_, rect)| rect.contains(at)).map(|(index, _)| *index)
}
/// The line boxes the rail lays out at `scene.time`, for tests and for callers that need the geometry without a draw.
pub fn boxes(scene: &Scene<'_>, layout: &Layout) -> Vec<(usize, Rectangle)> {
    let ctx = Ctx::new(scene, layout);
    let mut rail = Rail::default();
    let visuals = rail.visuals(&ctx, scene.time);
    visuals
        .iter()
        .filter_map(|visual| {
            let measured = rail.measured(&ctx, visual.index, visual.status == Status::Active);
            let hit = clip_to(
                Rectangle {
                    x: layout.rail.x,
                    y: layout.rail.y + visual.y,
                    width: layout.rail.width,
                    height: measured.height * visual.scale,
                },
                layout.rail,
            );
            (hit.height > 0.0).then_some((visual.index, hit))
        })
        .collect()
}
/// Drops a held manual anchor, so the rail returns to the playing position (`setManualScrollAnchorIndex(null)`).
pub fn end_manual(rail: &mut Rail) {
    rail.scroll.anchor = None;
    rail.scroll.wheel = 0.0;
    rail.scroll.direction = 0.0;
}
/// Scale with the font size snapped to a quarter pixel, so a spring reuses glyph sizes.
fn snap_scale(px: f32, scale: f32) -> f32 {
    if px <= 0.0 {
        return scale;
    }
    (px * scale * 4.0).round() / 4.0 / px
}
