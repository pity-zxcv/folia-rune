//! Port of the decision core of `useBravaisDisplay.ts` — the layer-shift
//! orchestration. The hook's refs, timers and effects are host concerns;
//! everything below is the pure decision tree the effect runs: which path a
//! layer/frame combination takes, where the flip starts, whether the whole
//! wall waves, what the camera/anchor/focus do, and the two-phase shape
//! change. Layout-memory shape fitting and the display-update merge live
//! here too (they only make sense with shapes).

use crate::bravais::{BravaisAnchor, LayoutRecord};
use crate::bravais_wall_shape::{
    nearest_shape_boundary_x, nearest_shape_boundary_y, BravaisWallShape, BravaisWallShapeKind,
};
use crate::explore_layout::WallSection;
use crate::wall_fixed::parse_wall_slot_key;

// ---- layout memory on shapes (bravaisLayoutMemory.ts) ----

/// fitBravaisLayoutToShape — a memory moved onto the shape in use: anchors
/// land on this shape's nearest block boundary; across kinds the start key
/// moves to the start of the block holding its old block's centre and the
/// focus key is dropped.
pub fn fit_layout_to_shape(record: &LayoutRecord, shape: &BravaisWallShape) -> LayoutRecord {
    let anchor_x = record.anchor_x.map(|x| nearest_shape_boundary_x(shape, x));
    let anchor_y = record.anchor_y.map(|y| nearest_shape_boundary_y(shape, y));
    let kind = record.shape_kind.as_deref().unwrap_or("blocks");
    let shape_kind = match shape.kind {
        BravaisWallShapeKind::Blocks => "blocks",
        BravaisWallShapeKind::Explore => "explore",
    };
    if kind == shape_kind {
        return LayoutRecord {
            shape_kind: Some(kind.to_string()),
            anchor_x,
            anchor_y,
            ..record.clone()
        };
    }
    let size = if kind == "explore" {
        crate::bravais_wall_shape::explore_block_size()
    } else {
        crate::wall_fixed::get_block_size(crate::bravais::bravais_metrics())
    };
    let start_slot_key = record.start_slot_key.as_ref().and_then(|key| {
        parse_wall_slot_key(key).map(|(column, row, _)| {
            shape.start_key_at((
                (f64::from(column) + 0.5) * size.0,
                (f64::from(row) + 0.5) * size.1,
            ))
        })
    });
    LayoutRecord {
        shape_kind: Some(shape_kind.to_string()),
        anchor_x,
        anchor_y,
        start_slot_key,
        focus_slot_key: None,
        ..record.clone()
    }
}

/// writeBravaisLayout's serialization half — upstream JSON.stringify of the
/// camelCase record. Storage IO is the host's.
pub fn serialize_layout_record(record: &LayoutRecord) -> String {
    let mut map = serde_json::Map::new();
    if let Some((x, y)) = record.center {
        map.insert("center".to_string(), serde_json::json!({ "x": x, "y": y }));
    } else {
        map.insert("center".to_string(), serde_json::Value::Null);
    }
    if let Some(x) = record.anchor_x {
        map.insert("anchorX".to_string(), serde_json::json!(x));
    } else {
        map.insert("anchorX".to_string(), serde_json::Value::Null);
    }
    if let Some(y) = record.anchor_y {
        map.insert("anchorY".to_string(), serde_json::json!(y));
    }
    if let Some(key) = &record.start_slot_key {
        map.insert("startSlotKey".to_string(), serde_json::json!(key));
    } else {
        map.insert("startSlotKey".to_string(), serde_json::Value::Null);
    }
    if let Some(key) = &record.focus_slot_key {
        map.insert("focusSlotKey".to_string(), serde_json::json!(key));
    } else {
        map.insert("focusSlotKey".to_string(), serde_json::Value::Null);
    }
    if let Some(kind) = &record.shape_kind {
        map.insert("shapeKind".to_string(), serde_json::json!(kind));
    }
    serde_json::Value::Object(map).to_string()
}

/// memoryAnchor — the memory's anchor, or None when there is no memory or
/// no anchor on it.
pub fn memory_anchor(memory: Option<&LayoutRecord>) -> Option<BravaisAnchor> {
    let memory = memory?;
    let anchor = BravaisAnchor {
        x: memory.anchor_x,
        y: memory.anchor_y,
    };
    if crate::bravais::anchor_axis(&anchor).is_none() {
        None
    } else {
        Some(anchor)
    }
}

/// anchorOnShape — reuse `from` when it is on the same axis (landing on
/// this shape's nearest block boundary), otherwise the boundary nearest to
/// the camera centre along `axis`.
pub fn anchor_on_shape(
    shape: &BravaisWallShape,
    axis: char,
    from: Option<BravaisAnchor>,
    center: (f64, f64),
) -> BravaisAnchor {
    if axis == 'y' {
        let y = from.and_then(|a| a.y).unwrap_or(center.1);
        crate::bravais::row_anchor(Some(nearest_shape_boundary_y(shape, y)))
    } else {
        let x = from.and_then(|a| a.x).unwrap_or(center.0);
        crate::bravais::column_anchor(Some(nearest_shape_boundary_x(shape, x)))
    }
}

// ---- mergeFlipSteps (useBravaisDisplay.ts) ----

/// One entry of the flip-step map: upstream steps are keyed by slot key.
pub trait FlipStepLike: Clone {
    fn to_face(&self) -> &str;
    fn is_wave(&self) -> bool;
    /// The same step with only its target face swapped.
    fn with_to(&self, to: &str) -> Self;
}

/// mergeFlipSteps — a same-layer data update: tiles still flipping (same
/// target, not re-planned) keep their arrangement instead of being
/// interrupted. While the whole-wall entrance is still running, a fresh
/// step on a tile that already has a wave step inherits it with only the
/// target swapped (the tile still lands back, into the new content).
/// `slots` are the slot keys currently rendered.
pub fn merge_flip_steps<F: FlipStepLike>(
    previous: &[(String, F)],
    slots: &[String],
    fresh: Vec<(String, F)>,
    resolve_target: impl Fn(&str) -> Option<String>,
    wave_running: bool,
) -> Vec<(String, F)> {
    if previous.is_empty() {
        return fresh;
    }
    let mut merged: Vec<(String, F)> = fresh;
    if wave_running {
        for (key, step) in merged.iter_mut() {
            if let Some((_, running)) = previous.iter().find(|(k, _)| k == key) {
                if running.is_wave() {
                    *step = running.with_to(step.to_face());
                }
            }
        }
    }
    for key in slots {
        if merged.iter().any(|(k, _)| k == key) {
            continue;
        }
        if let Some((_, step)) = previous.iter().find(|(k, _)| k == key) {
            if Some(step.to_face().to_string()) == resolve_target(key) {
                merged.push((key.clone(), step.clone()));
            }
        }
    }
    merged
}

// ---- the layer-shift decision tree ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftKind {
    Push,
    Back,
    Replace,
    Enter,
    Exit,
}

/// resolveShiftKind (bravaisShift.ts) re-exported as a plain enum.
pub fn resolve_shift_kind(
    from_depth: i32,
    to_depth: i32,
    from_origin_is_source: bool,
    to_origin_is_source: bool,
) -> ShiftKind {
    if to_depth > from_depth {
        if from_depth == 0 && to_origin_is_source {
            ShiftKind::Enter
        } else {
            ShiftKind::Push
        }
    } else if to_depth < from_depth {
        if to_depth == 0 && from_origin_is_source {
            ShiftKind::Exit
        } else {
            ShiftKind::Back
        }
    } else {
        ShiftKind::Replace
    }
}

/// Everything the decision tree needs to know about the incoming layer.
#[derive(Debug, Clone)]
pub struct ShiftLayerInfo {
    pub key: String,
    pub surface: String,
    /// The layer's explore sections, when it has a shape.
    pub shape_sections: Option<Vec<WallSection>>,
    /// The seam is an album (artist ↔ album hop detection).
    pub seam_is_album: bool,
}

/// Everything about the wall's current state the decisions read.
#[derive(Debug, Clone)]
pub struct ShiftFrameInput {
    /// No display yet (first mount).
    pub has_previous: bool,
    pub previous_layer_key: String,
    pub previous_surface: String,
    /// The previous layer object identity changed (upstream `previous.layer === layer`).
    pub same_layer_object: bool,
    pub previous_shape_id: String,
    pub previous_seam_is_album: bool,
    /// Same-key depth shift only counts when the layer is the navigation top.
    pub layer_matches_navigation: bool,
    /// The displayed depth/origin before this frame.
    pub displayed_depth: i32,
    pub displayed_origin_is_source: bool,
    /// The incoming navigation snapshot.
    pub to_depth: i32,
    pub to_origin_is_source: bool,
    /// The wall-look still matches what is displayed.
    pub wall_look_matches: bool,
    /// A removal's first phase is still holding the data update.
    pub removal_holding: bool,
    /// A shape change's release is pending for this layer.
    pub shape_change_released: bool,
    /// The whole-wall entrance/wave is still running.
    pub entrance_running: bool,
    pub wave_running: bool,
    /// The displayed start slot key (shape decisions resolve against it).
    pub previous_start_slot_key: Option<String>,
    /// The previous display's explore strip, for the grown re-lay check:
    /// the host compares with `is_grown_explore_shape` and passes the result.
    pub grown_relay: bool,
    /// The incoming layer resolves to another shape id than displayed.
    pub shape_changed: bool,
}

/// What the effect decides, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplayShiftPath {
    /// Nothing to do: same layer object, no depth shift, look unchanged.
    Skip,
    /// A removal's first phase still plays: wait it out.
    WaitForRemovalHold,
    /// The shape change's second phase runs (finishShapeChange).
    FinishShapeChange,
    /// First mount: draw the layer directly, no flip.
    FirstMount { entrance: bool },
    /// Sections were appended: re-lay in place.
    GrownRelay,
    /// The shape changed: phase one plays the exit wave on the old shape.
    BeginShapeChange,
    /// Same layer, new data (refresh/update/removal per decideDataUpdate —
    /// already ported; this only carries the wave-running flag forward).
    DataUpdate,
    /// A layer shift.
    LayerShift(Box<LayerShiftPlan>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerShiftPlan {
    pub kind: ShiftKind,
    /// Whole-wall wave instead of a point-origin flip.
    pub waves: bool,
    /// Whole-wall entrance planned (enter).
    pub entrance: bool,
    /// Camera tweens (otherwise it is in place before the wave/entrance).
    pub tween_camera: bool,
    /// The shift leaves (back/exit): memory drives the restore.
    pub leaving: bool,
    /// The layer memory is used at all (not for pending-origin pushes).
    pub uses_memory: bool,
    /// Focus comes from the session entry rather than a slot key.
    pub focus_from_session: bool,
    /// Panel history release kind: first/push/back/replace.
    pub release_kind: &'static str,
}

/// The layer-shift half of the decision: given the shift kind and the two
/// surfaces, pick wave vs flip, entrance, camera motion and focus sourcing.
/// Mirrors the bottom half of useBravaisDisplay's effect.
pub fn plan_layer_shift(
    kind: ShiftKind,
    layer: &ShiftLayerInfo,
    previous_surface: &str,
    previous_seam_is_album: bool,
    reduced_transitions: bool,
    pending_origin: bool,
    had_keyboard_focus: bool,
    enter_has_memory_center: bool,
) -> LayerShiftPlan {
    let leaving = matches!(kind, ShiftKind::Back | ShiftKind::Exit);
    let is_home_tab_switch =
        kind == ShiftKind::Replace && layer.surface == "home" && previous_surface == "home";
    let is_artist_album_hop = (kind == ShiftKind::Push && previous_surface == "artist" && layer.seam_is_album)
        || (kind == ShiftKind::Back && layer.surface == "artist" && previous_seam_is_album);
    let waves = (is_home_tab_switch || is_artist_album_hop || kind == ShiftKind::Exit) && !reduced_transitions;
    let entrance = kind == ShiftKind::Enter;
    LayerShiftPlan {
        kind,
        waves,
        entrance,
        // enter: the camera is in place first (nothing to follow); others tween.
        tween_camera: kind != ShiftKind::Enter,
        leaving,
        uses_memory: !(pending_origin && !leaving),
        focus_from_session: !pending_origin && !had_keyboard_focus && !leaving,
        release_kind: match kind {
            ShiftKind::Enter => "push",
            ShiftKind::Exit => "back",
            ShiftKind::Push => "push",
            ShiftKind::Back => "back",
            ShiftKind::Replace => "replace",
        },
    }
}

/// The effect's path selection, in upstream order. The host calls this with
/// the frame snapshot and then runs the returned path with the already
/// ported primitives (createBravaisDisplay, planFlip/planWallWave, etc.).
pub fn resolve_display_shift_path(frame: &ShiftFrameInput, layer: &ShiftLayerInfo) -> DisplayShiftPath {
    let same_key_shift = frame.has_previous
        && frame.previous_layer_key == layer.key
        && frame.to_depth != frame.displayed_depth
        && frame.layer_matches_navigation;

    if frame.has_previous
        && frame.same_layer_object
        && !same_key_shift
        && !frame.removal_holding
        && frame.wall_look_matches
    {
        return DisplayShiftPath::Skip;
    }
    // The removal's first phase still plays: same layer, no depth shift — wait.
    if frame.removal_holding && frame.has_previous && frame.previous_layer_key == layer.key && !same_key_shift {
        return DisplayShiftPath::WaitForRemovalHold;
    }
    if !frame.has_previous {
        // First mount: entering from the search/player page runs the
        // whole-wall entrance.
        let entering = frame.to_depth > 0 && frame.to_origin_is_source;
        return DisplayShiftPath::FirstMount { entrance: entering };
    }
    if frame.shape_change_released && frame.previous_layer_key == layer.key && !same_key_shift {
        return DisplayShiftPath::FinishShapeChange;
    }
    if frame.previous_layer_key == layer.key && !same_key_shift {
        // Same layer: sections appended re-lay in place, another shape
        // plays the two-phase change, otherwise a plain data update.
        if frame.grown_relay {
            return DisplayShiftPath::GrownRelay;
        }
        if frame.shape_changed {
            return DisplayShiftPath::BeginShapeChange;
        }
        return DisplayShiftPath::DataUpdate;
    }
    let kind = resolve_shift_kind(
        frame.displayed_depth,
        frame.to_depth,
        frame.displayed_origin_is_source,
        frame.to_origin_is_source,
    );
    // A shape change during a layer shift runs beginShapeChange with the
    // shift kind recorded; the host detects it with resolve_layer_shape.
    if frame.shape_changed {
        return DisplayShiftPath::BeginShapeChange;
    }
    // The kind-only decision: the host refines it with plan_layer_shift
    // using the real pending/focus/memory inputs.
    DisplayShiftPath::LayerShift(Box::new(plan_layer_shift(
        kind,
        layer,
        &frame.previous_surface,
        frame.previous_seam_is_album,
        false,
        false,
        false,
        false,
    )))
}

/// REMOVAL_SETTLE_MS — after a removal's first phase the data update waits
/// this much longer.
pub const REMOVAL_SETTLE_MS: f64 = 40.0;
/// FLIP_OVERSCAN — flip/wave planning reaches this far past the viewport.
pub const FLIP_OVERSCAN: f64 = 160.0;

/// The shape-change two-phase timing: how long phase one holds the data.
/// Reduced motion plays half a fade; otherwise the exit wave.
pub fn shape_change_hold_ms(reduced_transitions: bool) -> f64 {
    if reduced_transitions {
        f64::from(crate::bravais::BRAVAIS_REDUCED_FADE_MS) / 2.0 + REMOVAL_SETTLE_MS
    } else {
        crate::bravais::WALL_WAVE_EXIT_TOTAL_MS + REMOVAL_SETTLE_MS
    }
}

/// The removal hold: the flip's duration plus the settle.
pub fn removal_hold_ms(flip_duration_ms: f64) -> f64 {
    flip_duration_ms + REMOVAL_SETTLE_MS
}

/// markSettling — when the wall stops settling: the later of overlapping
/// flips wins, plus two settle margins.
pub fn settle_until(now: f64, previous_until: f64, planned_ms: f64, reduced_transitions: bool) -> Option<f64> {
    if planned_ms <= 0.0 {
        return None;
    }
    let duration = if reduced_transitions {
        f64::from(crate::bravais::BRAVAIS_REDUCED_FADE_MS)
    } else {
        planned_ms
    };
    Some(previous_until.max(now + duration + REMOVAL_SETTLE_MS * 2.0))
}

/// The enter-first-mount focus/camera rule (first mount): entering from a
/// source origin plans the entrance unless suppressed.
pub fn first_mount_entrance(depth: i32, origin_is_source: bool, suppress_entrance: bool) -> bool {
    depth > 0 && origin_is_source && !suppress_entrance
}



