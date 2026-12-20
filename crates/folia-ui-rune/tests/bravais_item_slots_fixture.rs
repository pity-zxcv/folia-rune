//! Fixture comparison — bravaisItemSlots reverse lookup.

use folia_ui_rune::bravais::find_infinite_item_slot;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisItemSlotsFixture.json")).expect("fixture json")
}

#[test]
fn infinite_item_slots_match() {
    let f = fixture();
    let mut checked = 0usize;
    for row in f["rows"].as_array().unwrap() {
        let index = row["index"].as_u64().unwrap() as usize;
        let period_count = row["periodCount"].as_u64().unwrap() as usize;
        let wrap_offset = row["wrapOffset"].as_i64().unwrap();
        let near = (row["near"]["x"].as_f64().unwrap(), row["near"]["y"].as_f64().unwrap());
        let reserved = row["reservedPerBlock"].as_i64().unwrap() as i32;
        let got = find_infinite_item_slot(index, period_count, wrap_offset, near, reserved);
        let ctx = format!("index={index} pc={period_count} near={near:?} res={reserved}");
        match &row["result"] {
            serde_json::Value::Null => assert!(got.is_none(), "{ctx} should be null"),
            want => {
                let Some(slot) = got else { panic!("{ctx} should find a slot") };
                assert_eq!(slot.key, want["key"].as_str().unwrap(), "{ctx} key");
                assert!((slot.x - want["x"].as_f64().unwrap()).abs() < 1e-9, "{ctx} x");
                assert!((slot.y - want["y"].as_f64().unwrap()).abs() < 1e-9, "{ctx} y");
                assert!((slot.center_x - want["centerX"].as_f64().unwrap()).abs() < 1e-9, "{ctx} cx");
                assert_eq!(slot.column, want["column"].as_i64().unwrap() as i32, "{ctx} column");
                assert_eq!(slot.row, want["row"].as_i64().unwrap() as i32, "{ctx} row");
                assert_eq!(slot.slot_index, want["slotIndex"].as_u64().unwrap() as usize, "{ctx} slotIndex");
            }
        }
        checked += 1;
    }
    assert_eq!(checked, 182, "coverage");
}
