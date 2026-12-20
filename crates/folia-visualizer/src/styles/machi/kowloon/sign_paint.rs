// Port of machi/scenes/kowloon/kowloonSignPaint.ts — the walled-city sign painting as
// paint-op IR: neon shop signs (dark panel, glowing tube border, blurred fill plus white-core
// tube strokes), lightbox signs (bright panel, solid ink), vertical stacking or rotation of
// long latin names, and the bar's cocktail/title/「酒吧」front sign. Canvas texture/GPU work is
// represented only as data here; measurement is injected so the layout math is testable.

use crate::styles::machi::paint_ir::{MachiFont, Measure, Painter, fit_font, is_cjk};

pub const NEON_BACKGROUND: &str = "#130f19";

/// A rectangle inside the sign atlas, in atlas pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KowloonSignRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The two panel treatments: a neon tube sign or a lit box sign.
#[derive(Debug, Clone, PartialEq)]
pub enum KowloonSignStyle {
    Neon { color: String, border: String },
    Box { background: String, ink: String },
}

impl KowloonSignStyle {
    pub fn neon(color: &str, border: &str) -> Self {
        KowloonSignStyle::Neon { color: color.to_string(), border: border.to_string() }
    }

    pub fn light_box(background: &str, ink: &str) -> Self {
        KowloonSignStyle::Box { background: background.to_string(), ink: ink.to_string() }
    }

    fn neon_color(&self) -> Option<&str> {
        match self {
            KowloonSignStyle::Neon { color, .. } => Some(color),
            _ => None,
        }
    }

    fn ink(&self) -> Option<&str> {
        match self {
            KowloonSignStyle::Box { ink, .. } => Some(ink),
            _ => None,
        }
    }
}

/// What one hanging sign paints.
pub struct KowloonSignPaint<'a> {
    pub font: MachiFont,
    pub text: &'a str,
    pub vertical: bool,
    pub style: &'a KowloonSignStyle,
    /// The small latin caption under a vertical sign; empty behaves as absent, as in JS.
    pub caption: Option<&'a str>,
}

/// How a vertical sign writes its main text.
#[derive(Debug, Clone, PartialEq)]
pub enum KowloonVerticalText {
    Stack { glyphs: Vec<String> },
    Rotate { text: String },
}

/// Vertical writing: CJK text and short latin text stack glyph by glyph; longer latin rotates
/// sideways. Whitespace is stripped before the decision, and overlong stacked text truncates
/// to seven glyphs plus an ellipsis (exactly the original's >8 rule).
pub fn resolve_kowloon_vertical_text(text: &str) -> KowloonVerticalText {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let glyphs: Vec<String> = compact.chars().map(|c| c.to_string()).collect();
    if glyphs.is_empty() {
        return KowloonVerticalText::Stack { glyphs };
    }
    if compact.chars().any(is_cjk) || glyphs.len() <= 7 {
        let glyphs = if glyphs.len() > 8 {
            glyphs[..7].iter().cloned().chain(std::iter::once("…".to_string())).collect()
        } else {
            glyphs
        };
        return KowloonVerticalText::Stack { glyphs };
    }
    KowloonVerticalText::Rotate { text: text.trim().to_string() }
}

/// Panel painting: neon is the dark ground plus a tube rounded border; a box is the bright
/// ground slightly darkened (long lens streaks otherwise bloom it too much) plus an inner stroke.
fn paint_panel(p: &mut Painter, rect: KowloonSignRect, style: &KowloonSignStyle) {
    let unit = rect.width.min(rect.height);
    match style {
        KowloonSignStyle::Neon { border, .. } => {
            p.fill_rect(rect.x, rect.y, rect.width, rect.height, NEON_BACKGROUND);
            let inset = unit * 0.06;
            p.stroke_round_rect(
                rect.x + inset,
                rect.y + inset,
                rect.width - inset * 2.0,
                rect.height - inset * 2.0,
                unit * 0.06,
                border,
                2.0_f64.max(unit * 0.025),
                1.0,
                unit * 0.05,
            );
        }
        KowloonSignStyle::Box { background, ink } => {
            p.fill_rect(rect.x, rect.y, rect.width, rect.height, background);
            p.fill_rect(rect.x, rect.y, rect.width, rect.height, "rgba(0, 0, 0, 0.16)");
            let inset = unit * 0.05;
            p.stroke_round_rect(
                rect.x + inset,
                rect.y + inset,
                rect.width - inset * 2.0,
                rect.height - inset * 2.0,
                unit * 0.04,
                ink,
                2.0_f64.max(unit * 0.02),
                0.55,
                0.0,
            );
        }
    }
}

/// Write centred middle-baseline text. Neon is two logical passes in the IR: the blurred color
/// fill, then the tube stroke op (whose halo and white core widths derive from glow in the
/// rasterizer). Box text is one solid ink fill.
fn write_text(p: &mut Painter, text: &str, cx: f64, cy: f64, px: f64, weight: u32, style: &KowloonSignStyle) {
    if let Some(color) = style.neon_color() {
        p.glow_text(text, cx, cy, px, weight, color, 0.0, 1.0, px * 0.25);
        p.neon_text(text, cx, cy, px, weight, color, 0.0, px * 0.07);
    } else if let Some(ink) = style.ink() {
        p.text(text, cx, cy, px, weight, ink, 0.0, 1.0);
    }
}

/// One hanging shop sign, horizontal or vertical.
pub fn paint_kowloon_sign(rect: KowloonSignRect, paint: &KowloonSignPaint, measure: &Measure) -> Painter {
    let mut p = Painter::new();
    p.clip_rect(rect.x, rect.y, rect.width, rect.height);
    paint_panel(&mut p, rect, paint.style);
    let caption = paint.caption.filter(|caption| !caption.is_empty());
    let caption_height = caption.map(|_| rect.width.min(rect.height) * 0.22).unwrap_or(0.0);
    if paint.vertical {
        let vertical = resolve_kowloon_vertical_text(paint.text);
        let top = rect.y + rect.height * 0.07;
        let usable = rect.height * 0.86 - caption_height;
        match vertical {
            KowloonVerticalText::Stack { glyphs } => {
                let count = glyphs.len().max(1) as f64;
                let step = usable / count;
                let px = (rect.width * 0.7).min(step * 0.86);
                for (index, glyph) in glyphs.iter().enumerate() {
                    write_text(
                        &mut p,
                        glyph,
                        rect.x + rect.width / 2.0,
                        top + step * (index as f64 + 0.5),
                        px,
                        800,
                        paint.style,
                    );
                }
            }
            KowloonVerticalText::Rotate { text } => {
                p.save();
                p.translate(rect.x + rect.width / 2.0, top + usable / 2.0);
                p.rotate(std::f64::consts::FRAC_PI_2);
                let px = fit_font(measure, &text, usable * 0.94, rect.width * 0.62, 8.0);
                write_text(&mut p, &text, 0.0, 0.0, px, 800, paint.style);
                p.restore();
            }
        }
        if let Some(caption) = caption {
            let px = fit_font(measure, caption, rect.width * 0.84, caption_height * 0.7, 8.0);
            write_text(
                &mut p,
                caption,
                rect.x + rect.width / 2.0,
                rect.y + rect.height * 0.93 - caption_height / 2.0,
                px,
                700,
                paint.style,
            );
        }
    } else {
        let px = fit_font(measure, paint.text, rect.width * 0.84, rect.height * 0.66, 8.0);
        write_text(&mut p, paint.text, rect.x + rect.width / 2.0, rect.y + rect.height * 0.53, px, 800, paint.style);
    }
    p
}

/// What the bar front sign paints.
pub struct KowloonBarSignPaint<'a> {
    pub font: MachiFont,
    pub title: &'a str,
    pub neon: &'a str,
    pub glass: &'a str,
    pub mark: &'a str,
}

/// The cocktail glass tube mark: inverted-triangle bowl, stem, base, and the olive. The glow
/// radius travels with every op because the original draws all of them under one shadowBlur.
pub fn draw_cocktail(p: &mut Painter, cx: f64, cy: f64, size: f64, color: &str) {
    let line_width = size * 0.07;
    let glow = size * 0.18;
    let top = cy - size * 0.42;
    p.neon_stroke_path(
        &[[cx - size * 0.38, top], [cx + size * 0.38, top], [cx, cy + size * 0.05]],
        color,
        line_width,
        true,
        glow,
    );
    p.neon_stroke_path(&[[cx, cy + size * 0.05], [cx, cy + size * 0.38]], color, line_width, false, glow);
    p.neon_stroke_path(
        &[[cx - size * 0.2, cy + size * 0.4], [cx + size * 0.2, cy + size * 0.4]],
        color,
        line_width,
        false,
        glow,
    );
    p.neon_fill_circle(cx + size * 0.08, top + size * 0.14, size * 0.07, color, glow);
}

/// The bar front sign: dark neon panel, cocktail at the left, the song title in the middle,
/// and 「酒」「吧」 stacked at the right.
pub fn paint_kowloon_bar_sign(rect: KowloonSignRect, paint: &KowloonBarSignPaint, measure: &Measure) -> Painter {
    let mut p = Painter::new();
    p.clip_rect(rect.x, rect.y, rect.width, rect.height);
    p.fill_rect(rect.x, rect.y, rect.width, rect.height, NEON_BACKGROUND);
    draw_cocktail(&mut p, rect.x + rect.height * 0.6, rect.y + rect.height * 0.5, rect.height * 0.8, paint.glass);
    let mark_width = rect.height * 0.7;
    let mark_x = rect.x + rect.width - mark_width * 0.75;
    let mark_px = rect.height * 0.36;
    let mark_style = KowloonSignStyle::neon(paint.mark, paint.mark);
    write_text(&mut p, "酒", mark_x, rect.y + rect.height * 0.29, mark_px, 800, &mark_style);
    write_text(&mut p, "吧", mark_x, rect.y + rect.height * 0.71, mark_px, 800, &mark_style);
    let left = rect.x + rect.height * 1.15;
    let right = mark_x - mark_width * 0.55;
    let px = fit_font(measure, paint.title, right - left, rect.height * 0.6, 8.0);
    let title_style = KowloonSignStyle::neon(paint.neon, paint.neon);
    write_text(
        &mut p,
        paint.title,
        (left + right) / 2.0,
        rect.y + rect.height * 0.54,
        px,
        paint.font.weight,
        &title_style,
    );
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::paint_ir::{PaintOp, REFERENCE_PX, Transform};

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

    const FONT: MachiFont = MachiFont { weight: 700 };

    fn rect() -> KowloonSignRect {
        KowloonSignRect { x: 10.0, y: 20.0, width: 100.0, height: 200.0 }
    }

    fn neon_style() -> KowloonSignStyle {
        KowloonSignStyle::neon("#3fe8ff", "#ff4fb0")
    }

    #[test]
    fn vertical_resolution_stacks_cjk_and_short_latin() {
        assert!(
            matches!(resolve_kowloon_vertical_text(""), KowloonVerticalText::Stack { glyphs } if glyphs.is_empty())
        );
        match resolve_kowloon_vertical_text("夜 總 會") {
            KowloonVerticalText::Stack { glyphs } => assert_eq!(glyphs, vec!["夜", "總", "會"], "whitespace stripped"),
            _ => panic!("CJK stacks"),
        }
        match resolve_kowloon_vertical_text("CLUB") {
            KowloonVerticalText::Stack { glyphs } => assert_eq!(glyphs.len(), 4),
            _ => panic!("short latin stacks"),
        }
    }

    #[test]
    fn vertical_resolution_truncates_only_stacked_text_over_eight() {
        match resolve_kowloon_vertical_text("一二三四五六七八九") {
            KowloonVerticalText::Stack { glyphs } => {
                assert_eq!(glyphs.len(), 8);
                assert_eq!(glyphs[6], "七");
                assert_eq!(glyphs[7], "…");
            }
            _ => panic!("CJK always stacks"),
        }
        match resolve_kowloon_vertical_text("一二三四五六七") {
            KowloonVerticalText::Stack { glyphs } => assert_eq!(glyphs.len(), 7, "seven is untruncated"),
            _ => panic!(),
        }
        match resolve_kowloon_vertical_text("  MEMORY TRADE  ") {
            KowloonVerticalText::Rotate { text } => assert_eq!(text, "MEMORY TRADE", "trimmed but inner spacing kept"),
            _ => panic!("long latin rotates"),
        }
    }

    #[test]
    fn neon_panel_has_dark_fill_and_glowing_round_border() {
        let style = neon_style();
        let paint = KowloonSignPaint { font: FONT, text: "氷", vertical: false, style: &style, caption: None };
        let p = paint_kowloon_sign(rect(), &paint, &fake_measure);
        assert!(
            matches!(p.ops[0], PaintOp::ClipRect { x, y, w, h } if x == 10.0 && y == 20.0 && w == 100.0 && h == 200.0)
        );
        assert!(matches!(p.ops[1], PaintOp::FillRect { ref color, .. } if color == NEON_BACKGROUND));
        let border = p
            .ops
            .iter()
            .find_map(|op| match op {
                PaintOp::StrokeRoundRect { x, y, w, h, radius, line_width, glow, color, .. } => {
                    Some((*x, *y, *w, *h, *radius, *line_width, *glow, color.clone()))
                }
                _ => None,
            })
            .expect("neon border");
        assert_eq!(border.0, 16.0, "unit 100 × .06 inset");
        assert_eq!(border.1, 26.0);
        assert_eq!(border.2, 88.0);
        assert_eq!(border.3, 188.0);
        assert!((border.4 - 6.0).abs() < 1e-9);
        assert!((border.5 - 2.5).abs() < 1e-9);
        assert!((border.6 - 5.0).abs() < 1e-9, "tube shadow blur");
        assert_eq!(border.7, "#ff4fb0");
    }

    #[test]
    fn box_panel_darkens_and_strokes_inside() {
        let style = KowloonSignStyle::light_box("#f4efe2", "#c8282c");
        let paint = KowloonSignPaint { font: FONT, text: "氷", vertical: false, style: &style, caption: None };
        let p = paint_kowloon_sign(rect(), &paint, &fake_measure);
        assert!(p.ops.iter().any(|op| matches!(op, PaintOp::FillRect { color, .. } if color == "rgba(0, 0, 0, 0.16)")));
        let stroke = p
            .ops
            .iter()
            .find_map(|op| match op {
                PaintOp::StrokeRoundRect { alpha, line_width, glow, .. } => Some((*alpha, *line_width, *glow)),
                _ => None,
            })
            .unwrap();
        assert!((stroke.0 - 0.55).abs() < 1e-9);
        assert!((stroke.1 - 2.0).abs() < 1e-9);
        assert_eq!(stroke.2, 0.0, "lightbox strokes do not glow");
    }

    #[test]
    fn vertical_stack_layout_matches_the_original_math() {
        let style = neon_style();
        let paint =
            KowloonSignPaint { font: FONT, text: "夜總會", vertical: true, style: &style, caption: Some("CLUB") };
        let p = paint_kowloon_sign(rect(), &paint, &fake_measure);
        let fills: Vec<_> = p
            .ops
            .iter()
            .filter_map(|op| match op {
                PaintOp::GlowText { text, x, y, px, weight, .. } => Some((text.clone(), *x, *y, *px, *weight)),
                _ => None,
            })
            .collect();
        // captionHeight 22, usable 150, step 50, px min(70,43)=43.
        assert_eq!(fills.len(), 4, "three glyphs plus caption");
        assert!((fills[0].2 - 59.0).abs() < 1e-9, "first centre: {}", fills[0].2);
        assert!((fills[1].2 - 109.0).abs() < 1e-9);
        assert!((fills[2].2 - 159.0).abs() < 1e-9);
        assert!((fills[0].3 - 43.0).abs() < 1e-9);
        assert_eq!(fills[0].4, 800);
        assert_eq!(fills[3].0, "CLUB");
        assert!((fills[3].2 - 195.0).abs() < 1e-9, "caption centre");
        assert_eq!(fills[3].4, 700);
    }

    #[test]
    fn rotated_vertical_text_uses_translation_rotation_and_fit_width() {
        let style = neon_style();
        let paint = KowloonSignPaint { font: FONT, text: "MEMORY TRADE", vertical: true, style: &style, caption: None };
        let p = paint_kowloon_sign(rect(), &paint, &fake_measure);
        let op =
            p.ops.iter().find(|op| matches!(op, PaintOp::GlowText { text, .. } if text == "MEMORY TRADE")).unwrap();
        match op {
            PaintOp::GlowText { transform, px, x, y, .. } => {
                assert!((transform.rotate - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
                assert!((transform.translate[0] - 60.0).abs() < 1e-9);
                assert!((transform.translate[1] - 120.0).abs() < 1e-9, "top 34 + usable/2 86");
                assert_eq!(*x, 0.0);
                assert_eq!(*y, 0.0);
                // usable*0.94=161.84 is the width budget, max px 62.
                assert!(*px <= 62.0);
                assert!(crate::styles::machi::paint_ir::width_at(&fake_measure, "MEMORY TRADE", *px) <= 161.84 + 1e-6);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn horizontal_sign_centres_at_53_percent() {
        let style = neon_style();
        let paint = KowloonSignPaint { font: FONT, text: "氷室", vertical: false, style: &style, caption: None };
        let p = paint_kowloon_sign(rect(), &paint, &fake_measure);
        let op = p
            .ops
            .iter()
            .find_map(|op| match op {
                PaintOp::GlowText { text, x, y, px, .. } if text == "氷室" => Some((*x, *y, *px)),
                _ => None,
            })
            .unwrap();
        assert!((op.0 - 60.0).abs() < 1e-9);
        assert!((op.1 - 126.0).abs() < 1e-9, "y + h*.53");
        assert!((op.2 - 42.0).abs() < 1e-9, "two CJK at 132 max px shrink to the width budget");
    }

    #[test]
    fn neon_text_is_blurred_fill_then_white_core_tube_stroke() {
        let style = neon_style();
        let paint = KowloonSignPaint { font: FONT, text: "氷", vertical: false, style: &style, caption: None };
        let p = paint_kowloon_sign(rect(), &paint, &fake_measure);
        let fill = p
            .ops
            .iter()
            .find_map(|op| match op {
                PaintOp::GlowText { text, glow, color, .. } if text == "氷" => Some((*glow, color.clone())),
                _ => None,
            })
            .expect("soft color fill");
        let tube = p
            .ops
            .iter()
            .find_map(|op| match op {
                PaintOp::NeonText { text, tube_glow, color, px, .. } if text == "氷" => {
                    Some((*tube_glow, color.clone(), *px))
                }
                _ => None,
            })
            .expect("tube stroke");
        assert!((fill.0 - tube.2 * 0.25).abs() < 1e-9, "fill shadow is px*.25");
        assert!((tube.0 - tube.2 * 0.07).abs() < 1e-9, "white-core stroke input is px*.07");
        assert_eq!(fill.1, "#3fe8ff");
        assert_eq!(tube.1, "#3fe8ff");
    }

    #[test]
    fn cocktail_geometry_is_the_martini_tube_mark() {
        let mut p = Painter::new();
        draw_cocktail(&mut p, 100.0, 200.0, 50.0, "#3fe8ff");
        assert_eq!(p.ops.len(), 4);
        match &p.ops[0] {
            PaintOp::NeonStrokePath { points, line_width, closed, glow, .. } => {
                assert_eq!(points[0], [81.0, 179.0], "top left: cx-size*.38, cy-size*.42");
                assert_eq!(points[1], [119.0, 179.0]);
                assert_eq!(points[2], [100.0, 202.5], "apex cy+size*.05");
                assert!(closed);
                assert!((line_width - 3.5).abs() < 1e-9);
                assert!((glow - 9.0).abs() < 1e-9);
            }
            _ => panic!("bowl"),
        }
        match &p.ops[3] {
            PaintOp::NeonFillCircle { x, y, radius, glow, .. } => {
                assert!((x - 104.0).abs() < 1e-9);
                assert!((y - 186.0).abs() < 1e-9, "top + size*.14");
                assert!((radius - 3.5).abs() < 1e-9);
                assert!((glow - 9.0).abs() < 1e-9);
            }
            _ => panic!("olive"),
        }
    }

    #[test]
    fn bar_sign_positions_cocktail_title_and_mark() {
        let rect = KowloonSignRect { x: 0.0, y: 0.0, width: 390.0, height: 46.0 };
        let paint =
            KowloonBarSignPaint { font: FONT, title: "夜の歌", neon: "#ffb547", glass: "#3fe8ff", mark: "#ff4fb0" };
        let p = paint_kowloon_bar_sign(rect, &paint, &fake_measure);
        // markWidth 32.2, markX 365.85, markPx 16.56.
        let marks: Vec<_> = p
            .ops
            .iter()
            .filter_map(|op| match op {
                PaintOp::NeonText { text, x, y, px, weight, .. } if text == "酒" || text == "吧" => {
                    Some((text.clone(), *x, *y, *px, *weight))
                }
                _ => None,
            })
            .collect();
        assert_eq!(marks.len(), 2);
        assert!((marks[0].1 - 365.85).abs() < 1e-6);
        assert!((marks[0].2 - 13.34).abs() < 1e-6);
        assert!((marks[1].2 - 32.66).abs() < 1e-6);
        assert!((marks[0].3 - 16.56).abs() < 1e-6);
        assert_eq!(marks[0].4, 800);
        let title = p
            .ops
            .iter()
            .find_map(|op| match op {
                PaintOp::NeonText { text, x, y, px, weight, .. } if text == "夜の歌" => Some((*x, *y, *px, *weight)),
                _ => None,
            })
            .unwrap();
        // left 52.9, right 348.14, centre 200.52, y 24.84.
        assert!((title.0 - 200.52).abs() < 1e-6);
        assert!((title.1 - 24.84).abs() < 1e-6);
        assert!(title.2 <= 27.6 + 1e-9);
        assert_eq!(title.3, FONT.weight, "bar title keeps the content font weight");
    }

    #[test]
    fn transform_restores_after_rotated_text() {
        let style = neon_style();
        let paint =
            KowloonSignPaint { font: FONT, text: "MEMORY TRADE", vertical: true, style: &style, caption: Some("CLUB") };
        let p = paint_kowloon_sign(rect(), &paint, &fake_measure);
        let caption = p.ops.iter().find(|op| matches!(op, PaintOp::GlowText { text, .. } if text == "CLUB")).unwrap();
        match caption {
            PaintOp::GlowText { transform, .. } => {
                assert_eq!(*transform, Transform::IDENTITY, "caption is outside the rotated save/restore")
            }
            _ => panic!(),
        }
    }
}
