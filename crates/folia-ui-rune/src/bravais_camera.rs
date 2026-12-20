//! Port of the pure camera decisions of `useBravaisCamera.ts` (upstream
//! folia-major rev 72aba91d). The rAF tween loop, pointer pan wiring and
//! React cull state are host concerns; the geometry and the cull/reserve
//! decisions are here.
//!
//! `BravaisFrameCameraState` mirrors the frame state's camera-relevant
//! fields (useBravaisFrame): the host keeps the mutable frame, these
//! functions read a snapshot of it.

use crate::bravais::{
    compute_bravais_frame, get_tilt_reach, rubber_band_default, BravaisFrameInput,
    BRAVAIS_CAMERA_TWEEN_S as BRAVAIS_CAMERA_TWEEN_S_F32,
    BRAVAIS_CULL_EDGE_MARGIN as BRAVAIS_CULL_EDGE_MARGIN_F32,
    BRAVAIS_OVERSCAN as BRAVAIS_OVERSCAN_F32,
};
use crate::lattice_wall::Bounds;
use crate::tokens_upstream::motion;
use crate::wall_fixed::{get_view_world_bounds, WallView};

/// bravaisConstants.ts: culling overscan and edge margin (f64 views of the
/// canonical f32 constants in bravais.rs).
pub const BRAVAIS_OVERSCAN: f64 = BRAVAIS_OVERSCAN_F32 as f64;
pub const BRAVAIS_CULL_EDGE_MARGIN: f64 = BRAVAIS_CULL_EDGE_MARGIN_F32 as f64;
/// useBravaisCamera.ts: a tween reserves at most this many viewports of
/// cull area; beyond that only the destination stays rendered.
pub const BRAVAIS_MAX_RESERVED_VIEWPORTS: f64 = 3.0;
/// bravaisConstants.ts BRAVAIS_CAMERA_TWEEN_S.
pub const BRAVAIS_CAMERA_TWEEN_S: f64 = BRAVAIS_CAMERA_TWEEN_S_F32 as f64;

/// The camera-relevant frame state snapshot (useBravaisFrame's frame).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BravaisFrameCameraState {
    pub center: (f64, f64),
    pub view: Option<WallView>,
    pub anchor_x: Option<f64>,
    pub anchor_y: Option<f64>,
    pub open_width: f64,
    pub content_width: f64,
    pub hidden: bool,
    pub poster: bool,
    pub tilt_deg: f64,
    pub tilt_lift_y: f64,
}

/// bravaisAnchor.ts seamBoundsOf — which span the open seam widens:
/// horizontal seams (anchorY) widen vertically, vertical ones horizontally.
/// Answers (seam_width, seam_height) for getViewWorldBounds.
pub fn seam_bounds_of(anchor_y: Option<f64>, open_width: f64) -> (f64, f64) {
    if anchor_y.is_some() {
        (0.0, open_width)
    } else {
        (open_width, 0.0)
    }
}

fn area(bounds: &Bounds) -> f64 {
    (bounds.right - bounds.left) * (bounds.bottom - bounds.top)
}

/// getVisibleWorldBounds — the world rect on screen. `seam` widens the span
/// by the seam opening; `overscan` extends it on all sides. The tilt lift
/// shifts the rect the other way, and a tilted viewport widens it by the
/// un-rotated reach (getTiltReach): when the seam is far the tilted
/// viewport shifts wholesale, overscan alone cannot cover it.
pub fn get_visible_world_bounds(
    state: &BravaisFrameCameraState,
    center: Option<(f64, f64)>,
    seam: bool,
    overscan: f64,
) -> Option<Bounds> {
    let view = state.view?;
    let center = center.unwrap_or(state.center);
    let (seam_width, seam_height) = if seam {
        seam_bounds_of(state.anchor_y, state.open_width)
    } else {
        (0.0, 0.0)
    };
    let flat = get_view_world_bounds(center, &view, seam_width, seam_height, overscan);
    // The lift padded while re-anchoring under tilt moves both halves on
    // screen; the visible world shifts the other way.
    let lift = if state.anchor_x.is_none() {
        0.0
    } else {
        state.tilt_lift_y / view.scale
    };
    let bounds = if lift == 0.0 {
        flat
    } else {
        Bounds {
            left: flat.left,
            right: flat.right,
            top: flat.top - lift,
            bottom: flat.bottom - lift,
        }
    };
    if state.tilt_deg.abs() < 0.001 || state.anchor_x.is_none() {
        return Some(bounds);
    }
    let frame = compute_bravais_frame(&BravaisFrameInput {
        center,
        view,
        anchor_x: state.anchor_x,
        anchor_y: state.anchor_y,
        open_width: state.open_width,
        content_width: state.content_width,
        hidden: state.hidden,
        poster: state.poster,
        tilt_deg: state.tilt_deg,
        lift_y: state.tilt_lift_y,
    });
    let (left, right, top, bottom) = get_tilt_reach(
        view.width,
        view.height,
        frame.tilt_deg,
        frame.tilt_pivot_x,
        frame.tilt_pivot_y,
    );
    Some(Bounds {
        left: bounds.left - left / view.scale,
        right: bounds.right + right / view.scale,
        top: bounds.top - top / view.scale,
        bottom: bounds.bottom + bottom / view.scale,
    })
}

/// getFlipRanges — the viewport itself (waves/entrances measure from its
/// top-left corner) and the animating span (seam-widened plus overscan).
pub fn get_flip_ranges(state: &BravaisFrameCameraState, overscan: f64) -> Option<(Bounds, Bounds)> {
    let viewport = get_visible_world_bounds(state, None, false, 0.0)?;
    let visible = get_visible_world_bounds(state, None, true, overscan)?;
    Some((viewport, visible))
}

/// filterOnScreenSlots — the slots on screen right now (not seam-widened),
/// by the tilt-adjusted visible range.
pub fn filter_on_screen_slots(
    state: &BravaisFrameCameraState,
    slots: &[crate::wall_fixed::WallSlot],
) -> Vec<crate::wall_fixed::WallSlot> {
    let Some(visible) = get_visible_world_bounds(state, None, false, 0.0) else {
        return Vec::new();
    };
    slots.iter()
        .filter(|slot| {
            slot.x < visible.right
                && slot.x + slot.width > visible.left
                && slot.y < visible.bottom
                && slot.y + slot.height > visible.top
        })
        .cloned()
        .collect()
}

/// needsRecull — the visible range must sit inside the culled range with
/// one overscan-minus-edge-margin of padding on every side.
pub fn needs_recull(visible: &Bounds, culled: Option<&Bounds>) -> bool {
    let Some(culled) = culled else {
        return true;
    };
    let padding = BRAVAIS_OVERSCAN - BRAVAIS_CULL_EDGE_MARGIN;
    visible.left < culled.left - padding
        || visible.right > culled.right + padding
        || visible.top < culled.top - padding
        || visible.bottom > culled.bottom + padding
}

/// The tween-time cull merge: union the current culled range with the
/// destination, unless the union exceeds MAX_RESERVED_VIEWPORTS times the
/// destination area — then only the destination stays rendered.
pub fn merge_reserved_bounds(current: Option<&Bounds>, destination: &Bounds) -> Bounds {
    let Some(current) = current else {
        return *destination;
    };
    let merged = Bounds {
        left: current.left.min(destination.left),
        right: current.right.max(destination.right),
        top: current.top.min(destination.top),
        bottom: current.bottom.max(destination.bottom),
    };
    if area(&merged) > area(destination) * BRAVAIS_MAX_RESERVED_VIEWPORTS {
        *destination
    } else {
        merged
    }
}

/// A camera range for the finite mode (wall/finiteWall WallCameraRange).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallCameraRange {
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

/// useBravaisCamera constrain — rubber band while dragging, hard clamp
/// otherwise (inertia and wheel are hard-clamped, the finger is elastic).
pub fn constrain_camera_center(
    center: (f64, f64),
    range: Option<&WallCameraRange>,
    dragging: bool,
) -> (f64, f64) {
    let Some(range) = range else {
        return center;
    };
    if dragging {
        (
            rubber_band_default(center.0, range.min_x, range.max_x),
            rubber_band_default(center.1, range.min_y, range.max_y),
        )
    } else {
        (
            center.0.clamp(range.min_x, range.max_x),
            center.1.clamp(range.min_y, range.max_y),
        )
    }
}

/// The settle target: the center hard-clamped into the range. The host
/// tweens to it when it differs by more than 0.5 on either axis.
pub fn settle_camera_target(center: (f64, f64), range: &WallCameraRange) -> Option<(f64, f64)> {
    let target = (
        center.0.clamp(range.min_x, range.max_x),
        center.1.clamp(range.min_y, range.max_y),
    );
    if (target.0 - center.0).abs() > 0.5 || (target.1 - center.1).abs() > 0.5 {
        Some(target)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// tweenTo — the camera flight (useBravaisCamera.ts).
// ---------------------------------------------------------------------------

/// bravaisConstants.ts BRAVAIS_CAMERA_TWEEN_S is re-exported above as 0.42's
/// canonical f32; upstream's default flight duration in seconds.
pub const BRAVAIS_CAMERA_TWEEN_SECONDS: f64 = motion::WALL_CAMERA_TWEEN_S;

/// Upstream's flight ease `ease: [0.22, 1, 0.36, 1]` — a cubic bezier solved
/// for x-progress given time-progress (framer-motion semantics: the curve
/// maps time through x(t) = t's inverse). Newton–Raphson with a bisection
/// fallback, the standard solver.
fn cubic_bezier_y_at_x(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    fn sample(ax: f64, bx: f64, t: f64) -> f64 {
        let inv = 1.0 - t;
        3.0 * inv * inv * t * ax + 3.0 * inv * t * t * bx + t * t * t
    }
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let mut t = x;
    for _ in 0..8 {
        let err = sample(x1, x2, t) - x;
        if err.abs() < 1e-6 {
            return sample(y1, y2, t);
        }
        let inv = 1.0 - t;
        let deriv = 3.0 * inv * inv * x1 + 6.0 * inv * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2);
        if deriv.abs() < 1e-6 {
            break;
        }
        t -= err / deriv;
    }
    // Bisection fallback.
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    t = x;
    while hi - lo > 1e-6 {
        if sample(x1, x2, t) < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    sample(y1, y2, t)
}

/// tweenTo's onUpdate: the eased camera center `elapsed_s` into the flight,
/// or None once the flight has completed (the host then hard-settles on
/// `to`, matching upstream's onComplete moveTo).
pub fn camera_tween_position(
    from: (f64, f64),
    to: (f64, f64),
    elapsed_s: f64,
    duration_s: f64,
) -> Option<(f64, f64)> {
    if duration_s <= 0.0 {
        return None;
    }
    let linear = (elapsed_s / duration_s).clamp(0.0, 1.0);
    if linear >= 1.0 {
        return None;
    }
    let e = motion::WALL_CAMERA_TWEEN_EASE;
    let progress = cubic_bezier_y_at_x(e[0], e[1], e[2], e[3], linear);
    Some((
        from.0 + (to.0 - from.0) * progress,
        from.1 + (to.1 - from.1) * progress,
    ))
}

/// tweenTo's early-out: a flight shorter than half a world unit on both
/// axes is no flight at all.
pub fn camera_tween_worthwhile(from: (f64, f64), to: (f64, f64)) -> bool {
    (to.0 - from.0).abs() >= 0.5 || (to.1 - from.1).abs() >= 0.5
}
