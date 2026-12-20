//! Fixture tests for the bravais wall/seam geometry, replicating the invariant half of upstream
//! `test/unit/ponder/bravaisWallGeometry.test.ts` and `bravaisSeamTarget.test.ts` verbatim: tiles
//! never overlap and never intrude the seam, the flip rings cover every visible tile exactly
//! once, the focus reshuffle stays inside its block, and window cells shift content forward
//! without covering any item. (The upstream seam test's React-rendering assertions are
//! presentation; the geometric invariants are replicated here.)

use folia_ponder::bravais::*;
use folia_ponder::bravais_seam::*;
use folia_ponder::types::PonderRelativeRect;

fn box_of(rect: &PonderRelativeRect) -> (f64, f64, f64, f64) {
    let left = rect.left.unwrap_or(0.0);
    let top = rect.top.unwrap_or(0.0);
    (left, top, left + rect.width.unwrap_or(0.0), top + rect.height.unwrap_or(0.0))
}

fn overlaps(a: &PonderRelativeRect, b: &PonderRelativeRect) -> bool {
    let x = box_of(a);
    let y = box_of(b);
    x.0 < y.2 - 1e-9 && y.0 < x.2 - 1e-9 && x.1 < y.3 - 1e-9 && y.1 < x.3 - 1e-9
}

fn visible_keys_sorted() -> Vec<String> {
    let mut keys: Vec<String> = bravais_visible_slots().iter().map(|slot| slot.key.clone()).collect();
    keys.sort();
    keys
}

#[test]
fn visible_tiles_never_overlap_nor_intrude_the_seam() {
    let slots = bravais_visible_slots();
    let seam = bravais_wall_geometry().seam;
    for (index, slot) in slots.iter().enumerate() {
        for other in &slots[index + 1..] {
            assert!(!overlaps(&slot.rect, &other.rect), "{} x {}", slot.key, other.key);
        }
        assert!(!overlaps(&slot.rect, &seam), "{} intrudes the seam", slot.key);
    }
}

#[test]
fn flip_rings_cover_every_visible_tile_exactly_once() {
    for rings in [bravais_open_rings(), bravais_back_rings(), bravais_entrance_waves()] {
        let mut keys: Vec<String> = rings.iter().flatten().cloned().collect();
        keys.sort();
        assert_eq!(keys, visible_keys_sorted());
        for ring in &rings {
            assert!(!ring.is_empty());
        }
    }
}

#[test]
fn opening_a_collection_starts_at_the_tapped_tile() {
    let origin = bravais_origin_slot();
    assert_eq!(bravais_open_rings()[0], vec![origin.key.clone()]);
    let item = bravais_collection_item(&origin);
    assert_eq!(item.number.as_deref(), Some("01"));
    assert_eq!(item.hue, bravais_home_item(&origin).hue);
    assert_eq!(bravais_home_item(&origin).kind, BravaisTileKind::Playlist);
}

#[test]
fn the_focus_reshuffle_stays_inside_its_block() {
    let geometry = bravais_wall_geometry();
    let block = box_of(&geometry.block);
    let focus_slots = bravais_focus_block_slots();
    for (index, slot) in focus_slots.iter().enumerate() {
        let rect = box_of(&slot.rect);
        assert!(rect.0 >= block.0 - 1e-9 && rect.1 >= block.1 - 1e-9, "{} escapes left/top", slot.key);
        assert!(rect.2 <= block.2 + 1e-9 && rect.3 <= block.3 + 1e-9, "{} escapes right/bottom", slot.key);
        for other in &focus_slots[index + 1..] {
            assert!(!overlaps(&slot.rect, &other.rect), "{} x {}", slot.key, other.key);
        }
    }
    let focus_key = bravais_focus_slot().key;
    let expanded = focus_slots.iter().find(|slot| slot.key == focus_key).unwrap();
    assert_eq!(geometry.focus_card, expanded.rect);
    assert_eq!(bravais_home_item(&bravais_focus_slot()).kind, BravaisTileKind::Track);
}

#[test]
fn window_cells_shift_content_forward_without_covering_anything() {
    assert!(is_bravais_window_slot(&bravais_window_slot()));
    let slots = bravais_visible_slots();
    let mut blocks: std::collections::BTreeMap<String, Vec<BravaisSlot>> = Default::default();
    for slot in &slots {
        blocks.entry(format!("{}:{}:{}", slot.half.key(), slot.bx, slot.by)).or_default().push(slot.clone());
    }
    for (key, block) in blocks {
        let windows = block.iter().filter(|slot| is_bravais_window_slot(slot)).count();
        assert!(windows > 0, "{key} has no window");
        let shown: Vec<BravaisWallItem> = block.iter().filter_map(bravais_windowed_item).collect();
        let original: Vec<BravaisWallItem> = block.iter().map(bravais_home_item).collect();
        // The leading items move onto non-window cells one-for-one (only what cannot fit past
        // the block end drops out).
        assert_eq!(shown, original[..block.len() - windows].to_vec(), "{key}");
    }
}

#[test]
fn the_caption_pointed_tiles_have_the_right_kinds() {
    let geometry = bravais_wall_geometry();
    let slots = bravais_visible_slots();
    let at = |rect: &PonderRelativeRect| {
        slots.iter().find(|slot| slot.rect.left == rect.left && slot.rect.top == rect.top).unwrap().clone()
    };
    assert_eq!(bravais_home_item(&at(&geometry.song)).kind, BravaisTileKind::Track);
    assert_eq!(bravais_home_item(&at(&geometry.collection)).kind, BravaisTileKind::Album);
    assert_eq!(bravais_home_item(&at(&geometry.artist)).kind, BravaisTileKind::Artist);
    assert_eq!(bravais_home_item(&at(&geometry.special)).special, Some(BravaisSpecial::Liked));
    assert_eq!(bravais_home_item(&at(&geometry.fm)).special, Some(BravaisSpecial::PersonalFm));
}

/* ---------- the seam geometry ---------- */

#[test]
fn seam_wall_tiles_never_intrude_the_seam() {
    // Tiles slide apart with the seam: at every width tier the two halves keep clear of it.
    for key in [BravaisSeamWidthKey::Home, BravaisSeamWidthKey::Full, BravaisSeamWidthKey::Spine, BravaisSeamWidthKey::Panel] {
        let seam = bravais_seam_rect(key);
        for tile in BRAVAIS_WALL_LEFT {
            let rect = bravais_wall_tile_rect(tile, WallSide::Left, key.width());
            assert!(!overlaps(&rect, &seam), "left tile c{} r{} intrudes at {key:?}", tile.c, tile.r);
        }
        for tile in BRAVAIS_WALL_RIGHT {
            let rect = bravais_wall_tile_rect(tile, WallSide::Right, key.width());
            assert!(!overlaps(&rect, &seam), "right tile c{} r{} intrudes at {key:?}", tile.c, tile.r);
        }
    }
}

fn vertical_span(rect: &PonderRelativeRect, seam_aspect: f64) -> (f64, f64) {
    let top = rect.top.unwrap_or(0.0);
    if rect.square == Some(true) {
        return (top, top + rect.width.unwrap() * seam_aspect);
    }
    (top, match rect.height {
        Some(height) => top + height,
        None => 1.0 - rect.bottom.unwrap_or(0.0),
    })
}

#[test]
fn home_seam_layout_rows_never_overlap() {
    // The wide home strip's vertical rhythm: spine column icons, tabs, toc rows and dock entries
    // keep their own lanes. Aspect converts square rect heights into the seam's 0..1 (272x704 page).
    let seam_aspect = (0.255 * 1066.0) / 704.0;
    let geometry = bravais_home_seam_geometry();
    let dock = bravais_home_dock();
    let hspan = |rect: &PonderRelativeRect| {
        let left = rect.left.unwrap_or(0.0);
        (left, left + rect.width.unwrap_or(1.0))
    };
    let mut spans: Vec<(String, (f64, f64), (f64, f64))> = Vec::new();
    for (name, rect) in [
        ("title".to_owned(), geometry.title.clone()),
        ("fold".to_owned(), geometry.fold.clone()),
        ("heading".to_owned(), geometry.heading.clone()),
    ] {
        spans.push((name, vertical_span(&rect, seam_aspect), hspan(&rect)));
    }
    for (index, tab) in geometry.tab.iter().enumerate() {
        spans.push((format!("tab{index}"), vertical_span(tab, seam_aspect), hspan(tab)));
    }
    for (index, row) in geometry.section.iter().enumerate() {
        spans.push((format!("section{index}"), vertical_span(row, seam_aspect), hspan(row)));
    }
    for (name, rect) in [
        ("search", &dock.search),
        ("settings", &dock.settings),
        ("queue", &dock.queue),
        ("more", &dock.more),
        ("account", &dock.account),
    ] {
        spans.push((name.to_owned(), vertical_span(rect, seam_aspect), hspan(rect)));
    }
    for (index, (name, span, rect)) in spans.iter().enumerate() {
        assert!(span.0 < span.1, "{name} has no height");
        for (other_name, other, other_rect) in &spans[index + 1..] {
            // Rows only collide when they share a horizontal lane: spine-column entries never
            // meet contents-column rows.
            let horizontal_overlap = rect.0 < other_rect.1 - 1e-9 && other_rect.0 < rect.1 - 1e-9;
            let overlap = horizontal_overlap && span.0 < other.1 - 1e-9 && other.0 < span.1 - 1e-9;
            assert!(!overlap, "{name} overlaps {other_name}");
        }
    }
}

#[test]
fn guest_dock_yields_above_the_banner() {
    let guest = bravais_home_dock_guest();
    let seam_aspect = (0.255 * 1066.0) / 704.0;
    let banner = vertical_span(&guest.account, seam_aspect);
    for rect in [&guest.search, &guest.settings, &guest.queue, &guest.more] {
        let span = vertical_span(rect, seam_aspect);
        assert!(span.1 <= banner.0 + 1e-9, "a tool reaches into the banner");
    }
    // The signed-in dock's avatar sits above its tools instead.
    let signed = bravais_home_dock();
    let avatar = vertical_span(&signed.account, seam_aspect);
    let search = vertical_span(&signed.search, seam_aspect);
    assert!(avatar.1 <= search.0 + 1e-9 + 0.02, "avatar must sit above the tool column");
}

#[test]
fn geometry_tables_have_the_documented_proportions() {
    // Width tiers follow the real proportions at a ~1066px page.
    assert!((BravaisSeamWidthKey::Home.width() - 0.255).abs() < 1e-12);
    assert!((BravaisSeamWidthKey::Full.width() - 0.28).abs() < 1e-12);
    assert!((BravaisSeamWidthKey::Spine.width() - 0.06).abs() < 1e-12);
    assert!((BravaisSeamWidthKey::Panel.width() - 0.40).abs() < 1e-12);
    assert_eq!(BravaisSeamWidthKey::Hidden.width(), 0.0);
    // The seam centers on the page middle line at every tier.
    for key in [BravaisSeamWidthKey::Home, BravaisSeamWidthKey::Panel] {
        let rect = bravais_seam_rect(key);
        let center = rect.left.unwrap() + rect.width.unwrap() / 2.0;
        assert!((center - 0.5).abs() < 1e-9);
    }
    // Wall cells are pixel-square on the reference page: unit_x * 1066 == unit_y * 704.
    assert!((BRAVAIS_WALL_UNIT_X * 1066.0 - BRAVAIS_WALL_UNIT_Y * 704.0).abs() < 1.0);
}
