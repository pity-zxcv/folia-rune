//! Scratchpad canvas geometry — verbatim port of
//! `components/app/scratchpad/canvasLayout.ts`. Pixels are f64; indices count
//! grid slots within a group.

pub const CARD_WIDTH: f64 = 136.0;
pub const CARD_HEIGHT: f64 = 176.0;
pub const CARD_GAP: f64 = 12.0;
pub const CONTENT_EDGE: f64 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasSpacing {
    pub x: f64,
    pub y: f64,
    pub edge: Option<f64>,
    pub card: Option<(f64, f64)>,
}

impl CanvasSpacing {
    pub const DEFAULT: Self = Self { x: CARD_GAP, y: CARD_GAP, edge: None, card: None };
    /// Sheet-F cards.
    pub const NOTE: Self = Self { x: 28.0, y: 56.0, edge: Some(10.0), card: Some((184.0, 220.0)) };
    pub const PHOTO: Self = Self { x: 28.0, y: 60.0, edge: Some(10.0), card: Some((152.0, 188.0)) };
    pub const CATALOG: Self = Self { x: 28.0, y: 40.0, edge: Some(10.0), card: Some((172.0, 214.0)) };
    /// Film width is a multiple of 28 so the sprocket holes (one per 28px)
    /// meet across cards.
    pub const FILM: Self = Self { x: 0.0, y: 56.0, edge: Some(28.0), card: Some((196.0, 176.0)) };
    /// Overview-row small cards.
    pub const NOTE_ROW: Self = Self { x: 14.0, y: 44.0, edge: Some(10.0), card: Some((104.0, 102.0)) };
    pub const PHOTO_ROW: Self = Self { x: 14.0, y: 48.0, edge: Some(10.0), card: Some((92.0, 102.0)) };
    pub const FILM_ROW: Self = Self { x: 0.0, y: 48.0, edge: Some(28.0), card: Some((112.0, 102.0)) };
    pub const CATALOG_ROW: Self = Self { x: 14.0, y: 44.0, edge: Some(10.0), card: Some((132.0, 102.0)) };

    pub fn card_size(&self) -> (f64, f64) {
        self.card.unwrap_or((CARD_WIDTH, CARD_HEIGHT))
    }
}

pub fn columns_for(width: f64, spacing: CanvasSpacing) -> usize {
    ((width + spacing.x) / (spacing.card_size().0 + spacing.x)).floor().max(1.0) as usize
}

pub fn slot_position(index: usize, columns: usize, spacing: CanvasSpacing) -> (f64, f64) {
    let (width, height) = spacing.card_size();
    ((index % columns) as f64 * (width + spacing.x), (index / columns) as f64 * (height + spacing.y))
}

pub fn grid_height(count: usize, columns: usize, spacing: CanvasSpacing) -> f64 {
    if count == 0 {
        return 0.0;
    }
    let rows = count.div_ceil(columns) as f64;
    rows * spacing.card_size().1 + (rows - 1.0) * spacing.y
}

/// `dropIndexAt`: nearest slot of the card center, clamped to [0, slot_count]
/// (slot_count counts the cards left after the dragged ones lift out).
pub fn drop_index_at(top_left: (f64, f64), columns: usize, slot_count: usize, spacing: CanvasSpacing) -> usize {
    let (width, height) = spacing.card_size();
    let column = ((top_left.0 / (width + spacing.x)).round() as i64).clamp(0, columns as i64 - 1) as usize;
    let row = ((top_left.1 / (height + spacing.y)).round() as i64).max(0) as usize;
    (row * columns + column).min(slot_count)
}

/// `previewSlots`: slots of the unmoved cards while dragging — the moved keys
/// lift out and a gap of their count opens at drop_index.
pub fn preview_slots(
    keys: &[String],
    moving: &std::collections::HashSet<String>,
    drop_index: usize,
) -> Vec<(String, usize)> {
    let mut slots = Vec::new();
    let mut index = 0usize;
    for key in keys {
        if moving.contains(key) {
            continue;
        }
        if index == drop_index {
            index += moving.len();
        }
        slots.push((key.clone(), index));
        index += 1;
    }
    slots
}

pub const OVERVIEW_ROW_BLOCK: f64 = 186.0;
pub const OVERVIEW_ROW_MIN_STEP: f64 = 200.0;
pub const OVERVIEW_ROW_TUCKED_STEP: f64 = OVERVIEW_ROW_BLOCK - 24.0;
const OVERVIEW_TOP_MIN: f64 = 36.0;
const OVERVIEW_BOTTOM_GAP: f64 = 8.0;
const OVERVIEW_ROW_RATIOS: [f64; 4] = [0.07, 0.29, 0.51, 0.73];

pub fn tilt_drop(offset: f64, tilt: f64) -> f64 {
    offset * (tilt * std::f64::consts::PI / 180.0).sin()
}

pub fn overview_bottom_inset(sheet_width: f64, tilt: f64) -> f64 {
    tilt_drop(sheet_width / 2.0 - 200.0, tilt).ceil().max(0.0)
}

/// `overviewRowTops` — the squeeze ladder: shift up first, then compress the
/// step down to the tucked minimum.
pub fn overview_row_tops(view_height: f64, bottom_inset: f64) -> Vec<f64> {
    let mut tops: Vec<f64> = OVERVIEW_ROW_RATIOS.iter().map(|ratio| ratio * view_height).collect();
    for index in 1..tops.len() {
        tops[index] = tops[index].max(tops[index - 1] + OVERVIEW_ROW_MIN_STEP);
    }
    let room = view_height - OVERVIEW_BOTTOM_GAP - bottom_inset;
    let last = tops.len() - 1;
    let overflow = tops[last] + OVERVIEW_ROW_BLOCK - room;
    if overflow <= 0.0 {
        return tops;
    }
    let shift = overflow.min((tops[0] - OVERVIEW_TOP_MIN).max(0.0));
    let shifted: Vec<f64> = tops.iter().map(|top| top - shift).collect();
    if shifted[last] + OVERVIEW_ROW_BLOCK <= room {
        return shifted;
    }
    let step = ((room - OVERVIEW_ROW_BLOCK - shifted[0]) / last as f64).max(OVERVIEW_ROW_TUCKED_STEP);
    (0..tops.len()).map(|index| shifted[0] + index as f64 * step).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

pub fn rect_from_points(a: (f64, f64), b: (f64, f64)) -> CanvasRect {
    CanvasRect { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) }
}

pub fn rects_intersect(a: CanvasRect, b: CanvasRect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

pub fn card_rect(origin: (f64, f64), index: usize, columns: usize, spacing: CanvasSpacing) -> CanvasRect {
    let (x, y) = slot_position(index, columns, spacing);
    let (width, height) = spacing.card_size();
    CanvasRect { left: origin.0 + x, top: origin.1 + y, right: origin.0 + x + width, bottom: origin.1 + y + height }
}

/// Upstream `scratchpadTilt.ts`: `SCRATCHPAD_TILT_DEG = 4`.
pub const SCRATCHPAD_TILT_DEG: f64 = 4.0;

/// Rotate a point around the origin by `deg` degrees (screen coordinates: y down, positive clockwise).
pub fn rotate_point(point: (f64, f64), deg: f64) -> (f64, f64) {
    if deg == 0.0 {
        return point;
    }
    let rad = deg.to_radians();
    let cos = rad.cos();
    let sin = rad.sin();
    (point.0 * cos - point.1 * sin, point.0 * sin + point.1 * cos)
}

/// Upstream `clientToLocal` (`scratchpadTilt.ts`): map a viewport point into
/// the tilted paper's own local coordinates `(0..offset_width, 0..offset_height)`.
pub fn client_to_local(client: (f64, f64), rect_center: (f64, f64), offset_size: (f64, f64), deg: f64) -> (f64, f64) {
    if deg == 0.0 {
        return (client.0 - (rect_center.0 - offset_size.0 / 2.0), client.1 - (rect_center.1 - offset_size.1 / 2.0));
    }
    let turned = rotate_point((client.0 - rect_center.0, client.1 - rect_center.1), -deg);
    (turned.0 + offset_size.0 / 2.0, turned.1 + offset_size.1 / 2.0)
}

/// Upstream `localToClient` (`scratchpadTilt.ts`): map a paper-local point back to viewport space.
pub fn local_to_client(local: (f64, f64), rect_center: (f64, f64), offset_size: (f64, f64), deg: f64) -> (f64, f64) {
    if deg == 0.0 {
        return (local.0 + (rect_center.0 - offset_size.0 / 2.0), local.1 + (rect_center.1 - offset_size.1 / 2.0));
    }
    let turned = rotate_point((local.0 - offset_size.0 / 2.0, local.1 - offset_size.1 / 2.0), deg);
    (turned.0 + rect_center.0, turned.1 + rect_center.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilt_round_trip() {
        let center = (640.0, 360.0);
        let size = (1360.0, 780.0);
        let pt = (312.5, 488.25);
        let local = client_to_local(pt, center, size, SCRATCHPAD_TILT_DEG);
        let back = local_to_client(local, center, size, SCRATCHPAD_TILT_DEG);
        assert!((back.0 - pt.0).abs() < 1e-9);
        assert!((back.1 - pt.1).abs() < 1e-9);
        assert_eq!(rotate_point(pt, 0.0), pt);
    }

    #[test]
    fn geometry_verbatim() {
        // columnsFor(400, default): floor((400+12)/(136+12)) = floor(2.78) = 2
        assert_eq!(columns_for(400.0, CanvasSpacing::DEFAULT), 2);
        assert_eq!(columns_for(10.0, CanvasSpacing::DEFAULT), 1);
        // slotPosition index 3 of 2 columns: row 1, col 1 → x=148, y=188
        assert_eq!(slot_position(3, 2, CanvasSpacing::DEFAULT), (148.0, 188.0));
        // gridHeight 5 cards 2 cols: 3 rows → 3*176 + 2*12
        assert_eq!(grid_height(5, 2, CanvasSpacing::DEFAULT), 552.0);
        assert_eq!(grid_height(0, 2, CanvasSpacing::DEFAULT), 0.0);
    }

    #[test]
    fn drop_and_preview_verbatim() {
        // Card top-left at the first slot exactly → index 0.
        assert_eq!(drop_index_at((0.0, 0.0), 2, 4, CanvasSpacing::DEFAULT), 0);
        // Beyond the last slot clamps to slotCount.
        assert_eq!(drop_index_at((900.0, 900.0), 2, 3, CanvasSpacing::DEFAULT), 3);
        let keys: Vec<String> = ["a", "b", "c", "d"].iter().map(|x| x.to_string()).collect();
        let mut moving = std::collections::HashSet::new();
        moving.insert("b".to_string());
        // Drop at index 1: 'a' takes slot 0, gap of 1 opens at 1, c→2, d→3.
        let slots = preview_slots(&keys, &moving, 1);
        assert_eq!(slots, vec![("a".to_string(), 0), ("c".to_string(), 2), ("d".to_string(), 3),]);
    }

    #[test]
    fn overview_verbatim() {
        // Tall window: pure ratios.
        let tops = overview_row_tops(1200.0, 0.0);
        assert_eq!(tops.len(), 4);
        assert!((tops[0] - 84.0).abs() < 1e-9);
        // Minimum step enforced for small heights.
        let tops = overview_row_tops(600.0, 0.0);
        for w in tops.windows(2) {
            assert!(w[1] - w[0] >= OVERVIEW_ROW_TUCKED_STEP - 1e-9);
        }
        assert!((tilt_drop(100.0, 30.0) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn rects_verbatim() {
        let a = rect_from_points((10.0, 20.0), (0.0, 0.0));
        assert_eq!(a, CanvasRect { left: 0.0, top: 0.0, right: 10.0, bottom: 20.0 });
        assert!(rects_intersect(a, card_rect((5.0, 5.0), 0, 2, CanvasSpacing::DEFAULT)));
        assert!(!rects_intersect(a, card_rect((500.0, 500.0), 0, 2, CanvasSpacing::DEFAULT)));
    }
}
