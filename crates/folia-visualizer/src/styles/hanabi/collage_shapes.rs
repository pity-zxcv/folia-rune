// Original hanabi/collage/collagePainters.ts: the collage piece artwork. The original paints
// onto Canvas 2D and caches textures; here every painter emits a resolution-independent vector
// intermediate representation — flattened contours plus paint operations — which the GPU layer
// tessellates with lyon (fills support holes, matching the original's destination-out cutouts)
// or rasterises once per key. Text-bearing pieces (echo hollow rows, sound headlines, labels,
// sticker labels) emit Text specs: exact measurement is a raster-time concern since browser
// font metrics were never portable, and the painter keys already carry text and size.

use super::collage_plan::{CANDY, CANDY_INK, PatchPattern, StickerShape, StripStyle, TapePattern};

/// The sticker texture's reference side (logical pixels); sprites scale from it.
pub const STICKER_PX: f64 = 112.0;
/// Tape texture reference length×width.
pub const TAPE_LENGTH: f64 = 160.0;
pub const TAPE_WIDTH: f64 = 48.0;

#[derive(Debug, Clone, PartialEq)]
pub enum PaintOp {
    /// Filled contours (nonzero rule) with optional hole contours (the destination-out
    /// cutouts: film sprocket holes, lace eyelets).
    Fill { contours: Vec<Vec<(f64, f64)>>, holes: Vec<Vec<(f64, f64)>>, color: u32, alpha: f64 },
    /// Stroked polylines, round join and cap.
    Stroke { contours: Vec<Vec<(f64, f64)>>, width: f64, color: u32, alpha: f64 },
    /// Text in the rounded pop font, centred at (x, y). `fill` and `stroke` layer in emission
    /// order; px is the font size. max_width shrinks the font to fit (sticker labels).
    Text {
        text: String,
        px: f64,
        x: f64,
        y: f64,
        max_width: Option<f64>,
        fill: Option<(u32, f64)>,
        stroke: Option<(u32, f64, f64)>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CollagePaint {
    pub width: f64,
    pub height: f64,
    pub ops: Vec<PaintOp>,
}

fn fill(contours: Vec<Vec<(f64, f64)>>, color: u32, alpha: f64) -> PaintOp {
    PaintOp::Fill { contours, holes: Vec::new(), color, alpha }
}

fn fill_holes(contours: Vec<Vec<(f64, f64)>>, holes: Vec<Vec<(f64, f64)>>, color: u32, alpha: f64) -> PaintOp {
    PaintOp::Fill { contours, holes, color, alpha }
}

fn stroke(contours: Vec<Vec<(f64, f64)>>, width: f64, color: u32, alpha: f64) -> PaintOp {
    PaintOp::Stroke { contours, width, color, alpha }
}

// ─── Path flattening ─────────────────────────────────────────────────────

fn cubic(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), p3: (f64, f64), segments: usize) -> Vec<(f64, f64)> {
    (0..=segments)
        .map(|i| {
            let t = i as f64 / segments as f64;
            let u = 1.0 - t;
            (
                u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0,
                u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1,
            )
        })
        .collect()
}

fn quadratic(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), segments: usize) -> Vec<(f64, f64)> {
    (0..=segments)
        .map(|i| {
            let t = i as f64 / segments as f64;
            let u = 1.0 - t;
            (u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0, u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1)
        })
        .collect()
}

fn arc(cx: f64, cy: f64, radius: f64, from: f64, to: f64, segments: usize) -> Vec<(f64, f64)> {
    (0..=segments)
        .map(|i| {
            let angle = from + (to - from) * i as f64 / segments as f64;
            (cx + radius * angle.cos(), cy + radius * angle.sin())
        })
        .collect()
}

fn circle(cx: f64, cy: f64, radius: f64) -> Vec<(f64, f64)> {
    arc(cx, cy, radius, 0.0, std::f64::consts::TAU, 24)
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64, rotation: f64) -> Vec<(f64, f64)> {
    let (sin, cos) = rotation.sin_cos();
    (0..=24)
        .map(|i| {
            let angle = std::f64::consts::TAU * i as f64 / 24.0;
            let (x, y) = (rx * angle.cos(), ry * angle.sin());
            (cx + x * cos - y * sin, cy + x * sin + y * cos)
        })
        .collect()
}

fn rounded_rect(x: f64, y: f64, width: f64, height: f64, radius: f64) -> Vec<(f64, f64)> {
    let radius = radius.min(width / 2.0).min(height / 2.0);
    let mut out = Vec::new();
    let corners = [
        (x + width - radius, y + radius, -std::f64::consts::FRAC_PI_2),
        (x + width - radius, y + height - radius, 0.0),
        (x + radius, y + height - radius, std::f64::consts::FRAC_PI_2),
        (x + radius, y + radius, std::f64::consts::PI),
    ];
    for (cx, cy, start) in corners {
        out.extend(
            arc(cx, cy, radius, start, start + std::f64::consts::FRAC_PI_2, 5).into_iter().skip(if out.is_empty() {
                0
            } else {
                1
            }),
        );
    }
    out
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Vec<(f64, f64)> {
    vec![(x, y), (x + width, y), (x + width, y + height), (x, y + height)]
}

// ─── Sticker shape paths (centred at (c, c), radius r) ───────────────────

fn path_heart(c: f64, r: f64) -> Vec<Vec<(f64, f64)>> {
    let mut out = vec![(c, c + r * 0.85)];
    out.extend(
        cubic((c, c + r * 0.85), (c - r * 1.25, c + r * 0.05), (c - r * 0.95, c - r * 0.95), (c, c - r * 0.42), 12)
            .into_iter()
            .skip(1),
    );
    out.extend(
        cubic((c, c - r * 0.42), (c + r * 0.95, c - r * 0.95), (c + r * 1.25, c + r * 0.05), (c, c + r * 0.85), 12)
            .into_iter()
            .skip(1),
    );
    vec![out]
}

pub fn path_star(c: f64, r: f64, points: usize, inner: f64, rotation: f64) -> Vec<Vec<(f64, f64)>> {
    let mut out = Vec::new();
    for i in 0..points * 2 {
        let radius = if i % 2 == 0 { r } else { r * inner };
        let angle = rotation + i as f64 * std::f64::consts::PI / points as f64;
        out.push((c + angle.cos() * radius, c + angle.sin() * radius));
    }
    vec![out]
}

fn path_sparkle(c: f64, r: f64) -> Vec<Vec<(f64, f64)>> {
    let pinch = r * 0.16;
    let mut out = vec![(c, c - r)];
    out.extend(quadratic((c, c - r), (c + pinch, c - pinch), (c + r, c), 8).into_iter().skip(1));
    out.extend(quadratic((c + r, c), (c + pinch, c + pinch), (c, c + r), 8).into_iter().skip(1));
    out.extend(quadratic((c, c + r), (c - pinch, c + pinch), (c - r, c), 8).into_iter().skip(1));
    out.extend(quadratic((c - r, c), (c - pinch, c - pinch), (c, c - r), 8).into_iter().skip(1));
    vec![out]
}

fn path_flower(c: f64, r: f64) -> Vec<Vec<(f64, f64)>> {
    // Five petal arcs; nonzero winding unions them visually as one flower.
    (0..5)
        .map(|i| {
            let angle = -std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::TAU / 5.0;
            circle(c + angle.cos() * r * 0.55, c + angle.sin() * r * 0.55, r * 0.42)
        })
        .collect()
}

fn path_cloud(c: f64, r: f64) -> Vec<Vec<(f64, f64)>> {
    let bumps: [(f64, f64, f64); 5] =
        [(-0.5, 0.15, 0.38), (-0.12, -0.18, 0.48), (0.38, -0.02, 0.42), (0.62, 0.25, 0.28), (0.05, 0.3, 0.4)];
    bumps.iter().map(|(dx, dy, k)| circle(c + dx * r, c + dy * r, k * r)).collect()
}

fn path_ribbon(c: f64, r: f64) -> Vec<Vec<(f64, f64)>> {
    // The bow: two rounded triangle wings plus the knot.
    let mut wing = vec![(c, c)];
    wing.extend(
        cubic((c, c), (c - r * 0.5, c - r * 0.75), (c - r * 1.05, c - r * 0.55), (c - r * 0.95, c), 10)
            .into_iter()
            .skip(1),
    );
    wing.extend(
        cubic((c - r * 0.95, c), (c - r * 1.05, c + r * 0.55), (c - r * 0.5, c + r * 0.75), (c, c), 10)
            .into_iter()
            .skip(1),
    );
    wing.extend(
        cubic((c, c), (c + r * 0.5, c - r * 0.75), (c + r * 1.05, c - r * 0.55), (c + r * 0.95, c), 10)
            .into_iter()
            .skip(1),
    );
    wing.extend(
        cubic((c + r * 0.95, c), (c + r * 1.05, c + r * 0.55), (c + r * 0.5, c + r * 0.75), (c, c), 10)
            .into_iter()
            .skip(1),
    );
    vec![wing, circle(c, c, r * 0.24)]
}

fn path_cat(c: f64, r: f64) -> Vec<Vec<(f64, f64)>> {
    let face = circle(c, c + r * 0.12, r * 0.78);
    let left_ear = vec![(c - r * 0.72, c - r * 0.2), (c - r * 0.62, c - r * 0.95), (c - r * 0.12, c - r * 0.6)];
    let right_ear = vec![(c + r * 0.72, c - r * 0.2), (c + r * 0.62, c - r * 0.95), (c + r * 0.12, c - r * 0.6)];
    vec![face, left_ear, right_ear]
}

fn path_bubble(c: f64, r: f64) -> Vec<Vec<(f64, f64)>> {
    let w = r;
    let h = r * 0.72;
    let top = c - h * 0.95;
    let mut body = rounded_rect(c - w, top, w * 2.0, h * 1.6, h * 0.55);
    // The tail: a little triangle bottom-left.
    let tail = vec![(c - w * 0.35, top + h * 1.55), (c - w * 0.62, top + h * 2.15), (c - w * 0.02, top + h * 1.55)];
    body.extend(tail.iter().take(0));
    vec![body, tail]
}

pub fn shape_path(shape: StickerShape, c: f64, r: f64) -> Vec<Vec<(f64, f64)>> {
    match shape {
        StickerShape::Heart => path_heart(c, r),
        StickerShape::Star => path_star(c, r, 5, 0.48, -std::f64::consts::FRAC_PI_2),
        StickerShape::Sparkle => path_sparkle(c, r),
        StickerShape::Flower => path_flower(c, r),
        StickerShape::Cloud => path_cloud(c, r),
        StickerShape::Ribbon => path_ribbon(c, r),
        StickerShape::Cat => path_cat(c, r),
        StickerShape::Bubble => path_bubble(c, r),
    }
}

/// Offset every contour — the sticker shadow is the whole sticker (border included) shifted
/// down-right.
fn translate(contours: &[Vec<(f64, f64)>], dx: f64, dy: f64) -> Vec<Vec<(f64, f64)>> {
    contours.iter().map(|contour| contour.iter().map(|(x, y)| (x + dx, y + dy)).collect()).collect()
}

// ─── Painters ────────────────────────────────────────────────────────────

/// The die-cut sticker: shape + thick white border + offset light shadow. The border in the
/// original is a thick stroke plus fill in white — in mesh terms that's the fill dilated;
/// approximate faithfully as stroke of the same contours, exactly what canvas does.
pub fn paint_sticker(shape: StickerShape, color: u32, label: Option<&str>) -> CollagePaint {
    let side = STICKER_PX;
    let c = side / 2.0;
    let r = side * 0.34;
    let path = shape_path(shape, c, r);
    let mut ops = Vec::new();
    // Shadow: the whole sticker shifted down-right, translucent dark.
    let shadow = translate(&path, side * 0.035, side * 0.05);
    ops.push(stroke(shadow.clone(), side * 0.13, 0x1e1030, 0.28));
    ops.push(fill(shadow, 0x1e1030, 0.28));
    // White border: thick stroke then fill.
    ops.push(stroke(path.clone(), side * 0.13, 0xffffff, 1.0));
    ops.push(fill(path.clone(), 0xffffff, 1.0));
    // The body.
    ops.push(fill(path.clone(), color, 1.0));
    // Highlight: a small white ellipse top-left, clipped to the shape in the original —
    // the ellipse is small enough to stay inside for every shape but cloud; draw it anyway,
    // it reads as the same gloss.
    ops.push(fill(vec![ellipse(c - r * 0.35, c - r * 0.4, r * 0.28, r * 0.16, -0.6)], 0xffffff, 0.4));
    if shape == StickerShape::Cat {
        // Eyes, mouth, cheeks.
        ops.push(fill(
            vec![circle(c - r * 0.3, c + r * 0.08, r * 0.08), circle(c + r * 0.3, c + r * 0.08, r * 0.08)],
            0x2b1f3d,
            1.0,
        ));
        let mouth_l = arc(c - r * 0.09, c + r * 0.28, r * 0.09, 0.1, std::f64::consts::PI - 0.1, 8);
        let mouth_r = arc(c + r * 0.09, c + r * 0.28, r * 0.09, 0.1, std::f64::consts::PI - 0.1, 8);
        ops.push(stroke(vec![mouth_l, mouth_r], r * 0.07, 0x2b1f3d, 1.0));
        ops.push(fill(
            vec![
                ellipse(c - r * 0.5, c + r * 0.3, r * 0.12, r * 0.07, 0.0),
                ellipse(c + r * 0.5, c + r * 0.3, r * 0.12, r * 0.07, 0.0),
            ],
            0xff78a0,
            0.55,
        ));
    }
    if let Some(label) = label {
        ops.push(PaintOp::Text {
            text: label.to_string(),
            px: r * 0.62,
            x: c,
            y: c - r * 0.08,
            max_width: Some(r * 1.7),
            fill: Some((0x2b1f3d, 1.0)),
            stroke: None,
        });
    }
    CollagePaint { width: side, height: side, ops }
}

/// Semi-transparent tape with锯齿 ends and a pattern clipped inside.
pub fn paint_tape(color: u32, pattern: TapePattern) -> CollagePaint {
    let (length, width) = (TAPE_LENGTH, TAPE_WIDTH);
    let tooth = 6.0;
    // The锯齿 outline: zigzag teeth on both short ends.
    let mut outline = vec![(0.0, 0.0)];
    let mut y = 0.0;
    let mut step = 0usize;
    while y < width {
        y += tooth;
        step += 1;
        outline.push((if step % 2 == 0 { 0.0 } else { tooth * 0.7 }, y.min(width)));
    }
    outline.push((length, width));
    let mut y = width;
    step = 0;
    while y > 0.0 {
        y -= tooth;
        step += 1;
        outline.push((if step % 2 == 0 { length } else { length - tooth * 0.7 }, y.max(0.0)));
    }
    let mut ops = vec![fill(vec![outline], color, 0.78)];
    match pattern {
        TapePattern::Stripe => {
            let mut stripes = Vec::new();
            let mut x = -width;
            while x < length + width {
                stripes.push(vec![(x, width), (x + width, 0.0)]);
                x += 18.0;
            }
            ops.push(stroke(stripes, 7.0, 0xffffff, 0.55));
        }
        TapePattern::Dot => {
            let mut dots = Vec::new();
            let mut yy = 8.0;
            while yy < width {
                // The original staggers rows by `(y / 16) % 2 === 0 ? 8 : 16` — but the rows
                // start at y = 8, so the quotient is never an integer and every row uses 16.
                // The alternation is dead code upstream; the even grid is the truth.
                let mut xx = 16.0;
                while xx < length {
                    dots.push(circle(xx, yy, 3.2));
                    xx += 16.0;
                }
                yy += 16.0;
            }
            ops.push(fill(dots, 0xffffff, 0.65));
        }
        TapePattern::Check => {
            let mut squares = Vec::new();
            let mut row = 0usize;
            let mut yy = 0.0;
            while yy < width {
                let mut xx = if row % 2 == 0 { 0.0 } else { 12.0 };
                while xx < length {
                    squares.push(rect(xx, yy, 12.0, 12.0));
                    xx += 24.0;
                }
                yy += 12.0;
                row += 1;
            }
            ops.push(fill(squares, 0xffffff, 0.38));
        }
    }
    CollagePaint { width: length, height: width, ops }
}

/// The unit collage's dot-paper tile: two pin dots in a 26px cell, white for tinting.
pub fn paint_unit_dots(color: u32) -> CollagePaint {
    let tile = 26.0;
    CollagePaint {
        width: tile,
        height: tile,
        ops: vec![fill(
            vec![circle(tile / 4.0, tile / 4.0, 1.6), circle(tile * 3.0 / 4.0, tile * 3.0 / 4.0, 1.6)],
            color,
            1.0,
        )],
    }
}

/// The little repeating pattern tile for patches and windows (white, tinted at draw time).
pub fn paint_pattern(kind: PatchPattern) -> CollagePaint {
    let tile = 24.0;
    let ops = match kind {
        PatchPattern::Grid => {
            vec![stroke(vec![vec![(0.0, 0.6), (tile, 0.6)], vec![(0.6, 0.0), (0.6, tile)]], 1.2, 0xffffff, 1.0)]
        }
        PatchPattern::Dots => vec![fill(
            vec![circle(tile / 4.0, tile / 4.0, 2.4), circle(tile * 3.0 / 4.0, tile * 3.0 / 4.0, 2.4)],
            0xffffff,
            1.0,
        )],
        PatchPattern::Gingham => {
            vec![fill(vec![rect(0.0, 0.0, tile / 2.0, tile), rect(0.0, 0.0, tile, tile / 2.0)], 0xffffff, 0.55)]
        }
        PatchPattern::Plain => Vec::new(),
    };
    CollagePaint { width: tile, height: tile, ops }
}

/// Film: dark base, sprocket holes punched through (holes — the original's destination-out),
/// three pastel frames with a highlight and a white shape each.
pub fn paint_film(color: u32, height: f64) -> CollagePaint {
    let frame = height * 1.18;
    let width = (frame * 3.0).round();
    let mut ops = Vec::new();
    let pitch = frame / 4.0;
    let hole_w = pitch * 0.48;
    let hole_h = height * 0.11;
    let mut holes = Vec::new();
    for k in 0..12 {
        let x = k as f64 * pitch + (pitch - hole_w) / 2.0;
        for y in [height * 0.07, height * 0.93 - hole_h] {
            holes.push(rounded_rect(x, y, hole_w, hole_h, hole_h * 0.3));
        }
    }
    ops.push(fill_holes(vec![rect(0.0, 0.0, width, height)], holes, CANDY_INK, 0.92));
    // The frames: base colour and two candies rotating, a highlight top-left and a small white
    // shape centred.
    let base = CANDY.iter().position(|c| *c == color).unwrap_or(0);
    let colors = [color, CANDY[(base + 2) % CANDY.len()], CANDY[(base + 4) % CANDY.len()]];
    let icons = [StickerShape::Heart, StickerShape::Star, StickerShape::Sparkle];
    for k in 0..3 {
        let x = k as f64 * frame + frame * 0.07;
        let y = height * 0.25;
        let w = frame * 0.86;
        let h = height * 0.5;
        ops.push(fill(vec![rounded_rect(x, y, w, h, h * 0.12)], colors[k], 0.92));
        ops.push(fill(vec![rounded_rect(x + w * 0.06, y + h * 0.1, w * 0.4, h * 0.16, h * 0.08)], 0xffffff, 0.28));
        let icon = shape_path(icons[k], x + w / 2.0, h * 0.24);
        ops.push(fill(icon, 0xffffff, 0.9));
    }
    CollagePaint { width, height, ops }
}

/// Cut line: a round-capped dash plus a light shadow below; whitespace above and below for
/// the scissors.
pub fn paint_cut(color: u32, height: f64) -> CollagePaint {
    let period = (height * 0.9).max(10.0);
    let line = (height * 0.11).max(2.0);
    let dash = period * 0.55;
    let ops = vec![
        stroke(
            vec![vec![(line, height / 2.0 + line * 0.6), (line + dash - line, height / 2.0 + line * 0.6)]],
            line,
            0x1e1030,
            0.35,
        ),
        stroke(vec![vec![(line, height / 2.0), (line + dash - line, height / 2.0)]], line, color, 1.0),
    ];
    CollagePaint { width: period, height, ops }
}

/// Lace: white body with two rows of scallops (each镂空 a small hole), eyelets along the
/// edges, a candy ribbon threaded through the middle with a highlight.
pub fn paint_lace(color: u32, height: f64) -> CollagePaint {
    let scallop = (height * 0.21).max(3.0);
    let width = scallop * 4.0;
    let top = height * 0.25;
    let bottom = height * 0.75;
    let centers = [scallop, scallop * 3.0];
    // The body shape: the rect plus scallop arcs top and bottom (semicircles bulging out).
    let shape = |dy: f64| {
        let mut contours = vec![rect(0.0, top + dy, width, bottom - top)];
        for cx in centers {
            // The top scallops bulge outward (up): the original sweeps 0 → PI anticlockwise,
            // which in y-down screen space passes through angle -PI/2. Sweeping PI → 0 the
            // short way instead dips inside the band and the fill union loses the frill.
            contours.push(arc(cx, top + dy, scallop, 0.0, -std::f64::consts::PI, 10));
            contours.push(arc(cx, bottom + dy, scallop, 0.0, std::f64::consts::PI, 10));
        }
        contours
    };
    let mut ops = Vec::new();
    ops.push(fill(shape(height * 0.05), 0x1e1030, 0.22));
    // Holes: scallop镂空 and eyelets along the body edges.
    let mut holes = Vec::new();
    for cx in centers {
        for (y, radius) in [
            (top - scallop * 0.45, scallop * 0.3),
            (bottom + scallop * 0.45, scallop * 0.3),
            (top + height * 0.075, height * 0.035),
            (bottom - height * 0.075, height * 0.035),
        ] {
            holes.push(circle(cx, y, radius.max(0.8)));
        }
    }
    ops.push(fill_holes(shape(0.0), holes, 0xffffff, 0.96));
    // The threaded ribbon with highlight and shading.
    let ribbon_top = height * 0.4;
    let ribbon_height = height * 0.2;
    ops.push(fill(vec![rect(0.0, ribbon_top, width, ribbon_height)], color, 1.0));
    ops.push(fill(
        vec![rect(0.0, ribbon_top + ribbon_height * 0.18, width, (ribbon_height * 0.16).max(1.0))],
        0xffffff,
        0.45,
    ));
    ops.push(fill(
        vec![rect(0.0, ribbon_top + ribbon_height * 0.86, width, (ribbon_height * 0.14).max(1.0))],
        0x2b1f3d,
        0.16,
    ));
    CollagePaint { width, height, ops }
}

pub fn paint_strip(style: StripStyle, color: u32, thickness: f64) -> CollagePaint {
    let height = thickness.round().max(10.0);
    match style {
        StripStyle::Film => paint_film(color, height),
        StripStyle::Cut => paint_cut(color, height),
        StripStyle::Lace => paint_lace(color, height),
    }
}

/// Scissors: two finger rings and two blades crossing at the pivot, white body with dark
/// outline (sticker-like), tips toward +x.
pub fn paint_scissors(thickness: f64) -> CollagePaint {
    let side = (thickness * 2.3).round().max(20.0);
    let c = side / 2.0;
    let ring = side * 0.15;
    let mut ops = Vec::new();
    // Blades: slender pointed leaves reaching up-right / down-right from the pivot.
    for dir in [-1.0f64, 1.0] {
        let mut blade = vec![(c - side * 0.12, c + dir * side * 0.1)];
        blade.extend(
            quadratic(
                (c - side * 0.12, c + dir * side * 0.1),
                (c + side * 0.15, c - dir * side * 0.02),
                (c + side * 0.46, c - dir * side * 0.06),
                8,
            )
            .into_iter()
            .skip(1),
        );
        blade.extend(
            quadratic(
                (c + side * 0.46, c - dir * side * 0.06),
                (c + side * 0.12, c + dir * side * 0.08),
                (c - side * 0.12, c + dir * side * 0.16),
                8,
            )
            .into_iter()
            .skip(1),
        );
        ops.push(stroke(vec![blade.clone()], side * 0.09, CANDY_INK, 1.0));
        ops.push(fill(vec![blade], 0xffffff, 1.0));
    }
    // Finger rings (pink).
    for dir in [-1.0f64, 1.0] {
        let circle_path = circle(c - side * 0.28, c + dir * side * 0.2, ring);
        ops.push(stroke(vec![circle_path.clone()], side * 0.1, CANDY_INK, 1.0));
        ops.push(stroke(vec![circle_path], side * 0.06, CANDY[0], 1.0));
    }
    // The pivot pin.
    ops.push(fill(vec![circle(c - side * 0.06, c, side * 0.04)], CANDY_INK, 1.0));
    CollagePaint { width: side, height: side, ops }
}

/// Echo hollow text tile: outlined text centred in a tile with spacing. Width is a raster-time
/// measurement; the spec carries the pieces the layout needs.
pub fn paint_echo(text: &str, color: u32, size: f64, axis_x: bool) -> CollagePaint {
    let px = size.round().max(10.0);
    let gap_x = if axis_x { px * 0.6 } else { px * 0.2 };
    // Width estimate: the GPU layer re-measures with real font metrics; the estimate matches
    // the fallback the text engine uses without canvas.
    let estimated = text.chars().count() as f64 * px * 0.9;
    let width = (estimated + gap_x * 2.0).ceil();
    let height = (px * if axis_x { 1.25 } else { 1.3 }).ceil();
    CollagePaint {
        width,
        height,
        ops: vec![PaintOp::Text {
            text: text.to_string(),
            px,
            x: width / 2.0,
            y: height * 0.52,
            max_width: None,
            fill: None,
            stroke: Some((color, 1.0, (px * 0.045).max(1.5))),
        }],
    }
}

/// Sound-effect headline: bold colourful text with a thick white border and a dark hard
/// shadow, plus a thin dark inner keyline.
pub fn paint_sound(text: &str, color: u32, size: f64) -> CollagePaint {
    let px = size.round().max(12.0);
    let stroke_w = px * 0.2;
    let shadow = px * 0.09;
    let estimated = text.chars().count() as f64 * px * 0.9;
    let width = (estimated + stroke_w * 2.0 + shadow + px * 0.2).ceil();
    let height = (px * 1.35 + stroke_w * 2.0 + shadow).ceil();
    let x = width / 2.0 - shadow / 2.0;
    let y = height / 2.0 - shadow / 2.0;
    CollagePaint {
        width,
        height,
        ops: vec![
            PaintOp::Text {
                text: text.to_string(),
                px,
                x: x + shadow,
                y: y + shadow,
                max_width: None,
                fill: None,
                stroke: Some((0x2b1f3d, 0.9, stroke_w * 2.0)),
            },
            PaintOp::Text {
                text: text.to_string(),
                px,
                x,
                y,
                max_width: None,
                fill: None,
                stroke: Some((0xffffff, 1.0, stroke_w * 2.0)),
            },
            PaintOp::Text { text: text.to_string(), px, x, y, max_width: None, fill: Some((color, 1.0)), stroke: None },
            PaintOp::Text {
                text: text.to_string(),
                px,
                x,
                y,
                max_width: None,
                fill: None,
                stroke: Some((0x2b1f3d, 0.85, (px * 0.04).max(1.0))),
            },
        ],
    }
}

/// Icon sticker: the lucide icon with a thick white border and coloured inner stroke. Lucide
/// path data is a shared-asset concern (sonnet uses it too); the spec carries names and sizes
/// for the raster layer, plus the five-petal flower fallback when the icon is missing.
pub fn paint_icon(name: &str, color: u32, size: f64, available: bool) -> CollagePaint {
    let side = size.round().max(16.0);
    let pad = side * 0.16;
    let scale = (side - pad * 2.0) / 24.0;
    let mut ops = Vec::new();
    if available {
        // Icon strokes in the icon's 24-unit space, scaled — emitted as a transform-carrying
        // spec via stroke widths pre-scaled.
        ops.push(PaintOp::Text {
            text: format!("icon:{name}"),
            px: scale,
            x: pad,
            y: pad,
            max_width: None,
            fill: None,
            stroke: Some((color, 1.0, 2.8)),
        });
    } else {
        // Fallback: the same five-petal flower as the stickers.
        let flower = shape_path(StickerShape::Flower, side / 2.0, side * 0.33);
        ops.push(stroke(translate(&flower, side * 0.03, side * 0.045), side * 0.29 * 7.2 / 24.0, 0x1e1030, 0.3));
        ops.push(stroke(flower.clone(), side * 0.29 * 7.2 / 24.0, 0xffffff, 1.0));
        ops.push(stroke(flower, side * 0.29 * 2.8 / 24.0, color, 1.0));
    }
    CollagePaint { width: side, height: side, ops }
}

/// Label: a small line of text inside a rounded capsule — dark shadow offset, white body,
/// coloured inner pill.
pub fn paint_label(text: &str, color: u32, size: f64) -> CollagePaint {
    let px = size.round().max(10.0);
    let pad_x = px * 0.7;
    let height = (px * 1.7).ceil();
    let estimated = text.chars().count() as f64 * px * 0.85;
    let width = (estimated + pad_x * 2.0).ceil();
    let mut ops = Vec::new();
    ops.push(fill(vec![rounded_rect(3.0, 3.0, width, height, height / 2.0)], 0x2b1f3d, 0.85));
    ops.push(fill(vec![rounded_rect(0.0, 0.0, width, height, height / 2.0)], 0xffffff, 1.0));
    ops.push(fill(vec![rounded_rect(2.0, 2.0, width - 4.0, height - 4.0, (height - 4.0) / 2.0)], color, 1.0));
    ops.push(PaintOp::Text {
        text: text.to_string(),
        px,
        x: width / 2.0,
        y: height * 0.54,
        max_width: None,
        fill: Some((0x2b1f3d, 1.0)),
        stroke: None,
    });
    CollagePaint { width: width + 4.0, height: height + 4.0, ops }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticker_has_shadow_border_body() {
        let paint = paint_sticker(StickerShape::Heart, 0xffb3d1, None);
        // shadow stroke+fill, border stroke+fill, body, highlight = 6 ops minimum.
        assert!(paint.ops.len() >= 6, "layered sticker: {} ops", paint.ops.len());
        assert_eq!(paint.width, STICKER_PX);
    }

    #[test]
    fn cat_face_details() {
        let plain = paint_sticker(StickerShape::Heart, 0xffb3d1, None);
        let cat = paint_sticker(StickerShape::Cat, 0xffb3d1, None);
        assert!(cat.ops.len() > plain.ops.len(), "the cat has eyes, mouth and cheeks");
    }

    #[test]
    fn bubble_label_text_op() {
        let paint = paint_sticker(StickerShape::Bubble, 0xffb3d1, Some("♡"));
        assert!(
            paint.ops.iter().any(|op| matches!(op, PaintOp::Text { text, .. } if text == "♡")),
            "the label text op"
        );
    }

    #[test]
    fn tape_is_toothed() {
        let paint = paint_tape(0xffb3d1, TapePattern::Stripe);
        if let PaintOp::Fill { contours, .. } = &paint.ops[0] {
            assert!(contours[0].len() > 10, "the锯齿 outline has teeth");
        } else {
            panic!("tape starts with the body fill");
        }
    }

    #[test]
    fn film_has_sprocket_holes() {
        let paint = paint_film(CANDY[0], 54.0);
        let has_holes = paint.ops.iter().any(|op| matches!(op, PaintOp::Fill { holes, .. } if !holes.is_empty()));
        assert!(has_holes, "sprocket holes punch through the base");
    }

    #[test]
    fn lace_has_eyelets_and_scallops() {
        let paint = paint_lace(CANDY[1], 43.0);
        let holes: usize =
            paint.ops.iter().map(|op| if let PaintOp::Fill { holes, .. } = op { holes.len() } else { 0 }).sum();
        assert!(holes >= 8, "scallop镂空 plus eyelets: {holes}");
    }

    #[test]
    fn scissors_point_right() {
        let paint = paint_scissors(20.0);
        // Blade fills exist and the blade tip reaches past centre.
        let max_x = paint
            .ops
            .iter()
            .filter_map(|op| match op {
                PaintOp::Fill { contours, .. } => {
                    contours.first().map(|c| c.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max))
                }
                _ => None,
            })
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(max_x > paint.width * 0.8, "tips toward +x");
    }

    #[test]
    fn paths_are_closed_and_finite() {
        for shape in [
            StickerShape::Heart,
            StickerShape::Star,
            StickerShape::Sparkle,
            StickerShape::Flower,
            StickerShape::Cloud,
            StickerShape::Ribbon,
            StickerShape::Cat,
            StickerShape::Bubble,
        ] {
            for contour in shape_path(shape, 56.0, 38.0) {
                assert!(contour.len() >= 3);
                for (x, y) in &contour {
                    assert!(x.is_finite() && y.is_finite());
                }
            }
        }
    }

    #[test]
    fn sound_layers_shadow_border_fill_keyline() {
        let paint = paint_sound("花火", 0xff5fa2, 60.0);
        let texts = paint.ops.iter().filter(|op| matches!(op, PaintOp::Text { .. })).count();
        assert_eq!(texts, 4, "shadow, border, fill, keyline");
    }
}
