//! Port of `bravaisWallShape.ts` — how the wall's block field is cut into
//! slots. TypeScript's closure-bearing shape object becomes an enum with
//! methods; the section-identity memoization is a host cache concern (the
//! `id` string carries the same identity semantics).

use crate::explore_layout::{
    build_strip, create_explore_layout, cut_grown_lot, lot_index_at, ExploreLayout, Lot, WallSection,
    LOT_COLS, LOT_ROWS,
};
use crate::lattice_wall::{get_pitch, overlaps, Bounds};
use crate::wall_fixed::{
    get_block_size, get_block_slots, get_wall_slot, layout_focused_block, nearest_seam_boundary_x,
    nearest_seam_boundary_y, parse_wall_slot_key, wall_slot_key, WallSlot,
};

fn metrics() -> crate::lattice_wall::Metrics {
    crate::bravais::bravais_metrics()
}

fn pitch() -> f64 {
    get_pitch(metrics())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisWallShapeKind {
    Blocks,
    Explore,
}

/// The explore shape's precomputed data: the lots strip, its origin block
/// and the lattice explore layout used for nearest-entry lookups.
#[derive(Debug, Clone)]
pub struct ExploreShapeData {
    pub origin: (i32, i32),
    /// Section keys in page order (only sections with entries).
    pub section_keys: Vec<String>,
    pub lots: Vec<Lot>,
    pub layout: ExploreLayout,
    /// The strip encoding: `${sectionKey}/${part}/${seats}:${tiles}` per lot.
    pub strip_lots: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct BravaisWallShape {
    /// Shape identity: a change means another set of slot rectangles.
    pub id: String,
    pub kind: BravaisWallShapeKind,
    pub explore: Option<ExploreShapeData>,
}

/// EXPLORE_BLOCK_SIZE — a lot plus the half-cell street.
pub fn explore_block_size() -> (f64, f64) {
    let p = pitch();
    let cell = metrics().cell_size;
    (
        f64::from(LOT_COLS) * p + cell / 2.0,
        f64::from(LOT_ROWS) * p + cell / 2.0,
    )
}

fn block_of(point: (f64, f64), size: (f64, f64)) -> (i32, i32) {
    (
        (point.0 / size.0).floor() as i32,
        (point.1 / size.1).floor() as i32,
    )
}

fn nearest_in(slots: &[WallSlot], point: (f64, f64)) -> Option<&WallSlot> {
    let mut best: Option<&WallSlot> = None;
    let mut best_distance = f64::INFINITY;
    for slot in slots {
        let distance = (slot.center_x - point.0).powi(2) + (slot.center_y - point.1).powi(2);
        if distance < best_distance {
            best_distance = distance;
            best = Some(slot);
        }
    }
    best
}

fn to_slot(column: i32, row: i32, slot_index: usize, rect: crate::lattice_wall::Slot) -> WallSlot {
    let (bw, bh) = explore_block_size();
    let p = pitch();
    let x = f64::from(column) * bw + f64::from(rect.x) * p;
    let y = f64::from(row) * bh + f64::from(rect.y) * p;
    let width = f64::from(rect.cols) * p - metrics().gap;
    let height = f64::from(rect.rows) * p - metrics().gap;
    WallSlot {
        key: wall_slot_key(column, row, slot_index),
        column,
        row,
        slot_index,
        x,
        y,
        width,
        height,
        center_x: x + width / 2.0,
        center_y: y + height / 2.0,
        area: i32::from(rect.cols) * i32::from(rect.rows),
    }
}

/// A lot's rectangles: seats by index, the heading last.
fn lot_rects(lot: &Lot) -> Vec<crate::lattice_wall::Slot> {
    let mut rects: Vec<_> = lot.seats.clone();
    rects.push(lot.heading);
    rects
}

fn lot_key(section_keys: &[String], lot: &Lot) -> String {
    format!("{}/{}/{}", section_keys[lot.section], lot.part, lot.seats.len())
}

/// BRAVAIS_BLOCK_SHAPE — the wall engine's 12×8 blocks, 12 template slots
/// each, blocks a GAP apart.
pub fn bravais_block_shape() -> BravaisWallShape {
    BravaisWallShape {
        id: "blocks".to_string(),
        kind: BravaisWallShapeKind::Blocks,
        explore: None,
    }
}

/// createExploreShape — the lattice explore layout lifted onto the wall:
/// one lot per block, streets half a cell wide, origin at the start slot's
/// block.
pub fn create_explore_shape(sections: &[WallSection], origin: (i32, i32)) -> BravaisWallShape {
    let standing: Vec<WallSection> = sections
        .iter()
        .filter(|s| !s.entries.is_empty())
        .cloned()
        .collect();
    let lots = build_strip(&standing);
    let layout = create_explore_layout(&standing, metrics());
    let strip_lots: Vec<String> = lots
        .iter()
        .map(|lot| {
            format!(
                "{}:{}",
                lot_key(
                    &standing.iter().map(|s| s.key.clone()).collect::<Vec<_>>(),
                    lot
                ),
                lot.tiles
                    .iter()
                    .map(|t| t.to_string())
                    .collect::<Vec<_>>()
                    .join(".")
            )
        })
        .collect();
    let id = format!(
        "explore:{},{}:{}",
        origin.0,
        origin.1,
        lots.iter()
            .map(|lot| format!("{}/{}", standing[lot.section].key, lot.seats.len()))
            .collect::<Vec<_>>()
            .join("|")
    );
    BravaisWallShape {
        id,
        kind: BravaisWallShapeKind::Explore,
        explore: Some(ExploreShapeData {
            origin,
            section_keys: standing.iter().map(|s| s.key.clone()).collect(),
            lots,
            layout,
            strip_lots,
        }),
    }
}

impl BravaisWallShape {
    fn lot_at(&self, column: i32, row: i32) -> &Lot {
        let data = self.explore.as_ref().expect("explore shape");
        &data.lots[lot_index_at(
            column - data.origin.0,
            row - data.origin.1,
            data.lots.len(),
        )]
    }

    /// blockSize — distance between neighboring blocks' top-left corners
    /// (the explore shape's includes the street).
    pub fn block_size(&self) -> (f64, f64) {
        match self.kind {
            BravaisWallShapeKind::Blocks => get_block_size(metrics()),
            BravaisWallShapeKind::Explore => explore_block_size(),
        }
    }

    pub fn block_slots(&self, column: i32, row: i32) -> Vec<WallSlot> {
        match self.kind {
            BravaisWallShapeKind::Blocks => get_block_slots(column, row, metrics()),
            BravaisWallShapeKind::Explore => lot_rects(self.lot_at(column, row))
                .iter()
                .enumerate()
                .map(|(index, rect)| to_slot(column, row, index, *rect))
                .collect(),
        }
    }

    pub fn slot_at(&self, column: i32, row: i32, slot_index: usize) -> Option<WallSlot> {
        match self.kind {
            BravaisWallShapeKind::Blocks => get_wall_slot(column, row, slot_index, metrics()),
            BravaisWallShapeKind::Explore => {
                let rects = lot_rects(self.lot_at(column, row));
                rects.get(slot_index).map(|rect| to_slot(column, row, slot_index, *rect))
            }
        }
    }

    /// grownBlock — the block's rectangles with the focus card grown; null
    /// when the slot cannot grow.
    pub fn grown_block(&self, column: i32, row: i32, slot_index: usize) -> Option<Vec<WallSlot>> {
        match self.kind {
            BravaisWallShapeKind::Blocks => layout_focused_block(column, row, slot_index, metrics()),
            BravaisWallShapeKind::Explore => {
                let lot = self.lot_at(column, row);
                if slot_index >= lot.seats.len() {
                    return None;
                }
                let grown = cut_grown_lot(lot.seats.len(), lot.mirrors, slot_index);
                let mut rects = grown;
                rects.push(lot.heading);
                Some(
                    rects
                        .iter()
                        .enumerate()
                        .map(|(index, rect)| to_slot(column, row, index, *rect))
                        .collect(),
                )
            }
        }
    }

    /// entryAt — which entry this slot shows; the blocks shape follows the
    /// wrap rules instead (null upstream).
    pub fn entry_at(&self, column: i32, row: i32, slot_index: usize) -> Option<usize> {
        match self.kind {
            BravaisWallShapeKind::Blocks => None,
            BravaisWallShapeKind::Explore => self
                .lot_at(column, row)
                .tiles
                .get(slot_index)
                .copied(),
        }
    }

    /// headingAt — the section index when this slot is a section heading.
    pub fn heading_at(&self, column: i32, row: i32, slot_index: usize) -> Option<usize> {
        match self.kind {
            BravaisWallShapeKind::Blocks => None,
            BravaisWallShapeKind::Explore => {
                let lot = self.lot_at(column, row);
                if slot_index == lot.seats.len() {
                    Some(lot.section)
                } else {
                    None
                }
            }
        }
    }

    /// nearestEntry — the copy of entry `index` nearest to `near`.
    pub fn nearest_entry(&self, index: usize, near: (f64, f64)) -> Option<WallSlot> {
        let data = self.explore.as_ref()?;
        let (bw, bh) = explore_block_size();
        let place = data.layout.nearest(
            index,
            (
                near.0 - f64::from(data.origin.0) * bw,
                near.1 - f64::from(data.origin.1) * bh,
            ),
        )?;
        self.slot_at(
            place.repeat_x + data.origin.0,
            place.repeat_y + data.origin.1,
            place.cell_slot,
        )
    }

    /// startKeyAt — the start slot key of the block holding a world point.
    pub fn start_key_at(&self, point: (f64, f64)) -> String {
        match self.kind {
            BravaisWallShapeKind::Blocks => {
                let (column, row) = block_of(point, get_block_size(metrics()));
                let slots = get_block_slots(column, row, metrics());
                nearest_in(&slots, point)
                    .map(|slot| slot.key.clone())
                    .unwrap_or_else(|| wall_slot_key(column, row, 0))
            }
            BravaisWallShapeKind::Explore => {
                let (column, row) = block_of(point, explore_block_size());
                wall_slot_key(column, row, 0)
            }
        }
    }

    /// blockKey — which rectangle set this block mounts (same value = same
    /// rectangles across shapes).
    pub fn block_key(&self, column: i32, row: i32) -> String {
        match self.kind {
            BravaisWallShapeKind::Blocks => "blocks".to_string(),
            BravaisWallShapeKind::Explore => {
                let data = self.explore.as_ref().expect("explore shape");
                format!("explore:{}", lot_key(&data.section_keys, self.lot_at(column, row)))
            }
        }
    }

    /// strip — the explore shape's origin and lot band.
    pub fn strip(&self) -> Option<((i32, i32), &[String])> {
        self.explore
            .as_ref()
            .map(|data| (data.origin, data.strip_lots.as_slice()))
    }
}

/// isGrownExploreShape — sections arrived: same origin, the old lots a
/// strict prefix of the new.
pub fn is_grown_explore_shape(from: &BravaisWallShape, to: &BravaisWallShape) -> bool {
    let (Some(a), Some(b)) = (from.explore.as_ref(), to.explore.as_ref()) else {
        return false;
    };
    a.origin == b.origin
        && b.strip_lots.len() > a.strip_lots.len()
        && a.strip_lots
            .iter()
            .zip(b.strip_lots.iter())
            .all(|(x, y)| x == y)
}

/// splitGrownSlots — in-place reshuffle splits rendered slots into kept
/// (same block key) and remounted (their block moved to another lot).
pub fn split_grown_slots(
    from: &BravaisWallShape,
    to: &BravaisWallShape,
    slots: &[WallSlot],
) -> (Vec<WallSlot>, Vec<WallSlot>) {
    let mut kept = Vec::new();
    let mut remounted = Vec::new();
    for slot in slots {
        if from.block_key(slot.column, slot.row) == to.block_key(slot.column, slot.row) {
            kept.push(slot.clone());
        } else {
            remounted.push(slot.clone());
        }
    }
    (kept, remounted)
}

/// resolveLayerShape — no shape (or no fillable sections) means blocks;
/// explore anchors its origin at the start slot's block. Upstream memoizes
/// on the sections array identity; the id carries the same semantics here.
pub fn resolve_layer_shape(
    sections: Option<&[WallSection]>,
    start_slot_key: Option<&str>,
) -> BravaisWallShape {
    let Some(sections) = sections else {
        return bravais_block_shape();
    };
    if !sections.iter().any(|s| !s.entries.is_empty()) {
        return bravais_block_shape();
    }
    let address = start_slot_key.and_then(parse_wall_slot_key);
    let origin = (
        address.map(|a| a.0).unwrap_or(0),
        address.map(|a| a.1).unwrap_or(0),
    );
    create_explore_shape(sections, origin)
}

/// shapeSlotFromKey — the slot a key addresses on this shape.
pub fn shape_slot_from_key(shape: &BravaisWallShape, key: Option<&str>) -> Option<WallSlot> {
    let (column, row, slot_index) = key.and_then(parse_wall_slot_key)?;
    shape.slot_at(column, row, slot_index)
}

/// exploreStartKey — a seat key is used as-is; headings and out-of-lot
/// indices become the same block's first seat so the keyboard focus never
/// lands on a heading.
pub fn explore_start_key(shape: &BravaisWallShape, key: Option<&str>) -> Option<String> {
    let (column, row, slot_index) = key.and_then(parse_wall_slot_key)?;
    if shape.entry_at(column, row, slot_index).is_some() {
        key.map(str::to_string)
    } else {
        Some(wall_slot_key(column, row, 0))
    }
}

/// moveStartSlotKey — a start slot from the old shape moved onto the new:
/// the start slot of the block holding its center.
pub fn move_start_slot_key(
    key: Option<&str>,
    from: &BravaisWallShape,
    to: &BravaisWallShape,
) -> Option<String> {
    if from.id == to.id {
        return key.map(str::to_string);
    }
    let slot = shape_slot_from_key(from, key)?;
    Some(to.start_key_at((slot.center_x, slot.center_y)))
}

/// The result of resolveShiftStart: the moved key, plus the slot on the old
/// shape (the flip starts there, in world coordinates either way).
pub struct ShiftStart {
    pub key: Option<String>,
    pub slot: Option<WallSlot>,
}

/// resolveShiftStart — a shift's start moves once: the clicked / nearest
/// slot from the old shape onto the layer's shape; a remembered key was
/// already moved by fitBravaisLayoutToShape and is used as-is.
pub fn resolve_shift_start_on_previous(
    on_previous: Option<&str>,
    from: &BravaisWallShape,
    layer_sections: Option<&[WallSection]>,
) -> ShiftStart {
    ShiftStart {
        key: move_start_slot_key(on_previous, from, &resolve_layer_shape(layer_sections, None)),
        slot: shape_slot_from_key(from, on_previous),
    }
}

pub fn resolve_shift_start_remembered(
    remembered: &str,
    layer_sections: Option<&[WallSection]>,
) -> ShiftStart {
    let shape = resolve_layer_shape(layer_sections, Some(remembered));
    ShiftStart {
        key: Some(remembered.to_string()),
        slot: shape_slot_from_key(&shape, Some(remembered)),
    }
}

/// collectShapeSlots — slots overlapping a world rectangle (capped), same
/// sweep as wall's collectWallSlots with blocks taken from the shape.
pub fn collect_shape_slots(
    shape: &BravaisWallShape,
    bounds: Bounds,
    limit: usize,
) -> Vec<WallSlot> {
    let (width, height) = shape.block_size();
    let mut result = Vec::new();
    let row_start = (bounds.top / height).floor() as i32;
    let row_end = (bounds.bottom / height).floor() as i32;
    let col_start = (bounds.left / width).floor() as i32;
    let col_end = (bounds.right / width).floor() as i32;
    for row in row_start..=row_end {
        for column in col_start..=col_end {
            for slot in shape.block_slots(column, row) {
                let slot_bounds = Bounds {
                    left: slot.x,
                    right: slot.x + slot.width,
                    top: slot.y,
                    bottom: slot.y + slot.height,
                };
                if !overlaps(slot_bounds, bounds) {
                    continue;
                }
                result.push(slot);
                if result.len() >= limit {
                    return result;
                }
            }
        }
    }
    result
}

/// nearestShapeBoundaryX — the block boundary nearest to x (the explore
/// shape's boundaries sit in the middle of the streets).
pub fn nearest_shape_boundary_x(shape: &BravaisWallShape, x: f64) -> f64 {
    nearest_seam_boundary_x(x, metrics(), Some(shape.block_size().0))
}

pub fn nearest_shape_boundary_y(shape: &BravaisWallShape, y: f64) -> f64 {
    nearest_seam_boundary_y(y, metrics(), Some(shape.block_size().1))
}
