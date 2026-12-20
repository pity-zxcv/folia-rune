//! Fixture verification of explore-wall lot layout against upstream-computed JSON.

use folia_ui_rune::explore_layout::*;
use folia_ui_rune::lattice_wall::{Bounds, Instance, Metrics, Rect, Slot};
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("explore_layout_fixtures.json")).expect("fixture json parses")
}

fn f(value: &Value) -> f64 {
    if let Some(bits) = value.get("$f64bits") {
        return f64::from_bits(bits.as_str().unwrap().parse::<u64>().unwrap());
    }
    value.as_f64().expect("number")
}

fn assert_bits(actual: f64, expected: f64, context: &str) {
    assert_eq!(actual.to_bits(), expected.to_bits(), "bit mismatch at {context}: {actual} vs {expected}");
}

fn slot(value: &Value) -> Slot {
    Slot {
        x: value["x"].as_i64().unwrap() as i32,
        y: value["y"].as_i64().unwrap() as i32,
        cols: value["cols"].as_i64().unwrap() as i32,
        rows: value["rows"].as_i64().unwrap() as i32,
    }
}

fn compare_slot(actual: Slot, expected: &Value, context: &str) {
    assert_eq!(actual, slot(expected), "{context}");
}

fn kind(value: &str) -> WallEntryKind {
    match value {
        "album" => WallEntryKind::Album,
        "playlist" => WallEntryKind::Playlist,
        "mix" => WallEntryKind::Mix,
        "artist" => WallEntryKind::Artist,
        "song" => WallEntryKind::Song,
        _ => unreachable!("fixture kind"),
    }
}

fn sections(value: &Value) -> Vec<WallSection> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|section| WallSection {
            key: section["key"].as_str().unwrap().to_owned(),
            heading: section["heading"].as_str().unwrap().to_owned(),
            entries: section["entries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| WallSectionEntry {
                    index: entry["index"].as_u64().unwrap() as usize,
                    kind: kind(entry["kind"].as_str().unwrap()),
                })
                .collect(),
        })
        .collect()
}

fn compare_sections(actual: &[WallSection], expected: &Value, context: &str) {
    let expected = sections(expected);
    assert_eq!(actual, expected.as_slice(), "{context}");
}

fn compare_lots(actual: &[Lot], expected: &Value, context: &str) {
    let expected = expected.as_array().unwrap();
    assert_eq!(actual.len(), expected.len(), "{context} lot len");
    for (index, lot) in actual.iter().enumerate() {
        let expected = &expected[index];
        let item = format!("{context} lot {index}");
        assert_eq!(lot.section, expected["section"].as_u64().unwrap() as usize, "{item} section");
        assert_eq!(lot.part, expected["part"].as_u64().unwrap() as usize, "{item} part");
        assert_eq!(lot.parts, expected["parts"].as_u64().unwrap() as usize, "{item} parts");
        let tiles: Vec<usize> = expected["tiles"].as_array().unwrap().iter().map(|tile| tile.as_u64().unwrap() as usize).collect();
        assert_eq!(lot.tiles, tiles, "{item} tiles");
        let seats: Vec<Slot> = expected["seats"].as_array().unwrap().iter().map(slot).collect();
        assert_eq!(lot.seats, seats, "{item} seats");
        compare_slot(lot.heading, &expected["heading"], &format!("{item} heading"));
        assert_eq!(lot.mirrors, expected["mirrors"].as_u64().unwrap() as u32, "{item} mirrors");
    }
}

#[test]
fn mirrors_lots_strip_and_plane_indices_match_upstream() {
    let data = fixtures();
    for case in data["mirrorsCases"].as_array().unwrap() {
        assert_eq!(
            mirrors_of(case["key"].as_str().unwrap(), case["part"].as_u64().unwrap() as usize),
            case["output"].as_u64().unwrap() as u32,
            "mirrorsOf",
        );
    }
    for case in data["lotCases"].as_array().unwrap() {
        let count = case["count"].as_u64().unwrap() as usize;
        let mirrors = case["mirrors"].as_u64().unwrap() as u32;
        let context = format!("cutLot {count}/{mirrors}");
        let (heading, seats) = cut_lot(count, mirrors);
        compare_slot(heading, &case["output"]["heading"], &format!("{context} heading"));
        let expected_seats: Vec<Slot> = case["output"]["seats"].as_array().unwrap().iter().map(slot).collect();
        assert_eq!(seats, expected_seats, "{context} seats");
        for (seat, expected) in case["grown"].as_array().unwrap().iter().enumerate() {
            let grown_seat = if seat == count { count + 20 } else { seat };
            let actual: Vec<Slot> = cut_grown_lot(count, mirrors, grown_seat);
            let expected: Vec<Slot> = expected.as_array().unwrap().iter().map(slot).collect();
            assert_eq!(actual, expected, "cutGrownLot {count}/{mirrors}/{grown_seat}");
        }
    }
    for case in data["stripCases"].as_array().unwrap() {
        compare_lots(&build_strip(&sections(&case["input"])), &case["lots"], "buildStrip");
    }
    for case in data["strideCases"].as_array().unwrap() {
        assert_eq!(stride_of(case["count"].as_u64().unwrap() as usize), case["stride"].as_i64().unwrap() as i32, "strideOf");
    }
    for case in data["lotIndexCases"].as_array().unwrap() {
        assert_eq!(
            lot_index_at(
                case["column"].as_i64().unwrap() as i32,
                case["row"].as_i64().unwrap() as i32,
                case["lotCount"].as_u64().unwrap() as usize,
            ),
            case["output"].as_u64().unwrap() as usize,
            "lotIndexAt",
        );
    }
}

fn bounds(value: &Value) -> Bounds {
    Bounds { left: f(&value["left"]), right: f(&value["right"]), top: f(&value["top"]), bottom: f(&value["bottom"]) }
}

fn instance(value: &Value) -> Instance {
    Instance {
        instance_id: value["instanceId"].as_str().unwrap().to_owned(),
        queue_index: value["queueIndex"].as_u64().unwrap() as usize,
        cell_slot: value["cellSlot"].as_u64().unwrap() as usize,
        repeat_x: value["repeatX"].as_i64().unwrap() as i32,
        repeat_y: value["repeatY"].as_i64().unwrap() as i32,
        x: f(&value["x"]),
        y: f(&value["y"]),
        width: f(&value["width"]),
        height: f(&value["height"]),
    }
}

fn compare_rect(actual: Rect, expected: &Value, context: &str) {
    assert_bits(actual.x, f(&expected["x"]), &format!("{context} x"));
    assert_bits(actual.y, f(&expected["y"]), &format!("{context} y"));
    assert_bits(actual.width, f(&expected["width"]), &format!("{context} width"));
    assert_bits(actual.height, f(&expected["height"]), &format!("{context} height"));
}

fn compare_instance(actual: &Instance, expected: &Value, context: &str) {
    assert_eq!(actual.instance_id, expected["instanceId"].as_str().unwrap(), "{context} id");
    assert_eq!(actual.queue_index, expected["queueIndex"].as_u64().unwrap() as usize, "{context} queue");
    assert_eq!(actual.cell_slot, expected["cellSlot"].as_u64().unwrap() as usize, "{context} cell");
    assert_eq!(actual.repeat_x, expected["repeatX"].as_i64().unwrap() as i32, "{context} repeatX");
    assert_eq!(actual.repeat_y, expected["repeatY"].as_i64().unwrap() as i32, "{context} repeatY");
    compare_rect(Rect { x: actual.x, y: actual.y, width: actual.width, height: actual.height }, expected, context);
}

fn compare_near(actual: ExploreNear, expected: &Value, context: &str) {
    let posters = expected["posters"].as_array().unwrap();
    assert_eq!(actual.posters.len(), posters.len(), "{context} poster len");
    for (index, poster) in actual.posters.iter().enumerate() {
        compare_instance(poster, &posters[index], &format!("{context} poster {index}"));
    }
    let headings = expected["headings"].as_array().unwrap();
    assert_eq!(actual.headings.len(), headings.len(), "{context} heading len");
    for (index, heading) in actual.headings.iter().enumerate() {
        let expected = &headings[index];
        let item = format!("{context} heading {index}");
        assert_eq!(heading.instance_id, expected["instanceId"].as_str().unwrap(), "{item} id");
        assert_eq!(heading.section, expected["section"].as_u64().unwrap() as usize, "{item} section");
        assert_eq!(heading.part, expected["part"].as_u64().unwrap() as usize, "{item} part");
        assert_eq!(heading.parts, expected["parts"].as_u64().unwrap() as usize, "{item} parts");
        compare_rect(Rect { x: heading.x, y: heading.y, width: heading.width, height: heading.height }, expected, &item);
    }
}

#[test]
fn explore_layout_methods_match_upstream() {
    let data = fixtures();
    for case in data["layoutCases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let metrics = Metrics { cell_size: f(&case["metrics"]["cellSize"]), gap: f(&case["metrics"]["gap"]) };
        let layout = create_explore_layout(&sections(&case["input"]), metrics);
        compare_sections(&layout.sections, &case["sections"], &format!("{name} sections"));
        assert_bits(layout.lot_size.0, f(&case["lotSize"]["width"]), &format!("{name} lot width"));
        assert_bits(layout.lot_size.1, f(&case["lotSize"]["height"]), &format!("{name} lot height"));

        for near_case in case["nearCases"].as_array().unwrap() {
            let actual = layout.near(bounds(&near_case["bounds"]), f(&near_case["overscan"]));
            compare_near(actual, &near_case["output"], &format!("{name} near"));
        }
        for nearest_case in case["nearestCases"].as_array().unwrap() {
            let point = (f(&nearest_case["point"]["x"]), f(&nearest_case["point"]["y"]));
            let actual = layout.nearest(nearest_case["queueIndex"].as_u64().unwrap() as usize, point);
            if nearest_case["output"].is_null() {
                assert!(actual.is_none(), "{name} nearest null");
            } else {
                compare_instance(&actual.expect("nearest instance"), &nearest_case["output"], &format!("{name} nearest"));
            }
        }
        for grown_case in case["grownCases"].as_array().unwrap() {
            let active = instance(&grown_case["active"]);
            let actual = layout.grown(&active);
            let expected = grown_case["output"].as_array().unwrap();
            assert_eq!(actual.len(), expected.len(), "{name} grown len");
            for (index, (key, actual_rect)) in actual.iter().enumerate() {
                assert_eq!(key, expected[index]["key"].as_str().unwrap(), "{name} grown key");
                compare_rect(*actual_rect, &expected[index]["rect"], &format!("{name} grown {index}"));
            }
        }
        for step_case in case["stepCases"].as_array().unwrap() {
            let active = instance(&step_case["active"]);
            let actual = layout.step_candidates(&active);
            let expected = step_case["output"].as_array().unwrap();
            assert_eq!(actual.len(), expected.len(), "{name} step len");
            for (index, candidate) in actual.iter().enumerate() {
                compare_instance(candidate, &expected[index], &format!("{name} step {index}"));
            }
        }
        for section_case in case["sectionAtCases"].as_array().unwrap() {
            let point = (f(&section_case["point"]["x"]), f(&section_case["point"]["y"]));
            let actual = layout.section_at(point);
            if section_case["output"].is_null() {
                assert!(actual.is_none(), "{name} sectionAt null");
            } else {
                assert_eq!(actual, Some(section_case["output"].as_u64().unwrap() as usize), "{name} sectionAt");
            }
        }
        for start_case in case["sectionStartCases"].as_array().unwrap() {
            let point = (f(&start_case["point"]["x"]), f(&start_case["point"]["y"]));
            let actual = layout.section_start(start_case["section"].as_u64().unwrap() as usize, point);
            if start_case["output"].is_null() {
                assert!(actual.is_none(), "{name} sectionStart null");
            } else {
                let actual = actual.expect("section start");
                assert_bits(actual.0, f(&start_case["output"]["x"]), &format!("{name} start x"));
                assert_bits(actual.1, f(&start_case["output"]["y"]), &format!("{name} start y"));
            }
        }
    }
}
