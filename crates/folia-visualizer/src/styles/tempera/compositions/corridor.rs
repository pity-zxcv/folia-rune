// Original tempera/compositions/temperaCorridorCompositions.ts: channels aligned to the flow.
// Everything here is anchored past the frame on both ends — a corridor with a visible end is
// a shape, and a shape betrays the cut. The type always rides a solid rib beside or across
// the opening; temperaCutout.ts explains why it can never sit on the opening itself.
use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::{circle_polygon, rect_polygon, rotate_polygon};
use crate::styles::tempera::types::TemperaShotKind;
use folia_core::Rgb;

fn opts() -> BlockOptions {
    BlockOptions::default()
}

fn poly(points: &[(f64, f64)]) -> Vec<(f32, f32)> {
    points.iter().map(|&(x, y)| (x as f32, y as f32)).collect()
}

// ---- temperaCutout.ts: the flow-aligned channel geometry shared by the cutout families ----

/// The full-bleed rectangle every composition starts from.
fn field_polygon(ctx: &CompCtx) -> Vec<(f32, f32)> {
    rect_polygon(
        (-ctx.bleed) as f32,
        (-ctx.bleed) as f32,
        (ctx.width + ctx.bleed * 2.0) as f32,
        (ctx.height + ctx.bleed * 2.0) as f32,
    )
}

fn add_cut_field(ctx: &mut CompCtx, color: Rgb, holes: &[Vec<(f32, f32)>], alpha: f64) {
    let field = field_polygon(ctx);
    let mesh = ctx.holes_mesh(&field, holes, color, alpha);
    ctx.add(mesh, BlockOptions { span: Some(0.5), ..opts() });
}

fn add_hole_lip(ctx: &mut CompCtx, hole: &[(f32, f32)], width: f32, alpha: f64, delay: f64) {
    let mesh = ctx.outline_mesh(hole, ctx.palette.ink, width, alpha);
    ctx.add(mesh, BlockOptions { delay: Some(delay), span: Some(0.5), ..opts() });
}

/// A rectangle centred on (cx, cy), `length` along `angle` and `width` across it.
fn axis_rect(cx: f64, cy: f64, length: f64, width: f64, angle: f64) -> Vec<(f32, f32)> {
    let rect = rect_polygon((cx - length / 2.0) as f32, (cy - width / 2.0) as f32, length as f32, width as f32);
    rotate_polygon(&rect, cx as f32, cy as f32, angle)
}

/// The flow angle, pulled halfway back toward its own vertical axis. A channel has to be
/// parallel to the travel or the hand-off stops reading as one continuous corridor — but a
/// channel is also long, so the raw tilt walks its ends sideways enough to slide an opening
/// under the type. Half the tilt keeps the direction and halves the walk.
fn channel_axis(ctx: &CompCtx) -> f64 {
    let axis = if ctx.flow_angle.sin() >= 0.0 { 1.0 } else { -1.0 } * std::f64::consts::FRAC_PI_2;
    axis + (ctx.flow_angle - axis) * 0.5
}

/// Unit vector across the channel axis, always pointing into the +x half of the frame.
fn across_flow(angle: f64) -> (f64, f64) {
    let across = angle + std::f64::consts::FRAC_PI_2;
    let sign = if across.cos() >= 0.0 { 1.0 } else { -1.0 };
    (across.cos() * sign, across.sin() * sign)
}

/// Centre of a channel offset sideways from the frame centre by `offset` across the axis.
fn across_point(ctx: &CompCtx, offset: f64) -> (f64, f64) {
    let across = across_flow(channel_axis(ctx));
    (ctx.width / 2.0 + across.0 * offset, ctx.height / 2.0 + across.1 * offset)
}

/// A point stepped `distance` along the axis from the frame centre, offset `offset` across it.
fn flow_point(ctx: &CompCtx, distance: f64, offset: f64) -> (f64, f64) {
    let base = across_point(ctx, offset);
    let angle = channel_axis(ctx);
    (base.0 + angle.cos() * distance, base.1 + angle.sin() * distance)
}

/// How far a shape must run to leave the frame on both ends whatever the flow angle.
fn flow_span(ctx: &CompCtx) -> f64 {
    (ctx.width * ctx.width + ctx.height * ctx.height).sqrt() * 1.6
}

fn channel(ctx: &CompCtx, offset: f64, width: f64) -> Vec<(f32, f32)> {
    let centre = across_point(ctx, offset);
    axis_rect(centre.0, centre.1, flow_span(ctx), width, channel_axis(ctx))
}

/// Rails running the length of a channel, a hair outside its lip.
fn add_rails(ctx: &mut CompCtx, offset: f64, width: f64, alpha: f64) {
    let angle = channel_axis(ctx);
    let half = flow_span(ctx) / 2.0;
    for (index, side) in [-1.0f64, 1.0].iter().enumerate() {
        let start = flow_point(ctx, -half, offset + side * width);
        let end = flow_point(ctx, half, offset + side * width);
        let rail = ctx.lines_mesh(
            &[((start.0 as f32, start.1 as f32), (end.0 as f32, end.1 as f32))],
            ctx.palette.tone4,
            1.4,
            alpha,
        );
        ctx.add(
            rail,
            BlockOptions {
                delay: Some(0.18 + index as f64 * 0.03),
                span: Some(0.5),
                enter_dx: Some(angle.cos() * ctx.width * 0.08),
                enter_dy: Some(angle.sin() * ctx.height * 0.08),
                ..opts()
            },
        );
    }
}

/// Rounded-rect polygon — temperaCurves.roundedRectPolygon.
fn rounded_rect_polygon(x: f64, y: f64, width: f64, height: f64, radius: f64, corner_segments: u32) -> Vec<(f32, f32)> {
    let limit = radius.min(width.min(height) / 2.0).max(0.0);
    let steps = corner_segments.max(1) as usize;
    let corners = [
        (x + width - limit, y + limit, -std::f64::consts::FRAC_PI_2),
        (x + width - limit, y + height - limit, 0.0),
        (x + limit, y + height - limit, std::f64::consts::FRAC_PI_2),
        (x + limit, y + limit, std::f64::consts::PI),
    ];
    let mut points = Vec::new();
    for (ccx, ccy, start) in corners {
        for step in 0..=steps {
            let angle = start + step as f64 / steps as f64 * std::f64::consts::FRAC_PI_2;
            points.push(((ccx + angle.cos() * limit) as f32, (ccy + angle.sin() * limit) as f32));
        }
    }
    points
}

pub fn draw(ctx: &mut CompCtx) {
    match ctx.kind {
        TemperaShotKind::FlowChannel => flow_channel(ctx),
        TemperaShotKind::TwinChannel => twin_channel(ctx),
        TemperaShotKind::ReedRun => reed_run(ctx),
        TemperaShotKind::TaperChannel => taper_channel(ctx),
        TemperaShotKind::ChainPorts => chain_ports(ctx),
        TemperaShotKind::DashChannel => dash_channel(ctx),
        TemperaShotKind::WindowRun => window_run(ctx),
        TemperaShotKind::BridgeSpan => bridge_span(ctx),
        TemperaShotKind::BraidChannel => braid_channel(ctx),
        TemperaShotKind::PortLadder => port_ladder(ctx),
        _ => {}
    }
}

/// One wide corridor down one side, railed on both edges.
fn flow_channel(ctx: &mut CompCtx) {
    let width = ctx.width;
    let unit = width.min(ctx.height);
    let slot = channel(ctx, width * 0.26, unit * 0.3);
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, &[slot.clone()], 0.94);
    add_hole_lip(ctx, &slot, 2.6, 0.85, 0.08);
    add_rails(ctx, width * 0.26, unit * 0.19, 0.55);
}

/// Two corridors with the type standing on the rib between them.
fn twin_channel(ctx: &mut CompCtx) {
    let width = ctx.width;
    let unit = width.min(ctx.height);
    let slots = [channel(ctx, -width * 0.34, unit * 0.16), channel(ctx, width * 0.34, unit * 0.16)];
    let tone4 = ctx.palette.tone4;
    add_cut_field(ctx, tone4, &slots, 0.94);
    for (index, slot) in slots.iter().enumerate() {
        add_hole_lip(ctx, slot, 2.4, 0.8, 0.1 + index as f64 * 0.04);
    }
}

/// Reeds: many hairline corridors in the outer thirds, leaving a clear column down the middle.
fn reed_run(ctx: &mut CompCtx) {
    let width = ctx.width;
    let unit = width.min(ctx.height);
    let mut slots: Vec<Vec<(f32, f32)>> = Vec::new();
    for side in [-1.0f64, 1.0] {
        for index in 0..4 {
            slots.push(channel(ctx, side * width * (0.22 + index as f64 * 0.08), unit * 0.035));
        }
    }
    let tone2 = ctx.palette.tone2;
    add_cut_field(ctx, tone2, &slots, 0.9);
    add_rails(ctx, 0.0, width * 0.17, 0.4);
}

/// A corridor that narrows as it runs: the only kind here whose opening is not translation
/// invariant, so it reads as the corridor arriving somewhere.
fn taper_channel(ctx: &mut CompCtx) {
    let width = ctx.width;
    let unit = width.min(ctx.height);
    let half = flow_span(ctx) / 2.0;
    let wide = unit * 0.24;
    let narrow = unit * 0.06;
    let offset = width * 0.24;
    let corners = [
        flow_point(ctx, -half, offset - wide),
        flow_point(ctx, -half, offset + wide),
        flow_point(ctx, half, offset + narrow),
        flow_point(ctx, half, offset - narrow),
    ];
    let slot = poly(&corners);
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, &[slot.clone()], 0.94);
    add_hole_lip(ctx, &slot, 2.6, 0.85, 0.08);
}

/// Ports bored along the travel line, chained by a hairline.
fn chain_ports(ctx: &mut CompCtx) {
    let (width, height) = (ctx.width, ctx.height);
    let unit = width.min(height);
    let offset = width * 0.28;
    let spacing = height * 0.26;
    let ports: Vec<(f64, f64)> =
        [-1.5f64, -0.5, 0.5, 1.5].iter().map(|step| flow_point(ctx, step * spacing, offset)).collect();
    let holes: Vec<Vec<(f32, f32)>> =
        ports.iter().map(|port| circle_polygon(port.0 as f32, port.1 as f32, (unit * 0.11) as f32, 40)).collect();
    let tone4 = ctx.palette.tone4;
    add_cut_field(ctx, tone4, &holes, 0.94);
    let rings =
        ctx.rings_mesh(&ports.iter().map(|p| (p.0, p.1, unit * 0.11)).collect::<Vec<_>>(), ctx.palette.ink, 2.4, 0.85);
    ctx.add(rings, BlockOptions { delay: Some(0.1), span: Some(0.55), ..opts() });
    let head = flow_point(ctx, -spacing * 2.4, offset);
    let tail = flow_point(ctx, spacing * 2.4, offset);
    let chain = ctx.lines_mesh(
        &[((head.0 as f32, head.1 as f32), (tail.0 as f32, tail.1 as f32))],
        ctx.palette.tone2,
        1.6,
        0.6,
    );
    ctx.add(chain, BlockOptions { delay: Some(0.18), span: Some(0.5), ..opts() });
}

/// A corridor cut into dashes, with solid ties left between them.
fn dash_channel(ctx: &mut CompCtx) {
    let (width, height) = (ctx.width, ctx.height);
    let unit = width.min(height);
    let offset = width * 0.24;
    let step = height * 0.32;
    let angle = channel_axis(ctx);
    let slots: Vec<Vec<(f32, f32)>> = [-1.5f64, -0.5, 0.5, 1.5]
        .iter()
        .map(|index| {
            let centre = flow_point(ctx, index * step, offset);
            axis_rect(centre.0, centre.1, step * 0.72, unit * 0.22, angle)
        })
        .collect();
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, &slots, 0.94);
    for (index, slot) in slots.iter().enumerate() {
        add_hole_lip(ctx, slot, 2.2, 0.8, 0.08 + index as f64 * 0.03);
    }
}

/// Carriage windows: rounded openings stepping past at a fixed pitch.
fn window_run(ctx: &mut CompCtx) {
    let (width, height) = (ctx.width, ctx.height);
    let unit = width.min(height);
    let offset = width * 0.27;
    // Pitch has to clear the window plus its lip, or the run reads as one chain of cells.
    let step = height * 0.36;
    let angle = channel_axis(ctx);
    let slots: Vec<Vec<(f32, f32)>> = [-1.5f64, -0.5, 0.5, 1.5]
        .iter()
        .map(|index| {
            let centre = flow_point(ctx, index * step, offset);
            let size = unit * 0.2;
            let rounded =
                rounded_rect_polygon(centre.0 - size, centre.1 - size * 0.62, size * 2.0, size * 1.24, size * 0.3, 6);
            rotate_polygon(&rounded, centre.0 as f32, centre.1 as f32, angle + std::f64::consts::FRAC_PI_2)
        })
        .collect();
    let tone4 = ctx.palette.tone4;
    add_cut_field(ctx, tone4, &slots, 0.94);
    for (index, slot) in slots.iter().enumerate() {
        add_hole_lip(ctx, slot, 2.4, 0.85, 0.08 + index as f64 * 0.03);
    }
}

/// The widest corridor in the family, crossed by one solid band. The type rides the band, so
/// the shot reads as a bridge over the background rather than as a plate with a hole in it.
fn bridge_span(ctx: &mut CompCtx) {
    let (width, height) = (ctx.width, ctx.height);
    let unit = width.min(height);
    let slot = channel(ctx, 0.0, unit * 0.62);
    let tone4 = ctx.palette.tone4;
    add_cut_field(ctx, tone4, &[slot.clone()], 0.94);
    add_hole_lip(ctx, &slot, 2.6, 0.8, 0.08);
    // The band is deliberately thicker than the type needs: it leans with the channel, and a
    // tilted band loses height off its own ends before the type has anywhere safe to sit.
    let band = axis_rect(
        width / 2.0,
        height / 2.0,
        flow_span(ctx),
        height * 0.46,
        channel_axis(ctx) + std::f64::consts::FRAC_PI_2,
    );
    let band_mesh = ctx.polygon_mesh(&band, ctx.palette.tone3, 0.95);
    ctx.add(band_mesh, BlockOptions { delay: Some(0.12), span: Some(0.6), enter_dx: Some(-width * 0.16), ..opts() });
    let outline = ctx.outline_mesh(&band, ctx.palette.ink, 2.0, 0.7);
    ctx.add(outline, BlockOptions { delay: Some(0.2), span: Some(0.5), enter_dx: Some(width * 0.1), ..opts() });
}

/// Two corridors, each interrupted where the other one runs clear: the ties alternate, so
/// the pair reads as woven rather than as two parallel slots.
fn braid_channel(ctx: &mut CompCtx) {
    let (width, height) = (ctx.width, ctx.height);
    let unit = width.min(height);
    let angle = channel_axis(ctx);
    let pitch = height * 0.42;
    let mut slots: Vec<Vec<(f32, f32)>> = Vec::new();
    for side in [-1.0f64, 1.0] {
        // Half a pitch of offset between the two sides is the whole trick: where one corridor
        // is tied off, the other one is running clear.
        for index in -1..=1 {
            let centre = flow_point(ctx, index as f64 * pitch + side * pitch * 0.5, side * width * 0.32);
            slots.push(axis_rect(centre.0, centre.1, pitch * 0.78, unit * 0.16, angle));
        }
    }
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, &slots, 0.94);
    for (index, slot) in slots.iter().enumerate() {
        add_hole_lip(ctx, slot, 2.2, 0.8, 0.08 + index as f64 * 0.025);
    }
}

/// A corridor with rungs ticked along both rails — the corridor as a measuring scale.
fn port_ladder(ctx: &mut CompCtx) {
    let (width, height) = (ctx.width, ctx.height);
    let unit = width.min(height);
    let offset = width * 0.3;
    let slot = channel(ctx, offset, unit * 0.14);
    let tone2 = ctx.palette.tone2;
    add_cut_field(ctx, tone2, &[slot.clone()], 0.94);
    add_hole_lip(ctx, &slot, 2.2, 0.8, 0.08);
    let rungs: Vec<((f32, f32), (f32, f32))> = (0..9)
        .map(|index| {
            let distance = (index as f64 - 4.0) * height * 0.13;
            let long = index % 3 == 0;
            let inner = flow_point(ctx, distance, offset - unit * 0.09);
            let outer = flow_point(ctx, distance, offset - unit * if long { 0.22 } else { 0.15 });
            ((inner.0 as f32, inner.1 as f32), (outer.0 as f32, outer.1 as f32))
        })
        .collect();
    let mesh = ctx.lines_mesh(&rungs, ctx.palette.tone4, 2.0, 0.7);
    ctx.add(mesh, BlockOptions { delay: Some(0.14), span: Some(0.6), ..opts() });
}
