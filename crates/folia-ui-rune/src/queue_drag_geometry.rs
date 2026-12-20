//! Port of `src/components/wall/queueDragGeometry.ts` — the queue island's
//! drag-reorder pure geometry: drop slot resolution, row give-way shifts,
//! and edge auto-scroll with start-suppression. Fixture-verified against
//! the upstream module.

/// 浮岛里一行的高度（px）。
pub const QUEUE_ISLAND_ROW_HEIGHT: f64 = 40.0;
/// 指针在手柄上按下后要移动超过这么多才算开始拖（px）。
pub const QUEUE_DRAG_THRESHOLD_PX: f64 = 4.0;
/// 指针离列表上下边缘这么近时开始自动滚动（px）。
pub const QUEUE_AUTOSCROLL_EDGE_PX: f64 = 32.0;
/// 自动滚动最快每帧这么多（px）。
pub const QUEUE_AUTOSCROLL_MAX_SPEED: f64 = 14.0;

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    max.min(value.max(min))
}

/// 落点下标 — the dragged row's centre line in content coordinates,
/// floored into slots, clamped to [0, rowCount − 1]; 0 when empty.
pub fn resolve_drop_index(center_y: f64, row_height: f64, row_count: usize) -> usize {
    if row_count == 0 || !center_y.is_finite() {
        return 0;
    }
    clamp((center_y / row_height).floor(), 0.0, row_count as f64 - 1.0) as usize
}

/// 拖拽中第 index 行该让开多少（px）— rows between from and to shift one
/// row towards `from`; the dragged row itself never shifts.
pub fn queue_row_shift(index: usize, from: usize, to: usize, row_height: f64) -> f64 {
    if index == from || from == to {
        return 0.0;
    }
    if from < to && index > from && index <= to {
        return -row_height;
    }
    if to < from && index >= to && index < from {
        return row_height;
    }
    0.0
}

/// 列表上下边缘感应区的宽度。
fn auto_scroll_zone(top: f64, bottom: f64, edge: f64) -> f64 {
    edge.min(((bottom - top) / 2.0).max(0.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueAutoScrollEdge {
    Top,
    Bottom,
}

/// 指针此刻落在哪一侧的边缘感应区里。
pub fn auto_scroll_edge_at(pointer_y: f64, top: f64, bottom: f64, edge: f64) -> Option<QueueAutoScrollEdge> {
    let zone = auto_scroll_zone(top, bottom, edge);
    if zone <= 0.0 {
        return None;
    }
    if pointer_y < top + zone {
        return Some(QueueAutoScrollEdge::Top);
    }
    if pointer_y > bottom - zone {
        return Some(QueueAutoScrollEdge::Bottom);
    }
    None
}

/// 自动滚动速度（px / 帧，负数往上）。
pub fn auto_scroll_velocity(pointer_y: f64, top: f64, bottom: f64, edge: f64, max_speed: f64) -> f64 {
    let zone = auto_scroll_zone(top, bottom, edge);
    if zone <= 0.0 {
        return 0.0;
    }
    if pointer_y < top + zone {
        let depth = clamp((top + zone - pointer_y) / zone, 0.0, 1.0);
        return -max_speed * depth;
    }
    if pointer_y > bottom - zone {
        let depth = clamp((pointer_y - (bottom - zone)) / zone, 0.0, 1.0);
        return max_speed * depth;
    }
    0.0
}

/// 带「起点抑制」的自动滚动 — the side the drag started in stays still
/// until the pointer leaves that zone once.
pub fn resolve_auto_scroll(
    pointer_y: f64,
    top: f64,
    bottom: f64,
    suppressed_edge: Option<QueueAutoScrollEdge>,
    edge: f64,
    max_speed: f64,
) -> (f64, Option<QueueAutoScrollEdge>) {
    if suppressed_edge.is_some() && auto_scroll_edge_at(pointer_y, top, bottom, edge) == suppressed_edge {
        return (0.0, suppressed_edge);
    }
    (auto_scroll_velocity(pointer_y, top, bottom, edge, max_speed), None)
}

/// The live drag session (useQueueDragReorder's DragSession, adapted to
/// rune's gesture model: cumulative pointer positions per frame rather
/// than DOM pointer capture).
#[derive(Debug, Clone)]
pub struct QueueDragState {
    /// The queue index the drag started on.
    pub from: usize,
    /// The current drop index.
    pub to: usize,
    /// The dragged song's track id — the drop re-verifies it still sits at
    /// `from` before applying (upstream songKey re-check).
    pub track_id: i64,
    /// Where the pointer is, in island-list client coordinates.
    pub client_y: f64,
    /// The press point's distance from the row's top edge — the ghost row
    /// keeps this grab point while following the pointer.
    pub grab_offset: f64,
    /// The edge zone the drag started in — its autoscroll stays suppressed
    /// until the pointer leaves that zone once.
    pub suppressed_edge: Option<QueueAutoScrollEdge>,
    /// Past the 4px threshold — before it the gesture is still a click.
    pub active: bool,
    /// The press position (threshold measurement).
    pub start_y: f64,
}
