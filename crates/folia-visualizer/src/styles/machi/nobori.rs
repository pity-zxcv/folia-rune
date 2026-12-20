// Port of machi/engine/actors/nobori.ts — the nobori flags: tall cloth banners on the lot edge
// waving in the wind. The wave runs in the vertex shader in the original — a pure function of
// position and ambient time ported here for both the GPU port and tests. The vertical text
// layout (CJK characters stacked, latin rotated 90°) ports exactly.

use super::mesh_ir::{MaterialRef, Node, Primitive};
use super::paint_ir::{MachiFont, Measure, Painter, is_cjk};

/// The flag cloth dimensions: width along the pole-outward x, height vertical, bottom edge
/// height above ground.
pub const FLAG_WIDTH: f64 = 0.46;
pub const FLAG_HEIGHT: f64 = 1.5;
pub const FLAG_BOTTOM: f64 = 0.62;
pub const WAVE_SEGMENTS: u32 = 10;

/// The cloth wave displacement (z outward, x pulled in slightly) at a cloth-local position.
/// `u` grows with distance from the pole — the free edge waves widest. Pure in ambient time:
/// paused, the flags freeze mid-swing.
pub fn wave_displacement(x: f64, y: f64, time: f64, wind: f64, phase: f64) -> [f64; 2] {
    let u = (x / FLAG_WIDTH).clamp(0.0, 1.0);
    let wave = (x * 7.0 - time * (3.2 + wind * 2.0) + phase + y * 1.3).sin()
        + 0.4 * (x * 13.0 - time * 5.1 + phase * 1.7).sin();
    let z = wave * u * (0.035 + 0.05 * wind);
    let pull = -wave.abs() * u * 0.012;
    [pull, z]
}

/// Vertical typesetting: CJK characters stack one per line, latin text rotates 90° and runs
/// down. Returns per-glyph (text, x, y, px, rotated) rows. Shrinks to fit the span.
pub struct VerticalLayout {
    /// (glyph, x, y, rotated) — rotated latin is a single row turned 90°.
    pub rows: Vec<(String, f64, f64, bool)>,
    pub px: f64,
}

pub fn layout_vertical(
    text: &str,
    x: f64,
    top: f64,
    bottom: f64,
    max_width: f64,
    measure: &dyn Fn(&str) -> f64,
) -> VerticalLayout {
    let chars: Vec<char> = text.trim().chars().collect();
    let chars = if chars.is_empty() { vec![' '] } else { chars };
    let latin = !text.chars().any(is_cjk);
    let available = bottom - top;
    if latin {
        let mut px = max_width * 0.8;
        let width = measure(text) * px / 100.0;
        if width > available {
            px *= available / width;
        }
        return VerticalLayout { rows: vec![(text.to_string(), x, (top + bottom) / 2.0, true)], px };
    }
    let px = (max_width * 0.82).min(available / chars.len() as f64 / 1.04);
    let step = px * 1.04;
    let start = top + (available - step * chars.len() as f64) / 2.0 + step / 2.0;
    let rows =
        chars.iter().enumerate().map(|(index, c)| (c.to_string(), x, start + index as f64 * step, false)).collect();
    VerticalLayout { rows, px }
}

/// The flag pole/bar/base geometry: heights and lengths for the mesh builder.
pub const POLE_HEIGHT: f64 = FLAG_BOTTOM + FLAG_HEIGHT + 0.12;
pub const BAR_LENGTH: f64 = FLAG_WIDTH + 0.04;

/// One flag's ground placement and facing, matching the original actor's spot data.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoboriSpot {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub rotation_y: f64,
}

/// The painted face content: brand background, ink colour, vertical text and an optional top icon.
pub struct NoboriFace<'a> {
    pub background: &'a str,
    pub ink: &'a str,
    pub text: &'a str,
    pub icon: Option<&'a str>,
}

/// The 128×416 canvas recipe from the original actor: white cloth strips top and bottom,
/// a darker pole sleeve on the left, optional icon, then vertical text. The output is paint
/// IR so the same rasterizer that paints the signs paints the flags.
pub fn paint_flag(width: f64, height: f64, face: &NoboriFace<'_>, font: MachiFont, measure: &Measure) -> Painter {
    let mut p = Painter::new();
    p.fill_rect(0.0, 0.0, width, height, face.background);
    p.fill_rect(0.0, height * 0.03, width, height * 0.012, "rgba(255,255,255,0.85)");
    p.fill_rect(0.0, height * 0.955, width, height * 0.012, "rgba(255,255,255,0.85)");
    p.fill_rect(0.0, 0.0, width * 0.08, height, "rgba(0,0,0,0.18)");
    let mut top = height * 0.07;
    if let Some(icon) = face.icon {
        let size = width * 0.62;
        p.icon(icon, (width - size) / 2.0 + width * 0.03, top, size, face.ink, 2.2);
        top += size + height * 0.03;
    }
    let layout = layout_vertical(face.text, width * 0.53, top, height * 0.93, width, measure);
    for (text, x, y, rotated) in &layout.rows {
        if *rotated {
            p.save();
            p.translate(*x, *y);
            p.rotate(std::f64::consts::FRAC_PI_2);
            p.text(text, 0.0, 0.0, layout.px, font.weight, face.ink, 0.0, 1.0);
            p.restore();
        } else {
            p.text(text, *x, *y, layout.px, font.weight, face.ink, 0.0, 1.0);
        }
    }
    p
}

fn toon(key: &str) -> MaterialRef {
    MaterialRef::Toon(key.to_string())
}

/// The static part of every flag: pole, horizontal cloth bar and weighted base. Cloth is
/// rendered separately because its vertices wave every frame; placements are still the same
/// group transform as the original actor, so the cloth and supports share one pose path.
pub fn support_group(spots: &[NoboriSpot]) -> Node {
    let flags = spots
        .iter()
        .enumerate()
        .map(|(index, spot)| {
            let pole = Node::mesh(
                Primitive::Cylinder { radius_top: 0.018, radius_bottom: 0.022, height: POLE_HEIGHT, segments: 6 },
                toon("white"),
                "Pole",
            )
            .at(0.0, POLE_HEIGHT / 2.0, 0.0);
            let bar = Node::mesh(
                Primitive::Cylinder { radius_top: 0.012, radius_bottom: 0.012, height: BAR_LENGTH, segments: 5 },
                toon("white"),
                "Bar",
            )
            .at(FLAG_WIDTH / 2.0, FLAG_BOTTOM + FLAG_HEIGHT + 0.01, 0.0)
            .rotated_euler(0.0, 0.0, std::f64::consts::FRAC_PI_2);
            let base = Node::mesh(
                Primitive::Cylinder { radius_top: 0.14, radius_bottom: 0.16, height: 0.12, segments: 10 },
                toon("darkMetal"),
                "Base",
            )
            .at(0.0, 0.06, 0.0);
            Node::group(&format!("Nobori{index}"), vec![pole, bar, base])
                .at(spot.x, spot.y, spot.z)
                .rotated_y(spot.rotation_y)
        })
        .collect();
    Node::group("Nobori/supports", flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(text: &str) -> f64 {
        text.chars().map(|c| if is_cjk(c) { 100.0 } else { 50.0 }).sum()
    }

    #[test]
    fn wave_is_pure_in_time() {
        assert_eq!(wave_displacement(0.3, 1.0, 5.0, 0.5, 0.0), wave_displacement(0.3, 1.0, 5.0, 0.5, 0.0));
    }

    #[test]
    fn wave_grows_away_from_the_pole() {
        let near = wave_displacement(0.02, 1.0, 3.0, 0.5, 0.0)[1].abs();
        let far = wave_displacement(0.45, 1.0, 3.0, 0.5, 0.0)[1].abs();
        // Statistically across time the free edge dominates; check several phases.
        let mut far_wins = 0;
        for tick in 0..50 {
            let t = tick as f64 * 0.13;
            if wave_displacement(0.45, 1.0, t, 0.5, 0.0)[1].abs() >= wave_displacement(0.02, 1.0, t, 0.5, 0.0)[1].abs()
            {
                far_wins += 1;
            }
        }
        assert!(far_wins > 40, "the free edge waves widest: {far_wins}/50, {near} vs {far}");
    }

    #[test]
    fn cjk_text_stacks_vertically() {
        let layout = layout_vertical("夜の歌", 0.5, 0.0, 1.4, 0.4, &measure);
        assert_eq!(layout.rows.len(), 3, "one row per character");
        assert!(!layout.rows[0].3, "not rotated");
        assert!(layout.rows[1].2 > layout.rows[0].2, "descending");
    }

    #[test]
    fn latin_text_rotates_as_one_row() {
        let layout = layout_vertical("OPEN", 0.5, 0.0, 1.4, 0.4, &measure);
        assert_eq!(layout.rows.len(), 1);
        assert!(layout.rows[0].3, "rotated 90°");
    }

    #[test]
    fn long_text_shrinks_to_fit() {
        let short = layout_vertical("歌", 0.5, 0.0, 1.4, 0.4, &measure);
        let long = layout_vertical("これはとてもながいのぼりのぶんです", 0.5, 0.0, 1.4, 0.4, &measure);
        assert!(long.px < short.px, "longer text, smaller type");
    }

    #[test]
    fn paint_recipe_has_strips_sleeve_icon_and_text() {
        let face = NoboriFace { background: "#123456", ink: "#ffffff", text: "おでん", icon: Some("flame") };
        let measure = |text: &str| text.chars().count() as f64 * 100.0;
        let p = paint_flag(128.0, 416.0, &face, MachiFont { weight: 700 }, &measure);
        let strips = p
            .ops
            .iter()
            .filter(|op| matches!(op, crate::styles::machi::paint_ir::PaintOp::FillRect { color, .. } if color == "rgba(255,255,255,0.85)"))
            .count();
        assert_eq!(strips, 2, "top and bottom cloth strips");
        assert!(p.ops.iter().any(|op| matches!(op, crate::styles::machi::paint_ir::PaintOp::FillRect { x, w, color, .. } if *x == 0.0 && (*w - 128.0 * 0.08).abs() < 1e-9 && color == "rgba(0,0,0,0.18)")), "pole sleeve");
        assert!(
            p.ops
                .iter()
                .any(|op| matches!(op, crate::styles::machi::paint_ir::PaintOp::Icon { name, .. } if name == "flame"))
        );
        assert_eq!(
            p.ops.iter().filter(|op| matches!(op, crate::styles::machi::paint_ir::PaintOp::Text { .. })).count(),
            3
        );
    }

    #[test]
    fn support_geometry_uses_actor_dimensions() {
        let group = support_group(&[NoboriSpot { x: 1.0, y: 0.2, z: 3.0, rotation_y: 0.4 }]);
        let flag = group.find("Nobori0").expect("flag group");
        assert_eq!(flag.mesh_count(), 3, "pole, bar and base");
        let pole = group.find("Pole").expect("pole");
        match pole {
            Node::Mesh { primitive: Primitive::Cylinder { radius_top, radius_bottom, height, segments }, .. } => {
                assert_eq!((*radius_top, *radius_bottom, *segments), (0.018, 0.022, 6));
                assert!((*height - (FLAG_BOTTOM + FLAG_HEIGHT + 0.12)).abs() < 1e-9);
            }
            _ => panic!("pole cylinder"),
        }
    }
}
