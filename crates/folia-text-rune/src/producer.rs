//! [`KaraokeProducer`]: the shell compositor boundary for lyric/karaoke text.
//!
//! Mirrors the visualizer bridge's structure (`folia-visualizer-rune`): the
//! producer encodes nothing of its own in `prepare` — the glyph atlas upload
//! is a queue write, not a pass — and draws inside rune's own pass in
//! `draw_effect`, scissored to the effect slot. All GPU state is keyed by
//! [`DeviceKey`](rune::compose::DeviceKey) and dropped in `release_gpu`.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};

use folia_core::{Line, SubtitleContentMode, WordColor};
use folia_render_text::font_system;
use folia_render_text::glyphs::Glyphs;
use folia_shell_rune::compositor::VisualProducer;
use folia_shell_rune::shared::ShellShared;
use rune::compose::Frame;
use rune::render::EffectSite;

use crate::karaoke::{EXIT_TAIL, KaraokeStyle, LineTransition, ShapedLine, shape_block};

/// Effect-slot mark the example/tests use; apps pick their own.
pub const MARK_KARAOKE: u32 = 2;

/// How far below the stage's top the harmony overlay sits — upstream
/// `HARMONY_TOP_PX` in VisualizerHarmonyOverlay.tsx.
pub const HARMONY_TOP_PX: f32 = 76.0;

/// What the producer needs from app state, once per frame. Lines are the
/// production `folia_core::Line` model (word/syllable timings included);
/// position is playback time in seconds, the same clock the player drives.
pub trait KaraokeState: Send + 'static {
    /// The lyric document's lines, in order.
    fn karaoke_lines(&self) -> &[Line];
    /// Playback position in seconds.
    fn karaoke_position(&self) -> f64;
    /// Colors and metrics; the default impl returns [`KaraokeStyle::default`].
    fn karaoke_style(&self) -> KaraokeStyle {
        KaraokeStyle::default()
    }
    /// Typeface the lines shape in; defaults to the platform UI font.
    fn karaoke_font(&self) -> folia_render_text::Font {
        folia_render_text::Font::DEFAULT
    }
    /// The theme's custom word colours (`wordColorRanges` in the Electron
    /// original); empty means every timed word uses the style accent.
    fn karaoke_word_colors(&self) -> &[WordColor] {
        &[]
    }
    /// Which alternate subline to show under the lyrics. Production
    /// (`SubtitleSettings::content_mode`) prefers translation in `Both`.
    fn karaoke_subtitle_mode(&self) -> SubtitleContentMode {
        SubtitleContentMode::Both
    }
    /// Upstream `subtitleFontScale` — multiplies every harmony/subtitle
    /// clamp size. Default 1.0.
    fn karaoke_subtitle_font_scale(&self) -> f32 {
        1.0
    }
    /// Upstream `showHarmonySubtitle` — the top harmony overlay's master
    /// switch. Default on.
    fn karaoke_show_harmony(&self) -> bool {
        true
    }
    /// Upstream `hideTranslationSubtitle` — drops the alternate row under
    /// each harmony vocal. Default off.
    fn karaoke_hide_translation(&self) -> bool {
        false
    }
    /// The bottom subtitle overlay's row layout, upstream
    /// `subtitleOverlayLayout` — e.g. "translation" (the default) or
    /// "current+translation", with an optional "|only" suffix.
    fn karaoke_subtitle_layout(&self) -> &str {
        "translation"
    }
    /// Upstream `subtitleOverlayOpacity` — the whole-overlay opacity,
    /// default 0.6.
    fn karaoke_subtitle_opacity(&self) -> f32 {
        0.6
    }
    /// The subtitle overlay's bottom distance in logical pixels — upstream
    /// resolves it from the bottom-bar baseline (32 + presence * 80 desktop,
    /// compact 16 + 72); the host passes the live value. Default 112, the
    /// resting desktop position with the control bar present.
    fn karaoke_subtitle_bottom_px(&self) -> f32 {
        112.0
    }
    /// Upstream `showText` master switch for lyric text. Default on.
    fn karaoke_show_text(&self) -> bool {
        true
    }
}

/// GPU objects for one device generation.
struct GpuText {
    key: u64,
    format: rune::wgpu::TextureFormat,
    glyphs: Glyphs,
}

/// Lyric/karaoke overlay producer: shapes the active line (plus the upcoming
/// line as a dimmed preview, plus the alternate subline) through
/// `folia-render-text`, sweeps the sung highlight by playback position, and
/// draws into the `El::effect` slot tagged `mark`.
pub struct KaraokeProducer {
    mark: u32,
    gpu: Option<GpuText>,
    /// Shaped-line cache keyed by content+size+font+width+word-colours hash.
    /// Lyric lines are shaped once per song and reused for every frame they
    /// are visible.
    cache: HashMap<u64, Arc<ShapedLine>>,
    count: u32,
    animating: AtomicBool,
    surface: std::sync::Arc<folia_shell_rune::warp::SurfaceShared>,
}

impl KaraokeProducer {
    /// A producer drawing into slots tagged `mark`.
    pub fn new(mark: u32) -> Self {
        Self::with_surface(mark, std::sync::Arc::new(folia_shell_rune::warp::SurfaceShared::default()))
    }

    /// The production constructor: the surface channel the cinema publishes.
    /// The harmony/subtitle overlay draws glyphs directly in the UI pass — a
    /// projective warp needs per-vertex homogeneous interpolation in the glyph
    /// pipeline, which is the documented deferred piece; until it lands the
    /// overlay hides while the scene is active (upstream places it inside the
    /// warped surface), which is the honest degradation over painting it
    /// unwarped across the hall. The main lyric text is unaffected: the
    /// visualizer styles render it inside their own warped layer.
    pub fn with_surface(mark: u32, surface: std::sync::Arc<folia_shell_rune::warp::SurfaceShared>) -> Self {
        Self { mark, gpu: None, cache: HashMap::new(), count: 0, animating: AtomicBool::new(false), surface }
    }

    fn shaped(
        &mut self,
        line: &Line,
        size: f32,
        font: folia_render_text::Font,
        max_width: f32,
        word_colors: &[WordColor],
        accent: [f32; 3],
    ) -> Arc<ShapedLine> {
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        line.text.hash(&mut hasher);
        for word in &line.words {
            word.text.hash(&mut hasher);
            word.start.to_bits().hash(&mut hasher);
            word.end.to_bits().hash(&mut hasher);
        }
        line.start.to_bits().hash(&mut hasher);
        line.end.to_bits().hash(&mut hasher);
        size.to_bits().hash(&mut hasher);
        max_width.to_bits().hash(&mut hasher);
        format!("{font:?}").hash(&mut hasher);
        for entry in word_colors {
            entry.word.hash(&mut hasher);
            entry.color.hash(&mut hasher);
        }
        let key = hasher.finish();
        if let Some(hit) = self.cache.get(&key) {
            return hit.clone();
        }
        let shaped = Arc::new(ShapedLine::shape_line(line, size, font, max_width, word_colors, accent));
        // A song has hundreds of lines at most; bound the cache regardless so
        // a streaming/playlist source cannot grow it without limit.
        if self.cache.len() > 512 {
            self.cache.clear();
        }
        self.cache.insert(key, shaped.clone());
        shaped
    }
}

/// Pick the alternate subline text for a line, production
/// `Line::alternate(mode)` semantics: `Both` prefers translation.
fn alternate<'a>(line: &'a Line, mode: SubtitleContentMode) -> Option<&'a str> {
    match mode {
        SubtitleContentMode::None => None,
        SubtitleContentMode::Translation | SubtitleContentMode::Both => line.alternate_text("translation"),
        SubtitleContentMode::Romanization => line.alternate_text("romanization"),
    }
}

impl<S: KaraokeState> VisualProducer<S> for KaraokeProducer {
    fn prepare(&mut self, f: &mut Frame<'_, S>, _shared: &Arc<ShellShared>) {
        self.count = 0;
        // Cinema active: the overlay is part of the warped surface upstream;
        // hidden here until the glyph pipeline warps (see with_surface).
        if self.surface.active() {
            self.animating.store(false, Ordering::Release);
            return;
        }
        let mut sprites = Vec::new();
        let Some(slot) = f.effect_slot(self.mark).map(|slot| (slot.rect, slot.scale, slot.opacity)) else {
            self.animating.store(false, Ordering::Release);
            return;
        };
        let (rect, scale, opacity) = slot;
        if rect[2] < 1.0 || rect[3] < 1.0 || opacity <= 0.0 || scale <= 0.0 {
            self.animating.store(false, Ordering::Release);
            return;
        }

        // Copy everything the frame needs out of state up front: the state's
        // borrow of `f.rt` must end before the encoder-side fields are used.
        let (position, style, font, word_colors, mode, font_scale, show_harmony, hide_translation, vocals, subtitle) = {
            let state = &f.rt.state;
            let lines = state.karaoke_lines();
            let position = state.karaoke_position();
            let vocals = collect_harmony_vocals(lines, position);
            let subtitle = state.karaoke_show_text().then(|| {
                resolve_subtitle_content(
                    lines,
                    position,
                    state.karaoke_subtitle_layout(),
                    state.karaoke_hide_translation(),
                )
                .map(|content| {
                    (
                        content,
                        state.karaoke_subtitle_opacity(),
                        state.karaoke_subtitle_bottom_px(),
                    )
                })
            });
            let subtitle = subtitle.flatten();
            (
                position,
                state.karaoke_style(),
                state.karaoke_font(),
                state.karaoke_word_colors().to_vec(),
                state.karaoke_subtitle_mode(),
                state.karaoke_subtitle_font_scale(),
                state.karaoke_show_harmony(),
                state.karaoke_hide_translation(),
                vocals,
                subtitle,
            )
        };

        if (vocals.is_empty() || !show_harmony) && subtitle.is_none() {
            self.animating.store(false, Ordering::Release);
            return;
        }

        // Layout in frame logical pixels: the slot rect is device pixels, the
        // glyph shader converts logical positions to clip space against the
        // logical frame size.
        let frame_logical = [f.size.0 as f32 / scale, f.size.1 as f32 / scale];
        let origin = [rect[0] / scale, rect[1] / scale];
        let slot_size = [rect[2] / scale, rect[3] / scale];
        let accent = [style.accent[0], style.accent[1], style.accent[2]];

        // Upstream harmony overlay metrics (VisualizerHarmonyOverlay.tsx):
        // the overlay sits `top: 76px` in the stage, horizontally padded by
        // px-5 (20 px each side), rows capped at max-w-4xl (896 px), stacked
        // with gap-1.5 (6 px). Font is the clamp: 0.95rem/1.8vw/1.3rem scaled
        // by subtitleFontScale (1 rem = 16 px; vw measured on the frame).
        let (harmony_size, alternate_size) = harmony_clamp_sizes(frame_logical[0], font_scale);
        let wrap_width = (slot_size[0] - 40.0).min(896.0).max(1.0);
        let center_x = origin[0] + slot_size[0] * 0.5;
        // The harmony text's own size drives the sweep softness upstream —
        // clone the style with the clamp size in place.
        let mut harmony_style = style.clone();
        harmony_style.size = harmony_size;

        let mut cursor_y = origin[1] + HARMONY_TOP_PX;
        for vocal in vocals.iter().filter(|_| show_harmony) {
            let shaped = self.shaped(vocal, harmony_size, font, wrap_width, &word_colors, accent);
            let transition = if style.transitions { LineTransition::at(vocal, position, EXIT_TAIL) } else { LineTransition::identity() };
            let center = [center_x, cursor_y + shaped.height * 0.5];
            shaped.sprites(&mut sprites, vocal, center, &harmony_style, position, transition, opacity, true);
            let mut bottom = cursor_y + shaped.height;

            // The alternate row (translation preferred) directly under the
            // vocal: mt-0.5 (2 px), alpha 0.82, secondary colour, the small
            // clamp size — upstream `resolveHarmonyAlternateText` under the
            // 'both' option collapses to translation, as here.
            if !hide_translation {
                if let Some(text) = alternate(vocal, mode) {
                    let (alt_shaped, alt_height, _, _) = shape_block(text, alternate_size, font, wrap_width);
                    let alpha = transition.alpha * opacity * style.subline_alpha;
                    if alpha > 0.0 {
                        let alt_center = [center_x, bottom + 2.0 + alt_height * 0.5 + transition.rise];
                        for glyph in &alt_shaped.glyphs {
                            sprites.push(folia_render_text::glyphs::Sprite {
                                mark: folia_render_text::glyphs::Mark::Glyph { glyph: *glyph, size: alternate_size, outline: 0.0, max_scale: 4.0 },
                                anchor: alt_center,
                                pen: [glyph.x - alt_shaped.width * 0.5, glyph.y + alternate_size * 1.3 * 0.5],
                                axes: [transition.scale, 0.0, 0.0, transition.scale],
                                color: [style.color[0], style.color[1], style.color[2], alpha],
                            });
                        }
                    }
                    bottom += 2.0 + alt_height;
                }
            }
            cursor_y = bottom + 6.0;
        }

        // --- Bottom subtitle overlay (upstream VisualizerSubtitleOverlay) ---
        // Rows stack bottom-up above the bottom-bar baseline; the canonical
        // font sizes are resolveSubtitleFontSizes' clamps, further scaled by
        // subtitleFontScale exactly as the overlay's scaleFontSize does.
        if let Some((content, overlay_opacity, bottom_px)) = &subtitle {
            let translation_size = (18.0 * font_scale)
                .max(frame_logical[0] * 0.026 * font_scale)
                .min(20.0 * font_scale);
            let upcoming_size = (14.0 * font_scale)
                .max(frame_logical[0] * 0.02 * font_scale)
                .min(16.0 * font_scale);
            let wrap = (slot_size[0] - 32.0).min(896.0).max(1.0);
            let center_x = origin[0] + slot_size[0] * 0.5;
            let slot_bottom = origin[1] + slot_size[1];

            // Per-line enter: 0.3 s ease-out alpha plus a 10 px rise — the
            // stand-in for framer's re-key transition, documented in the
            // audit; the whole-overlay mount transition (0.24 s, y 20) is
            // folded into the same curve.
            let age = (position - content.base_start).max(0.0);
            let enter_alpha = crate::karaoke::tween_out(0.0, 1.0, age, 0.3) as f32;
            let rise = 10.0 * (1.0 - enter_alpha);

            // Measure the stack first: rows sit on one baseline anchored
            // `bottom_px` above the slot bottom.
            struct RowSpec {
                shaped: folia_render_text::glyphs::Shaped,
                width: f32,
                height: f32,
                size: f32,
                alpha_factor: f32,
                margin_top: f32,
            }
            let mut specs = Vec::new();
            if !content.rows.is_empty() {
                for (index, row) in content.rows.iter().enumerate() {
                    let secondary = index > 0;
                    let size = translation_size * if secondary { 0.88 } else { 1.0 };
                    // 'next' rows stay on one line (truncate upstream — here
                    // the slot scissor clips instead, documented); the rest
                    // wrap within the 896 px cap.
                    let width_cap = if row.is_next { f32::INFINITY } else { wrap };
                    let (shaped, height, _, _) = shape_block(&row.text, size, font, width_cap);
                    specs.push(RowSpec {
                        width: shaped.width,
                        shaped,
                        height,
                        size,
                        alpha_factor: if secondary { 0.82 } else { 1.0 },
                        margin_top: if secondary { size * 0.25 } else { 0.0 },
                    });
                }
            } else {
                for text in &content.upcoming {
                    let (shaped, height, _, _) = shape_block(text, upcoming_size, font, f32::INFINITY);
                    specs.push(RowSpec {
                        width: shaped.width,
                        shaped,
                        height,
                        size: upcoming_size,
                        alpha_factor: 1.0,
                        margin_top: if specs.is_empty() { 0.0 } else { 8.0 },
                    });
                }
            }

            let total_height: f32 = specs.iter().map(|spec| spec.height + spec.margin_top).sum();
            let mut top = slot_bottom - bottom_px - total_height;
            for spec in &specs {
                let alpha = enter_alpha * opacity * overlay_opacity * spec.alpha_factor;
                if alpha > 0.0 {
                    let center = [center_x, top + spec.margin_top + spec.height * 0.5 + rise];
                    for glyph in &spec.shaped.glyphs {
                        sprites.push(folia_render_text::glyphs::Sprite {
                            mark: folia_render_text::glyphs::Mark::Glyph { glyph: *glyph, size: spec.size, outline: 0.0, max_scale: 4.0 },
                            anchor: center,
                            pen: [glyph.x - spec.width * 0.5, glyph.y + spec.size * 1.3 * 0.5],
                            axes: [1.0, 0.0, 0.0, 1.0],
                            color: [style.color[0], style.color[1], style.color[2], alpha],
                        });
                    }
                }
                top += spec.margin_top + spec.height;
            }
        }

        if sprites.is_empty() {
            self.animating.store(false, Ordering::Release);
            return;
        }

        // GPU objects, keyed by device generation like the visualizer bridge.
        let key = f.device_key().as_u64();
        let format = f.format;
        let rebuild = match &self.gpu {
            Some(gpu) => gpu.key != key || gpu.format != format,
            None => true,
        };
        if rebuild {
            self.gpu = Some(GpuText { key, format, glyphs: Glyphs::new(f.device, format, 1024, Vec::new()) });
        }
        let Some(gpu) = self.gpu.as_mut() else { return };

        let mut system = font_system().write().unwrap_or_else(PoisonError::into_inner);
        gpu.glyphs.prepare(&mut system, f.device, f.queue, &sprites, frame_logical, scale);
        drop(system);
        self.count = sprites.len() as u32;

        // The layer changes while any vocal is entering, sung or fading out;
        // outside that the frame is static and the occlusion gate may stop
        // repainting.
        let harmony_live = vocals.iter().any(|vocal| position >= vocal.start - 0.3 && position <= vocal.end + EXIT_TAIL);
        // Line-boundary crossings are invisible without a repaint, so the
        // layer stays live while shown — the visualizer beneath animates
        // through playback regardless.
        let subtitle_live = subtitle.is_some();
        self.animating.store(harmony_live || subtitle_live, Ordering::Release);
    }

    fn draw_effect(&mut self, pass: &mut rune::wgpu::RenderPass<'_>, site: &EffectSite<'_>, _device: &rune::wgpu::Device) {
        if site.mark != self.mark || self.count == 0 {
            return;
        }
        let Some(gpu) = self.gpu.as_mut() else { return };
        pass.set_scissor_rect(site.scissor[0], site.scissor[1], site.scissor[2], site.scissor[3]);
        gpu.glyphs.draw(pass, 0..self.count);
    }

    fn animating(&self) -> bool {
        self.animating.load(Ordering::Acquire)
    }

    fn release_gpu(&mut self) {
        if let Some(mut gpu) = self.gpu.take() {
            gpu.glyphs.release();
        }
    }
}


/// One row of the bottom subtitle overlay: owned text plus whether it is a
/// 'next'-line row (single-line truncated upstream).
#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleRow {
    pub text: String,
    pub is_next: bool,
}

/// The resolved bottom-subtitle content for one frame — upstream
/// `resolveVisualizerSubtitleOverlayContent` with owned strings.
#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleContent {
    pub rows: Vec<SubtitleRow>,
    /// The coming-lines preview, shown instead when the rows have nothing
    /// for this line and the layout previews upcoming lyrics.
    pub upcoming: Vec<String>,
    /// Start time of the line the rows belong to — drives the enter
    /// transition, upstream re-keys the content on it.
    pub base_start: f64,
}

/// Upstream: a string is only shown if it contains at least one letter or
/// digit of any script — marker/separator lines never reach the subtitle.
fn has_readable_text(text: &str) -> bool {
    text.chars().any(|c| c.is_alphanumeric())
}

/// The index of the line containing `position` — the port of upstream's
/// currentLineIndex semantics as the harmony filter applies them.
fn current_line_index(lines: &[Line], position: f64) -> Option<usize> {
    lines.iter().position(|line| position >= line.start && position <= line.end)
}

/// Upstream `getRecentCompletedLine`: only when nothing is active, the last
/// line whose end is behind the position — keeps the translation up through
/// small instrumental gaps.
fn recent_completed_line(lines: &[Line], position: f64) -> Option<usize> {
    lines.iter().enumerate().rev().find(|(_, line)| position > line.end).map(|(index, _)| index)
}

/// Resolve the bottom subtitle overlay's content — the faithful port of
/// upstream `resolveVisualizerSubtitleOverlayContent` plus the runtime.ts
/// line picking (active line, recent completed in gaps, two next lines).
///
/// `layout` is the stored `subtitleOverlayLayout` ("translation",
/// "current+translation", ..., with an optional "|only" suffix); anything
/// unparseable falls back to the default single translation row, as the
/// upstream parser's null does at read time.
pub fn resolve_subtitle_content(
    lines: &[Line],
    position: f64,
    layout: &str,
    hide_translation: bool,
) -> Option<SubtitleContent> {
    if hide_translation {
        return None;
    }
    let previews_upcoming = !layout.ends_with("|only");
    let rows_spec = layout.strip_suffix("|only").unwrap_or(layout);
    // Validate like upstream's parseRowsLayout: first row current/
    // translation/romanization, follows next/translation/romanization, at
    // most three rows — anything else reads as the default.
    let parts: Vec<&str> = rows_spec.split('+').collect();
    let valid = !parts.is_empty()
        && parts.len() <= 3
        && matches!(parts[0], "current" | "translation" | "romanization")
        && parts[1..].iter().all(|part| matches!(*part, "next" | "translation" | "romanization"));
    let sources: Vec<&str> = if valid { parts } else { vec!["translation"] };

    let active = current_line_index(lines, position);
    let recent = if active.is_none() { recent_completed_line(lines, position) } else { None };
    let base_index = active.or(recent)?;
    let base = &lines[base_index];

    // Upstream getSubtitleNextLines: two lines after the base line, marker
    // rows filtered out of the preview.
    let preview: Vec<&Line> = lines[base_index + 1..]
        .iter()
        .filter(|line| has_readable_text(line.text.trim()))
        .take(2)
        .collect();

    let mut rows: Vec<SubtitleRow> = Vec::new();
    let mut next_index = 0usize;
    for source in &sources {
        match *source {
            "next" => {
                next_index += 1;
                if let Some(line) = preview.get(next_index - 1) {
                    rows.push(SubtitleRow { text: line.text.clone(), is_next: true });
                }
            }
            "current" => {
                let text = base.text.trim();
                if has_readable_text(text) {
                    rows.push(SubtitleRow { text: text.to_owned(), is_next: false });
                }
            }
            role => {
                if let Some(text) = base.alternate_text(role) {
                    if has_readable_text(text) && !rows.iter().any(|row| !row.is_next && row.text == text) {
                        rows.push(SubtitleRow { text: text.to_owned(), is_next: false });
                    }
                }
            }
        }
    }
    // With none of the line's own rows to show, the coming lines do not take
    // their place: the layout then has nothing for this line.
    if rows.iter().all(|row| row.is_next) {
        rows.clear();
    }

    let upcoming = if rows.is_empty() && active.is_some() && previews_upcoming {
        preview.iter().map(|line| line.text.clone()).collect()
    } else {
        Vec::new()
    };

    if rows.is_empty() && upcoming.is_empty() {
        return None;
    }
    Some(SubtitleContent { rows, upcoming, base_start: base.start })
}

/// Upstream `getLyricsBackgroundVocals` + the harmony snapshot filter: every
/// line's background vocals flattened into line-shaped entries, sorted by
/// (start, end), kept while the position is inside them. The exit tail keeps
/// a vocal mounted through its 0.2 s fade exactly as AnimatePresence does
/// upstream.
pub fn collect_harmony_vocals(lines: &[Line], position: f64) -> Vec<Line> {
    let mut vocals: Vec<Line> = lines
        .iter()
        .flat_map(|line| line.background_vocals.iter())
        .filter(|vocal| {
            !vocal.text.trim().is_empty()
                && position >= vocal.start
                && position <= vocal.end + EXIT_TAIL
        })
        .map(|vocal| Line {
            words: vocal.words.clone(),
            start: vocal.start,
            end: vocal.end,
            text: vocal.text.clone(),
            translation: vocal.translation.clone(),
            romanization: vocal.romanization.clone(),
            alternate_texts: vocal.alternate_texts.clone(),
            ..Line::default()
        })
        .collect();
    vocals.sort_by(|left, right| {
        left.start
            .partial_cmp(&right.start)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(left.end.partial_cmp(&right.end).unwrap_or(std::cmp::Ordering::Equal))
    });
    vocals
}

/// The harmony overlay's clamp font sizes, upstream
/// VisualizerHarmonyOverlay.tsx: main text `clamp(0.95rem, 1.8vw, 1.3rem)`
/// and the alternate row `clamp(0.72rem, 1.2vw, 0.9rem)`, each scaled by
/// `subtitleFontScale` (1 rem = 16 px; vw on the frame width in logical px).
pub fn harmony_clamp_sizes(frame_width: f32, font_scale: f32) -> (f32, f32) {
    let harmony = (15.2 * font_scale)
        .max(frame_width * 0.018 * font_scale)
        .min(20.8 * font_scale);
    let alternate = (11.52 * font_scale)
        .max(frame_width * 0.012 * font_scale)
        .min(14.4 * font_scale);
    (harmony, alternate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::BackgroundVocal;

    fn line_with_vocal(vocal: BackgroundVocal) -> Line {
        Line { background_vocals: vec![vocal], ..Line::default() }
    }

    fn vocal(text: &str, start: f64, end: f64) -> BackgroundVocal {
        BackgroundVocal { text: text.to_string(), start, end, ..BackgroundVocal::default() }
    }

    #[test]
    fn harmony_vocals_filter_sort_and_tail() {
        let lines = vec![
            line_with_vocal(vocal("late", 20.0, 25.0)),
            line_with_vocal(vocal("early", 10.0, 15.0)),
            line_with_vocal(vocal("  ", 10.0, 15.0)),
        ];
        // Only the early vocal is live at 12; whitespace-only text is dropped.
        let found = collect_harmony_vocals(&lines, 12.0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].text, "early");
        // The exit tail keeps a vocal mounted 0.2 s past its end.
        let tail = collect_harmony_vocals(&lines, 15.15);
        assert_eq!(tail.len(), 1);
        // Past the tail nothing remains.
        assert!(collect_harmony_vocals(&lines, 15.3).is_empty());
        // Whitespace-only vocals never render.
        let ws = vec![line_with_vocal(vocal("   ", 0.0, 30.0))];
        assert!(collect_harmony_vocals(&ws, 12.0).is_empty());
    }

    fn subtitle_line(text: &str, start: f64, end: f64, translation: Option<&str>) -> Line {
        Line {
            text: text.to_owned(),
            start,
            end,
            translation: translation.map(str::to_owned),
            ..Line::default()
        }
    }

    #[test]
    fn subtitle_rows_follow_the_layout() {
        let lines = vec![
            subtitle_line("main one", 0.0, 4.0, Some("翻訳一")),
            subtitle_line("main two", 4.0, 8.0, Some("翻訳二")),
            subtitle_line("main three", 8.0, 12.0, None),
        ];
        // Default layout: a single translation row for the active line.
        let content = resolve_subtitle_content(&lines, 2.0, "translation", false).unwrap();
        assert_eq!(content.rows.len(), 1);
        assert_eq!(content.rows[0].text, "翻訳一");
        assert!(!content.rows[0].is_next);
        assert!(content.upcoming.is_empty());
        assert_eq!(content.base_start, 0.0);

        // current+next: the line itself plus the one after.
        let content = resolve_subtitle_content(&lines, 2.0, "current+next", false).unwrap();
        assert_eq!(content.rows.len(), 2);
        assert_eq!(content.rows[0].text, "main one");
        assert!(!content.rows[0].is_next);
        assert_eq!(content.rows[1].text, "main two");
        assert!(content.rows[1].is_next);

        // A line without translation yields no rows; the upcoming preview
        // takes over unless the layout is rows-only.
        let four_lines = vec![
            subtitle_line("main one", 0.0, 4.0, Some("翻訳一")),
            subtitle_line("main two", 4.0, 8.0, Some("翻訳二")),
            subtitle_line("main three", 8.0, 12.0, None),
            subtitle_line("main four", 12.0, 16.0, None),
        ];
        let content = resolve_subtitle_content(&four_lines, 9.0, "translation", false).unwrap();
        assert!(content.rows.is_empty());
        assert_eq!(content.upcoming, vec!["main four".to_owned()]);
        assert!(resolve_subtitle_content(&four_lines, 9.0, "translation|only", false).is_none());

        // hide_translation kills the whole overlay upstream.
        assert!(resolve_subtitle_content(&lines, 2.0, "current", true).is_none());
    }

    #[test]
    fn subtitle_gap_keeps_the_completed_line() {
        let lines = vec![
            subtitle_line("first", 0.0, 4.0, Some("一")),
            subtitle_line("second", 10.0, 14.0, Some("二")),
        ];
        // In the gap: no active line, the completed one's translation stays.
        let content = resolve_subtitle_content(&lines, 6.0, "translation", false).unwrap();
        assert_eq!(content.rows[0].text, "一");
        // Nothing completed yet before the first line: no overlay.
        assert!(resolve_subtitle_content(&lines, -1.0, "translation", false).is_none());
    }

    #[test]
    fn subtitle_dedupes_and_drops_marker_lines() {
        // Translation identical to the current text never double-shows.
        let lines = vec![subtitle_line("already latin", 0.0, 4.0, Some("already latin"))];
        let content = resolve_subtitle_content(&lines, 2.0, "current+translation", false).unwrap();
        assert_eq!(content.rows.len(), 1);
        // Marker lines (no letters or digits) never reach the overlay.
        let markers = vec![subtitle_line("......", 0.0, 4.0, None)];
        assert!(resolve_subtitle_content(&markers, 2.0, "current", false).is_none());
    }

    #[test]
    fn harmony_clamp_matches_upstream_rem_vw() {
        // Narrow frame: the 0.95 rem floor wins (15.2 px at scale 1).
        let (harmony, alternate) = harmony_clamp_sizes(600.0, 1.0);
        assert!((harmony - 15.2).abs() < 1e-4, "floor: {harmony}");
        assert!((alternate - 11.52).abs() < 1e-4, "floor: {alternate}");
        // Wide frame: the vw term wins between the posts — 1600 * 0.018 = 28.8
        // exceeds the 1.3 rem cap (20.8), so the cap wins.
        let (harmony, _) = harmony_clamp_sizes(1600.0, 1.0);
        assert!((harmony - 20.8).abs() < 1e-4, "cap: {harmony}");
        // Middle frame: the vw term is inside the posts — 1000 * 0.018 = 18.
        let (harmony, _) = harmony_clamp_sizes(1000.0, 1.0);
        assert!((harmony - 18.0).abs() < 1e-4, "vw: {harmony}");
        // subtitleFontScale multiplies every term of the clamp.
        let (harmony, _) = harmony_clamp_sizes(600.0, 1.5);
        assert!((harmony - 15.2 * 1.5).abs() < 1e-4, "scaled: {harmony}");
    }
}
