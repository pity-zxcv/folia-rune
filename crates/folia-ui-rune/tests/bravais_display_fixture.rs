//! Fixture comparison — bravaisDisplay: the layer-to-slot projection.

use folia_ui_rune::bravais::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisDisplayFixture.json")).expect("fixture json")
}

fn make_display(count: usize, period_count: usize, look: BravaisWallLook) -> BravaisDisplay {
    let keys = (0..count).map(|i| format!("item-{i}")).collect();
    create_bravais_display(keys, false, period_count, Some("0,0,0".to_string()), look)
}

const SOLID_LOOK: BravaisWallLook = BravaisWallLook { look: WallLook::Solid, windows_per_block: 3 };
const PARTIAL_LOOK: BravaisWallLook = BravaisWallLook { look: WallLook::Partial, windows_per_block: 3 };

#[test]
fn wrap_offsets_match() {
    for row in fixture()["wrapOffsets"].as_array().unwrap() {
        let got = resolve_wrap_offset(
            row["key"].as_str(),
            row["count"].as_u64().unwrap() as usize,
            row["res"].as_u64().unwrap() as usize,
        );
        assert_eq!(got, row["result"].as_u64().unwrap() as usize, "wrap {row}");
    }
}

fn parse_key(key: &str) -> (i32, i32, usize) {
    folia_ui_rune::wall_fixed::parse_wall_slot_key(key).unwrap()
}

#[test]
fn slot_faces_match() {
    let f = fixture();
    for (section, look) in [("solid", SOLID_LOOK), ("partial", PARTIAL_LOOK)] {
        let display = make_display(30, 0, look);
        for row in f["slotFaces"][section].as_array().unwrap() {
            let (column, row_i, slot_index) = parse_key(row["key"].as_str().unwrap());
            let index = resolve_slot_item_index(&display, column, row_i, slot_index);
            let got_key = index.map(|i| display.item_keys[i].clone());
            let ctx = format!("{section} {}", row["key"]);
            assert_eq!(got_key.as_deref(), row["itemKey"].as_str(), "{ctx} itemKey");
            let (_, kind) = resolve_slot_face(&display, column, row_i, slot_index);
            let want_kind = row["face"].as_str().unwrap();
            let got_kind = match kind {
                TileKind::Content => "content",
                TileKind::Wall => "wall",
                TileKind::Window => "window",
                TileKind::Heading => "heading",
            };
            assert_eq!(got_kind, want_kind, "{ctx} kind");
            assert_eq!(
                resolve_slot_face_key(&display, column, row_i, slot_index).as_deref(),
                row["faceKey"].as_str(),
                "{ctx} faceKey"
            );
        }
    }
    // paged: period count 100 > 30 items — unloaded positions are wall
    let display = make_display(30, 100, SOLID_LOOK);
    for row in f["slotFaces"]["paged"].as_array().unwrap() {
        let (column, row_i, slot_index) = parse_key(row["key"].as_str().unwrap());
        let index = resolve_slot_item_index(&display, column, row_i, slot_index);
        let got_key = index.map(|i| display.item_keys[i].clone());
        assert_eq!(got_key.as_deref(), row["itemKey"].as_str(), "paged {} itemKey", row["key"]);
    }
}

#[test]
fn hidden_keys_read_as_wall() {
    let mut display = make_display(30, 0, SOLID_LOOK);
    display.hidden_keys = vec!["item-0".to_string(), "item-5".to_string()];
    for row in fixture()["hiddenFaces"].as_array().unwrap() {
        let (column, row_i, slot_index) = parse_key(row["key"].as_str().unwrap());
        let index = resolve_slot_item_index(&display, column, row_i, slot_index);
        let got_key = index.map(|i| display.item_keys[i].clone());
        assert_eq!(got_key.as_deref(), row["itemKey"].as_str(), "hidden {}", row["key"]);
    }
}

#[test]
fn tile_transitions_match() {
    for row in fixture()["transitions"].as_array().unwrap() {
        let step = row["step"].as_object().map(|s| BravaisFlipStep {
            token: s["token"].as_u64().unwrap() as u32,
            to: s["to"].as_str().map(|v| v.to_string()),
            delay: s["delay"].as_f64().unwrap(),
            direction: s["direction"].as_i64().unwrap() as i32,
            wave_in_delay: None,
        });
        let got = resolve_tile_transition(
            row["shown"].as_str(),
            row["target"].as_str(),
            step.as_ref(),
            row["reduced"].as_bool().unwrap(),
        );
        let want = row["result"].as_str().unwrap();
        let got_str = match got {
            TileTransition::None => "none",
            TileTransition::Flip => "flip",
            TileTransition::Fade => "fade",
            TileTransition::Swap => "swap",
        };
        assert_eq!(got_str, want, "transition {row}");
    }
}

#[test]
fn near_lookups_match() {
    let display = make_display(30, 0, SOLID_LOOK);
    for row in fixture()["nearLookups"].as_array().unwrap() {
        let got = find_item_slot_near(
            &display,
            row["itemKey"].as_str().unwrap(),
            (row["point"]["x"].as_f64().unwrap(), row["point"]["y"].as_f64().unwrap()),
            row["radius"].as_i64().unwrap() as i32,
        );
        assert_eq!(got.map(|slot| slot.key).as_deref(), row["result"].as_str(), "near {row}");
    }
}
