// Original sonnet/sonnetShotFlowLayouts.ts: the per-shot-kind placement of typography boxes —
// quiet-tableau columns, the tracking ribbon row, five editorial variants, the fragment collage's
// collision-resolving ring, and the cross-stack fallback. Every layout is deterministic math over
// measured boxes; positions are centre-based in a coordinate system centred on the viewport.

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.clamp(min, max)
}

/// One typography bx the flow layouts position.
#[derive(Debug, Clone)]
pub struct FlowBox {
    pub index: usize,
    pub is_hero: bool,
    pub is_semi_hero: bool,
    pub font_scale: f64,
    pub measured_width: f64,
    pub measured_height: f64,
    pub vertical: bool,
    pub layout_horizontal: bool,
    pub rotation: f64,
    pub x: f64,
    pub y: f64,
    pub enter_x: f64,
    pub enter_y: f64,
}

pub struct FlowCtx<'a> {
    pub boxes: &'a mut [FlowBox],
    pub hero_index: usize,
    pub width: f64,
    pub height: f64,
    pub flow_gap: f64,
    pub stack_gap: f64,
}

pub fn flow_gaps(base_font_size: f64) -> (f64, f64) {
    let flow_gap = clamp(base_font_size * 0.35, 16.0, 40.0);
    (flow_gap, (flow_gap * 1.35).max(24.0))
}

/// Retry the placement at shrinking global scales until every bx fits inside the safe frame.
pub fn place_with_global_fit(ctx: &mut FlowCtx, mut place: impl FnMut(&mut [FlowBox], &FlowCtxDims, f64)) {
    let snapshot: Vec<(f64, f64, f64)> =
        ctx.boxes.iter().map(|bx| (bx.font_scale, bx.measured_width, bx.measured_height)).collect();
    let dims = FlowCtxDims {
        width: ctx.width,
        height: ctx.height,
        flow_gap: ctx.flow_gap,
        stack_gap: ctx.stack_gap,
        hero_index: ctx.hero_index,
    };
    let safe_half_w = ctx.width * 0.48;
    let safe_half_h = ctx.height * 0.46;
    for global_scale in [1.0, 0.92, 0.84, 0.76, 0.68, 0.6, 0.52] {
        for (bx, snap) in ctx.boxes.iter_mut().zip(snapshot.iter()) {
            bx.font_scale = snap.0 * global_scale;
            bx.measured_width = snap.1 * global_scale;
            bx.measured_height = snap.2 * global_scale;
        }
        place(ctx.boxes, &dims, global_scale);
        let fits = ctx.boxes.iter().all(|bx| {
            bx.x.abs() + bx.measured_width / 2.0 <= safe_half_w + 0.5
                && bx.y.abs() + bx.measured_height / 2.0 <= safe_half_h + 0.5
        });
        if fits {
            return;
        }
    }
}

/// The placement inputs that do not change across fit retries.
pub struct FlowCtxDims {
    pub width: f64,
    pub height: f64,
    pub flow_gap: f64,
    pub stack_gap: f64,
    pub hero_index: usize,
}

pub fn layout_quiet_tableau(ctx: &mut FlowCtx, variant: u32) {
    let hero_index = ctx.hero_index;
    let height = ctx.height;
    let stack_gap = ctx.stack_gap;
    let horizontal_card = variant == 2 || variant == 3;
    for bx in ctx.boxes.iter_mut() {
        bx.layout_horizontal = horizontal_card;
    }
    let safe_half_h = height * 0.46;
    place_with_global_fit(ctx, move |boxes, dims, _scale| {
        let hero_y;
        let hero_x;
        let hero_h;
        let hero_w;
        {
            let hero = &boxes[hero_index];
            hero_x = 0.0;
            hero_y = if horizontal_card { 0.0 } else { -dims.height * 0.1 };
            hero_h = hero.measured_height;
            hero_w = hero.measured_width;
        }
        boxes[hero_index].x = hero_x;
        boxes[hero_index].y = hero_y;
        let stagger = if variant == 3 { 70.0 } else { 0.0 };
        let column_step = boxes.iter().map(|bx| bx.measured_width).fold(0.0f64, f64::max) + dims.stack_gap + stagger;
        let x_for = |index: usize, width: f64| {
            if variant == 1 {
                hero_x - hero_w / 2.0 + width / 2.0
            } else if variant == 3 {
                hero_x + if index % 2 == 0 { 1.0 } else { -1.0 } * 35.0
            } else {
                hero_x
            }
        };
        let mut column = 0.0;
        let mut current_y = hero_y - hero_h / 2.0 - dims.stack_gap;
        for i in (0..hero_index).rev() {
            if current_y - boxes[i].measured_height < -safe_half_h {
                column += 1.0;
                current_y = safe_half_h;
            }
            boxes[i].x = x_for(i, boxes[i].measured_width) + column * column_step;
            boxes[i].y = current_y - boxes[i].measured_height / 2.0;
            current_y -= boxes[i].measured_height + dims.stack_gap;
            if variant == 1 {
                boxes[i].enter_x = 20.0;
                boxes[i].enter_y = 0.0;
            } else if variant == 3 {
                boxes[i].enter_x = if boxes[i].x > hero_x { 30.0 } else { -30.0 };
                boxes[i].enter_y = 0.0;
            } else {
                boxes[i].enter_x = 0.0;
                boxes[i].enter_y = 20.0;
            }
        }
        column = 0.0;
        current_y = hero_y + hero_h / 2.0 + dims.stack_gap;
        for i in (hero_index + 1)..boxes.len() {
            if current_y + boxes[i].measured_height > safe_half_h {
                column += 1.0;
                current_y = -safe_half_h;
            }
            boxes[i].x = x_for(i, boxes[i].measured_width) - column * column_step;
            boxes[i].y = current_y + boxes[i].measured_height / 2.0;
            current_y += boxes[i].measured_height + dims.stack_gap;
            if variant == 1 {
                boxes[i].enter_x = -20.0;
                boxes[i].enter_y = 0.0;
            } else if variant == 3 {
                boxes[i].enter_x = if boxes[i].x > hero_x { 30.0 } else { -30.0 };
                boxes[i].enter_y = 0.0;
            } else {
                boxes[i].enter_x = 0.0;
                boxes[i].enter_y = -20.0;
            }
        }
        let _ = hero_y;
        let _ = stack_gap;
        let _ = height;
    });
}

pub fn layout_tracking_ribbon(ctx: &mut FlowCtx, variant: u32) {
    let hero_index = ctx.hero_index;
    for bx in ctx.boxes.iter_mut() {
        bx.layout_horizontal = true;
    }
    place_with_global_fit(ctx, move |boxes, dims, _scale| {
        boxes[hero_index].x = 0.0;
        boxes[hero_index].y = 0.0;
        let hero_h = boxes[hero_index].measured_height;
        let hero_w = boxes[hero_index].measured_width;
        let align_y = |index: usize, height: f64| {
            if variant == 1 {
                hero_h / 2.0 - height / 2.0
            } else if variant == 2 {
                -hero_h / 2.0 + height / 2.0
            } else {
                if index % 2 == 0 { 10.0 } else { -10.0 }
            }
        };
        let enter = if variant == 2 { 20.0 } else { 30.0 };
        let mut current_x = -hero_w / 2.0 - dims.flow_gap;
        for i in (0..hero_index).rev() {
            boxes[i].x = current_x - boxes[i].measured_width / 2.0;
            boxes[i].y = align_y(i, boxes[i].measured_height);
            current_x -= boxes[i].measured_width + dims.flow_gap;
            boxes[i].enter_x = enter;
            boxes[i].enter_y = 0.0;
        }
        current_x = hero_w / 2.0 + dims.flow_gap;
        for i in (hero_index + 1)..boxes.len() {
            boxes[i].x = current_x + boxes[i].measured_width / 2.0;
            boxes[i].y = align_y(i, boxes[i].measured_height);
            current_x += boxes[i].measured_width + dims.flow_gap;
            boxes[i].enter_x = -enter;
            boxes[i].enter_y = 0.0;
        }
    });
}

pub fn layout_editorial_column(ctx: &mut FlowCtx, variant: u32, secondary_hero: i64) {
    let hero_index = ctx.hero_index;
    let width = ctx.width;
    let height = ctx.height;
    match variant {
        0 => {
            for bx in ctx.boxes.iter_mut() {
                bx.layout_horizontal = false;
            }
            place_with_global_fit(ctx, move |boxes, dims, _scale| {
                boxes[hero_index].x = -dims.width * 0.15;
                boxes[hero_index].y = 0.0;
                let hero_x = boxes[hero_index].x;
                let hero_w = boxes[hero_index].measured_width;
                let hero_h = boxes[hero_index].measured_height;
                let mut current_y = -hero_h / 2.0 + dims.stack_gap * 0.5;
                for i in 0..hero_index {
                    boxes[i].x = hero_x + hero_w / 2.0 + dims.flow_gap + boxes[i].measured_width / 2.0;
                    boxes[i].y = current_y + boxes[i].measured_height / 2.0;
                    current_y += boxes[i].measured_height + dims.stack_gap;
                    boxes[i].enter_x = -20.0;
                    boxes[i].enter_y = 0.0;
                }
                current_y = -hero_h / 2.0 + dims.stack_gap * 0.5;
                for i in (hero_index + 1)..boxes.len() {
                    boxes[i].x = hero_x - hero_w / 2.0 - dims.flow_gap - boxes[i].measured_width / 2.0;
                    boxes[i].y = current_y + boxes[i].measured_height / 2.0;
                    current_y += boxes[i].measured_height + dims.stack_gap;
                    boxes[i].enter_x = 20.0;
                    boxes[i].enter_y = 0.0;
                }
            });
        }
        1 => {
            for bx in ctx.boxes.iter_mut() {
                bx.layout_horizontal = false;
            }
            place_with_global_fit(ctx, move |boxes, dims, _scale| {
                let right_edge = dims.width * 0.28;
                let safe_half_h = dims.height * 0.46;
                let rail_step = boxes.iter().map(|bx| bx.measured_width).fold(0.0f64, f64::max) + dims.stack_gap;
                let total_height: f64 =
                    boxes.iter().map(|bx| bx.measured_height).sum::<f64>() + dims.stack_gap * (boxes.len() - 1) as f64;
                let fits_single_rail = boxes.iter().map(|bx| bx.measured_height).sum::<f64>() * 0.52
                    + dims.stack_gap * (boxes.len() - 1) as f64
                    <= safe_half_h * 2.0;
                if fits_single_rail {
                    let mut current_y = -total_height / 2.0;
                    for bx in boxes.iter_mut() {
                        bx.x = right_edge - bx.measured_width / 2.0;
                        bx.y = current_y + bx.measured_height / 2.0;
                        current_y += bx.measured_height + dims.stack_gap;
                        bx.enter_x = 20.0;
                        bx.enter_y = 0.0;
                    }
                    return;
                }
                let mut rail = 0.0;
                let mut current_y = -safe_half_h;
                for bx in boxes.iter_mut() {
                    if current_y + bx.measured_height > safe_half_h {
                        rail += 1.0;
                        current_y = -safe_half_h;
                    }
                    bx.x = (right_edge - rail * rail_step) - bx.measured_width / 2.0;
                    bx.y = current_y + bx.measured_height / 2.0;
                    current_y += bx.measured_height + dims.stack_gap;
                    bx.enter_x = 20.0;
                    bx.enter_y = 0.0;
                }
            });
        }
        2 => {
            for bx in ctx.boxes.iter_mut() {
                bx.layout_horizontal = true;
            }
            place_with_global_fit(ctx, move |boxes, dims, _scale| {
                boxes[hero_index].x = 0.0;
                boxes[hero_index].y = -dims.height * 0.25;
                let hero_y = boxes[hero_index].y;
                let hero_h = boxes[hero_index].measured_height;
                let hero_w = boxes[hero_index].measured_width;
                if hero_index > 0 {
                    let kicker_height = boxes[..hero_index].iter().map(|bx| bx.measured_height).fold(0.0f64, f64::max);
                    let kicker_width: f64 = boxes[..hero_index].iter().map(|bx| bx.measured_width).sum::<f64>()
                        + dims.flow_gap * (hero_index - 1) as f64;
                    let kicker_y = hero_y - hero_h / 2.0 - dims.stack_gap - kicker_height / 2.0;
                    let mut current_x = -kicker_width / 2.0;
                    for i in 0..hero_index {
                        boxes[i].x = current_x + boxes[i].measured_width / 2.0;
                        boxes[i].y = kicker_y;
                        current_x += boxes[i].measured_width + dims.flow_gap;
                        boxes[i].enter_x = 0.0;
                        boxes[i].enter_y = -20.0;
                    }
                }
                let left_anchor = -hero_w * 0.25 - dims.flow_gap;
                let right_anchor = hero_w * 0.25 + dims.flow_gap;
                let mut current_y = hero_y + hero_h / 2.0 + dims.stack_gap;
                let after_start = hero_index + 1;
                let after_count = boxes.len().saturating_sub(after_start);
                let mut pair = 0;
                while pair < after_count {
                    let left_i = after_start + pair;
                    let right_i = if pair + 1 < after_count { Some(after_start + pair + 1) } else { None };
                    let row_height =
                        boxes[left_i].measured_height.max(right_i.map_or(0.0, |r| boxes[r].measured_height));
                    boxes[left_i].x = left_anchor - boxes[left_i].measured_width / 2.0;
                    boxes[left_i].y = current_y + boxes[left_i].measured_height / 2.0;
                    boxes[left_i].enter_x = -20.0;
                    boxes[left_i].enter_y = 0.0;
                    if let Some(r) = right_i {
                        boxes[r].x = right_anchor + boxes[r].measured_width / 2.0;
                        boxes[r].y = current_y + boxes[r].measured_height / 2.0;
                        boxes[r].enter_x = 20.0;
                        boxes[r].enter_y = 0.0;
                    }
                    current_y += row_height + dims.stack_gap;
                    pair += 2;
                }
            });
        }
        3 => {
            for bx in ctx.boxes.iter_mut() {
                bx.layout_horizontal = true;
            }
            place_with_global_fit(ctx, move |boxes, dims, _scale| {
                boxes[hero_index].x = 0.0;
                boxes[hero_index].y = 0.0;
                let first_hero = (hero_index as i64).min(secondary_hero).max(0) as usize;
                let split = (first_hero + 1).min(boxes.len());
                let line1_height = boxes[..split].iter().map(|bx| bx.measured_height).fold(0.0f64, f64::max);
                let line2_height = boxes[split..].iter().map(|bx| bx.measured_height).fold(0.0f64, f64::max);
                let total_height = line1_height + dims.stack_gap + line2_height;
                let line1_y = -total_height / 2.0 + line1_height / 2.0;
                let line2_y = line1_y + line1_height / 2.0 + dims.stack_gap + line2_height / 2.0;
                let lay_line =
                    |range: std::ops::Range<usize>, line_y: f64, enter_x: f64, boxes: &mut [FlowBox]| -> f64 {
                        let count = range.end - range.start;
                        if count == 0 {
                            return 0.0;
                        }
                        let line_width: f64 = boxes[range.clone()].iter().map(|bx| bx.measured_width).sum::<f64>()
                            + dims.flow_gap * (count - 1) as f64;
                        let mut current_x = -line_width / 2.0;
                        for i in range {
                            boxes[i].x = current_x + boxes[i].measured_width / 2.0;
                            boxes[i].y = line_y;
                            current_x += boxes[i].measured_width + dims.flow_gap;
                            boxes[i].enter_x = enter_x;
                            boxes[i].enter_y = 0.0;
                        }
                        line_width
                    };
                let line1_width = lay_line(0..split, line1_y, 30.0, boxes);
                let line2_width = lay_line(split..boxes.len(), line2_y, -30.0, boxes);
                let offset = line1_width.max(line2_width) * 0.12;
                for i in 0..split {
                    boxes[i].x -= offset;
                }
                for i in split..boxes.len() {
                    boxes[i].x += offset;
                }
            });
        }
        _ => {
            // Variant 4: the hero as a vertical pillar, the other words flowing beside it.
            let hero_index_capture = hero_index;
            for (index, bx) in ctx.boxes.iter_mut().enumerate() {
                bx.layout_horizontal = index != hero_index_capture;
            }
            place_with_global_fit(ctx, move |boxes, dims, _scale| {
                let hero_on_right = hero_index == boxes.len() - 1;
                let block_left = -dims.width * 0.40;
                let block_right = dims.width * 0.40;
                let mut current_y = -dims.height * 0.34;
                let hero_w = boxes[hero_index].measured_width;
                let hero_h = boxes[hero_index].measured_height;
                // Words flow inside a region that can depend on the row top.
                let flow_words = |indices: &[usize],
                                  region: &dyn Fn(f64) -> (f64, f64),
                                  boxes: &mut [FlowBox],
                                  start_y: f64|
                 -> f64 {
                    let mut current_y = start_y;
                    let (mut left, mut right) = region(current_y);
                    let mut current_x = left;
                    let mut row_height = 0.0f64;
                    for &index in indices {
                        if current_x > left && current_x + boxes[index].measured_width > right {
                            current_y += row_height + dims.stack_gap;
                            (left, right) = region(current_y);
                            current_x = left;
                            row_height = 0.0;
                        }
                        boxes[index].x = current_x + boxes[index].measured_width / 2.0;
                        boxes[index].y = current_y + boxes[index].measured_height / 2.0;
                        boxes[index].enter_x = if hero_on_right { -25.0 } else { 25.0 };
                        boxes[index].enter_y = 0.0;
                        current_x += boxes[index].measured_width + dims.flow_gap;
                        row_height = row_height.max(boxes[index].measured_height);
                    }
                    if !indices.is_empty() {
                        current_y += row_height;
                    }
                    current_y
                };
                let before: Vec<usize> = (0..hero_index).collect();
                let after: Vec<usize> = ((hero_index + 1)..boxes.len()).collect();
                current_y = flow_words(&before, &|_| (block_left, block_right), boxes, current_y);
                current_y += dims.stack_gap;
                let pillar_left = if hero_on_right { block_right - hero_w } else { block_left };
                boxes[hero_index].x = pillar_left + hero_w / 2.0;
                boxes[hero_index].y = current_y + hero_h / 2.0;
                let pillar_bottom = current_y + hero_h + dims.stack_gap;
                let beside_left = if hero_on_right { block_left } else { pillar_left + hero_w + dims.flow_gap };
                let beside_right = if hero_on_right { pillar_left - dims.flow_gap } else { block_right };
                flow_words(
                    &after,
                    &|row_top| {
                        if row_top < pillar_bottom - 0.5 {
                            (beside_left, beside_right)
                        } else {
                            (block_left, block_right)
                        }
                    },
                    boxes,
                    current_y,
                );
            });
        }
    }
    let _ = width;
    let _ = height;
}

#[derive(Clone, Copy, Default)]
struct PlacedRect {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

fn rect_separation(a: &PlacedRect, b: &PlacedRect) -> f64 {
    (a.left - b.right).max(b.left - a.right).max((a.top - b.bottom).max(b.top - a.bottom))
}

pub fn layout_fragment_collage(ctx: &mut FlowCtx, variant: u32) {
    let hero_index = ctx.hero_index;
    // Rotated boxes measure as their bounding bx, then lie flat.
    for (index, bx) in ctx.boxes.iter_mut().enumerate() {
        if index == hero_index {
            continue;
        }
        if (bx.rotation / (std::f64::consts::PI / 2.0)).round() as i64 % 2 != 0 {
            std::mem::swap(&mut bx.measured_width, &mut bx.measured_height);
        }
        bx.rotation = 0.0;
    }
    place_with_global_fit(ctx, move |boxes, dims, global_scale| {
        boxes[hero_index].x = 0.0;
        boxes[hero_index].y = 0.0;
        let hero_w = boxes[hero_index].measured_width;
        let hero_h = boxes[hero_index].measured_height;
        let base_radius = hero_w.hypot(hero_h) / 2.0 + dims.stack_gap;
        let count = (boxes.len() - 1).max(1) as f64;
        let squash = 0.65;
        let mut placed: Vec<PlacedRect> =
            vec![PlacedRect { left: -hero_w / 2.0, right: hero_w / 2.0, top: -hero_h / 2.0, bottom: hero_h / 2.0 }];
        let mut angle = std::f64::consts::PI / 4.0;
        let mut support_index = 0usize;
        for i in 0..boxes.len() {
            if i == hero_index {
                continue;
            }
            let mut radius = base_radius;
            if variant == 1 {
                radius += (35.0 + (support_index as f64 / count) * 150.0) * global_scale;
            } else if variant == 2 {
                radius += if support_index % 2 == 1 { 140.0 } else { 50.0 } * global_scale;
            } else {
                radius += (45.0 + ((support_index * 23) % 90) as f64) * global_scale;
            }
            support_index += 1;
            let mut candidate = angle;
            let mut rect = PlacedRect::default();
            let mut resolved_radius = radius;
            let mut placed_clear = false;
            let box_w = boxes[i].measured_width;
            let box_h = boxes[i].measured_height;
            for ring in 0..14 {
                if placed_clear {
                    break;
                }
                for _attempt in 0..400 {
                    let cx = candidate.cos() * resolved_radius;
                    let cy = candidate.sin() * resolved_radius * squash;
                    rect = PlacedRect {
                        left: cx - box_w / 2.0,
                        right: cx + box_w / 2.0,
                        top: cy - box_h / 2.0,
                        bottom: cy + box_h / 2.0,
                    };
                    if placed.iter().all(|entry| rect_separation(entry, &rect) >= dims.flow_gap) {
                        placed_clear = true;
                        break;
                    }
                    candidate += 0.07;
                }
                if !placed_clear {
                    resolved_radius += (36.0 + ring as f64 * 12.0) * global_scale;
                }
            }
            angle = candidate + 0.02;
            placed.push(rect);
            boxes[i].x = boxes[hero_index].x + candidate.cos() * resolved_radius;
            boxes[i].y = boxes[hero_index].y + candidate.sin() * resolved_radius * squash;
            boxes[i].layout_horizontal = candidate.cos().abs() < candidate.sin().abs();
            boxes[i].enter_x = candidate.cos() * -60.0;
            boxes[i].enter_y = candidate.sin() * -60.0;
        }
    });
}

pub fn layout_cross_stack(ctx: &mut FlowCtx) {
    let hero_index = ctx.hero_index;
    let height = ctx.height;
    place_with_global_fit(ctx, move |boxes, dims, _scale| {
        boxes[hero_index].x = 0.0;
        boxes[hero_index].y = 0.0;
        let hero_w = boxes[hero_index].measured_width;
        let hero_h = boxes[hero_index].measured_height;
        let hero_font = boxes[hero_index].font_scale;
        let before_count = hero_index;
        let top_count = before_count / 2;
        let after_count = boxes.len() - 1 - hero_index;
        let right_count = after_count.div_ceil(2);
        // fill_column: grow undersized columns toward the available height, then the extra pitch.
        let fill_column = |range: std::ops::Range<usize>, boxes: &mut [FlowBox]| -> f64 {
            let len = range.end - range.start;
            if len == 0 {
                return 0.0;
            }
            let available = (dims.height * 0.46 - hero_h / 2.0 - dims.stack_gap).max(0.0);
            if available <= 0.0 {
                return 0.0;
            }
            let gaps = dims.stack_gap * (len - 1) as f64;
            let content_height: f64 = boxes[range.clone()].iter().map(|bx| bx.measured_height).sum();
            let target = available * 0.72;
            if content_height + gaps < target {
                let boost = ((target - gaps) / content_height.max(1.0)).min(2.2);
                for i in range.clone() {
                    let capped = boost.min((hero_font * 0.6) / boxes[i].font_scale);
                    if capped > 1.05 {
                        boxes[i].font_scale *= capped;
                        boxes[i].measured_width *= capped;
                        boxes[i].measured_height *= capped;
                    }
                }
            }
            if len < 2 {
                return 0.0;
            }
            let grown: f64 = boxes[range].iter().map(|bx| bx.measured_height).sum();
            let pitch = (available * 0.95 - grown) / (len - 1) as f64;
            ((pitch - dims.stack_gap).min(dims.stack_gap * 2.0)).max(0.0)
        };
        let top_stretch = fill_column(0..top_count, boxes);
        let bottom_start = hero_index + right_count + 1;
        let bottom_stretch = fill_column(bottom_start..boxes.len(), boxes);
        let mut current_x = -hero_w / 2.0 - dims.stack_gap;
        for i in (top_count..hero_index).rev() {
            boxes[i].layout_horizontal = true;
            boxes[i].x = current_x - boxes[i].measured_width / 2.0;
            boxes[i].y = if i % 2 == 0 { 10.0 } else { -10.0 };
            current_x -= boxes[i].measured_width + dims.flow_gap;
            boxes[i].enter_x = -30.0;
            boxes[i].enter_y = 0.0;
        }
        let mut current_y = -hero_h / 2.0 - dims.stack_gap;
        for i in (0..top_count).rev() {
            boxes[i].layout_horizontal = false;
            boxes[i].x = if i % 2 == 0 { 15.0 } else { -15.0 };
            boxes[i].y = current_y - boxes[i].measured_height / 2.0;
            current_y -= boxes[i].measured_height + dims.stack_gap + top_stretch;
            boxes[i].enter_x = 0.0;
            boxes[i].enter_y = -30.0;
        }
        current_x = hero_w / 2.0 + dims.stack_gap;
        for i in (hero_index + 1)..=(hero_index + right_count).min(boxes.len().saturating_sub(1)) {
            boxes[i].layout_horizontal = true;
            boxes[i].x = current_x + boxes[i].measured_width / 2.0;
            boxes[i].y = if i % 2 == 0 { 10.0 } else { -10.0 };
            current_x += boxes[i].measured_width + dims.flow_gap;
            boxes[i].enter_x = 30.0;
            boxes[i].enter_y = 0.0;
        }
        current_y = hero_h / 2.0 + dims.stack_gap;
        for i in bottom_start..boxes.len() {
            boxes[i].layout_horizontal = false;
            boxes[i].x = if i % 2 == 0 { 15.0 } else { -15.0 };
            boxes[i].y = current_y + boxes[i].measured_height / 2.0;
            current_y += boxes[i].measured_height + dims.stack_gap + bottom_stretch;
            boxes[i].enter_x = 0.0;
            boxes[i].enter_y = 30.0;
        }
    });
    let _ = height;
}
