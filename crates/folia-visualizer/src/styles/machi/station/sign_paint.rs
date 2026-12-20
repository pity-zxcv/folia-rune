// Port of machi/scenes/station/stationSignPaint.ts — every sign canvas as paint-op IR:
// canopy fascia, price pylon with seven-segment digits, and the motel neon boards.

use crate::styles::machi::paint_ir::{MachiFont, Measure, PaintOp, Painter, fit_font};

/// Inputs the canopy face needs from the station/brand metadata.
pub struct CanopyPaintInput<'a> {
    pub font: MachiFont,
    pub name: &'a str,
    pub icon: &'a str,
    pub fallbacks: &'a [&'a str],
    pub base: &'a str,
    pub text: &'a str,
    pub brand: [&'a str; 3],
}

/// Canopy fascia: brand badge and icon, fitted station name, and the pill-shaped SELF tag.
pub fn paint_station_canopy(width: f64, height: f64, input: &CanopyPaintInput, measure: &Measure) -> Painter {
    let mut p = Painter::new();
    p.fill_rect(0.0, 0.0, width, height, input.base);
    let badge = height * 0.86;
    let badge_x = height * 0.2;
    p.fill_circle(badge_x + badge / 2.0, height / 2.0, badge / 2.0, input.brand[0]);
    p.icon_with_fallbacks(
        input.icon,
        input.fallbacks,
        badge_x + badge * 0.2,
        height / 2.0 - badge * 0.3,
        badge * 0.6,
        "#ffffff",
        2.4,
    );
    let tag_width = height * 1.7;
    let text_left = badge_x + badge + height * 0.3;
    let text_right = width - tag_width - height * 0.3;
    let font_px = fit_font(measure, input.name, text_right - text_left, height * 0.62, 8.0);
    p.text(input.name, text_left, height * 0.53, font_px, input.font.weight, input.text, -1.0, 1.0);
    p.fill_round_rect(
        width - tag_width - height * 0.12,
        height * 0.16,
        tag_width,
        height * 0.68,
        height * 0.12,
        input.brand[2],
    );
    let self_px = fit_font(measure, "SELF", tag_width * 0.8, height * 0.46, 8.0);
    p.text("SELF", width - tag_width / 2.0 - height * 0.12, height * 0.53, self_px, 800, "#ffffff", 0.0, 1.0);
    p
}

/// Seven-segment membership. Index order matches the original: 0..9, '-', ' '.
pub const SEVEN_SEGMENTS: [&str; 12] =
    ["abcdef", "bc", "abdeg", "abcdg", "bcfg", "acdfg", "acdefg", "abc", "abcdefg", "abcdfg", "g", ""];

fn horizontal_segment(x: f64, y: f64, length: f64, thickness: f64) -> Vec<[f64; 2]> {
    vec![
        [x + thickness * 0.5, y],
        [x + thickness, y - thickness * 0.5],
        [x + length - thickness, y - thickness * 0.5],
        [x + length - thickness * 0.5, y],
        [x + length - thickness, y + thickness * 0.5],
        [x + thickness, y + thickness * 0.5],
    ]
}

fn vertical_segment(x: f64, y: f64, length: f64, thickness: f64) -> Vec<[f64; 2]> {
    vec![
        [x, y + thickness * 0.5],
        [x + thickness * 0.5, y + thickness],
        [x + thickness * 0.5, y + length - thickness],
        [x, y + length - thickness * 0.5],
        [x - thickness * 0.5, y + length - thickness],
        [x - thickness * 0.5, y + thickness],
    ]
}

fn segment_key(ch: char) -> &'static str {
    match ch {
        '0'..='9' => SEVEN_SEGMENTS[ch as usize - '0' as usize],
        '-' => SEVEN_SEGMENTS[10],
        _ => SEVEN_SEGMENTS[11],
    }
}

/// Draw one seven-segment digit or separator glyph; inactive segments keep the faint off colour.
pub fn draw_seven_segment(p: &mut Painter, ch: char, x: f64, y: f64, width: f64, height: f64, on: &str, off: &str) {
    let thickness = width * 0.18;
    let half = height / 2.0;
    let active = segment_key(ch);
    let mut push = |letter: char, points: Vec<[f64; 2]>| {
        p.fill_path(&points, if active.contains(letter) { on } else { off });
    };
    push('a', horizontal_segment(x, y + thickness * 0.5, width, thickness));
    push('g', horizontal_segment(x, y + half, width, thickness));
    push('d', horizontal_segment(x, y + height - thickness * 0.5, width, thickness));
    push('f', vertical_segment(x + thickness * 0.5, y, half, thickness));
    push('e', vertical_segment(x + thickness * 0.5, y + half, half, thickness));
    push('b', vertical_segment(x + width - thickness * 0.5, y, half, thickness));
    push('c', vertical_segment(x + width - thickness * 0.5, y + half, half, thickness));
}

/// Width of a digit string in digit-height units, including the digit separator gaps.
pub fn digit_span(value: &str) -> f64 {
    let chars: Vec<char> = value.chars().collect();
    let mut total = 0.0;
    for (index, ch) in chars.iter().enumerate() {
        total += if *ch == ':' { 0.26 } else { 0.52 };
        if index > 0 {
            let prev = chars[index - 1];
            if *ch != ':' && prev != ':' {
                total += 0.52 * 0.32;
            }
        }
    }
    total
}

pub struct PylonRow<'a> {
    pub label: &'a str,
    pub digits: &'a str,
}

pub struct PylonPaintInput<'a> {
    pub font: MachiFont,
    pub icon: &'a str,
    pub fallbacks: &'a [&'a str],
    pub brand: [&'a str; 3],
    pub rows: &'a [PylonRow<'a>],
    pub digit: &'a str,
}

/// The price pylon: header strip and rows with right-aligned orange seven-segment digits.
pub fn paint_station_pylon(width: f64, height: f64, input: &PylonPaintInput, measure: &Measure) -> Painter {
    let rows = input.rows;
    let digit_color = input.digit;
    let mut p = Painter::new();
    p.fill_rect(0.0, 0.0, width, height, "#f4f2ec");
    let head = height * 0.34;
    p.fill_rect(0.0, 0.0, width, head, input.brand[0]);
    p.fill_rect(0.0, head - height * 0.025, width, height * 0.025, input.brand[2]);
    p.icon_with_fallbacks(
        input.icon,
        input.fallbacks,
        width / 2.0 - head * 0.31,
        head * 0.08,
        head * 0.62,
        "#ffffff",
        2.3,
    );
    let self_px = fit_font(measure, "SELF", width * 0.8, head * 0.2, 8.0);
    p.text("SELF", width / 2.0, head * 0.84, self_px, 800, "#ffffff", 0.0, 1.0);

    let row_top = head + height * 0.03;
    let row_height = (height - row_top - height * 0.03) / rows.len().max(1) as f64;
    let widest = rows.iter().map(|row| digit_span(row.digits)).fold(1.0_f64, f64::max);
    let panel_top = row_height * 0.06;
    let panel_height = row_height * 0.88;
    let label_band = panel_height * 0.28;
    let digit_area = panel_height - label_band - panel_height * 0.06;
    let digit_height = (digit_area * 0.88).min((width * 0.8) / widest);
    let digit_width = digit_height * 0.52;
    let digit_gap = digit_width * 0.32;
    let colon_width = digit_width * 0.5;
    for (index, row) in rows.iter().enumerate() {
        let y = row_top + index as f64 * row_height;
        p.fill_rect(width * 0.05, y + panel_top, width * 0.9, panel_height, "#16191f");
        let label_px = fit_font(measure, row.label, width * 0.78, label_band * 0.62, 8.0);
        p.text(
            row.label,
            width * 0.1,
            y + panel_top + label_band * 0.58,
            label_px,
            input.font.weight,
            "#e8eaee",
            -1.0,
            1.0,
        );
        let mut x = width * 0.9 - digit_span(row.digits) * digit_height;
        let digit_y = y + panel_top + label_band + (digit_area - digit_height) / 2.0;
        let chars: Vec<char> = row.digits.chars().collect();
        for (char_index, ch) in chars.iter().enumerate() {
            if char_index > 0 {
                let prev = chars[char_index - 1];
                if *ch != ':' && prev != ':' {
                    x += digit_gap;
                }
            }
            if *ch == ':' {
                p.fill_circle(x + colon_width * 0.5, digit_y + digit_height * 0.32, digit_width * 0.09, digit_color);
                p.fill_circle(x + colon_width * 0.5, digit_y + digit_height * 0.72, digit_width * 0.09, digit_color);
                x += colon_width;
            } else {
                draw_seven_segment(
                    &mut p,
                    *ch,
                    x,
                    digit_y,
                    digit_width,
                    digit_height,
                    digit_color,
                    "rgba(255,255,255,0.05)",
                );
                x += digit_width;
            }
        }
    }
    p
}

/// Tall vertical MOTEL neon sign.
pub fn paint_motel_tall(width: f64, height: f64, neon: &str) -> Painter {
    let mut p = Painter::new();
    p.fill_rect(0.0, 0.0, width, height, "#10161c");
    let letters = ['M', 'O', 'T', 'E', 'L'];
    let step = height / (letters.len() as f64 + 0.2);
    let px = (width * 0.72).min(step * 0.86);
    for (index, letter) in letters.iter().enumerate() {
        let s = letter.to_string();
        p.neon_text(&s, width / 2.0, step * (index as f64 + 0.6), px, 800, neon, 0.0, width * 0.08);
    }
    p
}

/// Motel name board, fitted then painted as neon tubing.
pub fn paint_motel_name(width: f64, height: f64, title: &str, neon: &str, measure: &Measure) -> Painter {
    let mut p = Painter::new();
    p.fill_rect(0.0, 0.0, width, height, "#10161c");
    let px = fit_font(measure, title, width * 0.86, height * 0.62, 8.0);
    p.neon_text(title, width / 2.0, height * 0.54, px, 800, neon, 0.0, height * 0.1);
    p
}

/// NO VACANCY board: NO is lit only when the motel is full; VACANCY is always green.
pub fn paint_motel_vacancy(width: f64, height: f64, full: bool) -> Painter {
    let mut p = Painter::new();
    p.fill_rect(0.0, 0.0, width, height, "#10161c");
    let px = height * 0.62;
    if full {
        p.neon_text("NO", width * 0.05, height * 0.55, px, 800, "#ff3b4a", -1.0, height * 0.12);
    } else {
        p.text("NO", width * 0.05, height * 0.55, px, 800, "#3a2328", -1.0, 1.0);
    }
    p.neon_text("VACANCY", width * 0.95, height * 0.55, px, 800, "#58f0a0", 1.0, height * 0.12);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure_40(text: &str) -> f64 {
        text.chars().count() as f64 * 40.0
    }

    #[test]
    fn canopy_layout_places_badge_name_and_self_tag() {
        let input = CanopyPaintInput {
            font: MachiFont { weight: 700 },
            name: "夜間給油",
            icon: "fuel",
            fallbacks: &[],
            base: "#f3f1eb",
            text: "#1a1c20",
            brand: ["#e33", "#fc0", "#06c"],
        };
        let p = paint_station_canopy(460.0, 68.0, &input, &measure_40);
        match &p.ops[0] {
            PaintOp::FillRect { w, h, color, .. } => assert_eq!((*w, *h, color.as_str()), (460.0, 68.0, "#f3f1eb")),
            _ => panic!("base first"),
        }
        assert!(
            p.ops.iter().any(|op| matches!(op, PaintOp::FillCircle { x, .. } if (*x - 13.6 - 29.24).abs() < 0.1)),
            "badge circle near the left"
        );
        let self_text = p
            .ops
            .iter()
            .find(|op| matches!(op, PaintOp::Text { text, weight, .. } if text == "SELF" && *weight == 800));
        assert!(self_text.is_some(), "SELF tag is bold");
    }

    #[test]
    fn seven_segment_digits_have_exact_membership() {
        assert_eq!(segment_key('8'), "abcdefg");
        assert_eq!(segment_key('4'), "bcfg");
        assert_eq!(segment_key('-'), "g");
        assert_eq!(segment_key(' '), "");
    }

    #[test]
    fn seven_segment_paints_seven_paths_and_marks_inactive_segments() {
        let mut p = Painter::new();
        draw_seven_segment(&mut p, '1', 0.0, 0.0, 30.0, 60.0, "#ff5a3c", "off");
        let paths: Vec<_> = p
            .ops
            .iter()
            .filter_map(|op| match op {
                PaintOp::FillPath { points, color } => Some((points, color)),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 7);
        assert_eq!(paths.iter().filter(|(_, color)| color.as_str() == "#ff5a3c").count(), 2, "digit 1 lights b+c");
        assert!(paths.iter().all(|(points, _)| points.len() == 6));
    }

    #[test]
    fn digit_span_follows_colon_and_gap_rules() {
        assert!((digit_span("0") - 0.52).abs() < 1e-9);
        assert!((digit_span("00") - (0.52 * 2.0 + 0.52 * 0.32)).abs() < 1e-9);
        assert!((digit_span("0:0") - (0.52 + 0.26 + 0.52)).abs() < 1e-9);
    }

    #[test]
    fn pylon_rows_are_dark_panels_with_right_aligned_digits() {
        let rows = [
            PylonRow { label: "レギュラー", digits: "12:34" },
            PylonRow { label: "ハイオク", digits: "  45" },
            PylonRow { label: "軽油", digits: "---" },
        ];
        let input = PylonPaintInput {
            font: MachiFont { weight: 700 },
            icon: "fuel",
            fallbacks: &[],
            brand: ["#e33", "#fc0", "#06c"],
            rows: &rows,
            digit: "#ff5a3c",
        };
        let p = paint_station_pylon(200.0, 300.0, &input, &measure_40);
        let panels =
            p.ops.iter().filter(|op| matches!(op, PaintOp::FillRect { color, .. } if color == "#16191f")).count();
        assert_eq!(panels, 3);
        assert!(
            p.ops.iter().any(|op| matches!(op, PaintOp::FillCircle { color, .. } if color == "#ff5a3c")),
            "colon dots"
        );
        assert!(
            p.ops.iter().filter(|op| matches!(op, PaintOp::FillPath { color, .. } if color == "#ff5a3c")).count() > 20,
            "segments emitted"
        );
    }

    #[test]
    fn motel_tall_letters_are_neon_and_evenly_stepped() {
        let p = paint_motel_tall(100.0, 300.0, "#58f0a0");
        let neon: Vec<_> = p
            .ops
            .iter()
            .filter_map(|op| match op {
                PaintOp::NeonText { text, y, tube_glow, .. } => Some((text.clone(), *y, *tube_glow)),
                _ => None,
            })
            .collect();
        assert_eq!(neon.len(), 5);
        assert_eq!(neon[0].0, "M");
        assert!(neon[1].1 > neon[0].1);
        assert_eq!(neon[0].2, 8.0);
    }

    #[test]
    fn vacancy_no_lights_only_when_full() {
        let vacant = paint_motel_vacancy(200.0, 60.0, false);
        assert!(
            vacant
                .ops
                .iter()
                .any(|op| matches!(op, PaintOp::Text { text, color, .. } if text == "NO" && color == "#3a2328"))
        );
        let full = paint_motel_vacancy(200.0, 60.0, true);
        assert!(
            full.ops
                .iter()
                .any(|op| matches!(op, PaintOp::NeonText { text, color, .. } if text == "NO" && color == "#ff3b4a"))
        );
        assert!(
            full.ops.iter().any(
                |op| matches!(op, PaintOp::NeonText { text, color, .. } if text == "VACANCY" && color == "#58f0a0")
            )
        );
    }
}
