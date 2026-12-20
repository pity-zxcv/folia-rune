//! `components/ponder/surfaces/ponderBravaisSeamGeometry.ts` verbatim: the geometry table the
//! bravais-seam tutorial's synthetic surface and its anchors share. Coordinates are the owning
//! container's 0..1; widths follow the real proportions at a ~1066px-wide page (home wide strip
//! 272px ≈ 0.255, full strip 300px ≈ 0.28, spine 64px ≈ 0.06, list panel 420px ≈ 0.40).

use crate::types::{AnchorEdgeX, PonderRelativeRect, PonderViewportRect};

/// The synthetic surface's position in the viewport — the same rect the Lattice and grid-page
/// tutorials use, so switching lessons does not jump the picture.
pub fn bravais_seam_page_rect() -> PonderViewportRect {
    PonderViewportRect { left: 0.5, top: 0.11, width: 0.74, height: 0.64, aspect: None, anchor_x: Some(AnchorEdgeX::Center), anchor_y: None }
}

pub const BRAVAIS_SEAM_WIDTH_HOME: f64 = 0.255;
pub const BRAVAIS_SEAM_WIDTH_FULL: f64 = 0.28;
pub const BRAVAIS_SEAM_WIDTH_SPINE: f64 = 0.06;
pub const BRAVAIS_SEAM_WIDTH_PANEL: f64 = 0.40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisSeamWidthKey {
    Home,
    Full,
    Spine,
    Panel,
    Hidden,
}

impl BravaisSeamWidthKey {
    pub fn width(self) -> f64 {
        match self {
            Self::Home => BRAVAIS_SEAM_WIDTH_HOME,
            Self::Full => BRAVAIS_SEAM_WIDTH_FULL,
            Self::Spine => BRAVAIS_SEAM_WIDTH_SPINE,
            Self::Panel => BRAVAIS_SEAM_WIDTH_PANEL,
            Self::Hidden => 0.0,
        }
    }
}

/// The gap between seam and neighbouring tiles and between tiles (page-width fraction); the real
/// implementation uses one value for both.
pub const BRAVAIS_WALL_GAP_X: f64 = 0.007;
pub const BRAVAIS_WALL_GAP_Y: f64 = 0.011;
/// A wall cell's width and height (page fraction); the height is pixel-square on a 1066x704 page.
pub const BRAVAIS_WALL_UNIT_X: f64 = 0.1;
pub const BRAVAIS_WALL_UNIT_Y: f64 = 0.152;

fn rect(left: f64, top: f64, width: f64, height: f64) -> PonderRelativeRect {
    PonderRelativeRect {
        left: Some(left),
        top: Some(top),
        width: Some(width),
        height: Some(height),
        ..Default::default()
    }
}

/// A width tier's rect in the page: full height, centered on the middle line.
pub fn bravais_seam_rect(key: BravaisSeamWidthKey) -> PonderRelativeRect {
    let width = key.width();
    PonderRelativeRect {
        left: Some(0.5 - width / 2.0),
        width: Some(width),
        top: Some(0.0),
        bottom: Some(0.0),
        ..Default::default()
    }
}

/// A wall tile in cells: `c` columns out from the seam edge, `r` rows down, `w`/`h` cells big.
/// The two halves use different patterns — asymmetric, so it reads as a wall not a mirror.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BravaisWallTile {
    pub c: i64,
    pub r: i64,
    pub w: i64,
    pub h: i64,
    pub accent: bool,
}

const fn tile(c: i64, r: i64, w: i64, h: i64, accent: bool) -> BravaisWallTile {
    BravaisWallTile { c, r, w, h, accent }
}

pub const BRAVAIS_WALL_RIGHT: &[BravaisWallTile] = &[
    tile(0, 0, 2, 2, true),
    tile(2, 0, 1, 1, false),
    tile(3, 0, 1, 1, false),
    tile(4, 0, 1, 2, false),
    tile(2, 1, 2, 1, false),
    tile(0, 2, 1, 1, false),
    tile(1, 2, 1, 2, false),
    tile(2, 2, 2, 2, true),
    tile(4, 2, 1, 1, false),
    tile(0, 3, 1, 1, false),
    tile(4, 3, 1, 2, false),
    tile(0, 4, 2, 2, false),
    tile(2, 4, 1, 1, false),
    tile(3, 4, 1, 1, false),
    tile(2, 5, 2, 2, false),
    tile(4, 5, 1, 2, false),
    tile(0, 6, 1, 1, false),
    tile(1, 6, 1, 1, false),
];

pub const BRAVAIS_WALL_LEFT: &[BravaisWallTile] = &[
    tile(0, 0, 1, 1, false),
    tile(1, 0, 1, 1, false),
    tile(2, 0, 2, 2, false),
    tile(4, 0, 1, 1, false),
    tile(0, 1, 2, 2, false),
    tile(4, 1, 1, 2, false),
    tile(2, 2, 1, 1, true),
    tile(3, 2, 1, 1, false),
    tile(0, 3, 1, 1, false),
    tile(1, 3, 2, 2, false),
    tile(3, 3, 2, 2, false),
    tile(0, 4, 1, 2, true),
    tile(1, 5, 1, 1, false),
    tile(2, 5, 2, 2, false),
    tile(4, 5, 1, 1, false),
    tile(1, 6, 1, 1, false),
    tile(4, 6, 1, 1, false),
];

/// Row zero reaches a little above the top, so the wall reads as infinite instead of starting
/// at the page edge.
const WALL_TOP_OFFSET: f64 = -0.045;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallSide {
    Left,
    Right,
}

/// A tile's rect in the page. The side decides which seam edge it grows from: when the seam
/// widens the half-walls slide apart with tile sizes unchanged — like the real wall — instead
/// of squeezing the tiles.
pub fn bravais_wall_tile_rect(tile: &BravaisWallTile, side: WallSide, seam_width: f64) -> PonderRelativeRect {
    let edge = match side {
        WallSide::Right => 0.5 + seam_width / 2.0 + BRAVAIS_WALL_GAP_X,
        WallSide::Left => 0.5 - seam_width / 2.0 - BRAVAIS_WALL_GAP_X,
    };
    let width = tile.w as f64 * BRAVAIS_WALL_UNIT_X - BRAVAIS_WALL_GAP_X;
    let height = tile.h as f64 * BRAVAIS_WALL_UNIT_Y - BRAVAIS_WALL_GAP_Y;
    let offset = tile.c as f64 * BRAVAIS_WALL_UNIT_X;
    rect(
        match side {
            WallSide::Right => edge + offset,
            WallSide::Left => edge - offset - width,
        },
        WALL_TOP_OFFSET + tile.r as f64 * BRAVAIS_WALL_UNIT_Y,
        width,
        height,
    )
}

/*
 * The home wide strip (272px) is laid out in pixels of a 272 x 704 seam (its size on a 1066 x
 * 704 page), then converted to the seam's 0..1. Horizontally these are the real pixels: the
 * spine column is 76px, the contents page keeps 12/14px margins; vertically it is tighter than
 * the real interface — smaller row pitch and icons.
 */
const SEAM_PX_W: f64 = 272.0;
const SEAM_PX_H: f64 = 704.0;

fn sx(px: f64) -> f64 {
    (px / SEAM_PX_W * 10000.0).round() / 10000.0
}

fn sy(px: f64) -> f64 {
    (px / SEAM_PX_H * 10000.0).round() / 10000.0
}

/// The spine's width; the contents page starts after it.
const SPINE_PX: f64 = 76.0;

/// An icon on the spine (tools, fold): a square centered on the spine's middle line.
fn spine_icon(top: f64, size: f64) -> PonderRelativeRect {
    PonderRelativeRect {
        left: Some(sx(SPINE_PX / 2.0 - size / 2.0)),
        top: Some(sy(top)),
        width: Some(sx(size)),
        square: Some(true),
        ..Default::default()
    }
}

/// A vertical band on the spine (tabs, tool column, avatar): 5px wider than the icons each side.
fn spine_band(top: f64, height: f64) -> PonderRelativeRect {
    rect(sx(16.0), sy(top), sx(SPINE_PX - 32.0), sy(height))
}

/// A row in the contents page (chapter name, toc row, section): flush with the page margins.
fn page_row(top: f64, height: f64) -> PonderRelativeRect {
    PonderRelativeRect {
        left: Some(sx(SPINE_PX + 12.0)),
        right: Some(sx(14.0)),
        top: Some(sy(top)),
        height: Some(sy(height)),
        ..Default::default()
    }
}

/// Vertical tabs: 58px cells at a 64px pitch from 90px. The fifth cell belongs to mod home pages.
fn home_tab(index: i64) -> PonderRelativeRect {
    rect(sx(20.0), sy(90.0 + index as f64 * 64.0), sx(36.0), sy(58.0))
}

/// Toc rows: 28px high at a 30px pitch, from 62px under the chapter name.
const TOC_TOP: f64 = 62.0;
const TOC_PITCH: f64 = 30.0;

fn toc_row(index: i64) -> PonderRelativeRect {
    page_row(TOC_TOP + index as f64 * TOC_PITCH, 28.0)
}

/// A section group (jumps, page tools): a 16px caption row plus one 28px row per item.
pub const BRAVAIS_HOME_GROUP_ROWS_CAPTION: f64 = 16.0;
pub const BRAVAIS_HOME_GROUP_ROWS_ROW: f64 = 28.0;

fn group_height(rows: i64) -> f64 {
    BRAVAIS_HOME_GROUP_ROWS_CAPTION + rows as f64 * BRAVAIS_HOME_GROUP_ROWS_ROW
}

/// Jumps follow the toc (`sections` rows) with a 10px gap.
fn jumps_rect(sections: i64, rows: i64) -> PonderRelativeRect {
    page_row(TOC_TOP + sections as f64 * TOC_PITCH + 10.0, group_height(rows))
}

/// Page tools stack upward from the contents page bottom.
fn page_tools_rect(rows: i64, bottom: f64) -> PonderRelativeRect {
    page_row(bottom - group_height(rows), group_height(rows))
}

/// Page-tool row counts: the online tab (playlist page) has filter-this-page and finite-wall
/// mode; local adds toc, import folder and refresh.
pub const BRAVAIS_HOME_PAGE_TOOL_ROWS_ONLINE: i64 = 2;
pub const BRAVAIS_HOME_PAGE_TOOL_ROWS_LOCAL: i64 = 5;

/// The contents page bottom (also the tool column's lowest icon bottom): 680px signed in,
/// yielding above the banner when signed out.
const PAGE_BOTTOM_PX: f64 = 680.0;
const PAGE_BOTTOM_GUEST_PX: f64 = 606.0;

/// The spine's bottom account entry and app-tool column (search, settings, queue, …; one more
/// for the stage when it is open), and the contents page bottom. Three shapes: signed in (avatar
/// above the tools), stage open, and guest (the avatar becomes a banner across both columns and
/// everything yields above it).
pub struct BravaisHomeDock {
    pub stage: PonderRelativeRect,
    pub tools: PonderRelativeRect,
    pub search: PonderRelativeRect,
    pub settings: PonderRelativeRect,
    pub queue: PonderRelativeRect,
    pub more: PonderRelativeRect,
    pub account: PonderRelativeRect,
    pub foot_rule: PonderRelativeRect,
}

fn home_dock(mode: DockMode) -> BravaisHomeDock {
    #[derive(PartialEq)]
    enum Mode {
        SignedIn,
        Stage,
        Guest,
    }
    use Mode as M;
    let mode = match mode {
        DockMode::SignedIn => M::SignedIn,
        DockMode::Stage => M::Stage,
        DockMode::Guest => M::Guest,
    };
    let guest = mode == M::Guest;
    let size = 34.0;
    let pitch = 38.0;
    let bottom = if guest { PAGE_BOTTOM_GUEST_PX } else { PAGE_BOTTOM_PX };
    let at = |from_bottom: f64| bottom - size - from_bottom * pitch;
    let tools_top = at(if mode == M::Stage { 4.0 } else { 3.0 });
    // The avatar sits above the tool column, over a short rule.
    let avatar_top = tools_top - 14.0 - size;
    BravaisHomeDock {
        stage: spine_icon(at(4.0), size),
        tools: spine_band(tools_top - 4.0, bottom - tools_top + 8.0),
        search: spine_icon(at(3.0), size),
        settings: spine_icon(at(2.0), size),
        queue: spine_icon(at(1.0), size),
        more: spine_icon(at(0.0), size),
        account: if guest {
            PonderRelativeRect {
                left: Some(0.0),
                right: Some(0.0),
                top: Some(sy(620.0)),
                height: Some(sy(52.0)),
                ..Default::default()
            }
        } else {
            spine_band(avatar_top, size + 6.0)
        },
        foot_rule: rect(sx(14.0), sy(if guest { 612.0 } else { 692.0 }), sx(SPINE_PX - 28.0), sy(1.0)),
    }
}

#[derive(Debug, Clone, Copy)]
pub enum DockMode {
    SignedIn,
    Stage,
    Guest,
}

pub fn bravais_home_dock() -> BravaisHomeDock {
    home_dock(DockMode::SignedIn)
}

pub fn bravais_home_dock_stage() -> BravaisHomeDock {
    home_dock(DockMode::Stage)
}

pub fn bravais_home_dock_guest() -> BravaisHomeDock {
    home_dock(DockMode::Guest)
}

pub struct BravaisHomeSeamGeometry {
    pub spine: PonderRelativeRect,
    pub contents: PonderRelativeRect,
    pub spine_head: PonderRelativeRect,
    pub title: PonderRelativeRect,
    pub fold: PonderRelativeRect,
    pub tabs: PonderRelativeRect,
    pub tab: Vec<PonderRelativeRect>,
    pub heading: PonderRelativeRect,
    pub section: Vec<PonderRelativeRect>,
    pub sections: PonderRelativeRect,
    pub shortcuts: PonderRelativeRect,
    pub shortcuts_online: PonderRelativeRect,
    pub page_tools: PonderRelativeRect,
    pub page_tools_online: PonderRelativeRect,
    pub page_tools_guest: PonderRelativeRect,
    pub filter: PonderRelativeRect,
    pub menu_popup: PonderRelativeRect,
}

pub fn bravais_home_seam_geometry() -> BravaisHomeSeamGeometry {
    BravaisHomeSeamGeometry {
        spine: PonderRelativeRect {
            left: Some(0.0),
            top: Some(0.0),
            bottom: Some(0.0),
            width: Some(sx(SPINE_PX)),
            ..Default::default()
        },
        contents: PonderRelativeRect {
            left: Some(sx(SPINE_PX)),
            right: Some(0.0),
            top: Some(0.0),
            bottom: Some(0.0),
            ..Default::default()
        },
        spine_head: rect(sx(14.0), sy(10.0), sx(SPINE_PX - 28.0), sy(1.0)),
        title: rect(sx(18.0), sy(22.0), sx(40.0), sy(14.0)),
        fold: spine_icon(44.0, 28.0),
        tabs: spine_band(86.0, 4.0 * 64.0 + 58.0 + 8.0),
        tab: (0..5).map(home_tab).collect(),
        heading: page_row(18.0, 34.0),
        section: (0..4).map(toc_row).collect(),
        sections: page_row(TOC_TOP - 2.0, 3.0 * TOC_PITCH + 2.0),
        shortcuts: jumps_rect(3, 1),
        shortcuts_online: jumps_rect(4, 2),
        page_tools: page_tools_rect(BRAVAIS_HOME_PAGE_TOOL_ROWS_LOCAL, PAGE_BOTTOM_PX),
        page_tools_online: page_tools_rect(BRAVAIS_HOME_PAGE_TOOL_ROWS_ONLINE, PAGE_BOTTOM_PX),
        page_tools_guest: page_tools_rect(BRAVAIS_HOME_PAGE_TOOL_ROWS_ONLINE, PAGE_BOTTOM_GUEST_PX),
        filter: page_row(PAGE_BOTTOM_PX - group_height(BRAVAIS_HOME_PAGE_TOOL_ROWS_ONLINE) - 8.0 - 28.0, 28.0),
        menu_popup: rect(sx(8.0), sy(558.0), sx(200.0), sy(80.0)),
    }
}

pub struct BravaisSearchSeamGeometry {
    pub crumbs: PonderRelativeRect,
    pub box_: PonderRelativeRect,
    pub hint: PonderRelativeRect,
    pub submit: PonderRelativeRect,
}

/// The home search state: the seam expands to full width (300px), relative to that tier.
pub fn bravais_search_seam_geometry() -> BravaisSearchSeamGeometry {
    BravaisSearchSeamGeometry {
        crumbs: lr_rect(0.07, 0.028, 0.03),
        box_: lr_rect(0.07, 0.085, 0.058),
        hint: lr_rect(0.07, 0.162, 0.05),
        submit: rect(0.07, 0.232, 0.38, 0.052),
    }
}

fn lr_rect(lr: f64, top: f64, height: f64) -> PonderRelativeRect {
    PonderRelativeRect { left: Some(lr), right: Some(lr), top: Some(top), height: Some(height), ..Default::default() }
}

pub struct BravaisStripGeometry {
    pub crumbs: PonderRelativeRect,
    pub filter: PonderRelativeRect,
    pub title: PonderRelativeRect,
    pub meta: PonderRelativeRect,
    pub about: PonderRelativeRect,
    pub actions: PonderRelativeRect,
    pub star: PonderRelativeRect,
    pub list: PonderRelativeRect,
    pub more: PonderRelativeRect,
    pub menu: PonderRelativeRect,
    pub menu_fold: PonderRelativeRect,
}

/// A collection layer's full strip (300px), relative to that tier.
pub fn bravais_strip_geometry() -> BravaisStripGeometry {
    BravaisStripGeometry {
        crumbs: lr_rect(0.06, 0.02, 0.045),
        filter: lr_rect(0.06, 0.08, 0.045),
        title: lr_rect(0.04, 0.142, 0.48),
        meta: rect(0.06, 0.652, 0.14, 0.022),
        about: lr_rect(0.06, 0.69, 0.085),
        actions: lr_rect(0.06, 0.79, 0.052),
        star: PonderRelativeRect { right: Some(0.06), top: Some(0.79), width: Some(0.1), height: Some(0.052), ..Default::default() },
        list: rect(0.06, 0.862, 0.27, 0.046),
        more: rect(0.36, 0.862, 0.27, 0.046),
        menu: rect(0.06, 0.575, 0.6, 0.275),
        menu_fold: rect(0.06, 0.795, 0.6, 0.05),
    }
}

pub struct BravaisSpineGeometry {
    pub back: PonderRelativeRect,
    pub fold: PonderRelativeRect,
    pub title: PonderRelativeRect,
    pub count: PonderRelativeRect,
    pub play: PonderRelativeRect,
    pub expand: PonderRelativeRect,
}

fn centered_square(left: f64, top: f64, width: f64) -> PonderRelativeRect {
    PonderRelativeRect { left: Some(left), top: Some(top), width: Some(width), square: Some(true), ..Default::default() }
}

/// The spine (64px), relative to that tier.
pub fn bravais_spine_geometry() -> BravaisSpineGeometry {
    BravaisSpineGeometry {
        back: centered_square(0.2, 0.024, 0.6),
        fold: centered_square(0.2, 0.088, 0.6),
        title: lr_rect(0.18, 0.16, 0.38),
        count: lr_rect(0.3, 0.56, 0.06),
        play: centered_square(0.2, 0.84, 0.6),
        expand: centered_square(0.2, 0.905, 0.6),
    }
}

/// The vertical edge tab after folding, relative to page.
pub fn bravais_edge_tab() -> PonderRelativeRect {
    rect(0.0, 0.3, 0.034, 0.34)
}

pub struct BravaisPanelGeometry {
    pub crumbs: PonderRelativeRect,
    pub heading: PonderRelativeRect,
    pub toolbar: PonderRelativeRect,
    pub rows: PonderRelativeRect,
    pub hover_row: PonderRelativeRect,
    pub footer: PonderRelativeRect,
}

/// The list panel (420px), relative to that tier.
pub fn bravais_panel_geometry() -> BravaisPanelGeometry {
    BravaisPanelGeometry {
        crumbs: lr_rect(0.05, 0.02, 0.045),
        heading: rect(0.05, 0.085, 0.5, 0.04),
        toolbar: lr_rect(0.05, 0.14, 0.045),
        rows: lr_rect(0.05, 0.2, 0.62),
        hover_row: lr_rect(0.05, 0.2 + 0.0775 * 2.0, 0.0775),
        footer: lr_rect(0.05, 0.86, 0.05),
    }
}

/// The wall tile the hovered list row corresponds to (right half-wall, first column, third row).
pub const BRAVAIS_PANEL_LINKED_TILE_SIDE: WallSide = WallSide::Right;
pub const BRAVAIS_PANEL_LINKED_TILE_INDEX: usize = 5;

pub struct BravaisToolsGeometry {
    pub button: PonderRelativeRect,
    pub panel: PonderRelativeRect,
    pub quick: PonderRelativeRect,
    pub volume: PonderRelativeRect,
    pub appearance: PonderRelativeRect,
}

/// The wall tools at the bottom right (same button as Lattice), relative to page; the panel's
/// sections relative to panel.
pub fn bravais_tools_geometry() -> BravaisToolsGeometry {
    BravaisToolsGeometry {
        button: PonderRelativeRect { right: Some(0.016), bottom: Some(0.03), width: Some(0.046), square: Some(true), ..Default::default() },
        panel: PonderRelativeRect { right: Some(0.016), bottom: Some(0.12), width: Some(0.3), height: Some(0.56), ..Default::default() },
        quick: lr_rect(0.06, 0.05, 0.19),
        volume: lr_rect(0.06, 0.29, 0.1),
        appearance: lr_rect(0.06, 0.45, 0.43),
    }
}
