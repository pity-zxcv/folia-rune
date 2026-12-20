//! Karaoke layout and sprite construction — pure CPU logic, no GPU handles.
//!
//! Semantics mirror the production karaoke rasterizer (`folia-ui/src/harmony.rs`),
//! which is the iced/Electron ground truth for Folia's lyric display:
//!
//! - **Wrapping**: lines shape with a width constraint (cosmic-text word wrap,
//!   the same engine `folia-render-text::Paragraph` pins bit-identical to iced)
//!   instead of clipping.
//! - **Sweep highlight**: the sung highlight is a horizontal wipe in reading
//!   order with a soft edge (`softness = (size × 1.35).clamp(18, 36)`), the
//!   unsung base at `base_alpha` (production 0.56) — evaluated per glyph rather
//!   than per pixel-slice, visually equivalent at normal glyph sizes.
//! - **Word colours**: timed words resolve per Electron `resolveWordColor`
//!   (harmony overlay 'exact' CJK mode), unmatched words fall back to the
//!   accent; untimed static text takes the base colour — the overlay's
//!   secondaryColor split.
//! - **Sublines**: one alternate subtitle (translation preferred, per
//!   `SubtitleContentMode`) under the main block, smaller, at 0.82 alpha.
//! - **Transitions**: enter = 0.3 s ease-out fade + 0.97→1.0 spring scale +
//!   12 px rise, exit = 0.2 s ease-out fade after the line ends — the harmony
//!   tween/spring curve parameters, copied verbatim from
//!   `folia-visualizer/src/anim.rs` (this crate must stay iced-free, and
//!   depending on the visualizer for two functions would pull every style).
//!
//! The timing model is the production one: [`folia_lyrics::grapheme_timeline`]
//! reproduces the Electron original's `buildLineGraphemeTimeline` bit for bit.
//! Syllable-level timing comes free when TTML syllable subspans are present;
//! line-level progression is the even-division fallback for untimed words.

use std::ops::Range;
use std::sync::PoisonError;

use folia_core::{CjkMatchMode, Line, Rgb, WordColor, resolve_word_color};
use folia_lyrics::{GraphemeTiming, grapheme_timeline, graphemes};
use folia_render_text::cosmic_text::{Buffer, Metrics, Shaping};
use folia_render_text::glyphs::{Mark, Shaped, Sprite};
use folia_render_text::{Font, font_system, to_attributes};

/// Colours and metrics of the karaoke text layer. `[f32; 4]` colors are
/// straight-alpha RGBA, matching the glyph shader's expectation. Defaults
/// follow production: unsung base alpha 0.56, subline alpha 0.82, 2 px gap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KaraokeStyle {
    /// Point size of the active line.
    pub size: f32,
    /// Point size of the upcoming-line preview.
    pub next_size: f32,
    /// Base text colour (production: theme secondary).
    pub color: [f32; 4],
    /// Colour of matched karaoke words without a custom word colour
    /// (production: theme accent).
    pub accent: [f32; 4],
    /// Alpha of the not-yet-sung base layer (production: 0.56).
    pub base_alpha: f32,
    /// Alpha scale applied to the upcoming-line preview.
    pub next_dim: f32,
    /// Point size of the translation subline.
    pub translation_size: f32,
    /// Point size of the romanization subline.
    pub romanization_size: f32,
    /// Alpha of the alternate subline (production: 0.82).
    pub subline_alpha: f32,
    /// Vertical gap between the main block and its subline (production: 2 px).
    pub subline_gap: f32,
    /// Wrap width as a fraction of the effect slot width.
    pub wrap_fraction: f32,
    /// Enter/exit transitions (fade, spring scale, rise) on line changes.
    pub transitions: bool,
}

impl Default for KaraokeStyle {
    fn default() -> Self {
        Self {
            size: 34.0,
            next_size: 22.0,
            color: [1.0, 1.0, 1.0, 1.0],
            accent: [1.0, 1.0, 1.0, 1.0],
            base_alpha: 0.56,
            next_dim: 0.4,
            translation_size: 20.0,
            romanization_size: 16.0,
            subline_alpha: 0.82,
            subline_gap: 2.0,
            wrap_fraction: 0.9,
            transitions: true,
        }
    }
}

// --- Animation curves: verbatim copies of folia-visualizer/src/anim.rs (see
// module docs) so the easing matches the production styles bit for bit.

fn ease_out_at(t: f64) -> f64 {
    // cubic-bezier(0.0, 0.0, 0.58, 1.0) — Ease::OUT.
    let t = t.clamp(0.0, 1.0);
    let (x1, y1, x2, y2) = (0.0, 0.0, 0.58, 1.0);
    let bezier = |a: f64, b: f64, s: f64| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..20 {
        let mid = (low + high) / 2.0;
        if bezier(x1, x2, mid) < t {
            low = mid;
        } else {
            high = mid;
        }
    }
    bezier(y1, y2, (low + high) / 2.0)
}

/// `folia_visualizer::tween` with `Ease::OUT`.
pub fn tween_out(from: f64, to: f64, elapsed: f64, duration: f64) -> f64 {
    if duration <= 0.0 || elapsed >= duration {
        return to;
    }
    from + (to - from) * ease_out_at(elapsed.max(0.0) / duration)
}

/// `folia_visualizer::spring` — released at rest from `from` towards `to`.
pub fn spring(from: f64, to: f64, elapsed: f64, stiffness: f64, damping: f64) -> f64 {
    let t = elapsed.max(0.0);
    let offset = from - to;
    let omega = stiffness.sqrt();
    let zeta = damping / (2.0 * omega);
    let decay = (-zeta * omega * t).exp();
    let displacement = if zeta < 1.0 {
        let omega_d = omega * (1.0 - zeta * zeta).sqrt();
        offset * decay * ((omega_d * t).cos() + zeta * omega / omega_d * (omega_d * t).sin())
    } else {
        offset * decay * (1.0 + omega * t)
    };
    to + displacement
}

/// Line-enter transition state at `age` seconds after the line start, per
/// production harmony: 0.3 s ease-out alpha, spring(0.97→1.0, 100, 10) scale,
/// 12 px rise with the alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineTransition {
    pub alpha: f32,
    pub scale: f32,
    pub rise: f32,
}

impl LineTransition {
    /// Transition state for a line at `position` seconds. `tail` is how long
    /// after `line.end` the exit fade runs (production: 0.2 s).
    pub fn at(line: &Line, position: f64, tail: f64) -> Self {
        let age = position - line.start;
        let mut alpha = tween_out(0.0, 1.0, age, 0.3);
        if position > line.end {
            alpha *= tween_out(1.0, 0.0, position - line.end, tail);
        }
        let scale = spring(0.97, 1.0, age.max(0.0), 100.0, 10.0);
        let rise = 12.0 * (1.0 - alpha);
        Self { alpha: alpha as f32, scale: scale as f32, rise: rise as f32 }
    }

    /// No transition (fully entered, unit scale).
    pub fn identity() -> Self {
        Self { alpha: 1.0, scale: 1.0, rise: 0.0 }
    }
}

/// How long after `line.end` the exit fade runs; the line stays visible for
/// this tail (production harmony uses a fixed 0.2 s).
pub const EXIT_TAIL: f64 = 0.2;

/// Shape `text` with a width constraint, multi-line when it wraps.
///
/// Returns the shaped run, the block height, the row count, and — parallel to
/// `shaped.glyphs` — each glyph's continuous reading-order x (row stride × row
/// + pen x), the coordinate the karaoke sweep moves through. Glyph `y` is
/// normalized so the block vertically centers where a single line would.
pub fn shape_block(text: &str, size: f32, font: Font, max_width: f32) -> (Shaped, f32, usize, Vec<f32>) {
    let mut fonts = font_system().write().unwrap_or_else(PoisonError::into_inner);
    let system = &mut *fonts;
    let line_height = size * 1.3;
    let mut buffer = Buffer::new(system, Metrics::new(size, line_height));
    let attrs = to_attributes(font);
    let mut shaped = Shaped::default();
    let mut view = buffer.borrow_with(system);
    let wrap = if max_width.is_finite() && max_width > 0.0 { Some(max_width) } else { None };
    view.set_size(wrap, None);
    view.set_text(text, &attrs, Shaping::Advanced, None);
    view.shape_until_scroll(false);

    // Collect runs first: the reading-order x needs the widest row as the
    // stride, and vertical centering needs the row count.
    struct Run {
        line_y: f32,
        w: f32,
        glyphs: Vec<folia_render_text::glyphs::ShapedGlyph>,
    }
    let mut runs: Vec<Run> = Vec::new();
    let mut rows: Vec<f32> = Vec::new();
    for run in view.layout_runs() {
        let row = match rows.iter().position(|&y| (y - run.line_y).abs() < 0.5) {
            Some(index) => index,
            None => {
                rows.push(run.line_y);
                rows.len() - 1
            }
        };
        let _ = row;
        runs.push(Run {
            line_y: run.line_y,
            w: run.line_w,
            glyphs: run
                .glyphs
                .iter()
                .map(|glyph| folia_render_text::glyphs::ShapedGlyph {
                    font: glyph.font_id,
                    id: glyph.glyph_id,
                    weight: glyph.font_weight.0,
                    flags: glyph.cache_key_flags,
                    cluster: glyph.start,
                    x: glyph.x + glyph.font_size * glyph.x_offset,
                    y: glyph.y - glyph.font_size * glyph.y_offset,
                })
                .collect(),
        });
    }
    rows.sort_by(f32::total_cmp);
    let row_count = rows.len().max(1);
    let stride = runs.iter().map(|run| run.w).fold(0.0_f32, f32::max).max(1.0);
    let top = rows.first().copied().unwrap_or(0.0);
    let shift = (row_count as f32 - 1.0) * line_height * 0.5;

    let mut gx = Vec::new();
    for run in &runs {
        let row = rows.iter().position(|&y| (y - run.line_y).abs() < 0.5).unwrap_or(0);
        shaped.width = shaped.width.max(run.w);
        for glyph in &run.glyphs {
            shaped.glyphs.push(folia_render_text::glyphs::ShapedGlyph {
                x: glyph.x,
                y: glyph.y + run.line_y - top - shift,
                ..*glyph
            });
            gx.push(glyph.x + row as f32 * stride);
        }
    }
    shaped.baseline = -line_height * 0.5;
    let height = row_count as f32 * line_height;
    (shaped, height, row_count, gx)
}

/// One lyric line shaped once and reused across frames: glyph positions plus
/// everything karaoke coloring needs. Shaping is the expensive part
/// (cosmic-text + rustybuzz); sweep evaluation is arithmetic.
#[derive(Debug)]
pub struct ShapedLine {
    /// Shaped glyphs of `line.text` at the style size, wrapped at the width
    /// the line was shaped with.
    pub shaped: Shaped,
    /// Total block height in logical pixels (one line × 1.3 × size per row).
    pub height: f32,
    /// Wrapped row count (1 when unwrapped).
    pub rows: usize,
    /// Byte ranges of the user-perceived characters, in order.
    pub graphemes: Vec<Range<usize>>,
    /// Per-grapheme sung interval in seconds, parallel to `graphemes`.
    pub timeline: Vec<GraphemeTiming>,
    /// Continuous reading-order x of each grapheme's leading boundary,
    /// parallel to `graphemes`; the sweep interpolates between these.
    pub boundaries: Vec<f32>,
    /// End boundary of the sweep: total continuous x span.
    pub span: f32,
    /// Per-glyph continuous reading-order x, parallel to `shaped.glyphs`.
    pub gx: Vec<f32>,
    /// Byte-range → RGB color overrides from the theme's word colors,
    /// resolved per timed word in text order (production harmony semantics).
    pub colors: Vec<(Range<usize>, [f32; 3])>,
    /// The size the line shaped at, for the sweep softness.
    pub size: f32,
}

impl ShapedLine {
    /// Shape `line.text` wrapped at `max_width` (`f32::INFINITY` disables
    /// wrapping) and build its karaoke metadata. `word_colors` is the theme's
    /// custom word-colour list; matched words colour by it, unmatched timed
    /// words take `accent` (production: every timed word is accent unless a
    /// custom colour wins).
    pub fn shape_line(line: &Line, size: f32, font: Font, max_width: f32, word_colors: &[WordColor], accent: [f32; 3]) -> Self {
        let (shaped, height, rows, gx) = shape_block(&line.text, size, font, max_width);
        let grapheme_ranges = graphemes(&line.text);
        let timeline = grapheme_timeline(line);

        // Grapheme leading boundaries in continuous reading-order x: the left
        // edge of the grapheme's first glyph. Glyphs are stored in visual
        // order; clusters inside one grapheme share its range.
        let mut boundaries = Vec::with_capacity(grapheme_ranges.len());
        for range in &grapheme_ranges {
            let x = shaped
                .glyphs
                .iter()
                .zip(&gx)
                .filter(|(glyph, _)| glyph.cluster >= range.start && glyph.cluster < range.end)
                .map(|(_, x)| *x)
                .fold(f32::INFINITY, f32::min);
            boundaries.push(if x.is_finite() { x } else { boundaries.last().copied().unwrap_or(0.0) });
        }
        let span = gx.iter().copied().fold(0.0_f32, f32::max) + size;

        // Word colours: timed words resolve per Electron `resolveWordColor`
        // in the harmony overlay's 'exact' CJK mode — punctuation inside the
        // lyric word is normalized away before comparison, and unmatched
        // words take the accent. Static (untimed) text takes no range here
        // and falls back to the base colour at sprite time, exactly like
        // Electron's secondaryColor static parts.
        let mut colors = Vec::new();
        let mut cursor = 0usize;
        let accent_rgb = Rgb { r: (accent[0] * 255.0).round() as u8, g: (accent[1] * 255.0).round() as u8, b: (accent[2] * 255.0).round() as u8 };
        for word in &line.words {
            let Some(at) = line.text[cursor..].find(&word.text) else { continue };
            let start = cursor + at;
            cursor = start + word.text.len();
            let rgb = resolve_word_color(&word.text, word_colors, accent_rgb, CjkMatchMode::Exact);
            colors.push((start..cursor, [rgb.r as f32 / 255.0, rgb.g as f32 / 255.0, rgb.b as f32 / 255.0]));
        }

        Self { shaped, height, rows, graphemes: grapheme_ranges, timeline, boundaries, span, gx, colors, size }
    }

    /// Horizontal sweep edge in continuous reading-order x at `position`
    /// seconds — the production `Line::fill`: interpolate between grapheme
    /// boundary offsets inside each grapheme's timed interval.
    pub fn fill_x(&self, line: &Line, position: f64) -> f32 {
        if position <= line.start {
            return 0.0;
        }
        let full = self.span;
        if position >= line.end {
            // Past the end the sweep is complete: push the edge a full
            // softness width beyond the last glyph so every glyph saturates
            // (production paints the region behind edge-softness at full alpha).
            return full + (self.size * 1.35).clamp(18.0, 36.0) + self.size * 0.5;
        }
        for (index, timing) in self.timeline.iter().enumerate() {
            let start = timing.start.max(line.start);
            let end = timing.end.max(start);
            let left = self.boundaries.get(index).copied().unwrap_or(full);
            let right = self.boundaries.get(index + 1).copied().unwrap_or(full);
            if position < start {
                return left;
            }
            if position <= end {
                return left + (right - left) * ((position - start) / (end - start).max(0.001)) as f32;
            }
        }
        full
    }

    /// Colour override for the glyph at byte offset `cluster`, if a timed
    /// word covering it was colour-resolved.
    fn word_color(&self, cluster: usize) -> Option<[f32; 3]> {
        self.colors.iter().find(|(range, _)| cluster >= range.start && cluster < range.end).map(|(_, rgb)| *rgb)
    }

    /// Append this line's sprites, horizontally centered at `center` (frame
    /// logical pixels), with the karaoke sweep evaluated at `position`
    /// seconds. `transition` carries the enter/exit fade, spring scale and
    /// rise; `dim` additionally scales every alpha (slot opacity, preview).
    /// `highlight` off renders the line uniformly dimmed (upcoming preview).
    pub fn sprites(
        &self,
        sprites: &mut Vec<Sprite>,
        line: &Line,
        center: [f32; 2],
        style: &KaraokeStyle,
        position: f64,
        transition: LineTransition,
        dim: f32,
        highlight: bool,
    ) {
        let alpha_scale = transition.alpha * dim;
        if alpha_scale <= 0.0 {
            return;
        }
        let edge = if highlight { self.fill_x(line, position) } else { 0.0 };
        let softness = (self.size * 1.35).clamp(18.0, 36.0) * transition.scale;
        let base = style.base_alpha;
        let scale = transition.scale;
        let anchor = [center[0], center[1] + transition.rise];
        for (glyph, gx) in self.shaped.glyphs.iter().zip(&self.gx) {
            // Sweep mask, production paint_slice logic at glyph granularity:
            // inside the softness zone the alpha ramps 0→0.86, then climbs to
            // 1.0 over the next octave of the softness width.
            let mask = if !highlight {
                0.0
            } else {
                let distance = edge - gx - self.size * 0.25;
                if distance <= 0.0 {
                    0.0
                } else if distance < softness * 0.5 {
                    distance / (softness * 0.5) * 0.86
                } else {
                    (0.86 + (distance / softness - 0.5) * 0.28).min(1.0)
                }
            };
            // Base layer at base_alpha everywhere with the sweep composited
            // over it (same-colour paint-over).
            let alpha = (base + mask * (1.0 - base)) * alpha_scale;
            let rgb = self.word_color(glyph.cluster).unwrap_or([style.color[0], style.color[1], style.color[2]]);
            sprites.push(Sprite {
                mark: Mark::Glyph { glyph: *glyph, size: self.size, outline: 0.0, max_scale: 4.0 },
                anchor,
                pen: [glyph.x - self.shaped.width * 0.5, glyph.y + self.size * 1.3 * 0.5],
                axes: [scale, 0.0, 0.0, scale],
                color: [rgb[0], rgb[1], rgb[2], alpha],
            });
        }
    }
}

/// Which line is live at `position` seconds: the line containing it (plus the
/// exit tail, so the fade-out is visible), or — in an instrumental gap — the
/// next upcoming line, so lyrics pre-appear before their first syllable.
pub fn active_index(lines: &[Line], position: f64) -> Option<usize> {
    if let Some(index) = lines.iter().position(|line| position >= line.start && position <= line.end + EXIT_TAIL) {
        return Some(index);
    }
    lines.iter().position(|line| line.start > position)
}
