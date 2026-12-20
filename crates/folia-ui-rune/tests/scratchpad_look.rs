//! Scratchpad look: fixture verification of the seeded scatter against
//! upstream-computed JSON, plus replication of the invariant scenarios from
//! upstream `test/unit/scratchpad/scratchpadTilt.test.ts`.

use folia_ui_rune::scratchpad_look::*;
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("fixtures/scratchpad_look.json")).expect("fixture json parses")
}

fn style_of(value: &Value) -> ScratchpadDecoStyle {
    match value.as_str().unwrap() {
        "fill" => ScratchpadDecoStyle::Fill,
        "wire" => ScratchpadDecoStyle::Wire,
        "ink" => ScratchpadDecoStyle::Ink,
        "hollow" => ScratchpadDecoStyle::Hollow,
        "image" => ScratchpadDecoStyle::Image,
        other => panic!("unknown style {other}"),
    }
}

fn assert_decos_eq(actual: &[ScratchpadDeco], expected: &Value, ctx: &str) {
    let list = expected.as_array().expect("array");
    assert_eq!(actual.len(), list.len(), "{ctx}: count");
    for (index, (deco, want)) in actual.iter().zip(list.iter()).enumerate() {
        let at = format!("{ctx}[{index}]");
        assert_eq!(deco.x, want["x"].as_f64().unwrap(), "{at}.x");
        assert_eq!(deco.y, want["y"].as_f64().unwrap(), "{at}.y");
        assert_eq!(deco.size, want["size"].as_f64().unwrap(), "{at}.size");
        assert_eq!(deco.rotate, want["rotate"].as_f64().unwrap(), "{at}.rotate");
        assert_eq!(deco.style, style_of(&want["style"]), "{at}.style");
    }
}

#[test]
fn mulberry32_matches_upstream_stream() {
    let fixture = fixtures();
    let mut random = Mulberry32::new(11);
    for (index, want) in fixture["stream11"].as_array().unwrap().iter().enumerate() {
        assert_eq!(random.next(), want.as_f64().unwrap(), "stream11[{index}]");
    }
}

#[test]
fn scatter_band_decos_match_upstream_fixture() {
    let fixture = fixtures();
    let cases: [(&str, f64, &str, &str); 6] = [
        ("history", 1760.0, "full", "history-full-1760"),
        ("notes", 1760.0, "full", "notes-full-1760"),
        ("queue", 1760.0, "full", "queue-full-1760"),
        ("comments", 1760.0, "full", "comments-full-1760"),
        ("history", 1760.0, "row", "history-row-1760"),
        ("notes", 900.0, "full", "notes-full-900"),
    ];
    for (tab, width, variant, key) in cases {
        assert_decos_eq(&scatter_band_decos(tab, width, variant), &fixture["band"][key], key);
    }
}

#[test]
fn scatter_slim_decos_match_upstream_fixture() {
    let fixture = fixtures();
    assert_decos_eq(&scatter_slim_decos("queue"), &fixture["slim"]["queue"], "slim-queue");
    assert_decos_eq(&scatter_slim_decos("notes"), &fixture["slim"]["notes"], "slim-notes");
}

// --- upstream invariant scenarios replicated 1:1 ---

#[test]
fn scatter_is_deterministic_inside_zones_without_overlap() {
    let decos = scatter_band_decos("history", 1760.0, "full");
    assert_eq!(scatter_band_decos("history", 1760.0, "full"), decos);
    assert!(decos.len() > 8);
    for deco in &decos {
        assert!(deco.x >= 742.0, "x {} below heading", deco.x);
        assert!(deco.x + deco.size <= 1760.0 - 220.0, "x+size past tail");
    }
    for a in 0..decos.len() {
        for b in (a + 1)..decos.len() {
            let one = decos[a];
            let other = decos[b];
            let overlap = one.x < other.x + other.size
                && one.x + one.size > other.x
                && one.y < other.y + other.size
                && one.y + one.size > other.y;
            assert!(!overlap, "overlap between {a} and {b}");
        }
    }
    assert!(scatter_slim_decos("queue").iter().all(|deco| deco.x > 500.0));
}

#[test]
fn scatter_keeps_right_of_heading_on_narrow_sheets() {
    for tab in ["notes", "history", "queue"] {
        for width in [695.0, 900.0, 1100.0] {
            assert!(
                scatter_band_decos(tab, width, "full").iter().all(|deco| deco.x >= 742.0),
                "{tab} at {width}: deco left of heading"
            );
        }
    }
}

#[test]
fn tab_shape_assignments() {
    assert_eq!(scratchpad_tab_shape("notes"), Some(ScratchpadShapeKind::Circle));
    assert_eq!(scratchpad_tab_shape("history"), Some(ScratchpadShapeKind::Tri));
    assert_eq!(scratchpad_tab_shape("queue"), Some(ScratchpadShapeKind::Chev));
    assert_eq!(scratchpad_tab_shape("comments"), Some(ScratchpadShapeKind::Bracket));
    assert_eq!(scratchpad_tab_shape("else"), None);
}

#[test]
fn chev_is_two_separate_arrows() {
    let polygons = scratchpad_shape_polygons(ScratchpadShapeKind::Chev, 100.0);
    assert_eq!(polygons.len(), 2);
    assert_eq!(polygons[0].len(), 6);
    // the second arrow is shifted right of the first
    assert!(polygons[1].iter().all(|(x, _)| *x >= polygons[0].iter().map(|(x, _)| *x).fold(0.0, f64::max) - 100.0 * 0.22 - 1e-9));
}

#[test]
fn circle_polygon_and_clip() {
    let polygons = scratchpad_shape_polygons(ScratchpadShapeKind::Circle, 10.0);
    assert_eq!(polygons.len(), 1);
    assert_eq!(polygons[0].len(), 36);
    assert_eq!(scratchpad_shape_clip_path(ScratchpadShapeKind::Circle, 10.0), "circle(50%)");
    let tri_clip = scratchpad_shape_clip_path(ScratchpadShapeKind::Tri, 10.0);
    assert!(tri_clip.starts_with("path('M"), "{tri_clip}");
}

#[test]
fn shape_path_numbers_trim_like_js() {
    // tri at size 10: (5, 0) (10, 10) (0, 10) — integers print without decimals
    assert_eq!(scratchpad_shape_path(ScratchpadShapeKind::Tri, 10.0), "M5 0 L10 10 L0 10 Z");
}

#[test]
fn panel_band_decos_present_for_each_tab() {
    for tab in ["notes", "history", "queue", "comments"] {
        assert_eq!(scratchpad_panel_band_decos(tab).len(), 6, "{tab}");
    }
    assert!(scratchpad_panel_band_decos("else").is_empty());
}

#[test]
fn look_constants_and_rest_ink() {
    assert_eq!(SCRATCHPAD_PAPER, "#f4f0e6");
    assert_eq!(SCRATCHPAD_INK, "#141414");
    assert_eq!(SCRATCHPAD_MARK_FALLBACK, "#c43521");
    assert_eq!(SCRATCHPAD_MARK_WALL_FALLBACK, "#e45a43");
    assert_eq!(scratchpad_rest_ink(true), SCRATCHPAD_INK);
    assert_eq!(scratchpad_rest_ink(false), SCRATCHPAD_PAPER);
    assert_eq!(SCRATCHPAD_TABS, ["notes", "history", "queue", "comments"]);
    assert_eq!(band_height("full"), 120.0);
    assert_eq!(band_height("row"), 72.0);
}
