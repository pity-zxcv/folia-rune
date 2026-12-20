// Original hanabi/collage/collageViews.ts and unitCollage.ts: the per-frame posing of one
// shot's collage. pixi nests containers (holders positioned and rotated, children in local
// space) and flips visibility; here every frame instead emits fresh primitives in world space,
// holder transforms baked into each child — same pixels, no retained scene graph. Strips wipe
// out by shrinking the tiling region while the pattern stays pinned to the band; scissors
// snip along cut lines; everything animates as a pure function of time.

use super::collage_plan::{CANDY, CANDY_INK, CollageItem, CollagePlan, StripStyle};
use super::mg_math::{TAU, clamp01, ease_in_cubic, ease_out_back, ease_out_cubic};

/// The sticker texture's reference side length (collagePainters STICKER_PX); sprites scale
/// from it — the shape radius is about 0.34 of the side, plus the white border about 0.4.
pub const STICKER_PX: f64 = 112.0;

/// What the painters layer keys a texture by. Colours bake into textures (white borders,
/// dark text can't follow a tint), so keys carry them.
#[derive(Debug, Clone, PartialEq)]
pub enum CollageTexKey {
    Sticker {
        shape: super::collage_plan::StickerShape,
        color: u32,
        label: Option<String>,
    },
    Tape {
        color: u32,
        pattern: super::collage_plan::TapePattern,
    },
    Pattern {
        pattern: super::collage_plan::PatchPattern,
    },
    Strip {
        style: StripStyle,
        color: u32,
        thickness: u32,
    },
    Scissors {
        thickness: u32,
    },
    Echo {
        text: String,
        color: u32,
        size: u32,
        axis_x: bool,
    },
    Sound {
        text: String,
        color: u32,
        size: u32,
    },
    Icon {
        name: String,
        color: u32,
        size: u32,
    },
    Label {
        text: String,
        color: u32,
        size: u32,
    },
    /// The shared particle dot (window buttons), tinted to the key's colour.
    Dot {
        color: u32,
    },
    /// The unit collage's dot-paper tile (two pin dots in a 26px cell), tinted to paper.
    UnitDots {
        color: u32,
    },
}

/// One emitted collage primitive for a frame, in world space, rotation about its centre.
#[derive(Debug, Clone, PartialEq)]
pub enum CollagePrim {
    /// A solid-colour rect centred at (cx, cy).
    Rect { front: bool, cx: f64, cy: f64, width: f64, height: f64, rotation: f64, color: u32, alpha: f64 },
    /// A textured sprite, anchored at its centre unless `anchor` says otherwise.
    Sprite { front: bool, key: CollageTexKey, x: f64, y: f64, scale_x: f64, scale_y: f64, rotation: f64, alpha: f64 },
    /// A repeating texture clipped to a width×height region centred at (cx, cy); the pattern
    /// scrolls by (tile_x, tile_y).
    Tile {
        front: bool,
        key: CollageTexKey,
        cx: f64,
        cy: f64,
        width: f64,
        height: f64,
        rotation: f64,
        tile_x: f64,
        tile_y: f64,
        alpha: f64,
    },
}

/// Pop-in: easeOutBack over `duration` (default 0.32), overshoot 2.4.
fn pop_in(time: f64, at: f64, duration: f64) -> f64 {
    ease_out_back((time - at) / duration, 2.4)
}

/// Exit progress 0..1.
fn leave(time: f64, exit_at: f64, exit_duration: f64) -> f64 {
    clamp01((time - exit_at) / exit_duration.max(0.05))
}

/// Sticker sprite scale: shape radius ≈ 0.34 of the texture side, plus border ≈ 0.4.
fn sticker_scale(size: f64) -> f64 {
    size / (STICKER_PX * 0.8)
}

/// Rotate a local offset by `rotation` and translate into the holder's world position.
fn bake(hx: f64, hy: f64, hrot: f64, lx: f64, ly: f64) -> (f64, f64) {
    let (sin, cos) = hrot.sin_cos();
    (hx + lx * cos - ly * sin, hy + lx * sin + ly * cos)
}

/// One shot's collage evaluated at a time: every visible primitive, back layer first then
/// front (painter order inside each preserved by emission order). Seek-stable: the frame is a
/// pure function of time.
pub fn eval_shot_collage(plan: &CollagePlan, time: f64) -> Vec<CollagePrim> {
    let mut back: Vec<CollagePrim> = Vec::new();
    let mut front: Vec<CollagePrim> = Vec::new();
    for item in &plan.items {
        eval_item(item, time, &mut back, &mut front);
    }
    back.extend(front);
    back
}

fn eval_item(item: &CollageItem, time: f64, back: &mut Vec<CollagePrim>, front: &mut Vec<CollagePrim>) {
    match item {
        CollageItem::Strip { style, x, y, length, thickness, rotation, color, speed, from, timed } => {
            let wipe = match style {
                StripStyle::Cut => 1.25,
                StripStyle::Lace => 0.55,
                StripStyle::Film => 0.42,
            };
            let raw = clamp01((time - timed.at) / wipe);
            let enter = if *style == StripStyle::Cut { raw * raw * (3.0 - 2.0 * raw) } else { ease_out_cubic(raw) };
            let exit = ease_in_cubic(leave(time, timed.exit_at, timed.exit_duration));
            if time <= timed.at || exit >= 1.0 {
                return;
            }
            let half = length / 2.0;
            let lift = thickness * 0.14;
            // Wipe out from the `from` end, retracting toward the other on exit.
            let start_at = if *from < 0 { exit } else { 1.0 - enter };
            let end_at = if *from < 0 { enter } else { 1.0 - exit };
            let x0 = -half + length * start_at.min(end_at);
            let width = length * (end_at - start_at).abs().max(0.0);
            if width <= 0.0 {
                return;
            }
            // The film strip's shadow is an offset dark rect; lace and cut lines carry theirs
            // in the texture.
            if *style == StripStyle::Film {
                let (sx, sy) = bake(*x, *y, *rotation, x0 + width / 2.0 + lift, lift * 1.3);
                back.push(CollagePrim::Rect {
                    front: false,
                    cx: sx,
                    cy: sy,
                    width,
                    height: *thickness,
                    rotation: *rotation,
                    color: CANDY_INK,
                    alpha: 0.3,
                });
            }
            // The pattern is pinned to the whole band: as the band's left edge moves the tile
            // compensates oppositely; plus the pattern's own scroll.
            let tile_span = 1.0f64.max(*thickness * 4.0);
            let tile_x = ((speed * time - (x0 + half)) % tile_span + tile_span) % tile_span;
            let (cx, cy) = bake(*x, *y, *rotation, x0 + width / 2.0, 0.0);
            back.push(CollagePrim::Tile {
                front: false,
                key: CollageTexKey::Strip { style: *style, color: *color, thickness: *thickness as u32 },
                cx,
                cy,
                width,
                height: *thickness,
                rotation: *rotation,
                tile_x,
                tile_y: 0.0,
                alpha: 1.0,
            });
            // Cut lines: scissors at the cutting end, snipping open-shut as they travel.
            if *style == StripStyle::Cut {
                let age = time - timed.at;
                if raw < 1.0 && exit <= 0.0 {
                    let blade_x = if *from < 0 { x0 + width } else { x0 };
                    let (bx, by) = bake(*x, *y, *rotation, blade_x, 0.0);
                    front.push(CollagePrim::Sprite {
                        front: true,
                        key: CollageTexKey::Scissors { thickness: *thickness as u32 },
                        x: bx,
                        y: by,
                        scale_x: if *from < 0 { 1.0 } else { -1.0 },
                        scale_y: 1.0 - 0.3 * (age * 16.0).sin().abs(),
                        rotation: *rotation,
                        alpha: clamp01(age / 0.12),
                    });
                }
            }
        }
        CollageItem::Echo { x, y, width, height, rotation, text, color, size, axis_x, speed, alpha, timed } => {
            let enter = ease_out_cubic((time - timed.at) / 0.6);
            let exit = leave(time, timed.exit_at, timed.exit_duration);
            let alpha = alpha * enter * (1.0 - exit);
            if alpha <= 0.002 {
                return;
            }
            let scale = 1.0 + 0.06 * (1.0 - enter);
            back.push(CollagePrim::Tile {
                front: false,
                key: CollageTexKey::Echo { text: text.clone(), color: *color, size: *size as u32, axis_x: *axis_x },
                cx: *x,
                cy: *y,
                width: *width * scale,
                height: *height * scale,
                rotation: *rotation,
                tile_x: if *axis_x { speed * time } else { 0.0 },
                tile_y: if *axis_x { 0.0 } else { speed * time },
                alpha,
            });
        }
        CollageItem::Patch { x, y, width, height, rotation, color, pattern, dark, timed } => {
            let enter = pop_in(time, timed.at, 0.36);
            let exit = leave(time, timed.exit_at, timed.exit_duration);
            if time < timed.at || exit >= 1.0 {
                return;
            }
            let alpha = clamp01((time - timed.at) / 0.12) * (1.0 - exit);
            let scale = 1.14 - 0.14 * enter;
            let rot = rotation + 0.12 * (1.0 - enter.min(1.0));
            let cy = y + exit * height * 0.15;
            let border = (width.min(*height) * 0.025).max(3.0);
            let hw = width * scale / 2.0;
            let hh = height * scale / 2.0;
            let bw = (width + border * 2.0) * scale;
            let bh = (height + border * 2.0) * scale;
            // Shadow, white rim, fill, then the pattern — each a rect baked into the holder's
            // frame (centred, so the scale applies about the middle).
            let (sx, sy) = bake(*x, cy, rot, border * 2.2 * scale, border * 2.6 * scale);
            back.push(CollagePrim::Rect {
                front: false,
                cx: sx,
                cy: sy,
                width: bw,
                height: bh,
                rotation: rot,
                color: CANDY_INK,
                alpha: if *dark { 0.35 } else { 0.3 } * alpha,
            });
            back.push(CollagePrim::Rect {
                front: false,
                cx: *x,
                cy,
                width: bw,
                height: bh,
                rotation: rot,
                color: 0xffffff,
                alpha: if *dark { 0.9 } else { 1.0 } * alpha,
            });
            back.push(CollagePrim::Rect {
                front: false,
                cx: *x,
                cy,
                width: hw * 2.0,
                height: hh * 2.0,
                rotation: rot,
                color: *color,
                alpha: if *dark { 0.86 } else { 1.0 } * alpha,
            });
            if *pattern != super::collage_plan::PatchPattern::Plain {
                back.push(CollagePrim::Tile {
                    front: false,
                    key: CollageTexKey::Pattern { pattern: *pattern },
                    cx: *x,
                    cy,
                    width: hw * 2.0,
                    height: hh * 2.0,
                    rotation: rot,
                    tile_x: 0.0,
                    tile_y: 0.0,
                    alpha: if *dark { 0.16 } else { 0.45 } * alpha,
                });
            }
        }
        CollageItem::Window { x, y, width, height, rotation, bar, title, timed } => {
            let enter = pop_in(time, timed.at, 0.34);
            let exit = leave(time, timed.exit_at, timed.exit_duration);
            if time < timed.at || exit >= 1.0 {
                return;
            }
            let alpha = clamp01((time - timed.at) / 0.1) * (1.0 - ease_in_cubic(exit));
            let scale = (0.86 + 0.14 * enter) * (1.0 - 0.12 * exit);
            let hw = width / 2.0;
            let hh = height / 2.0;
            let border = (bar * 0.12).max(2.5);
            let offset = bar * 0.32;
            let mut rect_at = |lx: f64, ly: f64, w: f64, h: f64, color: u32, a: f64, list: &mut Vec<CollagePrim>| {
                // Rects in the original are positioned by top-left corner inside the holder;
                // centre them and bake the holder's frame — the holder's scale acts on the
                // local positions as much as on the sizes.
                let (cx, cy) = bake(*x, *y, *rotation, (lx + w / 2.0) * scale, (ly + h / 2.0) * scale);
                list.push(CollagePrim::Rect {
                    front: false,
                    cx,
                    cy,
                    width: w * scale,
                    height: h * scale,
                    rotation: *rotation,
                    color,
                    alpha: a * alpha,
                });
            };
            // The candy-pink hard shadow: japanese PV windows don't do grey shadows.
            rect_at(-hw + offset, -hh + offset, *width, *height, CANDY[0], 0.85, back);
            rect_at(-hw - border, -hh - border, width + border * 2.0, height + border * 2.0, 0xffffff, 1.0, back);
            rect_at(-hw, -hh + bar, *width, height - bar, 0x1d1838, 0.62, back);
            let title_color = CANDY[(x + y).round().abs() as usize % CANDY.len()];
            rect_at(-hw, -hh, *width, *bar, title_color, 1.0, back);
            // Title-bar buttons: three round dots at the right.
            for (k, dot_color) in [0xff8fb5u32, 0xffe27a, 0x8ff0c8].iter().enumerate() {
                let (dx, dy) = bake(*x, *y, *rotation, (hw - bar * (0.55 + k as f64 * 0.6)) * scale, (-hh + bar / 2.0) * scale);
                back.push(CollagePrim::Sprite {
                    front: false,
                    key: CollageTexKey::Dot { color: *dot_color },
                    x: dx,
                    y: dy,
                    scale_x: bar * 0.42 * scale / 16.0,
                    scale_y: bar * 0.42 * scale / 16.0,
                    rotation: *rotation,
                    alpha,
                });
            }
            let (tx, ty) = bake(*x, *y, *rotation, (-hw + bar * 0.25 + width * 0.2) * scale, (-hh + bar / 2.0) * scale);
            back.push(CollagePrim::Sprite {
                front: false,
                key: CollageTexKey::Label { text: title.clone(), color: title_color, size: (bar * 0.48) as u32 },
                x: tx,
                y: ty,
                scale_x: 0.92 * scale,
                scale_y: 0.92 * scale,
                rotation: *rotation,
                alpha,
            });
        }
        CollageItem::Sticker { shape, x, y, size, rotation, color, label, front: is_front, timed } => {
            let exit = leave(time, timed.exit_at, timed.exit_duration.min(0.3));
            if time < timed.at || exit >= 1.0 {
                return;
            }
            let enter = pop_in(time, timed.at, 0.32);
            let age = time - timed.at;
            let base = sticker_scale(*size);
            let phase = (x * 0.013 + y * 0.007) % TAU;
            let scale = base * enter * (1.0 - ease_in_cubic(exit));
            let rot = rotation + (1.0 - enter.min(1.0)) * 0.8 + (age * 2.6 + phase).sin() * 0.07 + exit * 0.9;
            let yy = y + (age * 1.9 + phase).sin() * size * 0.05;
            let list = if *is_front { &mut *front } else { &mut *back };
            list.push(CollagePrim::Sprite {
                front: *is_front,
                key: CollageTexKey::Sticker { shape: *shape, color: *color, label: label.clone() },
                x: *x,
                y: yy,
                scale_x: scale,
                scale_y: scale,
                rotation: rot,
                alpha: 1.0,
            });
        }
        CollageItem::Tape { x, y, length, width, rotation, color, pattern, timed } => {
            let exit = leave(time, timed.exit_at, timed.exit_duration);
            if time < timed.at || exit >= 1.0 {
                return;
            }
            // The slap: pressing down from slightly larger.
            let stick = ease_out_cubic((time - timed.at) / 0.16);
            let scale = 1.25 - 0.25 * stick;
            // Tape textures measure 160×48 at reference size; scale derives from the piece's
            // length and width exactly as the original divides by the cached texture's size.
            front.push(CollagePrim::Sprite {
                front: true,
                key: CollageTexKey::Tape { color: *color, pattern: *pattern },
                x: *x,
                y: *y,
                scale_x: length / super::collage_shapes::TAPE_LENGTH * scale,
                scale_y: width / super::collage_shapes::TAPE_WIDTH * scale,
                rotation: *rotation,
                alpha: stick * (1.0 - exit),
            });
        }
        CollageItem::Label { x, y, text, color, size, rotation, timed } => {
            let exit = leave(time, timed.exit_at, timed.exit_duration);
            if time < timed.at || exit >= 1.0 {
                return;
            }
            let scale = pop_in(time, timed.at, 0.28) * (1.0 - ease_in_cubic(exit));
            front.push(CollagePrim::Sprite {
                front: true,
                key: CollageTexKey::Label { text: text.clone(), color: *color, size: *size as u32 },
                x: *x,
                y: *y,
                scale_x: scale,
                scale_y: scale,
                rotation: *rotation,
                alpha: 1.0,
            });
        }
        CollageItem::Headline { x, y, text, color, size, rotation, timed } => {
            let exit = leave(time, timed.exit_at, timed.exit_duration);
            if time < timed.at || exit >= 1.0 {
                return;
            }
            let age = time - timed.at;
            let scale = pop_in(time, timed.at, 0.4) * (1.0 - ease_in_cubic(exit));
            back.push(CollagePrim::Sprite {
                front: false,
                key: CollageTexKey::Sound { text: text.clone(), color: *color, size: *size as u32 },
                x: *x,
                y: y + (age * 2.1).sin() * size * 0.04,
                scale_x: scale,
                scale_y: scale,
                rotation: rotation + (age * 1.6).sin() * 0.015,
                alpha: 1.0,
            });
        }
        CollageItem::Pop { x, y, icon, color, size, rotation, at, duration } => {
            let age = time - at;
            if age < 0.0 || age > *duration {
                return;
            }
            let fade = clamp01((age - (duration - 0.35)) / 0.35);
            // Bursting out with the bloom: overshooting past 1 then settling, swinging twice;
            // drifting up and fading at the end.
            let pop = ease_out_back(age / 0.24, 3.0);
            let swing = (-age / 0.18).exp() * (age * 38.0).sin() * 0.22;
            front.push(CollagePrim::Sprite {
                front: true,
                key: CollageTexKey::Icon { name: icon.clone(), color: *color, size: *size as u32 },
                x: *x,
                y: y - fade * size * 0.6,
                scale_x: pop.max(0.0) * (1.0 + 0.06 * fade),
                scale_y: pop.max(0.0) * (1.0 + 0.06 * fade),
                rotation: rotation + swing,
                alpha: 1.0 - ease_in_cubic(fade),
            });
        }
        CollageItem::Whoosh { icon, from_x, from_y, to_x, to_y, at, duration, color, size } => {
            let age = time - at;
            let life = duration + 0.55;
            if age < 0.0 || age > life {
                return;
            }
            let p = ease_out_cubic(age / duration);
            // Hugging the trail's head, offset a little right, spinning all the way up; pausing
            // at the top before fading.
            front.push(CollagePrim::Sprite {
                front: true,
                key: CollageTexKey::Icon { name: icon.clone(), color: *color, size: *size as u32 },
                x: from_x + (to_x - from_x) * p + size * 0.8,
                y: from_y + (to_y - from_y) * p + size * 0.3,
                scale_x: 0.7 + 0.3 * clamp01(age / duration),
                scale_y: 0.7 + 0.3 * clamp01(age / duration),
                rotation: p * std::f64::consts::PI * 1.5,
                alpha: clamp01(age / 0.08) * (1.0 - clamp01((age - duration - 0.2) / 0.35)),
            });
        }
        CollageItem::Floater { shape, x, y, rise, size, color, at, duration, sway } => {
            let age = time - at;
            if age < 0.0 || age > *duration {
                return;
            }
            let p = age / duration;
            let base = sticker_scale(*size);
            let phase = (x * 0.017) % TAU;
            front.push(CollagePrim::Sprite {
                front: true,
                key: CollageTexKey::Sticker { shape: *shape, color: *color, label: None },
                x: x + (age * 2.2 + phase).sin() * sway,
                y: y - rise * p,
                scale_x: base * pop_in(time, *at, 0.3).min(1.0),
                scale_y: base * pop_in(time, *at, 0.3).min(1.0),
                rotation: (age * 1.7 + phase).sin() * 0.25,
                alpha: 1.0 - clamp01((p - 0.82) / 0.18),
            });
        }
    }
}

/// The unit-wide collage (screen space, not inside the rising world): the scrolling dot-paper
/// tint and the vertical film rail climbing the screen's left edge with the world. Positions
/// depend only on time and the world's rise — same seek-stable contract as everything else.
pub struct UnitCollageFrame {
    /// Dot-paper parallax offset (the dots flow down at 0.35× the rise).
    pub dots_tile_y: f64,
    /// The film rail's pattern offset along its length.
    pub rail_tile_x: f64,
    pub rail_x: f64,
    pub rail_thickness: f64,
    pub rail_length: f64,
    pub rail_color: u32,
    /// The paper tint of the dot tile.
    pub paper: u32,
    pub dots_alpha: f64,
}

pub fn eval_unit_collage(
    width: f64,
    height: f64,
    seed: &str,
    paper: u32,
    amount: f64,
    start_time: f64,
    time: f64,
    rise: f64,
) -> UnitCollageFrame {
    use crate::seed_hash::Rng;
    let unit = width.min(height);
    let mut random = Rng::from_str(&format!("{seed}:unit-collage"));
    let thickness = (unit * 0.055).max(20.0);
    let color = CANDY[(random.next() * CANDY.len() as f64).floor() as usize % CANDY.len()];
    let drift = unit * 0.03;
    // The cache paints the film at the rounded thickness: frame = height×1.18, three frames
    // per tile. The original reads the resulting texture width back for wrapping.
    let painted_height = thickness.round().max(10.0);
    let tile = (painted_height * 1.18 * 3.0).round().max(1.0);
    let rail_tile_x = (((-(rise + drift * (time - start_time))) % tile) + tile) % tile;
    UnitCollageFrame {
        dots_tile_y: rise * 0.35,
        rail_tile_x,
        rail_x: (thickness * 0.9).max(width * 0.022),
        rail_thickness: thickness,
        rail_length: height * 1.3,
        rail_color: color,
        paper,
        dots_alpha: 0.05 + 0.03 * amount.min(1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::collage_plan::*;
    use crate::styles::hanabi::color::{ColorMode, HanabiPalette, resolve_palette};
    use crate::styles::hanabi::types::PaletteRole;
    use crate::styles::hanabi::types::{BlockStyle, Mood};

    fn palette() -> HanabiPalette {
        resolve_palette(PaletteRole::Night, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Vivid)
    }

    fn scrapbook_plan() -> CollagePlan {
        let palette = palette();
        let input = CollagePlanInput {
            seed: "view-test",
            family: "uchiage",
            mood: Mood::Neutral,
            is_bridge: false,
            block: BlockStyle::Band,
            shot_number: 0,
            bounds: CollageRect { x: -200.0, y: -40.0, width: 400.0, height: 80.0 },
            screen: CollageRect { x: -640.0, y: -360.0, width: 1280.0, height: 720.0 },
            screen_at: None,
            unit: 720.0,
            palette: &palette,
            enter_at: 1.0,
            exit_at: 5.0,
            exit_duration: 0.5,
            start: 0.5,
            end: 5.5,
            keyword: Some("HANABI".to_string()),
            motifs: &[],
            bursts: &[],
            launches: &[],
            amount: 1.0,
            icons: &[],
            previous: None,
            opening: None,
        };
        plan_shot_collage(&input)
    }

    #[test]
    fn nothing_before_enter() {
        let plan = scrapbook_plan();
        assert!(eval_shot_collage(&plan, 0.0).is_empty(), "before any item starts");
    }

    #[test]
    fn pieces_appear_after_enter() {
        let plan = scrapbook_plan();
        let prims = eval_shot_collage(&plan, 2.5);
        assert!(!prims.is_empty(), "mid-shot has primitives");
    }

    #[test]
    fn everything_gone_after_exit() {
        let plan = scrapbook_plan();
        let prims = eval_shot_collage(&plan, 6.0);
        assert!(prims.is_empty(), "after exit + duration nothing remains");
    }

    #[test]
    fn seek_stable() {
        let plan = scrapbook_plan();
        let a = eval_shot_collage(&plan, 2.5);
        // Simulate a seek: evaluate other times first, then come back.
        let _ = eval_shot_collage(&plan, 0.1);
        let _ = eval_shot_collage(&plan, 4.9);
        let b = eval_shot_collage(&plan, 2.5);
        assert_eq!(a, b, "the frame is a pure function of time");
    }

    #[test]
    fn strip_wipes_in_from_one_end() {
        let plan = CollagePlan {
            recipe: Some(CollageRecipe::Strips),
            items: vec![CollageItem::Strip {
                style: StripStyle::Film,
                x: 0.0,
                y: 100.0,
                length: 1000.0,
                thickness: 50.0,
                rotation: 0.0,
                color: 0xffb3d1,
                speed: 10.0,
                from: -1,
                timed: Timed { at: 1.0, exit_at: 9.0, exit_duration: 0.5 },
            }],
        };
        let early = eval_shot_collage(&plan, 1.1);
        let late = eval_shot_collage(&plan, 1.4);
        let width_of = |prims: &[CollagePrim]| {
            prims
                .iter()
                .find_map(|p| if let CollagePrim::Tile { width, .. } = p { Some(*width) } else { None })
                .unwrap()
        };
        assert!(width_of(&early) < width_of(&late), "the strip widens as it wipes in");
    }

    #[test]
    fn sticker_bobs_and_spins_out() {
        let plan = CollagePlan {
            recipe: Some(CollageRecipe::Stickerbomb),
            items: vec![CollageItem::Sticker {
                shape: StickerShape::Heart,
                x: 0.0,
                y: 0.0,
                size: 60.0,
                rotation: 0.0,
                color: 0xffb3d1,
                label: None,
                front: true,
                timed: Timed { at: 1.0, exit_at: 5.0, exit_duration: 0.5 },
            }],
        };
        let mid = eval_shot_collage(&plan, 3.0);
        let exiting = eval_shot_collage(&plan, 5.2);
        let rot_of = |prims: &[CollagePrim]| {
            prims
                .iter()
                .find_map(|p| if let CollagePrim::Sprite { rotation, .. } = p { Some(*rotation) } else { None })
                .unwrap()
        };
        assert!(rot_of(&exiting) > rot_of(&mid), "the exit spins the sticker further");
    }

    #[test]
    fn pop_rises_and_fades() {
        let plan = CollagePlan {
            recipe: None,
            items: vec![CollageItem::Pop {
                x: 0.0,
                y: 0.0,
                icon: "Flower".to_string(),
                color: 0xff5fa2,
                size: 80.0,
                rotation: 0.0,
                at: 1.0,
                duration: 1.3,
            }],
        };
        let early = eval_shot_collage(&plan, 1.1);
        let late = eval_shot_collage(&plan, 2.2);
        let pos_of = |prims: &[CollagePrim]| {
            prims
                .iter()
                .find_map(|p| if let CollagePrim::Sprite { y, alpha, .. } = p { Some((*y, *alpha)) } else { None })
                .unwrap()
        };
        let (y0, a0) = pos_of(&early);
        let (y1, a1) = pos_of(&late);
        assert!(y1 < y0, "drifts up at the end");
        assert!(a1 < a0, "fades out");
        assert!(eval_shot_collage(&plan, 2.4).is_empty(), "gone after the duration");
    }

    #[test]
    fn whoosh_follows_the_launch() {
        let plan = CollagePlan {
            recipe: None,
            items: vec![CollageItem::Whoosh {
                icon: "Flower".to_string(),
                from_x: 0.0,
                from_y: 400.0,
                to_x: 100.0,
                to_y: -100.0,
                at: 0.0,
                duration: 1.0,
                color: 0xff5fa2,
                size: 30.0,
            }],
        };
        let start = eval_shot_collage(&plan, 0.1);
        let end = eval_shot_collage(&plan, 0.9);
        let pos_of = |prims: &[CollagePrim]| {
            prims
                .iter()
                .find_map(|p| if let CollagePrim::Sprite { x, y, .. } = p { Some((*x, *y)) } else { None })
                .unwrap()
        };
        let (_, sy) = pos_of(&start);
        let (_, ey) = pos_of(&end);
        assert!(sy > ey, "travels upward along the launch");
    }

    #[test]
    fn unit_collage_parallax() {
        let frame = eval_unit_collage(1280.0, 720.0, "42", 0xffffff, 1.0, 0.0, 10.0, 500.0);
        assert!((frame.dots_tile_y - 175.0).abs() < 0.01, "dots parallax at 0.35×rise");
        assert!(frame.rail_tile_x >= 0.0, "wrapped positive");
    }
}
