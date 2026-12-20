// Renderer-neutral sign painting: machi's signs are Canvas 2D compositions in the original
// (engine/signRaster.ts + scenes/konbini/konbiniSignPaint.ts). This module carries the layout
// math exactly — fit-to-width font sizing, CJK-aware wrapping, badge and tag geometry — as a
// flat list of paint operations. A CPU rasterizer (cosmic-text) or the GPU canvas executes
// them later; the ops are the testable truth of what each sign looks like.

/// Text measurement at the reference size, injected so tests can fake it and production uses
/// the cosmic-text rasterizer. Widths scale linearly with px.
pub type Measure<'a> = dyn Fn(&str) -> f64 + 'a;

/// The reference px measurement is at this size in the original.
pub const REFERENCE_PX: f64 = 100.0;

/// A 2D affine for the rare rotated pieces (poster tag, roof logo icon).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub translate: [f64; 2],
    pub rotate: f64,
}

impl Transform {
    pub const IDENTITY: Transform = Transform { translate: [0.0, 0.0], rotate: 0.0 };
}

#[derive(Debug, Clone, PartialEq)]
pub enum PaintOp {
    /// Clip every following op in this painter to the rectangle (each sign painter is one canvas sub-composition).
    ClipRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    FillRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        color: String,
    },
    StrokeRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        color: String,
        line_width: f64,
        alpha: f64,
    },
    FillRoundRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        radius: f64,
        color: String,
        transform: Transform,
    },
    FillCircle {
        x: f64,
        y: f64,
        radius: f64,
        color: String,
    },
    /// A convex polygon (the roof logo's triangle and its inset strokes).
    FillPath {
        points: Vec<[f64; 2]>,
        color: String,
    },
    StrokePath {
        points: Vec<[f64; 2]>,
        color: String,
        line_width: f64,
        closed: bool,
    },
    /// A stroked rounded rectangle. `glow` is the canvas shadow-blur radius (0 means none).
    StrokeRoundRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        radius: f64,
        color: String,
        line_width: f64,
        alpha: f64,
        glow: f64,
        transform: Transform,
    },
    /// A stroked path lit like a neon tube: same geometry as StrokePath plus the shadow-blur radius.
    /// Round joins/caps are implied (that is the only join style the neon signs use).
    NeonStrokePath {
        points: Vec<[f64; 2]>,
        color: String,
        line_width: f64,
        closed: bool,
        glow: f64,
        transform: Transform,
    },
    /// A filled circle lit like a neon tube (small lamp details such as the cocktail olive).
    NeonFillCircle {
        x: f64,
        y: f64,
        radius: f64,
        color: String,
        glow: f64,
        transform: Transform,
    },
    /// Horizontal text. `align`: -1 left, 0 center, 1 right (the original uses left/center only).
    Text {
        text: String,
        x: f64,
        y: f64,
        px: f64,
        weight: u32,
        color: String,
        align: f64,
        alpha: f64,
        transform: Transform,
    },
    /// Filled text with a coloured shadow blur (the neon sign's soft fill pass).
    GlowText {
        text: String,
        x: f64,
        y: f64,
        px: f64,
        weight: u32,
        color: String,
        align: f64,
        alpha: f64,
        transform: Transform,
        glow: f64,
    },
    /// Neon-tube text: a colour fill blurred by `fill_glow`, then the same-colour halo stroke
    /// and the hot white core stroke derived from `tube_glow` (strokeNeonText's recipe).
    NeonText {
        text: String,
        x: f64,
        y: f64,
        px: f64,
        weight: u32,
        color: String,
        align: f64,
        alpha: f64,
        transform: Transform,
        fill_glow: f64,
        tube_glow: f64,
        /// The caller-facing tube glow input (kept as `glow` for concise sign-pattern matching).
        glow: f64,
    },
    /// A stroked lucide-style line icon inside the square at (x, y, size); line_width is in
    /// the icon's 24-unit coordinate space. `glow` adds the neon halo passes.
    Icon {
        name: String,
        /// Additional lucide names tried in order when `name` does not resolve, exactly
        /// matching signRaster's `[name, ...fallbacks]` lookup before the fallback circle.
        fallbacks: Vec<String>,
        x: f64,
        y: f64,
        size: f64,
        color: String,
        line_width: f64,
        glow: f64,
        transform: Transform,
    },
}

/// Accumulates ops with a transform stack (save/translate/rotate/restore in the original).
pub struct Painter {
    pub ops: Vec<PaintOp>,
    stack: Vec<Transform>,
    current: Transform,
}

impl Default for Painter {
    fn default() -> Self {
        Self::new()
    }
}

impl Painter {
    pub fn new() -> Self {
        Painter { ops: Vec::new(), stack: Vec::new(), current: Transform::IDENTITY }
    }

    pub fn save(&mut self) {
        self.stack.push(self.current);
    }

    pub fn restore(&mut self) {
        self.current = self.stack.pop().unwrap_or(Transform::IDENTITY);
    }

    pub fn translate(&mut self, x: f64, y: f64) {
        self.current.translate = [self.current.translate[0] + x, self.current.translate[1] + y];
    }

    pub fn rotate(&mut self, angle: f64) {
        self.current.rotate += angle;
    }

    pub fn clip_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.ops.push(PaintOp::ClipRect { x, y, w, h });
    }

    pub fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: &str) {
        self.ops.push(PaintOp::FillRect { x, y, w, h, color: color.to_string() });
    }

    pub fn fill_round_rect(&mut self, x: f64, y: f64, w: f64, h: f64, radius: f64, color: &str) {
        self.ops.push(PaintOp::FillRoundRect { x, y, w, h, radius, color: color.to_string(), transform: self.current });
    }

    pub fn fill_circle(&mut self, x: f64, y: f64, radius: f64, color: &str) {
        self.ops.push(PaintOp::FillCircle { x, y, radius, color: color.to_string() });
    }

    pub fn text(&mut self, text: &str, x: f64, y: f64, px: f64, weight: u32, color: &str, align: f64, alpha: f64) {
        self.ops.push(PaintOp::Text {
            text: text.to_string(),
            x,
            y,
            px,
            weight,
            color: color.to_string(),
            align,
            alpha,
            transform: self.current,
        });
    }

    pub fn glow_text(
        &mut self,
        text: &str,
        x: f64,
        y: f64,
        px: f64,
        weight: u32,
        color: &str,
        align: f64,
        alpha: f64,
        glow: f64,
    ) {
        self.ops.push(PaintOp::GlowText {
            text: text.to_string(),
            x,
            y,
            px,
            weight,
            color: color.to_string(),
            align,
            alpha,
            transform: self.current,
            glow,
        });
    }

    pub fn neon_text(&mut self, text: &str, x: f64, y: f64, px: f64, weight: u32, color: &str, align: f64, glow: f64) {
        self.ops.push(PaintOp::NeonText {
            text: text.to_string(),
            x,
            y,
            px,
            weight,
            color: color.to_string(),
            align,
            alpha: 1.0,
            transform: self.current,
            fill_glow: 0.0,
            tube_glow: glow,
            glow,
        });
    }

    pub fn stroke_round_rect(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        radius: f64,
        color: &str,
        line_width: f64,
        alpha: f64,
        glow: f64,
    ) {
        self.ops.push(PaintOp::StrokeRoundRect {
            x,
            y,
            w,
            h,
            radius,
            color: color.to_string(),
            line_width,
            alpha,
            glow,
            transform: self.current,
        });
    }

    pub fn neon_stroke_path(&mut self, points: &[[f64; 2]], color: &str, line_width: f64, closed: bool, glow: f64) {
        self.ops.push(PaintOp::NeonStrokePath {
            points: points.to_vec(),
            color: color.to_string(),
            line_width,
            closed,
            glow,
            transform: self.current,
        });
    }

    pub fn neon_fill_circle(&mut self, x: f64, y: f64, radius: f64, color: &str, glow: f64) {
        self.ops.push(PaintOp::NeonFillCircle {
            x,
            y,
            radius,
            color: color.to_string(),
            glow,
            transform: self.current,
        });
    }

    pub fn icon(&mut self, name: &str, x: f64, y: f64, size: f64, color: &str, line_width: f64) {
        self.icon_with_fallbacks(name, &[], x, y, size, color, line_width);
    }

    pub fn icon_with_fallbacks(
        &mut self,
        name: &str,
        fallbacks: &[&str],
        x: f64,
        y: f64,
        size: f64,
        color: &str,
        line_width: f64,
    ) {
        self.push_icon(name, fallbacks, x, y, size, color, line_width, 0.0);
    }

    pub fn neon_icon(&mut self, name: &str, x: f64, y: f64, size: f64, color: &str, line_width: f64, glow: f64) {
        self.neon_icon_with_fallbacks(name, &[], x, y, size, color, line_width, glow);
    }

    pub fn neon_icon_with_fallbacks(
        &mut self,
        name: &str,
        fallbacks: &[&str],
        x: f64,
        y: f64,
        size: f64,
        color: &str,
        line_width: f64,
        glow: f64,
    ) {
        self.push_icon(name, fallbacks, x, y, size, color, line_width, glow);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_icon(
        &mut self,
        name: &str,
        fallbacks: &[&str],
        x: f64,
        y: f64,
        size: f64,
        color: &str,
        line_width: f64,
        glow: f64,
    ) {
        self.ops.push(PaintOp::Icon {
            name: name.to_string(),
            fallbacks: fallbacks.iter().map(|fallback| (*fallback).to_string()).collect(),
            x,
            y,
            size,
            color: color.to_string(),
            line_width,
            glow,
            transform: self.current,
        });
    }

    pub fn fill_path(&mut self, points: &[[f64; 2]], color: &str) {
        self.ops.push(PaintOp::FillPath { points: points.to_vec(), color: color.to_string() });
    }

    pub fn stroke_path(&mut self, points: &[[f64; 2]], color: &str, line_width: f64) {
        self.ops.push(PaintOp::StrokePath {
            points: points.to_vec(),
            color: color.to_string(),
            line_width,
            closed: true,
        });
    }

    pub fn stroke_rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: &str, line_width: f64, alpha: f64) {
        self.ops.push(PaintOp::StrokeRect { x, y, w, h, color: color.to_string(), line_width, alpha });
    }
}

/// A machi font: the stack name is opaque here, the weight travels with each op.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MachiFont {
    pub weight: u32,
}

/// Fit-to-width: the font size that keeps `text` within `max_width`, never below `min_px`.
/// Widths scale linearly with px, so one measurement at the reference size is enough.
pub fn fit_font(measure: &Measure, text: &str, max_width: f64, max_px: f64, min_px: f64) -> f64 {
    if text.is_empty() {
        return max_px;
    }
    let reference = measure(text);
    if reference <= 0.0 {
        return max_px;
    }
    let width_at_max = reference * max_px / REFERENCE_PX;
    if width_at_max <= max_width {
        return max_px;
    }
    (max_px * max_width / width_at_max).max(min_px)
}

/// Width in pixels of `text` at `px`, given the reference measurement.
pub fn width_at(measure: &Measure, text: &str, px: f64) -> f64 {
    measure(text) * px / REFERENCE_PX
}

/// Unicode-script union exactly as the original regex:
/// `\p{Script=Han}|\p{Script=Hiragana}|\p{Script=Katakana}|\p{Script=Hangul}`.
/// Unicode script membership is not the same thing as CJK block membership: halfwidth
/// katakana, Hangul jamo, Kangxi radicals and iteration marks are all script members too.
const CJK_SCRIPT_RANGES: &[(u32, u32)] = &[
    (4352, 4607),
    (11904, 11929),
    (11931, 12019),
    (12032, 12245),
    (12293, 12293),
    (12295, 12295),
    (12321, 12329),
    (12334, 12335),
    (12344, 12347),
    (12353, 12438),
    (12445, 12447),
    (12449, 12538),
    (12541, 12543),
    (12593, 12686),
    (12784, 12830),
    (12896, 12926),
    (13008, 13054),
    (13056, 13143),
    (13312, 19903),
    (19968, 40959),
    (43360, 43388),
    (44032, 55203),
    (55216, 55238),
    (55243, 55291),
    (63744, 64109),
    (64112, 64217),
    (65382, 65391),
    (65393, 65437),
    (65440, 65470),
    (65474, 65479),
    (65482, 65487),
    (65490, 65495),
    (65498, 65500),
    (94178, 94179),
    (94192, 94193),
    (110576, 110579),
    (110581, 110587),
    (110589, 110590),
    (110592, 110882),
    (110898, 110898),
    (110928, 110930),
    (110933, 110933),
    (110948, 110951),
    (127488, 127488),
    (131072, 173791),
    (173824, 177977),
    (177984, 178205),
    (178208, 183969),
    (183984, 191456),
    (191472, 192093),
    (194560, 195101),
    (196608, 201546),
    (201552, 205743),
];

pub fn is_cjk(c: char) -> bool {
    let code = c as u32;
    CJK_SCRIPT_RANGES
        .binary_search_by(|(start, end)| {
            if code < *start {
                std::cmp::Ordering::Greater
            } else if code > *end {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Break text into wrap units, matching the original's regex: each CJK character is its own
/// unit; runs of non-CJK non-space characters absorb trailing spaces; whitespace runs are units.
pub fn wrap_units(text: &str) -> Vec<String> {
    let mut units: Vec<String> = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if is_cjk(c) {
            units.push(c.to_string());
            index += 1;
        } else if c.is_whitespace() {
            let mut end = index;
            while end < chars.len() && chars[end].is_whitespace() && !is_cjk(chars[end]) {
                end += 1;
            }
            units.push(chars[index..end].iter().collect());
            index = end;
        } else {
            let mut end = index;
            while end < chars.len() && !is_cjk(chars[end]) && !chars[end].is_whitespace() {
                end += 1;
            }
            // Absorb trailing spaces into the word unit.
            while end < chars.len() && chars[end].is_whitespace() {
                end += 1;
            }
            units.push(chars[index..end].iter().collect());
            index = end;
        }
    }
    units
}

/// Wrap by width (CJK character by character, latin by word), at most `max_lines`; the last
/// line earns an ellipsis clipped to fit.
pub fn wrap_text(measure: &Measure, text: &str, max_width: f64, max_lines: usize, px: f64) -> Vec<String> {
    let width = |s: &str| width_at(measure, s, px);
    let units = wrap_units(text);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for unit in units {
        let next = format!("{current}{unit}");
        if !current.is_empty() && width(next.trim_end()) > max_width {
            lines.push(current.trim_end().to_string());
            current = unit.trim_start().to_string();
        } else {
            current = next;
        }
    }
    if !current.trim().is_empty() {
        lines.push(current.trim_end().to_string());
    }
    if lines.len() > max_lines {
        let mut kept: Vec<String> = lines[..max_lines].to_vec();
        let mut last = kept[max_lines - 1].clone();
        while last.chars().count() > 1 && width(&format!("{last}…")) > max_width {
            last = last.chars().take(last.chars().count() - 1).collect();
        }
        kept[max_lines - 1] = format!("{last}…");
        return kept;
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake measure: latin chars 0.5em, CJK 1em, space 0.3em at reference size.
    fn fake_measure(text: &str) -> f64 {
        text.chars()
            .map(|c| {
                if is_cjk(c) {
                    REFERENCE_PX
                } else if c.is_whitespace() {
                    REFERENCE_PX * 0.3
                } else {
                    REFERENCE_PX * 0.5
                }
            })
            .sum()
    }

    #[test]
    fn fit_font_shrinks_only_when_needed() {
        // Short text keeps max.
        assert_eq!(fit_font(&fake_measure, "hi", 1000.0, 40.0, 8.0), 40.0);
        // Long text shrinks proportionally.
        let px = fit_font(&fake_measure, "a very long sign title indeed", 100.0, 40.0, 4.0);
        assert!(px < 40.0);
        // The shrunk text fits.
        assert!(width_at(&fake_measure, "a very long sign title indeed", px) <= 100.0 + 1e-6);
        // But min_px is a hard floor: below it the text may overflow, exactly like the original.
        let floored = fit_font(&fake_measure, "a very long sign title indeed", 100.0, 40.0, 8.0);
        assert_eq!(floored, 8.0);
    }

    #[test]
    fn wrap_units_split_cjk_per_character() {
        let units = wrap_units("夜の歌abc def");
        assert!(units.contains(&"夜".to_string()));
        assert!(units.contains(&"の".to_string()));
        // Latin word absorbs its trailing space.
        assert!(units.iter().any(|u| u.starts_with("abc")));
    }

    #[test]
    fn wrap_text_respects_width_and_max_lines() {
        let lines =
            wrap_text(&fake_measure, "one two three four five six seven eight nine ten eleven twelve", 300.0, 2, 30.0);
        assert!(lines.len() <= 2);
        for line in &lines {
            assert!(width_at(&fake_measure, line.trim_end_matches('…'), 30.0) <= 300.0 + 1e-6, "fits: {line}");
        }
        assert!(lines.last().unwrap().ends_with('…'), "overflow elided");
    }

    #[test]
    fn cjk_classification_matches_unicode_scripts_not_blocks() {
        assert!(!is_cjk('ー'), "the prolonged sound mark is Unicode Common, not Katakana script");
        assert!(is_cjk('ｶ'), "halfwidth katakana");
        assert!(is_cjk('ᄀ'), "Hangul jamo");
        assert!(is_cjk('々'), "Han iteration mark");
        assert!(!is_cjk('A'));
        assert!(!is_cjk('。'), "CJK punctuation is not itself a Han/Hiragana/Katakana/Hangul script letter");
    }

    #[test]
    fn transform_stack_restores() {
        let mut painter = Painter::new();
        painter.save();
        painter.translate(10.0, 20.0);
        painter.rotate(0.5);
        painter.text("tag", 0.0, 0.0, 12.0, 800, "#fff", 0.0, 1.0);
        painter.restore();
        painter.text("plain", 0.0, 0.0, 12.0, 800, "#fff", 0.0, 1.0);
        match &painter.ops[0] {
            PaintOp::Text { transform, .. } => {
                assert!((transform.translate[0] - 10.0).abs() < 1e-9);
                assert!((transform.rotate - 0.5).abs() < 1e-9);
            }
            _ => panic!(),
        }
        match &painter.ops[1] {
            PaintOp::Text { transform, .. } => assert_eq!(*transform, Transform::IDENTITY),
            _ => panic!(),
        }
    }
}
