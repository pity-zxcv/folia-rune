//! `components/ponder/surfaces/ponderBravaisGeometry.ts` verbatim: the bravais-wall tutorial's
//! synthetic wall geometry and content tables. Coordinates are the page's 0..1; the page aspect
//! is locked so unit cells stay square at any window size. The wall mirrors the real
//! implementation's structure: the seam sits on a block boundary, each half-wall is 8x8 unit
//! cells per block, tiles follow templates, and the wall is infinite — blocks tile cyclically
//! and so does the content.

use crate::types::PonderRelativeRect;

/// Page aspect (height / width); target surface anchors lock the shape with the same value.
pub const BRAVAIS_PAGE_ASPECT: f64 = 0.6;

/// The seam (the home narrow strip): a vertical band at page center.
pub const BRAVAIS_SEAM_LEFT: f64 = 0.455;
pub const BRAVAIS_SEAM_WIDTH: f64 = 0.09;

const HALF_COLS: i64 = 8;
/// One unit cell's width as a fraction of page width.
const UNIT_X: f64 = BRAVAIS_SEAM_LEFT / HALF_COLS as f64;
/// One unit cell's height as a fraction of page height: cells are square in pixels.
const UNIT_Y: f64 = UNIT_X / BRAVAIS_PAGE_ASPECT;
/// How far row 0's top edge sits from the page top: a slice of the previous block shows above,
/// so the wall reads as infinite.
const ROW0_Y: f64 = 0.06;
/// The gap between tiles (x, page-width fraction); y converts by the aspect.
const GAP_X: f64 = 0.006;
const GAP_Y: f64 = GAP_X / BRAVAIS_PAGE_ASPECT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BravaisHalf {
    Left,
    Right,
}

impl BravaisHalf {
    pub fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

fn half_origin_x(half: BravaisHalf) -> f64 {
    match half {
        BravaisHalf::Left => 0.0,
        BravaisHalf::Right => BRAVAIS_SEAM_LEFT + BRAVAIS_SEAM_WIDTH,
    }
}

fn rect(left: f64, top: f64, width: f64, height: f64) -> PonderRelativeRect {
    PonderRelativeRect {
        left: Some(left),
        top: Some(top),
        width: Some(width),
        height: Some(height),
        ..Default::default()
    }
}

/// A tile's rect in unit cells (gaps already subtracted); col/row are global within the half-wall.
fn unit_rect(half: BravaisHalf, col: i64, row: i64, w: i64, h: i64) -> PonderRelativeRect {
    rect(
        half_origin_x(half) + col as f64 * UNIT_X + GAP_X / 2.0,
        ROW0_Y + row as f64 * UNIT_Y + GAP_Y / 2.0,
        w as f64 * UNIT_X - GAP_X,
        h as f64 * UNIT_Y - GAP_Y,
    )
}

#[derive(Debug, Clone, Copy)]
struct TemplateCell {
    col: i64,
    row: i64,
    w: i64,
    h: i64,
}

/// Template A: the left half-wall's row-0 block uses it, and the focus card's reshuffle happens
/// inside this block. The order is the in-block rank order.
const TEMPLATE_A: &[TemplateCell] = &[
    TemplateCell { col: 0, row: 0, w: 4, h: 4 },
    TemplateCell { col: 4, row: 0, w: 2, h: 2 },
    TemplateCell { col: 6, row: 0, w: 2, h: 2 },
    TemplateCell { col: 4, row: 2, w: 4, h: 4 },
    TemplateCell { col: 0, row: 4, w: 2, h: 2 },
    TemplateCell { col: 2, row: 4, w: 2, h: 2 },
    TemplateCell { col: 0, row: 6, w: 4, h: 2 },
    TemplateCell { col: 4, row: 6, w: 4, h: 2 },
];

/// Template B: the right half-wall's row-0 block.
const TEMPLATE_B: &[TemplateCell] = &[
    TemplateCell { col: 0, row: 0, w: 2, h: 2 },
    TemplateCell { col: 2, row: 0, w: 2, h: 2 },
    TemplateCell { col: 4, row: 0, w: 4, h: 4 },
    TemplateCell { col: 0, row: 2, w: 4, h: 4 },
    TemplateCell { col: 4, row: 4, w: 2, h: 2 },
    TemplateCell { col: 6, row: 4, w: 2, h: 2 },
    TemplateCell { col: 0, row: 6, w: 2, h: 2 },
    TemplateCell { col: 2, row: 6, w: 2, h: 2 },
    TemplateCell { col: 4, row: 6, w: 4, h: 2 },
];

/// Template A's block with the focus card expanded: the tapped song (the template's 4th tile)
/// grows to 6x6, the other seven fill the remaining L with 2x2 each. Indices match TEMPLATE_A
/// one-to-one — tile identity is stable, only position and size change, nothing outside the
/// block moves.
const TEMPLATE_A_EXPANDED: &[TemplateCell] = &[
    TemplateCell { col: 0, row: 0, w: 2, h: 2 },
    TemplateCell { col: 2, row: 6, w: 2, h: 2 },
    TemplateCell { col: 4, row: 6, w: 2, h: 2 },
    TemplateCell { col: 2, row: 0, w: 6, h: 6 },
    TemplateCell { col: 0, row: 2, w: 2, h: 2 },
    TemplateCell { col: 0, row: 4, w: 2, h: 2 },
    TemplateCell { col: 0, row: 6, w: 2, h: 2 },
    TemplateCell { col: 6, row: 6, w: 2, h: 2 },
];

/// The tile template A expands into the focus card.
pub const BRAVAIS_FOCUS_INDEX: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct BravaisSlot {
    /// `<half>:<bx>:<by>:<i>` — content tables and anchors look up by it.
    pub key: String,
    pub half: BravaisHalf,
    pub bx: i64,
    pub by: i64,
    pub index: usize,
    pub rect: PonderRelativeRect,
    /// Center in unit cells (both halves share one coordinate system; the seam occupies
    /// BRAVAIS_SEAM_WIDTH / UNIT_X cells).
    pub center: (f64, f64),
}

const SEAM_UNITS: f64 = BRAVAIS_SEAM_WIDTH / UNIT_X;

fn template_for(half: BravaisHalf, bx: i64, by: i64) -> &'static [TemplateCell] {
    let parity = match half {
        BravaisHalf::Left => bx + by,
        BravaisHalf::Right => bx + by + 1,
    };
    if parity.rem_euclid(2) == 0 { TEMPLATE_A } else { TEMPLATE_B }
}

fn build_slot(half: BravaisHalf, bx: i64, by: i64, index: usize, cell: TemplateCell) -> BravaisSlot {
    let col = bx * HALF_COLS + cell.col;
    let row = by * HALF_COLS + cell.row;
    let world_x = match half {
        BravaisHalf::Left => 0.0,
        BravaisHalf::Right => HALF_COLS as f64 + SEAM_UNITS,
    } + col as f64
        + cell.w as f64 / 2.0;
    BravaisSlot {
        key: format!("{}:{bx}:{by}:{index}", half.key()),
        half,
        bx,
        by,
        index,
        rect: unit_rect(half, col, row, cell.w, cell.h),
        center: (world_x, row as f64 + cell.h as f64 / 2.0),
    }
}

fn block_slots(half: BravaisHalf, bx: i64, by: i64) -> Vec<BravaisSlot> {
    template_for(half, bx, by)
        .iter()
        .enumerate()
        .map(|(index, cell)| build_slot(half, bx, by, index, *cell))
        .collect()
}

use BravaisHalf::{Left, Right};

/// The two on-screen blocks (one per side) plus the slices peeking above and below: every tile
/// visible without panning.
const VISIBLE_BLOCKS: &[(BravaisHalf, i64, i64)] = &[
    (Left, 0, -1), (Left, 0, 0), (Left, 0, 1),
    (Right, 0, -1), (Right, 0, 0), (Right, 0, 1),
];

/// Blocks that enter the viewport on pan, scroll or seam-close: one more column on the right
/// (wall dragged left) and on the left (halves slide together entering Lattice).
const WORLD_BLOCKS: &[(BravaisHalf, i64, i64)] = &[
    (Left, -1, -1), (Left, -1, 0), (Left, -1, 1),
    (Left, 0, -1), (Left, 0, 0), (Left, 0, 1),
    (Right, 0, -1), (Right, 0, 0), (Right, 0, 1),
    (Right, 1, -1), (Right, 1, 0), (Right, 1, 1),
];

pub fn bravais_visible_slots() -> Vec<BravaisSlot> {
    VISIBLE_BLOCKS.iter().flat_map(|(half, bx, by)| block_slots(*half, *bx, *by)).collect()
}

pub fn bravais_world_slots() -> Vec<BravaisSlot> {
    WORLD_BLOCKS.iter().flat_map(|(half, bx, by)| block_slots(*half, *bx, *by)).collect()
}

fn slot_key(half: BravaisHalf, index: usize, bx: i64, by: i64) -> String {
    format!("{}:{bx}:{by}:{index}", half.key())
}

pub fn bravais_slot_by_key(key: &str) -> BravaisSlot {
    bravais_world_slots()
        .into_iter()
        .find(|candidate| candidate.key == key)
        .unwrap_or_else(|| panic!("[ponderBravaisGeometry] unknown slot {key}"))
}

/// The left half-wall's row-0 block with the focus card expanded (indices match TEMPLATE_A).
pub fn bravais_focus_block_slots() -> Vec<BravaisSlot> {
    TEMPLATE_A_EXPANDED
        .iter()
        .enumerate()
        .map(|(index, cell)| build_slot(Left, 0, 0, index, *cell))
        .collect()
}

/* ---------- the content tables ---------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisTileKind {
    Track,
    Album,
    Playlist,
    Artist,
    Folder,
    Feed,
}

impl BravaisTileKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Playlist => "playlist",
            Self::Artist => "artist",
            Self::Folder => "folder",
            Self::Feed => "feed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisSpecial {
    Liked,
    PersonalFm,
    AllSongs,
}

impl BravaisSpecial {
    pub fn key(self) -> &'static str {
        match self {
            Self::Liked => "liked",
            Self::PersonalFm => "personal-fm",
            Self::AllSongs => "all-songs",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BravaisWallItem {
    pub kind: BravaisTileKind,
    /// The cover's hue.
    pub hue: f64,
    /// A collection's track count (the label reads "kind · N").
    pub count: Option<u32>,
    pub special: Option<BravaisSpecial>,
    /// A track's number at the top left.
    pub number: Option<std::borrow::Cow<'static, str>>,
    /// The title placeholder bar's length (0..1).
    pub title_width: f64,
}

const fn item(kind: BravaisTileKind, hue: f64, count: Option<u32>, special: Option<BravaisSpecial>, number: Option<&'static str>, title_width: f64) -> BravaisWallItem {
    BravaisWallItem {
        kind,
        hue,
        count,
        special,
        number: match number {
            Some(text) => Some(std::borrow::Cow::Borrowed(text)),
            None => None,
        },
        title_width,
    }
}

/// The home content pool mixing collections, artists and tracks; the on-screen tiles are pinned
/// individually, the rest hash by position.
const HOME_POOL: &[BravaisWallItem] = &[
    item(BravaisTileKind::Playlist, 286.0, Some(48), None, None, 0.62),
    item(BravaisTileKind::Artist, 18.0, None, None, None, 0.5),
    item(BravaisTileKind::Album, 168.0, Some(11), None, None, 0.7),
    item(BravaisTileKind::Track, 212.0, None, None, Some("07"), 0.56),
    item(BravaisTileKind::Playlist, 32.0, Some(120), None, None, 0.48),
    item(BravaisTileKind::Album, 330.0, Some(9), None, None, 0.66),
    item(BravaisTileKind::Artist, 248.0, None, None, None, 0.44),
    item(BravaisTileKind::Track, 96.0, None, None, Some("12"), 0.6),
    item(BravaisTileKind::Playlist, 196.0, Some(36), None, None, 0.54),
    item(BravaisTileKind::Album, 4.0, Some(14), None, None, 0.5),
];

fn hash_index(key: &str, modulo: usize) -> usize {
    let mut hash: i64 = 7;
    for character in key.chars() {
        hash = (hash * 31 + character as i64) % 9973;
    }
    (hash % modulo as i64) as usize
}

fn home_override(slot_key: &str) -> Option<BravaisWallItem> {
    use BravaisSpecial as S;
    use BravaisTileKind as K;
    Some(match slot_key {
        "left:0:0:0" => item(K::Album, 168.0, Some(12), None, None, 0.66),
        "left:0:0:1" => item(K::Track, 212.0, None, None, Some("03"), 0.6),
        "left:0:0:2" => item(K::Artist, 24.0, None, None, None, 0.56),
        "left:0:0:3" => item(K::Track, 192.0, None, None, Some("21"), 0.62),
        "left:0:0:4" => item(K::Playlist, 300.0, Some(24), None, None, 0.6),
        "left:0:0:5" => item(K::Track, 40.0, None, None, Some("08"), 0.54),
        "left:0:0:6" => item(K::Track, 128.0, None, None, Some("15"), 0.42),
        "left:0:0:7" => item(K::Playlist, 260.0, Some(64), None, None, 0.4),
        "right:0:0:0" => item(K::Artist, 338.0, None, None, None, 0.5),
        "right:0:0:1" => item(K::Track, 84.0, None, None, Some("05"), 0.58),
        "right:0:0:2" => item(K::Playlist, 350.0, Some(30), Some(S::Liked), None, 0.7),
        "right:0:0:3" => item(K::Playlist, 276.0, Some(350), None, None, 0.6),
        "right:0:0:4" => item(K::Feed, 14.0, None, Some(S::PersonalFm), None, 0.6),
        "right:0:0:5" => item(K::Track, 150.0, None, None, Some("11"), 0.5),
        "right:0:0:6" => item(K::Album, 220.0, Some(10), None, None, 0.6),
        "right:0:0:7" => item(K::Artist, 56.0, None, None, None, 0.48),
        "right:0:0:8" => item(K::Folder, 180.0, Some(128), Some(S::AllSongs), None, 0.42),
        _ => return None,
    })
}

pub fn bravais_home_item(slot: &BravaisSlot) -> BravaisWallItem {
    home_override(&slot.key).unwrap_or_else(|| HOME_POOL[hash_index(&slot.key, HOME_POOL.len())].clone())
}

/// Content after switching to the radio tab: playlists and feeds.
const RADIO_POOL: &[BravaisWallItem] = &[
    item(BravaisTileKind::Playlist, 46.0, Some(30), None, None, 0.6),
    item(BravaisTileKind::Playlist, 206.0, Some(52), None, None, 0.5),
    item(BravaisTileKind::Playlist, 312.0, Some(18), None, None, 0.66),
    item(BravaisTileKind::Playlist, 136.0, Some(40), None, None, 0.44),
    item(BravaisTileKind::Playlist, 268.0, Some(25), None, None, 0.56),
];

pub fn bravais_radio_item(slot: &BravaisSlot) -> BravaisWallItem {
    use BravaisTileKind as K;
    let override_item = match slot.key.as_str() {
        "left:0:0:0" => Some(item(K::Feed, 14.0, None, Some(BravaisSpecial::PersonalFm), None, 0.6)),
        "right:0:0:3" => Some(item(K::Feed, 352.0, Some(30), None, None, 0.5)),
        _ => None,
    };
    override_item.unwrap_or_else(|| RADIO_POOL[hash_index(&format!("radio:{}", slot.key), RADIO_POOL.len())].clone())
}

/// The playlist the "open a collection" tutorial taps: it becomes the new layer's 01 in place.
pub fn bravais_origin_slot() -> BravaisSlot {
    bravais_slot_by_key(&slot_key(Right, 3, 0, 0))
}

/// The artist tile of the tile-kind chapter (the one whose hover restores the color).
pub fn bravais_artist_slot() -> BravaisSlot {
    bravais_slot_by_key(&slot_key(Left, 2, 0, 0))
}

/// The song the focus-card tutorial taps.
pub fn bravais_focus_slot() -> BravaisSlot {
    bravais_slot_by_key(&slot_key(Left, BRAVAIS_FOCUS_INDEX, 0, 0))
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Visible slots sorted by distance to the origin tile: opening a collection numbers the new
/// layer outward in this order.
fn visible_by_origin() -> Vec<BravaisSlot> {
    let origin = bravais_origin_slot();
    let mut slots = bravais_visible_slots();
    slots.sort_by(|a, b| {
        distance(a.center, origin.center).partial_cmp(&distance(b.center, origin.center)).unwrap()
    });
    slots
}

/// The collection layer: all tracks, the origin is 01 and keeps its cover hue (a collection's
/// cover is usually its first track's).
pub fn bravais_collection_item(slot: &BravaisSlot) -> BravaisWallItem {
    let origin = bravais_origin_slot();
    let rank = visible_by_origin().iter().position(|candidate| candidate.key == slot.key);
    let hue = if slot.key == origin.key {
        bravais_home_item(slot).hue
    } else {
        250.0 + hash_index(&format!("collection:{}", slot.key), 70) as f64
    };
    BravaisWallItem {
        kind: BravaisTileKind::Track,
        hue,
        count: None,
        special: None,
        number: rank.map(|rank| std::borrow::Cow::Owned(format!("{:02}", rank + 1))),
        title_width: 0.4 + hash_index(&format!("title:{}", slot.key), 30) as f64 / 100.0,
    }
}

/// The flip "rings": one flip staggers by distance to the origin, compressed into a few rings
/// in the tutorial (each ring is one result layer).
fn rings_from(origin: impl Fn(&BravaisSlot) -> f64, edges: &[f64]) -> Vec<Vec<String>> {
    let mut rings: Vec<Vec<String>> = edges.iter().map(|_| Vec::new()).collect();
    for slot in bravais_visible_slots() {
        let d = origin(&slot);
        let ring = edges.iter().position(|edge| d <= *edge).unwrap_or(edges.len() - 1);
        rings[ring].push(slot.key);
    }
    rings
}

/// Opening a collection: flipping outward from the tapped tile, four rings.
pub fn bravais_open_rings() -> Vec<Vec<String>> {
    let origin = bravais_origin_slot();
    rings_from(|slot| distance(slot.center, origin.center), &[0.0, 5.0, 9.0, f64::INFINITY])
}

const SEAM_CENTER_X: f64 = HALF_COLS as f64 + SEAM_UNITS / 2.0;

/// Going back: flipping inward from the seam, three rings.
pub fn bravais_back_rings() -> Vec<Vec<String>> {
    rings_from(|slot| (slot.center.0 - SEAM_CENTER_X).abs(), &[3.5, 6.5, f64::INFINITY])
}

/// The whole-wall entrance: waves falling in from the top-left corner, three waves.
pub fn bravais_entrance_waves() -> Vec<Vec<String>> {
    rings_from(|slot| slot.center.0 + slot.center.1, &[8.0, 15.0, f64::INFINITY])
}

/// The see-through-window cells of the partial-transparency tier (2-3 per block, fixed to wall
/// positions). Written out directly so the tutorial can point at one of them.
fn window_slots() -> std::collections::HashSet<String> {
    [
        slot_key(Left, 1, 0, 0), slot_key(Left, 5, 0, 0), slot_key(Left, 6, 0, 0),
        slot_key(Right, 1, 0, 0), slot_key(Right, 5, 0, 0), slot_key(Right, 7, 0, 0),
        slot_key(Left, 2, 0, -1), slot_key(Left, 4, 0, 1), slot_key(Left, 7, 0, 1),
        slot_key(Right, 3, 0, -1), slot_key(Right, 6, 0, -1), slot_key(Right, 0, 0, 1), slot_key(Right, 5, 0, 1),
    ]
    .into_iter()
    .collect()
}

pub fn is_bravais_window_slot(slot: &BravaisSlot) -> bool {
    window_slots().contains(&slot.key)
}

/// Partial transparency: content skips window cells and shifts forward — a block's content moves
/// in order onto the next non-window cell, and no item is covered up.
pub fn bravais_windowed_item(slot: &BravaisSlot) -> Option<BravaisWallItem> {
    if is_bravais_window_slot(slot) {
        return None;
    }
    let block: Vec<BravaisSlot> = bravais_visible_slots()
        .into_iter()
        .filter(|candidate| candidate.half == slot.half && candidate.bx == slot.bx && candidate.by == slot.by)
        .collect();
    let content_index = block
        .iter()
        .filter(|candidate| candidate.index < slot.index && !is_bravais_window_slot(candidate))
        .count();
    Some(bravais_home_item(block.get(content_index).unwrap_or(slot)))
}

/// The window the caption points at in the partial-transparency tier (top-left block, never
/// covered by the tools panel).
pub fn bravais_window_slot() -> BravaisSlot {
    bravais_slot_by_key(&slot_key(Left, 1, 0, 0))
}

/* ---------- panning, overlay controls and anchors ---------- */

/// How far the wall moved after a drag pan (page fraction): dragged up-left, the seam follows.
pub const BRAVAIS_PAN: (f64, f64) = (-0.05, -0.2);
/// A further wheel scroll downward (pure vertical).
pub const BRAVAIS_SCROLL: (f64, f64) = (-0.05, -0.38);

/// Entering Lattice closes the seam: each half-wall slides inward by half the seam.
pub const BRAVAIS_SEAM_CLOSE_SHIFT: f64 = BRAVAIS_SEAM_WIDTH / 2.0;

/// The four vertical tabs inside the home seam, relative to the seam; the tab switch taps the second.
pub fn bravais_seam_tabs() -> Vec<PonderRelativeRect> {
    (0..4)
        .map(|index| rect(0.3, 0.15 + index as f64 * 0.105, 0.4, 0.09))
        .collect()
}

fn square_rect(left: f64, bottom: f64, width: f64) -> PonderRelativeRect {
    PonderRelativeRect { left: Some(left), bottom: Some(bottom), width: Some(width), square: Some(true), ..Default::default() }
}

fn aspect_rect(left: f64, bottom: f64, width: f64, aspect: f64) -> PonderRelativeRect {
    PonderRelativeRect { left: Some(left), bottom: Some(bottom), width: Some(width), aspect: Some(aspect), ..Default::default() }
}

fn right_rect(right: f64, bottom: f64, width: f64, height: f64) -> PonderRelativeRect {
    PonderRelativeRect { right: Some(right), bottom: Some(bottom), width: Some(width), height: Some(height), ..Default::default() }
}

/// The focus card's bottom button row, relative to focusCard: play now, add to queue, and an
/// extra "enter" while playing.
pub fn bravais_focus_play() -> PonderRelativeRect {
    square_rect(0.06, 0.06, 0.1)
}

pub fn bravais_focus_queue() -> PonderRelativeRect {
    aspect_rect(0.18, 0.06, 0.24, 0.4167)
}

pub fn bravais_focus_enter() -> PonderRelativeRect {
    square_rect(0.18, 0.06, 0.1)
}

/// The six icon-only quick actions across the tools panel top, relative to toolsPanel.
pub fn bravais_tools_quick() -> Vec<PonderRelativeRect> {
    (0..6)
        .map(|index| rect(0.04 + index as f64 * 0.153, 0.07, 0.135, 0.14))
        .collect()
}

pub struct BravaisToolsRows {
    pub volume: PonderRelativeRect,
    pub heading: PonderRelativeRect,
    pub look: PonderRelativeRect,
    pub tint: PonderRelativeRect,
    pub lights: PonderRelativeRect,
}

fn lr_rect(lr: f64, top: f64, height: f64) -> PonderRelativeRect {
    PonderRelativeRect { left: Some(lr), right: Some(lr), top: Some(top), height: Some(height), ..Default::default() }
}

pub fn bravais_tools_rows() -> BravaisToolsRows {
    BravaisToolsRows {
        volume: lr_rect(0.06, 0.29, 0.1),
        heading: lr_rect(0.06, 0.42, 0.06),
        look: lr_rect(0.04, 0.5, 0.12),
        tint: lr_rect(0.04, 0.63, 0.12),
        lights: lr_rect(0.06, 0.8, 0.13),
    }
}

pub struct BravaisWallGeometry {
    pub wall: PonderRelativeRect,
    pub seam: PonderRelativeRect,
    pub panned_seam: PonderRelativeRect,
    pub seam_tab: PonderRelativeRect,
    pub song: PonderRelativeRect,
    pub collection: PonderRelativeRect,
    pub artist: PonderRelativeRect,
    pub special: PonderRelativeRect,
    pub fm: PonderRelativeRect,
    pub origin: PonderRelativeRect,
    pub focus_song: PonderRelativeRect,
    pub block: PonderRelativeRect,
    pub focus_card: PonderRelativeRect,
    pub focus_play: PonderRelativeRect,
    pub focus_queue: PonderRelativeRect,
    pub focus_enter: PonderRelativeRect,
    pub window: PonderRelativeRect,
    pub tools: PonderRelativeRect,
    pub tools_panel: PonderRelativeRect,
    pub tools_lattice: PonderRelativeRect,
    pub tools_look: PonderRelativeRect,
}

pub fn bravais_wall_geometry() -> BravaisWallGeometry {
    let seam = rect(BRAVAIS_SEAM_LEFT, 0.0, BRAVAIS_SEAM_WIDTH, 1.0);
    let panned_seam = rect(BRAVAIS_SEAM_LEFT + BRAVAIS_SCROLL.0, 0.0, BRAVAIS_SEAM_WIDTH, 1.0);
    let focus_block = bravais_focus_block_slots();
    let expanded = focus_block[BRAVAIS_FOCUS_INDEX].rect.clone();
    BravaisWallGeometry {
        wall: rect(0.0, 0.0, 1.0, 1.0),
        seam: seam.clone(),
        panned_seam,
        seam_tab: bravais_seam_tabs()[1].clone(),
        song: bravais_slot_by_key(&slot_key(Left, 1, 0, 0)).rect,
        collection: bravais_slot_by_key(&slot_key(Left, 0, 0, 0)).rect,
        artist: bravais_artist_slot().rect,
        special: bravais_slot_by_key(&slot_key(Right, 2, 0, 0)).rect,
        fm: bravais_slot_by_key(&slot_key(Right, 4, 0, 0)).rect,
        origin: bravais_origin_slot().rect,
        focus_song: bravais_focus_slot().rect,
        block: unit_rect(Left, 0, 0, 8, 8),
        focus_card: expanded,
        focus_play: bravais_focus_play(),
        focus_queue: bravais_focus_queue(),
        focus_enter: bravais_focus_enter(),
        window: bravais_window_slot().rect,
        tools: PonderRelativeRect { right: Some(0.022), bottom: Some(0.035), width: Some(0.042), square: Some(true), ..Default::default() },
        tools_panel: right_rect(0.022, 0.13, 0.26, 0.6),
        tools_lattice: bravais_tools_quick()[3].clone(),
        tools_look: bravais_tools_rows().look,
    }
}
