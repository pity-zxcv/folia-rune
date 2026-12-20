// Original hanabi/text/lyricText.ts: the line text engine — one lyric line into per-glyph
// poses (enter / sung emphasis / exit, all functions of t) plus the colour blocks. Where the
// original rigs pixi sprites, the port evaluates everything into frame data: the GPU layer
// emits shaped glyphs and block meshes from it. The wipe mask — a per-glyph rectangle in row
// space in the original — becomes a per-glyph reveal clip, visually equivalent since both
// are rectangles along the row.

use folia_core::Line;
use folia_lyrics::grapheme_timeline;
use folia_render_text::glyphs::shape;

use super::animations::{
    EnterSchedule, ExitSchedule, FxContext, GlyphPose, STAMP_IMPACT, SingPose, combine_poses, enter_arrival,
    enter_order, enter_pose, exit_pose, rest_pose, rest_sing, schedule_enter, schedule_exit, sing_pose, stamp_shake,
};
use super::blocks::{BlockScene, TextRole, block_layout_params, block_text_role, build_blocks, darken, run_frame};
use super::color::{HanabiPalette, hanabi_backdrop_of, resolve_glyph_colors};
use super::glyphs::{estimate_advance, is_upright_glyph, pick_scramble_chars};
use super::layout::{GlyphInput, LayoutParams, PlacedGlyph, TextPlacement, WordInput, layout_text, word_scales};
use super::types::TextSpec;
use crate::seed_hash::Rng;

/// Outline width as a multiple of the font size (each side).
pub const OUTLINE_WIDTH: f64 = 0.085;
/// The hard shadow's offset (font-size multiples) and its lag behind the glyph in seconds.
pub const SHADOW_OFFSET_X: f64 = 0.07;
pub const SHADOW_OFFSET_Y: f64 = 0.085;
pub const SHADOW_LAG: f64 = 0.045;

fn mix_color(a: u32, b: u32, t: f64) -> u32 {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let channel = |shift: u32| {
        let av = ((a >> shift) & 0xff) as f64;
        let bv = ((b >> shift) & 0xff) as f64;
        (av + (bv - av) * t).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

#[derive(Clone)]
pub struct LineTextOptions {
    pub spec: TextSpec,
    pub palette: HanabiPalette,
    pub seed: String,
    pub enter_at: f64,
    pub exit_at: f64,
    pub exit_duration: f64,
    /// Motion amplitude multiplier (tuning.textMotion).
    pub motion: f64,
    pub block_opacity: f64,
    pub region_width: f64,
    pub region_height: f64,
    /// Screen dimensions: heroSize scales by the smaller edge.
    pub width: f64,
    pub height: f64,
    /// Keyword colours from the theme (word text → 0xRRGGBB).
    pub keyword_color: Option<std::sync::Arc<dyn Fn(&str) -> Option<u32> + Send + Sync>>,
    pub font: folia_visualizer_core::core::Font,
}

/// Per-glyph static rig: rest geometry, colours, timing windows, the random context.
#[derive(Debug, Clone)]
struct Rig {
    index: usize,
    x: f64,
    y: f64,
    size: f64,
    rotation: f64,
    angle: f64,
    tint: u32,
    sung_tint: u32,
    flash_tint: u32,
    back_tint: u32,
    shadow_tint: u32,
    outline_tint: u32,
    enter_start: f64,
    landed: f64,
    exit_start: f64,
    exit_end: f64,
    sung_at: f64,
    sung_end: f64,
    ctx: FxContext,
}

/// One glyph's evaluated frame — everything the GPU layer needs to emit it.
#[derive(Debug, Clone, Copy)]
pub struct GlyphFrame {
    /// Index into the placement's glyphs.
    pub index: usize,
    pub visible: bool,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub skew: f64,
    pub alpha: f64,
    /// Rest size in pixels (the emission scales the shaped glyph by frame scale / rest size).
    pub size: f64,
    /// The row direction at this glyph.
    pub angle: f64,
    pub tint: u32,
    pub sung_tint: u32,
    /// Scramble table index while scrambling; -1 shows the real glyph.
    pub scramble: f64,
    /// RGB split distance in pixels (glitch ghosting).
    pub rgb_split_px: f64,
    /// Blur ghost strength 0..1 (zoom/dissolve).
    pub blur: f64,
    /// Half-separation 0..1 (split entrance).
    pub split: f64,
    /// Wipe reveal 0..1 — clip the glyph's quad along the row direction.
    pub reveal: f64,
    pub backside: bool,
    /// Hard shadow: the lagged pose, fixed right-down offset.
    pub shadow: Option<ShadowFrame>,
    /// Glow halo strength 0..1.
    pub halo: f64,
    /// Alpha multiplier for outline/shadow attachment (hidden while split halves fly).
    pub attach: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct ShadowFrame {
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub skew: f64,
    pub alpha: f64,
    pub tint: u32,
}

/// The type entrance's cursor.
#[derive(Debug, Clone, Copy)]
pub struct CursorFrame {
    pub visible: bool,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub width: f64,
    pub height: f64,
}

/// A sung word's underline growing with the singing and retracting after.
#[derive(Debug, Clone, Copy)]
pub struct UnderlineFrame {
    pub visible: bool,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub length: f64,
    pub thickness: f64,
    pub alpha: f64,
    pub tint: u32,
}

/// Everything one frame of the line needs beyond the block meshes (which `BlockScene` emits).
#[derive(Debug, Clone)]
pub struct LineTextFrame {
    /// The stamp entrance's whole-group shake in pixels.
    pub shake: (f64, f64),
    pub glyphs: Vec<GlyphFrame>,
    pub cursor: Option<CursorFrame>,
    pub underlines: Vec<UnderlineFrame>,
}

pub use super::types::GlyphAnchor;

pub struct LineText {
    pub placement: TextPlacement,
    pub blocks: BlockScene,
    pub bounds: super::layout::Bounds,
    rigs: Vec<Rig>,
    enter: EnterSchedule,
    exit: ExitSchedule,
    spec: TextSpec,
    palette: HanabiPalette,
    motion: f64,
    enter_duration: f64,
    impacts: Vec<f64>,
    shake_amplitude: f64,
    first_start: f64,
    last_landed: f64,
    exit_from: f64,
    enter_at: f64,
    scramble_count: usize,
}

/// Segment a line into words the way the original does: the line's timed words mapped onto
/// grapheme ranges, falling back to per-grapheme words when the alignment fails.
fn line_words(line: &Line, count: usize) -> Vec<(String, WordInput)> {
    let ranges = folia_lyrics::graphemes(&line.text);
    // Walk the timed words: each covers as many graphemes as its own text has.
    let mut words: Vec<(String, WordInput)> = Vec::new();
    let mut cursor = 0usize;
    let mut text_cursor = 0usize;
    let chars: Vec<&str> = ranges.iter().map(|range| &line.text[range.clone()]).collect();
    let mut aligned = count > 0;
    for word in &line.words {
        let piece_ranges = folia_lyrics::graphemes(&word.text);
        if piece_ranges.is_empty() {
            continue;
        }
        // Whitespace between words belongs to the gaps.
        while text_cursor < chars.len()
            && cursor + piece_ranges.len() <= count
            && chars[text_cursor].trim().is_empty()
            && !word.text.starts_with(chars[text_cursor])
        {
            // Standalone whitespace word.
            let start = cursor;
            let mut end = cursor;
            while end < count && text_cursor < chars.len() && chars[text_cursor].trim().is_empty() {
                end += 1;
                text_cursor += 1;
                if text_cursor >= chars.len() || !chars[text_cursor].trim().is_empty() {
                    break;
                }
            }
            if end > start {
                let text: String = chars[text_cursor - (end - start)..text_cursor].concat();
                words.push((text, WordInput { start, end, blank: true, space: true, scale: 1.0 }));
                cursor = end;
            }
            if text_cursor >= chars.len() {
                break;
            }
        }
        let start = cursor;
        let end = (cursor + piece_ranges.len()).min(count);
        if end <= start {
            aligned = false;
            break;
        }
        let space = word.text.trim().is_empty();
        words.push((word.text.clone(), WordInput { start, end, blank: space, space, scale: 1.0 }));
        cursor = end;
        text_cursor = (text_cursor + piece_ranges.len()).min(chars.len());
    }
    if aligned && cursor == count && !words.is_empty() {
        return words;
    }
    // Fallback: one word per grapheme.
    chars
        .iter()
        .enumerate()
        .map(|(index, char)| {
            let space = char.trim().is_empty();
            (
                char.to_string(),
                WordInput {
                    start: index,
                    end: index + 1,
                    blank: space || !char.chars().any(|c| c.is_alphanumeric()),
                    space,
                    scale: 1.0,
                },
            )
        })
        .collect()
}

impl LineText {
    pub fn build(line: &Line, options: &LineTextOptions) -> LineText {
        let spec = &options.spec;
        let motion = options.motion.max(0.0);
        let mut rng = Rng::from_str(&format!("{}:text", options.seed));

        // ─── Glyphs, words and time ───
        let timeline = grapheme_timeline(line);
        let ranges = folia_lyrics::graphemes(&line.text);
        let chars: Vec<String> = ranges.iter().map(|range| line.text[range.clone()].to_string()).collect();
        let word_list = line_words(line, chars.len());
        let scale_inputs: Vec<(String, bool, bool)> =
            word_list.iter().map(|(text, input)| (text.clone(), input.blank, input.space)).collect();
        let scales = word_scales(&scale_inputs, spec.emphasis, &options.seed);
        let mut words: Vec<WordInput> = word_list.iter().map(|(_, input)| *input).collect();
        for (index, word) in words.iter_mut().enumerate() {
            word.scale = scales.get(index).copied().unwrap_or(1.0);
        }
        let mut glyph_word = vec![0usize; chars.len()];
        for (index, word) in words.iter().enumerate() {
            for g in word.start..word.end.min(chars.len()) {
                glyph_word[g] = index;
            }
        }
        let mut measure_cache = std::collections::HashMap::new();
        let inputs: Vec<GlyphInput> = chars
            .iter()
            .enumerate()
            .map(|(index, char)| {
                let advance = *measure_cache.entry(char.clone()).or_insert_with(|| {
                    let measured = f64::from(shape(char, 100.0, options.font).width) / 100.0;
                    if measured.is_finite() && measured > 0.0 { measured } else { estimate_advance(char) }
                });
                GlyphInput {
                    char: char.clone(),
                    advance,
                    blank: char.trim().is_empty(),
                    upright: is_upright_glyph(char),
                    word: glyph_word[index],
                }
            })
            .collect();
        let layout_params = block_layout_params(spec.block, spec.hard_shadow);
        let placement = layout_text(
            &inputs,
            &words,
            &LayoutParams {
                layout: spec.layout,
                region_width: options.region_width,
                region_height: options.region_height,
                font_px: spec.hero_size * options.width.min(options.height),
                tilt: spec.tilt,
                tracking: layout_params.tracking,
                word_gap: layout_params.word_gap,
                line_height: layout_params.line_height,
                min_advance: layout_params.min_advance,
                stair_step: layout_params.stair_step,
                padding: layout_params.padding,
            },
            &options.seed,
        );
        let glyphs = &placement.glyphs;
        let center_x = placement.bounds.x + placement.bounds.width / 2.0;
        let center_y = placement.bounds.y + placement.bounds.height / 2.0;

        let visible_indices: Vec<usize> = (0..glyphs.len()).filter(|index| !glyphs[*index].blank).collect();
        let visible_count = visible_indices.len();
        let order_ranks = enter_order(spec.enter, visible_count, &mut || rng.next());
        let mut enter_ranks = vec![-1.0; chars.len()];
        for (ordinal, index) in visible_indices.iter().enumerate() {
            enter_ranks[*index] = order_ranks[ordinal];
        }
        let first_sung = visible_indices.iter().map(|index| timeline[*index].start).fold(f64::INFINITY, f64::min);
        let deadline = if first_sung.is_finite() { first_sung } else { line.start };
        let enter = schedule_enter(spec.enter, &enter_ranks, options.enter_at, spec.stagger, deadline);
        let mut exit_ranks = vec![-1.0; chars.len()];
        let exit_shuffle: Vec<f64> =
            if matches!(spec.exit, super::types::ExitFx::Scatter | super::types::ExitFx::Dissolve) {
                let mut exit_rng = Rng::from_str(&format!("{}:exit-order", options.seed));
                enter_order(super::types::EnterFx::Scramble, visible_count, &mut || exit_rng.next())
            } else {
                (0..visible_count).map(|ordinal| ordinal as f64).collect()
            };
        for (ordinal, index) in visible_indices.iter().enumerate() {
            exit_ranks[*index] = exit_shuffle[ordinal];
        }
        let exit = schedule_exit(&exit_ranks, options.exit_at, options.exit_duration);

        // ─── Blocks ───
        let block_enter: Vec<f64> =
            enter.start.iter().map(|start| start + enter.duration * enter_arrival(spec.enter)).collect();
        let word_blank: Vec<bool> = words.iter().map(|word| word.blank).collect();
        let blocks_rgb: Vec<[f64; 3]> =
            options.palette.blocks.iter().map(|hex| super::color::rgb_of_hex(*hex)).collect();
        let blocks = build_blocks(
            spec.block,
            &placement,
            &word_blank,
            &blocks_rgb,
            super::color::rgb_of_hex(options.palette.accent),
            options.block_opacity.clamp(0.0, 1.0),
            motion,
            spec.exit,
            &options.seed,
            &block_enter,
            &exit.start,
            &exit.end,
            center_x,
            center_y,
        );

        // ─── Rigs ───
        let role = block_text_role(spec.block);
        let base_ink = if role == TextRole::Ink { options.palette.ink } else { options.palette.paper };
        let first_block = options.palette.blocks.first().copied().unwrap_or(options.palette.accent);
        let backdrop = hanabi_backdrop_of(&options.palette);
        let slide_distance = (options.region_width.max(options.region_height) * 0.8) / placement.font_px.max(1.0) + 3.0;
        let rigs: Vec<Rig> = visible_indices
            .iter()
            .enumerate()
            .map(|(ordinal, index)| {
                let index = *index;
                let glyph = &glyphs[index];
                let word_text = word_list.get(glyph.word).map(|(text, _)| text.as_str()).unwrap_or(glyph.char.as_str());
                let keyword = options
                    .keyword_color
                    .as_ref()
                    .and_then(|lookup| lookup(word_text))
                    .or_else(|| options.keyword_color.as_ref().and_then(|lookup| lookup(&glyph.char)));
                let under = blocks.glyph_colors.get(index).copied().flatten().map(|rgb| super::color::hex_of_rgb(rgb));
                let colors =
                    resolve_glyph_colors(&options.palette, keyword.unwrap_or(base_ink), under.unwrap_or(backdrop));
                let tint = colors.ink;
                let outline_tint = if tint == options.palette.paper || under == Some(options.palette.paper) {
                    first_block
                } else {
                    options.palette.paper
                };
                let shadow_tint = if let Some(under_color) = under {
                    super::color::hex_of_rgb(darken(super::color::rgb_of_hex(under_color), 0.42))
                } else if spec.outline && outline_tint == first_block {
                    options.palette.blocks.get(1).copied().unwrap_or_else(|| {
                        super::color::hex_of_rgb(darken(super::color::rgb_of_hex(first_block), 0.45))
                    })
                } else {
                    first_block
                };
                Rig {
                    index,
                    x: glyph.x,
                    y: glyph.y,
                    size: glyph.size,
                    rotation: glyph.rotation,
                    angle: glyph.angle,
                    tint,
                    sung_tint: colors.sung,
                    flash_tint: colors.flash,
                    back_tint: colors.back,
                    shadow_tint,
                    outline_tint,
                    enter_start: enter.start[index],
                    landed: enter.landed[index],
                    exit_start: exit.start[index],
                    exit_end: exit.end[index],
                    sung_at: timeline[index].start,
                    sung_end: timeline[index].end,
                    ctx: FxContext {
                        index: ordinal,
                        count: visible_count,
                        rand: [rng.next(), rng.next(), rng.next(), rng.next()],
                        to_center_x: (center_x - glyph.x) / glyph.size.max(1.0),
                        to_center_y: (center_y - glyph.y) / glyph.size.max(1.0),
                        dir_x: glyph.angle.cos(),
                        dir_y: glyph.angle.sin(),
                        time: 0.0,
                        motion,
                        slide_distance,
                    },
                }
            })
            .collect();

        // stamp: the group shakes as each word's first glyph slams home.
        let mut impacts = Vec::new();
        if spec.enter == super::types::EnterFx::Stamp {
            let mut seen = std::collections::HashSet::new();
            for rig in &rigs {
                let word = glyphs[rig.index].word;
                if seen.insert(word) {
                    impacts.push(rig.enter_start + enter.duration * STAMP_IMPACT);
                }
            }
        }
        let scramble_count = if spec.enter == super::types::EnterFx::Scramble {
            let mut scramble_rng = Rng::from_str(&format!("{}:scramble", options.seed));
            pick_scramble_chars(&line.text, 14, &mut || scramble_rng.next()).len()
        } else {
            0
        };
        let first_start = rigs.iter().map(|rig| rig.enter_start).fold(f64::INFINITY, f64::min);
        let last_landed = rigs.iter().map(|rig| rig.landed).fold(f64::NEG_INFINITY, f64::max);
        let exit_from = rigs.iter().map(|rig| rig.exit_start).fold(f64::INFINITY, f64::min);
        let shake_amplitude = placement.font_px * 0.05 * motion;

        LineText {
            bounds: placement.bounds,
            placement,
            blocks,
            rigs,
            enter_duration: enter.duration,
            enter,
            exit,
            spec: spec.clone(),
            palette: options.palette.clone(),
            motion,
            impacts,
            shake_amplitude,
            first_start,
            last_landed,
            exit_from,
            enter_at: options.enter_at,
            scramble_count,
        }
    }

    /// Evaluate one rig at time − lag. Mirrors the original's evaluate(): the enter pose
    /// composed over the exit pose, sung emphasis separately.
    fn evaluate(&self, rig: &Rig, time: f64, lag: f64) -> (GlyphPose, SingPose, bool) {
        let t = time - lag;
        if !(t >= rig.enter_start) || t >= rig.exit_end {
            return (GlyphPose { alpha: 0.0, ..rest_pose() }, rest_sing(), false);
        }
        let mut ctx = rig.ctx;
        ctx.time = t - rig.enter_start;
        let a = enter_pose(self.spec.enter, (t - rig.enter_start) / self.enter_duration.max(1e-3), &ctx);
        ctx.time = t - rig.exit_start;
        let span = rig.exit_end - rig.exit_start;
        let b = exit_pose(self.spec.exit, if span > 0.0 { (t - rig.exit_start) / span } else { 0.0 }, &ctx);
        let pose = combine_poses(&a, &b);
        let sing = if t >= rig.landed {
            sing_pose(self.spec.sing, t - rig.sung_at, rig.sung_end - rig.sung_at, rig.ctx.rand[3], self.motion)
        } else {
            rest_sing()
        };
        (pose, sing, pose.alpha > 0.002)
    }

    /// The whole line at a time: glyph frames, shake, cursor, underlines.
    pub fn eval(&self, time: f64) -> LineTextFrame {
        let shake =
            if self.impacts.is_empty() { (0.0, 0.0) } else { stamp_shake(time, &self.impacts, self.shake_amplitude) };
        let glyphs: Vec<GlyphFrame> = self
            .rigs
            .iter()
            .map(|rig| {
                let (pose, sing, visible) = self.evaluate(rig, time, 0.0);
                if !visible {
                    return GlyphFrame {
                        index: rig.index,
                        visible: false,
                        x: 0.0,
                        y: 0.0,
                        rotation: 0.0,
                        scale_x: 1.0,
                        scale_y: 1.0,
                        skew: 0.0,
                        alpha: 0.0,
                        size: rig.size,
                        angle: rig.angle,
                        tint: rig.tint,
                        sung_tint: rig.sung_tint,
                        scramble: -1.0,
                        rgb_split_px: 0.0,
                        blur: 0.0,
                        split: 0.0,
                        reveal: 1.0,
                        backside: false,
                        shadow: None,
                        halo: 0.0,
                        attach: 1.0,
                    };
                }
                let size = rig.size;
                let x = rig.x + (pose.dx + sing.dx) * size;
                let y = rig.y + (pose.dy + sing.dy) * size;
                let rotation = rig.rotation + pose.rotation + sing.rotation;
                let scale_x = pose.scale_x * sing.scale * sing.scale_x;
                let scale_y = pose.scale_y * sing.scale * sing.scale_y;
                // Colour: sung recolour then flash over it; the flip backside overrides.
                let mut tint = mix_color(rig.tint, rig.sung_tint, sing.color);
                tint = mix_color(tint, rig.flash_tint, sing.flash);
                if pose.backside {
                    tint = rig.back_tint;
                }
                let splitting = pose.split > 0.001;
                let attach = if splitting { 1.0 - super::animations::clamp01(pose.split * 3.0) } else { 1.0 };
                // Hard shadow: follows later, dragging the offset out while moving.
                let shadow = if self.spec.hard_shadow {
                    let (lagged, lagged_sing, lagged_visible) = self.evaluate(rig, time, SHADOW_LAG);
                    let (pose_ref, sing_ref) = if lagged_visible { (&lagged, &lagged_sing) } else { (&pose, &sing) };
                    let lx = rig.x + (pose_ref.dx + sing_ref.dx) * size + SHADOW_OFFSET_X * size;
                    let ly = rig.y + (pose_ref.dy + sing_ref.dy) * size + SHADOW_OFFSET_Y * size;
                    Some(ShadowFrame {
                        x: lx,
                        y: ly,
                        rotation: rig.rotation + pose_ref.rotation + sing_ref.rotation,
                        scale_x: pose_ref.scale_x * sing.scale * sing.scale_x,
                        scale_y: pose_ref.scale_y * sing.scale * sing.scale_y,
                        skew: pose_ref.skew,
                        alpha: pose.alpha.min(pose_ref.alpha) * attach,
                        tint: rig.shadow_tint,
                    })
                } else {
                    None
                };
                GlyphFrame {
                    index: rig.index,
                    visible: true,
                    x,
                    y,
                    rotation,
                    scale_x,
                    scale_y,
                    skew: pose.skew,
                    alpha: pose.alpha,
                    size,
                    angle: rig.angle,
                    tint,
                    sung_tint: rig.sung_tint,
                    scramble: if self.scramble_count > 0 { pose.scramble } else { -1.0 },
                    rgb_split_px: pose.rgb_split * size,
                    blur: pose.blur,
                    split: pose.split,
                    reveal: pose.reveal,
                    backside: pose.backside,
                    shadow,
                    halo: sing.glow,
                    attach,
                }
            })
            .collect();

        let cursor = if self.spec.enter == super::types::EnterFx::Type { self.eval_cursor(time) } else { None };
        let underlines = if self.spec.sing == super::types::SingFx::Underline {
            self.eval_underlines(time, &glyphs)
        } else {
            Vec::new()
        };
        LineTextFrame { shake, glyphs, cursor, underlines }
    }

    /// The type cursor: parked after the last glyph to appear, solid while typing, blinking
    /// after, gone at the exit.
    fn eval_cursor(&self, time: f64) -> Option<CursorFrame> {
        let mut current: Option<&Rig> = None;
        for rig in &self.rigs {
            if time >= rig.enter_start && current.is_none_or(|c| rig.enter_start >= c.enter_start) {
                current = Some(rig);
            }
        }
        let typing = time < self.last_landed;
        let visible_from = self.enter_at - 0.25;
        let hide_at = (self.last_landed + 1.2).min(self.exit_from);
        let blink_on = typing || ((time - self.last_landed) / 0.28).floor() as i64 % 2 == 0;
        let target = current.or_else(|| self.rigs.first());
        let target = target?;
        if time < visible_from || time >= hide_at || !blink_on {
            return Some(CursorFrame { visible: false, x: 0.0, y: 0.0, rotation: 0.0, width: 0.0, height: 0.0 });
        }
        let glyph = &self.placement.glyphs[target.index];
        let (tx, ty) = (target.angle.cos(), target.angle.sin());
        let side = if current.is_some() { 1.0 } else { -1.0 };
        let offset = (glyph.advance / 2.0 + target.size * 0.1) * side;
        Some(CursorFrame {
            visible: true,
            x: target.x + tx * offset,
            y: target.y + ty * offset,
            rotation: target.angle,
            width: (target.size * 0.09).max(2.0),
            height: target.size * 0.95,
        })
    }

    /// Underlines: a thick line under sung words grows with the singing and retracts from the
    /// word start after.
    fn eval_underlines(&self, time: f64, frames: &[GlyphFrame]) -> Vec<UnderlineFrame> {
        let glyphs = &self.placement.glyphs;
        // Group rigs by word (same row only).
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut group_word: Vec<usize> = Vec::new();
        for rig in &self.rigs {
            let glyph = &glyphs[rig.index];
            if let Some(pos) = group_word.iter().position(|word| *word == glyph.word) {
                let first_index = groups[pos][0];
                if glyphs[first_index].row == glyph.row {
                    groups[pos].push(rig.index);
                    continue;
                }
            }
            group_word.push(glyph.word);
            groups.push(vec![rig.index]);
        }
        let mut out = Vec::new();
        for indices in groups {
            let frame = match run_frame(glyphs, &indices, 0.0, 0.0) {
                Some(frame) => frame,
                None => continue,
            };
            let members: Vec<&Rig> =
                indices.iter().filter_map(|index| self.rigs.iter().find(|rig| rig.index == *index)).collect();
            if members.is_empty() {
                continue;
            }
            let (tx, ty) = (frame.angle.cos(), frame.angle.sin());
            let (nx, ny) = (-ty, tx);
            let avg_size = members.iter().map(|rig| rig.size).sum::<f64>() / members.len() as f64;
            let thick = (avg_size * 0.15).max(3.0);
            let offset = frame.thickness / 2.0 + thick * 0.4;
            let base_x = frame.cx - tx * frame.length / 2.0 + nx * offset;
            let base_y = frame.cy - ty * frame.length / 2.0 + ny * offset;
            let from = members.iter().map(|rig| rig.sung_at).fold(f64::INFINITY, f64::min);
            let to = members.iter().map(|rig| rig.sung_end).fold(f64::NEG_INFINITY, f64::max);
            let landed = members.iter().all(|rig| time >= rig.landed);
            let grow = super::animations::clamp01((time - from) / (to - from).max(0.12));
            let retract = super::animations::clamp01((time - to - 0.12) / 0.28);
            let head = 1.0 - (1.0 - grow).powi(3);
            let tail = retract.powi(3);
            let alpha = members
                .iter()
                .map(|rig| {
                    frames
                        .iter()
                        .find(|frame| frame.index == rig.index)
                        .map_or(0.0, |frame| if frame.visible { frame.alpha } else { 0.0 })
                })
                .fold(1.0f64, f64::min);
            if !landed || time < from || head <= tail || alpha <= 0.002 {
                continue;
            }
            let tint = members[0].sung_tint;
            out.push(UnderlineFrame {
                visible: true,
                x: base_x + tx * frame.length * tail,
                y: base_y + ty * frame.length * tail,
                rotation: frame.angle,
                length: frame.length * (head - tail),
                thickness: thick * (1.0 + 0.5 * (1.0 - super::animations::clamp01((time - from) / 0.12))),
                alpha,
                tint,
            });
        }
        out
    }

    /// Anchors for MG ornaments following glyphs.
    pub fn anchors(&self, time: f64) -> Vec<GlyphAnchor> {
        let frame = self.eval(time);
        let shake = frame.shake;
        let timeline = self.rigs.iter().map(|rig| (rig.sung_at, rig.sung_end, rig.landed)).collect::<Vec<_>>();
        self.placement
            .glyphs
            .iter()
            .enumerate()
            .map(|(index, glyph)| {
                let rig_frame = frame.glyphs.iter().find(|glyph_frame| glyph_frame.index == index);
                match rig_frame {
                    Some(rig_frame) if rig_frame.visible => {
                        let rig = self.rigs.iter().find(|rig| rig.index == index).expect("rig");
                        let scale = ((rig_frame.scale_x.abs() + rig_frame.scale_y.abs()) / 2.0).max(0.0);
                        GlyphAnchor {
                            x: rig_frame.x + shake.0,
                            y: rig_frame.y + shake.1,
                            size: rig.size * scale,
                            sung_at: rig.sung_at,
                            sung_end: rig.sung_end,
                            landed_at: rig.landed,
                            alpha: super::animations::clamp01(rig_frame.alpha),
                            blank: false,
                        }
                    }
                    _ => {
                        let (sung_at, sung_end, landed) = timeline.iter().find(|_| false).copied().unwrap_or((
                            0.0,
                            0.0,
                            self.enter_at_fallback(index),
                        ));
                        GlyphAnchor {
                            x: glyph.x + shake.0,
                            y: glyph.y + shake.1,
                            size: glyph.size,
                            sung_at,
                            sung_end,
                            landed_at: landed,
                            alpha: 0.0,
                            blank: true,
                        }
                    }
                }
            })
            .collect()
    }

    fn enter_at_fallback(&self, index: usize) -> f64 {
        let landed = self.enter.landed.get(index).copied().unwrap_or(f64::NAN);
        if landed.is_finite() { landed } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::types::{BlockStyle, EnterFx, ExitFx, SingFx, TextLayout};
    use folia_core::Word;

    fn line() -> Line {
        Line {
            text: "the harbor lights".to_owned(),
            start: 1.0,
            end: 4.0,
            alternate_texts: None,
            word_segments: None,
            auto_word_segments: None,
            words: vec![
                Word { text: "the ".to_owned(), start: 1.0, end: 1.6, syllables: None },
                Word { text: "harbor ".to_owned(), start: 1.6, end: 2.6, syllables: None },
                Word { text: "lights".to_owned(), start: 2.6, end: 3.8, syllables: None },
            ],
            ..Default::default()
        }
    }

    fn spec() -> TextSpec {
        TextSpec {
            hero_size: 0.1,
            emphasis: 0.8,
            tilt: 0.0,
            stagger: 0.04,
            outline: false,
            hard_shadow: false,
            layout: TextLayout::Center,
            block: BlockStyle::None,
            enter: EnterFx::Pop,
            sing: SingFx::Bounce,
            exit: ExitFx::Ascend,
        }
    }

    fn palette() -> HanabiPalette {
        super::super::color::resolve_palette(
            super::super::types::PaletteRole::Night,
            0xffffff,
            0xffd166,
            0x888888,
            0x000000,
            super::super::color::ColorMode::Vivid,
        )
    }

    fn options(spec: TextSpec) -> LineTextOptions {
        LineTextOptions {
            spec,
            palette: palette(),
            seed: "test".to_owned(),
            enter_at: 0.6,
            exit_at: 4.2,
            exit_duration: 0.8,
            motion: 1.0,
            block_opacity: 0.9,
            region_width: 600.0,
            region_height: 200.0,
            width: 1280.0,
            height: 720.0,
            keyword_color: None,
            font: folia_visualizer_core::core::Font::DEFAULT,
        }
    }

    #[test]
    fn glyphs_invisible_before_entering_and_after_exit() {
        let text = LineText::build(&line(), &options(spec()));
        let frame = text.eval(0.0);
        assert!(frame.glyphs.iter().all(|glyph| !glyph.visible), "nothing before entering");
        let frame = text.eval(6.0);
        assert!(frame.glyphs.iter().all(|glyph| !glyph.visible), "nothing after the exit");
    }

    #[test]
    fn glyphs_visible_mid_line() {
        let text = LineText::build(&line(), &options(spec()));
        let frame = text.eval(2.5);
        let visible = frame.glyphs.iter().filter(|glyph| glyph.visible).count();
        assert!(visible > 10, "most glyphs landed: {visible}");
        for glyph in frame.glyphs.iter().filter(|glyph| glyph.visible) {
            assert!((0.0..=1.0).contains(&glyph.alpha), "alpha in range: {}", glyph.alpha);
        }
    }

    #[test]
    fn entrance_finishes_before_first_sung() {
        let text = LineText::build(&line(), &options(spec()));
        // The deadline is the first sung grapheme at t=1.0.
        let frame = text.eval(1.0);
        let landed = frame.glyphs.iter().filter(|glyph| glyph.visible).count();
        assert!(landed > 5, "entering well underway by the first sung glyph: {landed}");
    }

    #[test]
    fn stamp_shakes_the_group() {
        let mut spec = spec();
        spec.enter = EnterFx::Stamp;
        spec.stagger = 0.1;
        let text = LineText::build(&line(), &options(spec));
        // Find a moment right after an impact.
        let mut shaken = false;
        for step in 0..200 {
            let time = 0.6 + step as f64 * 0.01;
            let frame = text.eval(time);
            if frame.shake.0.abs() + frame.shake.1.abs() > 0.01 {
                shaken = true;
                break;
            }
        }
        assert!(shaken, "stamp shakes the whole group");
    }

    #[test]
    fn type_cursor_blinks_after_typing() {
        let mut spec = spec();
        spec.enter = EnterFx::Type;
        let text = LineText::build(&line(), &options(spec));
        // Sample after typing lands but inside the 1.2s blink window.
        let mut cursor_frames = 0;
        let mut samples = 0;
        for step in 0..100 {
            let time = 1.1 + step as f64 * 0.01;
            if let Some(cursor) = text.eval(time).cursor {
                samples += 1;
                if cursor.visible {
                    cursor_frames += 1;
                }
            }
        }
        assert!(
            cursor_frames > samples / 4 && cursor_frames < samples * 3 / 4,
            "blinking: {cursor_frames}/{samples} visible"
        );
    }

    #[test]
    fn underline_grows_while_sung() {
        let mut spec = spec();
        spec.sing = SingFx::Underline;
        let text = LineText::build(&line(), &options(spec));
        let frame = text.eval(2.0);
        assert!(!frame.underlines.is_empty(), "underline under sung words");
        for underline in &frame.underlines {
            assert!(underline.length > 0.0, "positive length");
        }
    }

    #[test]
    fn blocks_emit_with_block_styles() {
        let mut spec = spec();
        spec.block = BlockStyle::Tile;
        let text = LineText::build(&line(), &options(spec));
        let mut mesh = Vec::new();
        super::super::blocks::emit_blocks(&mut mesh, &text.blocks, 2.5);
        assert!(!mesh.is_empty(), "tile blocks emit geometry");
    }

    #[test]
    fn anchors_follow_glyph_poses() {
        let text = LineText::build(&line(), &options(spec()));
        let anchors = text.anchors(2.5);
        assert_eq!(anchors.len(), 17, "one anchor per grapheme");
        assert!(anchors.iter().any(|anchor| anchor.alpha > 0.5), "landed anchors visible");
    }
}
