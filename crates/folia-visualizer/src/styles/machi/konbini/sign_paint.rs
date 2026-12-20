// Port of machi/scenes/konbini/konbiniSignPaint.ts — the konbini's sign painting as paint-op
// IR: the fascia (icon logo + store name), the pylon lightbox, the window posters, the neon
// icon behind the glass, the rooftop logo on the ad tower, the A-frame chalkboard. Shared
// font fitting, wrapping and icon strokes live in engine/paint_ir (the original's signRaster).

use crate::styles::machi::paint_ir::{MachiFont, Measure, Painter, fit_font, wrap_text};

/// The fascia: a circular logo badge on the left, the store name (the song title) in the
/// middle, a small 24H tag on the right.
pub struct FasciaPaint<'a> {
    pub font: MachiFont,
    pub title: &'a str,
    pub icon: &'a str,
    pub fallbacks: &'a [&'a str],
    pub base: &'a str,
    pub text: &'a str,
    pub brand: [&'a str; 3],
}

pub fn paint_fascia(width: f64, height: f64, paint: &FasciaPaint, measure: &Measure) -> Painter {
    let mut p = Painter::new();
    p.fill_rect(0.0, 0.0, width, height, paint.base);
    let badge = height * 0.86;
    let badge_x = height * 0.3;
    let badge_y = (height - badge) / 2.0;
    p.fill_circle(badge_x + badge / 2.0, badge_y + badge / 2.0, badge / 2.0, paint.brand[0]);
    p.icon_with_fallbacks(
        paint.icon,
        paint.fallbacks,
        badge_x + badge * 0.2,
        badge_y + badge * 0.2,
        badge * 0.6,
        "#ffffff",
        2.4,
    );
    let tag_width = height * 1.5;
    let text_left = badge_x + badge + height * 0.35;
    let text_right = width - tag_width - height * 0.3;
    let px = fit_font(measure, paint.title, text_right - text_left, height * 0.6, 8.0);
    p.text(paint.title, text_left, height * 0.53, px, paint.font.weight, paint.text, -1.0, 1.0);
    // The 24H tag in the third brand color.
    p.fill_round_rect(
        width - tag_width - height * 0.15,
        height * 0.18,
        tag_width,
        height * 0.64,
        height * 0.12,
        paint.brand[2],
    );
    let tag_px = fit_font(measure, "24H", tag_width * 0.8, height * 0.42, 8.0);
    p.text("24H", width - tag_width / 2.0 - height * 0.15, height * 0.52, tag_px, 800, "#ffffff", 0.0, 1.0);
    p
}

/// The pylon lightbox: brand color up top with the big icon, white below with 24 HOURS.
pub struct PylonPaint<'a> {
    pub font: MachiFont,
    pub icon: &'a str,
    pub fallbacks: &'a [&'a str],
    pub base: &'a str,
    pub brand: [&'a str; 3],
}

pub fn paint_pylon(width: f64, height: f64, paint: &PylonPaint, measure: &Measure) -> Painter {
    let mut p = Painter::new();
    p.fill_rect(0.0, 0.0, width, height, paint.base);
    p.fill_rect(0.0, 0.0, width, height * 0.58, paint.brand[0]);
    p.fill_rect(0.0, height * 0.58, width, height * 0.05, paint.brand[2]);
    let icon_size = height * 0.44;
    p.icon_with_fallbacks(
        paint.icon,
        paint.fallbacks,
        (width - icon_size) / 2.0,
        height * 0.07,
        icon_size,
        "#ffffff",
        2.6,
    );
    let big = fit_font(measure, "24", width * 0.5, height * 0.26, 8.0);
    p.text("24", width * 0.32, height * 0.8, big, 800, paint.brand[2], 0.0, 1.0);
    let small = fit_font(measure, "HOURS", width * 0.36, height * 0.12, 8.0);
    p.text("HOURS", width * 0.66, height * 0.8, small, paint.font.weight, "#2a2f3a", 0.0, 1.0);
    p
}

/// A window poster: colored ground, big icon, heading (artist/album), a little rotated tag.
pub struct PosterPaint<'a> {
    pub font: MachiFont,
    pub heading: &'a str,
    pub body: &'a str,
    pub icon: &'a str,
    pub fallbacks: &'a [&'a str],
    pub background: &'a str,
    pub ink: &'a str,
    pub accent: &'a str,
    pub tag: &'a str,
}

pub fn paint_poster(width: f64, height: f64, paint: &PosterPaint, measure: &Measure) -> Painter {
    let mut p = Painter::new();
    p.fill_rect(0.0, 0.0, width, height, paint.background);
    p.stroke_rect(width * 0.05, width * 0.05, width * 0.9, height - width * 0.1, paint.ink, width * 0.02, 0.18);
    let icon_size = width * 0.5;
    p.icon_with_fallbacks(
        paint.icon,
        paint.fallbacks,
        (width - icon_size) / 2.0,
        height * 0.12,
        icon_size,
        paint.ink,
        2.4,
    );
    let heading_px = fit_font(measure, paint.heading, width * 0.84, width * 0.15, 8.0);
    let lines = wrap_text(measure, paint.heading, width * 0.84, 2, heading_px);
    for (index, line) in lines.iter().enumerate() {
        p.text(
            line,
            width / 2.0,
            height * 0.62 + index as f64 * heading_px * 1.15,
            heading_px,
            paint.font.weight,
            paint.ink,
            0.0,
            1.0,
        );
    }
    let body_px = fit_font(measure, paint.body, width * 0.8, width * 0.075, 8.0);
    p.text(
        paint.body,
        width / 2.0,
        height * 0.86,
        body_px,
        (paint.font.weight as i64 - 300).max(400) as u32,
        paint.ink,
        0.0,
        0.75,
    );
    // The rotated corner tag.
    p.save();
    p.translate(width * 0.78, height * 0.07);
    p.rotate(0.22);
    p.fill_round_rect(-width * 0.17, -width * 0.06, width * 0.34, width * 0.12, width * 0.03, paint.accent);
    let tag_px = fit_font(measure, paint.tag, width * 0.28, width * 0.08, 8.0);
    p.text(paint.tag, 0.0, width * 0.005, tag_px, 800, "#ffffff", 0.0, 1.0);
    p.restore();
    p
}

/// The roof logo on the ad tower: a brand-color triangle, two inset stroke rings, the big
/// theme icon in the middle rotated to face the default camera.
pub struct RoofLogoPaint<'a> {
    /// Triangle corners in canvas pixels.
    pub corners: Vec<[f64; 2]>,
    pub icon: &'a str,
    pub fallbacks: &'a [&'a str],
    pub brand: [&'a str; 3],
    /// The icon's rotation in the canvas (radians).
    pub rotation: f64,
}

pub fn paint_roof_logo(width: f64, _height: f64, paint: &RoofLogoPaint, _measure: &Measure) -> Painter {
    let mut p = Painter::new();
    p.fill_path(&paint.corners, paint.brand[0]);
    let cx = paint.corners.iter().map(|c| c[0]).sum::<f64>() / paint.corners.len() as f64;
    let cy = paint.corners.iter().map(|c| c[1]).sum::<f64>() / paint.corners.len() as f64;
    let inset = |scale: f64| -> Vec<[f64; 2]> {
        paint.corners.iter().map(|c| [cx + (c[0] - cx) * scale, cy + (c[1] - cy) * scale]).collect()
    };
    p.stroke_path(&inset(0.86), paint.brand[1], width * 0.022);
    p.stroke_path(&inset(0.78), paint.brand[2], width * 0.014);
    let radius = paint.corners.iter().map(|c| (c[0] - cx).hypot(c[1] - cy)).fold(f64::INFINITY, f64::min);
    let size = radius * 0.62;
    p.save();
    p.translate(cx, cy);
    p.rotate(paint.rotation);
    p.icon_with_fallbacks(paint.icon, paint.fallbacks, -size / 2.0, -size / 2.0, size, "#ffffff", 2.6);
    p.restore();
    p
}

/// The neon icon behind the window: a glowing line icon on transparent ground, additive.
pub fn paint_neon(width: f64, height: f64, icon: &str, fallbacks: &[&str], color: &str) -> Painter {
    let mut p = Painter::new();
    let size = width.min(height) * 0.7;
    let x = (width - size) / 2.0;
    let y = (height - size) / 2.0;
    // The original strokes twice: once wide and colored with a big blur halo, once thin and
    // near-white for the hot core. The glow field carries the halo magnitudes.
    p.neon_icon_with_fallbacks(icon, fallbacks, x, y, size, color, 1.6, size * 0.12);
    p.neon_icon_with_fallbacks(icon, fallbacks, x, y, size, "#ffffff", 0.6, size * 0.04);
    p
}

/// The A-frame chalkboard: wooden frame, chalk writing.
pub struct AFramePaint<'a> {
    pub font: MachiFont,
    pub heading: &'a str,
    pub title: &'a str,
    pub note: &'a str,
    pub icon: &'a str,
    pub fallbacks: &'a [&'a str],
    pub chalk: &'a str,
    pub accent: &'a str,
}

pub fn paint_a_frame(width: f64, height: f64, paint: &AFramePaint, measure: &Measure) -> Painter {
    let mut p = Painter::new();
    p.fill_rect(0.0, 0.0, width, height, "#7a5a3a");
    p.fill_rect(width * 0.05, width * 0.05, width * 0.9, height - width * 0.1, "#1f2a25");
    let heading_px = fit_font(measure, paint.heading, width * 0.8, width * 0.09, 8.0);
    p.text(paint.heading, width / 2.0, height * 0.12, heading_px, paint.font.weight, paint.accent, 0.0, 1.0);
    let title_px = fit_font(measure, paint.title, width * 0.82, width * 0.15, width * 0.08);
    let lines = wrap_text(measure, paint.title, width * 0.82, 2, title_px);
    for (index, line) in lines.iter().enumerate() {
        p.text(
            line,
            width / 2.0,
            height * 0.3 + index as f64 * title_px * 1.2,
            title_px,
            paint.font.weight,
            paint.chalk,
            0.0,
            1.0,
        );
    }
    let note_weight = (paint.font.weight as i64 - 300).max(400) as u32;
    let note_lines = wrap_text(measure, paint.note, width * 0.8, 4, width * 0.065);
    for (index, line) in note_lines.iter().enumerate() {
        p.text(
            line,
            width / 2.0,
            height * 0.55 + index as f64 * width * 0.085,
            width * 0.065,
            note_weight,
            paint.chalk,
            0.0,
            0.85,
        );
    }
    p.icon_with_fallbacks(paint.icon, paint.fallbacks, width * 0.38, height * 0.8, width * 0.24, paint.accent, 1.8);
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::paint_ir::{PaintOp, REFERENCE_PX, Transform, is_cjk};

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

    fn texts(p: &Painter) -> Vec<&PaintOp> {
        p.ops.iter().filter(|op| matches!(op, PaintOp::Text { .. })).collect()
    }

    #[test]
    fn fascia_has_badge_title_and_tag() {
        let paint = FasciaPaint {
            font: FONT,
            title: "夜の歌",
            icon: "moon",
            fallbacks: &[],
            base: "#111",
            text: "#eee",
            brand: ["#e00", "#eee", "#00e"],
        };
        let p = paint_fascia(1600.0, 200.0, &paint, &fake_measure);
        assert!(p.ops.iter().any(|op| matches!(op, PaintOp::FillCircle { .. })), "the logo badge");
        let text_ops = texts(&p);
        assert!(text_ops.iter().any(|op| matches!(op, PaintOp::Text { text, .. } if text == "夜の歌")), "the title");
        assert!(text_ops.iter().any(|op| matches!(op, PaintOp::Text { text, .. } if text == "24H")), "the tag");
    }

    #[test]
    fn pylon_paints_the_hours() {
        let paint =
            PylonPaint { font: FONT, icon: "store", fallbacks: &[], base: "#f4f1ea", brand: ["#e00", "#eee", "#00e"] };
        let p = paint_pylon(384.0, 400.0, &paint, &fake_measure);
        assert!(texts(&p).iter().any(|op| matches!(op, PaintOp::Text { text, .. } if text == "24")));
        assert!(texts(&p).iter().any(|op| matches!(op, PaintOp::Text { text, .. } if text == "HOURS")));
        // Two brand band rects plus the base.
        let rects = p.ops.iter().filter(|op| matches!(op, PaintOp::FillRect { .. })).count();
        assert_eq!(rects, 3);
    }

    #[test]
    fn poster_tag_is_rotated() {
        let paint = PosterPaint {
            font: FONT,
            heading: "Artist",
            body: "album",
            icon: "music",
            fallbacks: &[],
            background: "#222",
            ink: "#eee",
            accent: "#e00",
            tag: "NEW",
        };
        let p = paint_poster(256.0, 364.0, &paint, &fake_measure);
        let rotated = p.ops.iter().any(|op| match op {
            PaintOp::FillRoundRect { transform, .. } => (transform.rotate - 0.22).abs() < 1e-9,
            _ => false,
        });
        assert!(rotated, "the corner tag leans");
    }

    #[test]
    fn roof_logo_insets_stroke_toward_centroid() {
        let corners = vec![[100.0, 100.0], [400.0, 100.0], [250.0, 350.0]];
        let paint =
            RoofLogoPaint { corners, icon: "moon", fallbacks: &[], brand: ["#e00", "#eee", "#00e"], rotation: 0.7 };
        let p = paint_roof_logo(512.0, 512.0, &paint, &fake_measure);
        let strokes: Vec<&PaintOp> = p.ops.iter().filter(|op| matches!(op, PaintOp::StrokePath { .. })).collect();
        assert_eq!(strokes.len(), 2, "two inset rings");
        // Icon carries the rotation.
        let icon = p.ops.iter().find(|op| matches!(op, PaintOp::Icon { .. })).unwrap();
        match icon {
            PaintOp::Icon { transform, .. } => assert!((transform.rotate - 0.7).abs() < 1e-9),
            _ => panic!(),
        }
        // The fill itself carries no rotation — only the icon was inside the transform.
        assert!(matches!(p.ops[0], PaintOp::FillPath { .. }));
        let _ = Transform::IDENTITY;
    }

    #[test]
    fn neon_strokes_twice_for_halo_and_core() {
        let p = paint_neon(256.0, 256.0, "flame", &[], "#0ef");
        let icons: Vec<&PaintOp> = p.ops.iter().filter(|op| matches!(op, PaintOp::Icon { .. })).collect();
        assert_eq!(icons.len(), 2);
        match (icons[0], icons[1]) {
            (PaintOp::Icon { glow: outer, color, .. }, PaintOp::Icon { glow: inner, color: core, .. }) => {
                assert!(outer > inner, "the halo pass glows wider");
                assert_eq!(color, "#0ef");
                assert_eq!(core, "#ffffff", "the core runs hot white");
            }
            _ => panic!(),
        }
    }

    #[test]
    fn a_frame_uses_chalk_colors() {
        let paint = AFramePaint {
            font: FONT,
            heading: "本日のおすすめ",
            title: "夜の歌",
            note: "note text",
            icon: "moon",
            fallbacks: &[],
            chalk: "#eee",
            accent: "#fc0",
        };
        let p = paint_a_frame(200.0, 300.0, &paint, &fake_measure);
        let heading = texts(&p)
            .into_iter()
            .find(|op| matches!(op, PaintOp::Text { text, .. } if text == "本日のおすすめ"))
            .unwrap();
        match heading {
            PaintOp::Text { color, .. } => assert_eq!(color, "#fc0", "the heading takes the accent"),
            _ => panic!(),
        }
    }
}
