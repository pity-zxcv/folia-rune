// Original sonnet/sonnetPosterBlocksLayout.ts: the poster-blocks layout — a CSS-float-like
// packing where hero and semi-hero zones take their own bands (or float beside the following
// support group) and support chips wrap in lines around them, in horizontal or vertical flow.

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.clamp(min, max)
}

/// One box the poster layout positions; vertical measurements let CJK segments rotate into columns.
#[derive(Debug, Clone)]
pub struct PosterBox {
    pub is_hero: bool,
    pub is_semi_hero: bool,
    pub vertical_measured_width: Option<f64>,
    pub vertical_measured_height: Option<f64>,
    pub vertical_font_scale: Option<f64>,
    pub use_vertical_text: bool,
    pub font_scale: f64,
    pub measured_width: f64,
    pub measured_height: f64,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub vertical: bool,
    pub layout_horizontal: bool,
    pub enter_x: f64,
    pub enter_y: f64,
}

impl PosterBox {
    pub fn blank() -> Self {
        PosterBox {
            is_hero: false,
            is_semi_hero: false,
            vertical_measured_width: None,
            vertical_measured_height: None,
            vertical_font_scale: None,
            use_vertical_text: false,
            font_scale: 1.0,
            measured_width: 0.0,
            measured_height: 0.0,
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            vertical: false,
            layout_horizontal: true,
            enter_x: 0.0,
            enter_y: 0.0,
        }
    }
}

enum Item {
    Zone(usize),
    Group(Vec<usize>),
}

fn partition(boxes: &[PosterBox]) -> Vec<Item> {
    let mut items = Vec::new();
    let mut group: Vec<usize> = Vec::new();
    for (index, bx) in boxes.iter().enumerate() {
        if bx.is_hero || bx.is_semi_hero {
            if !group.is_empty() {
                items.push(Item::Group(std::mem::take(&mut group)));
            }
            items.push(Item::Zone(index));
        } else {
            group.push(index);
        }
    }
    if !group.is_empty() {
        items.push(Item::Group(group));
    }
    items
}

#[derive(Clone, Copy, PartialEq)]
enum Orientation {
    Horizontal,
    Vertical,
}

struct Space {
    orientation: Orientation,
    u: f64,
    v: f64,
}

#[derive(Clone, Copy, Default)]
struct FlowRect {
    u: f64,
    v: f64,
    u_size: f64,
    v_size: f64,
}

struct FlowPlacement {
    box_index: usize,
    rect: FlowRect,
    scale: f64,
    vertical: bool,
}

struct ZoneFloat {
    extent: f64,
    v_bottom: f64,
}

fn flow_to_screen(space: &Space, rect: &FlowRect, canvas: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    let (cx, cy, cw, _ch) = canvas;
    if space.orientation == Orientation::Horizontal {
        (cx + rect.u, cy + rect.v, rect.u_size, rect.v_size)
    } else {
        (cx + cw - rect.v - rect.v_size, cy + rect.u, rect.v_size, rect.u_size)
    }
}

struct Measured {
    use_vertical: bool,
    base_scale: f64,
    width: f64,
    height: f64,
}

fn measure_box(bx: &PosterBox, space: &Space, global_scale: f64) -> Measured {
    let use_vertical = space.orientation == Orientation::Vertical
        && bx.vertical_measured_width.is_some()
        && bx.vertical_measured_height.is_some()
        && bx.vertical_font_scale.is_some();
    let base_scale = if use_vertical { bx.vertical_font_scale.unwrap_or(bx.font_scale) } else { bx.font_scale };
    let width = if use_vertical { bx.vertical_measured_width.unwrap_or(bx.measured_width) } else { bx.measured_width }
        * global_scale;
    let height =
        if use_vertical { bx.vertical_measured_height.unwrap_or(bx.measured_height) } else { bx.measured_height }
            * global_scale;
    Measured { use_vertical, base_scale, width, height }
}

fn flow_size(space: &Space, width: f64, height: f64) -> (f64, f64) {
    if space.orientation == Orientation::Horizontal { (width, height) } else { (height, width) }
}

#[allow(unused_assignments)] // the trailing flush_line!() reset is dead only in the last expansion; the macro resets per line otherwise
fn attempt_flow(
    boxes: &[PosterBox],
    space: &Space,
    global_scale: f64,
    chip_gap: f64,
    line_gap: f64,
    seed: u32,
) -> (Vec<FlowPlacement>, f64) {
    let items = partition(boxes);
    let mut placements: Vec<FlowPlacement> = Vec::new();
    let mut floats: Vec<ZoneFloat> = Vec::new();
    let mut v_cursor = 0.0f64;
    let mut own_band_on_end_side = (seed >> 1) & 1 == 1;
    let prune = |floats: &mut Vec<ZoneFloat>, v_cursor: f64| {
        floats.retain(|entry| entry.v_bottom > v_cursor);
    };
    for (item_index, item) in items.iter().enumerate() {
        prune(&mut floats, v_cursor);
        match item {
            Item::Group(indices) => {
                let reserved_u: f64 = floats.iter().map(|entry| entry.extent).sum();
                let capacity = (space.u - reserved_u).max(chip_gap * 2.0);
                let u_start = reserved_u;
                struct Chip {
                    index: usize,
                    measured: Measured,
                    u_size: f64,
                    v_size: f64,
                    shrink: f64,
                }
                let chips: Vec<Chip> = indices
                    .iter()
                    .map(|&index| {
                        let measured = measure_box(&boxes[index], space, global_scale);
                        let (u_size, v_size) = flow_size(space, measured.width, measured.height);
                        Chip { index, measured, u_size, v_size, shrink: 1.0 }
                    })
                    .collect();
                let mut line: Vec<Chip> = Vec::new();
                let mut line_used_u = 0.0f64;
                macro_rules! flush_line {
                    () => {
                        if !line.is_empty() {
                            let line_v = line.iter().map(|chip| chip.v_size * chip.shrink).fold(0.0f64, f64::max);
                            let leftover = capacity - line_used_u;
                            let spread = if line.len() > 1 && leftover > 0.0 {
                                (leftover / (line.len() - 1) as f64).min(chip_gap * 2.5)
                            } else {
                                0.0
                            };
                            let mut u_cursor = u_start;
                            for chip in line.drain(..) {
                                placements.push(FlowPlacement {
                                    box_index: chip.index,
                                    rect: FlowRect {
                                        u: u_cursor,
                                        v: v_cursor,
                                        u_size: chip.u_size * chip.shrink,
                                        v_size: chip.v_size * chip.shrink,
                                    },
                                    scale: chip.measured.base_scale * global_scale * chip.shrink,
                                    vertical: chip.measured.use_vertical,
                                });
                                u_cursor += chip.u_size * chip.shrink + chip_gap + spread;
                            }
                            v_cursor += line_v + line_gap;
                            prune(&mut floats, v_cursor);
                            line_used_u = 0.0;
                        }
                    };
                }
                for mut chip in chips {
                    let needed = line_used_u + if line.is_empty() { 0.0 } else { chip_gap } + chip.u_size;
                    if needed > capacity && !line.is_empty() {
                        flush_line!();
                    }
                    if chip.u_size > capacity {
                        chip.shrink = (capacity / chip.u_size).max(0.5);
                        line.push(chip);
                        flush_line!();
                        continue;
                    }
                    line_used_u += if line.is_empty() { 0.0 } else { chip_gap } + chip.u_size;
                    line.push(chip);
                }
                flush_line!();
            }
            Item::Zone(index) => {
                v_cursor = floats.iter().map(|entry| entry.v_bottom).fold(v_cursor, f64::max);
                floats.clear();
                let dims = measure_box(&boxes[*index], space, global_scale);
                let (fu, fv) = flow_size(space, dims.width, dims.height);
                let followed_by_group = matches!(items.get(item_index + 1), Some(Item::Group(_)));
                let zone_shrink =
                    (space.u * if followed_by_group { 0.62 } else { 0.9 } / fu).min(space.v * 0.66 / fv).min(1.0);
                let u_size = fu * zone_shrink;
                let v_size = fv * zone_shrink;
                let only_zone = items.len() == 1;
                let u = if only_zone {
                    (space.u - u_size) / 2.0
                } else if followed_by_group {
                    0.0
                } else if own_band_on_end_side {
                    space.u - u_size
                } else {
                    0.0
                };
                placements.push(FlowPlacement {
                    box_index: *index,
                    rect: FlowRect { u, v: v_cursor, u_size, v_size },
                    scale: dims.base_scale * global_scale * zone_shrink,
                    vertical: dims.use_vertical,
                });
                if followed_by_group {
                    floats.push(ZoneFloat { extent: u_size + chip_gap, v_bottom: v_cursor + v_size + line_gap });
                } else {
                    v_cursor += v_size + line_gap;
                    own_band_on_end_side = !own_band_on_end_side;
                }
            }
        }
    }
    let v_total = placements.iter().map(|placement| placement.rect.v + placement.rect.v_size).fold(0.0f64, f64::max);
    (placements, v_total)
}

/// The poster-blocks plan: positions written back into the boxes, centre-based in the
/// viewport-centred coordinate system.
pub fn layout_poster_blocks(boxes: &mut [PosterBox], width: f64, height: f64, base_font_size: f64, seed: u32) {
    if boxes.is_empty() {
        return;
    }
    let gap = clamp(base_font_size * 0.35, 16.0, 40.0);
    let chip_gap = gap;
    let line_gap = gap * 1.15;
    let canvas = (-width * 0.42, -height * 0.40, width * 0.84, height * 0.80);
    let orientation = if seed % 2 == 0 { Orientation::Horizontal } else { Orientation::Vertical };
    let space = if orientation == Orientation::Horizontal {
        Space { orientation, u: canvas.2, v: canvas.3 }
    } else {
        Space { orientation, u: canvas.3, v: canvas.2 }
    };
    let snapshot: Vec<PosterBox> = boxes.to_vec();
    let (mut placements, mut v_total) = attempt_flow(&snapshot, &space, 1.0, chip_gap, line_gap, seed);
    for global_scale in [0.92, 0.84, 0.76, 0.68, 0.6, 0.52] {
        if v_total <= space.v + 0.5 {
            break;
        }
        let attempt = attempt_flow(&snapshot, &space, global_scale, chip_gap, line_gap, seed);
        placements = attempt.0;
        v_total = attempt.1;
    }
    if v_total > space.v {
        let fit_scale = space.v / v_total;
        for placement in placements.iter_mut() {
            placement.rect.u *= fit_scale;
            placement.rect.v *= fit_scale;
            placement.rect.u_size *= fit_scale;
            placement.rect.v_size *= fit_scale;
            placement.scale *= fit_scale;
        }
        v_total = space.v;
    }
    let v_shift = ((space.v - v_total) / 2.0).max(0.0);
    for placement in &placements {
        let bx = &mut boxes[placement.box_index];
        let rect = FlowRect { v: placement.rect.v + v_shift, ..placement.rect };
        let (sx, sy, sw, sh) = flow_to_screen(&space, &rect, canvas);
        bx.font_scale = placement.scale;
        bx.measured_width = sw;
        bx.measured_height = sh;
        bx.x = sx + sw / 2.0;
        bx.y = sy + sh / 2.0;
        bx.rotation = 0.0;
        bx.vertical = placement.vertical;
        if placement.vertical {
            bx.use_vertical_text = true;
        }
        bx.layout_horizontal = orientation == Orientation::Horizontal;
        if orientation == Orientation::Horizontal {
            bx.enter_x = (if sx + sw / 2.0 < 0.0 { -1.0 } else { 1.0 }) * (28.0f64).min(base_font_size * 0.45);
            bx.enter_y = (18.0f64).min(base_font_size * 0.25);
        } else {
            bx.enter_x = (18.0f64).min(base_font_size * 0.25);
            bx.enter_y = (if sy + sh / 2.0 < 0.0 { -1.0 } else { 1.0 }) * (28.0f64).min(base_font_size * 0.45);
        }
    }
}
