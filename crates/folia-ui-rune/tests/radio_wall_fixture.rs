//! Fixture verification of the radio-wall pure model against upstream-computed JSON.

use std::collections::HashMap;

use folia_ui_rune::lattice::{LatticeTile, LatticeTileKind, Section};
use folia_ui_rune::radio_wall::*;
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("radio_wall_fixtures.json")).expect("fixture json parses")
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

fn tile(index: usize, current: Option<usize>, kind: LatticeTileKind) -> LatticeTile {
    LatticeTile {
        id: format!("t{index}"),
        queue_index: index,
        title: format!("Title {index}"),
        artist: format!("Artist {index}"),
        section: match current {
            Some(current) if current == index => Section::Now,
            Some(current) if index < current => Section::Played,
            _ => Section::Upcoming,
        },
        kind,
    }
}

fn tiles(length: usize, current: Option<usize>, collection_at: Option<usize>) -> Vec<LatticeTile> {
    (0..length)
        .map(|index| {
            let kind = if Some(index) == collection_at { LatticeTileKind::Collection } else { LatticeTileKind::Song };
            tile(index, current, kind)
        })
        .collect()
}

fn role_text(role: RadioCardRole) -> &'static str {
    match role {
        RadioCardRole::Played => "played",
        RadioCardRole::Now => "now",
        RadioCardRole::Upcoming => "upcoming",
    }
}

fn compare_cards(actual: &[RadioCard], expected: &Value, context: &str) {
    let expected = expected.as_array().expect("cards array");
    assert_eq!(actual.len(), expected.len(), "{context} len");
    for (index, card) in actual.iter().enumerate() {
        let expected = &expected[index];
        assert_eq!(card.key, expected["key"].as_str().unwrap(), "{context}[{index}] key");
        assert_eq!(card.tile.id, expected["id"].as_str().unwrap(), "{context}[{index}] id");
        assert_eq!(role_text(card.role), expected["role"].as_str().unwrap(), "{context}[{index}] role");
        assert_eq!(card.offset, expected["offset"].as_i64().unwrap() as i32, "{context}[{index}] offset");
    }
}

fn options(value: &Value) -> RadioCardsOptions {
    let mut options = RadioCardsOptions::default();
    if let Some(played) = value.get("played") {
        options.played = played.as_u64().unwrap() as usize;
    }
    if let Some(upcoming) = value.get("upcoming") {
        options.upcoming = upcoming.as_u64().unwrap() as usize;
    }
    if let Some(wrap) = value.get("wrap") {
        options.wrap = wrap.as_bool().unwrap();
    }
    if value.get("prefer").and_then(Value::as_str) == Some("played") {
        options.prefer = RadioPrefer::Played;
    }
    options
}

#[test]
fn build_radio_cards_matches_upstream() {
    let data = fixtures();
    for case in data["cardCases"].as_array().unwrap() {
        let current = if case["current"].is_null() { None } else { Some(case["current"].as_u64().unwrap() as usize) };
        let collection_at = case.get("collectionAt").map(|value| value.as_u64().unwrap() as usize);
        let input = tiles(case["length"].as_u64().unwrap() as usize, current, collection_at);
        let actual = build_radio_cards(&input, options(&case["options"]));
        compare_cards(&actual, &case["cards"], case["name"].as_str().unwrap());
    }
}

fn slim_card(value: &Value) -> RadioCard {
    let role = match value["role"].as_str().unwrap() {
        "played" => RadioCardRole::Played,
        "now" => RadioCardRole::Now,
        _ => RadioCardRole::Upcoming,
    };
    let id = value["id"].as_str().unwrap();
    RadioCard {
        key: value["key"].as_str().unwrap().to_owned(),
        tile: LatticeTile {
            id: id.to_owned(),
            queue_index: 0,
            title: String::new(),
            artist: String::new(),
            section: Section::Upcoming,
            kind: LatticeTileKind::Song,
        },
        role,
        offset: value["offset"].as_i64().unwrap() as i32,
    }
}

fn positions(value: &Value) -> HashMap<String, i32> {
    value
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, value)| (key.clone(), value.as_i64().unwrap() as i32))
        .collect()
}

#[test]
fn place_radio_row_matches_upstream() {
    let data = fixtures();
    for case in data["rowCases"].as_array().unwrap() {
        let cards: Vec<RadioCard> = case["input"].as_array().unwrap().iter().map(slim_card).collect();
        let previous = case["previous"].as_object().map(|previous| RadioRowPlacement {
            anchor: previous["anchor"].as_i64().unwrap() as i32,
            positions: positions(&previous["positions"]),
        });
        let actual = place_radio_row(&cards, previous.as_ref());
        let name = case["name"].as_str().unwrap();
        assert_eq!(actual.anchor, case["output"]["anchor"].as_i64().unwrap() as i32, "{name} anchor");
        assert_eq!(actual.positions, positions(&case["output"]["positions"]), "{name} positions");
    }
}

#[test]
fn redactions_and_ranges_match_upstream() {
    let data = fixtures();
    for case in data["redactions"].as_array().unwrap() {
        let actual = radio_redaction_widths(case["title"].as_str().unwrap(), case["artist"].as_str().unwrap());
        assert_eq!(actual.0, case["output"]["title"].as_i64().unwrap() as i32, "redaction title");
        assert_eq!(actual.1, case["output"]["artist"].as_i64().unwrap() as i32, "redaction artist");
    }
    for case in data["ranges"].as_array().unwrap() {
        let input = tiles(case["length"].as_u64().unwrap() as usize, case["current"].as_u64().map(|v| v as usize), None);
        let actual = radio_browse_range(&input, case["wrap"].as_bool().unwrap());
        assert_eq!(actual.0, case["output"]["min"].as_i64().unwrap() as i32, "range min");
        assert_eq!(actual.1, case["output"]["max"].as_i64().unwrap() as i32, "range max");
    }
}

#[test]
fn browse_cards_match_upstream() {
    let data = fixtures();
    for case in data["browseCases"].as_array().unwrap() {
        let input = tiles(case["length"].as_u64().unwrap() as usize, case["current"].as_u64().map(|v| v as usize), None);
        let actual = build_radio_browse_cards(
            &input,
            case["from"].as_i64().unwrap() as i32,
            case["to"].as_i64().unwrap() as i32,
            case["wrap"].as_bool().unwrap(),
        );
        compare_cards(&actual, &case["cards"], case["name"].as_str().unwrap());
    }
}

fn compare_metrics(actual: RadioMetrics, expected: &Value, context: &str) {
    assert_bits(actual.now_size, f(&expected["nowSize"]), &format!("{context} nowSize"));
    assert_bits(actual.card_size, f(&expected["cardSize"]), &format!("{context} cardSize"));
    assert_bits(actual.gap, f(&expected["gap"]), &format!("{context} gap"));
    assert_bits(actual.center_x, f(&expected["centerX"]), &format!("{context} centerX"));
    assert_bits(actual.center_y, f(&expected["centerY"]), &format!("{context} centerY"));
    assert_bits(actual.width, f(&expected["width"]), &format!("{context} width"));
    assert_bits(actual.radius, f(&expected["radius"]), &format!("{context} radius"));
    assert_bits(actual.side_drop, f(&expected["sideDrop"]), &format!("{context} sideDrop"));
}

fn compare_rect(actual: RadioRect, expected: &Value, context: &str) {
    assert_bits(actual.x, f(&expected["x"]), &format!("{context} x"));
    assert_bits(actual.y, f(&expected["y"]), &format!("{context} y"));
    assert_bits(actual.width, f(&expected["width"]), &format!("{context} width"));
    assert_bits(actual.height, f(&expected["height"]), &format!("{context} height"));
    assert_bits(actual.rotate, f(&expected["rotate"]), &format!("{context} rotate"));
}

#[test]
fn geometry_matches_upstream() {
    let data = fixtures();
    for case in data["geometry"].as_array().unwrap() {
        let width = f(&case["width"]);
        let height = f(&case["height"]);
        let context = format!("{}x{}", width, height);
        let metrics = resolve_radio_metrics(width, height);
        compare_metrics(metrics, &case["metrics"], &context);
        assert_bits(radio_step_px(metrics), f(&case["step"]), &format!("{context} step"));
        let wave = radio_wave_center(metrics);
        assert_bits(wave.0, f(&case["waveCenter"]["x"]), &format!("{context} wave x"));
        assert_bits(wave.1, f(&case["waveCenter"]["y"]), &format!("{context} wave y"));
        assert_bits(radio_station_radius(metrics), f(&case["stationRadius"]), &format!("{context} station radius"));
        for (index, expected) in case["upperRings"].as_array().unwrap().iter().enumerate() {
            assert_bits(radio_upper_rings(metrics)[index], f(expected), &format!("{context} upper {index}"));
        }
        for rect_case in case["rects"].as_array().unwrap() {
            let offset = f(&rect_case["offset"]);
            let rect_context = format!("{context} offset {offset}");
            let rect = radio_card_rect(offset, metrics);
            compare_rect(rect, &rect_case["rect"], &rect_context);
            assert_eq!(radio_card_in_view(rect, metrics), rect_case["inView"].as_bool().unwrap(), "{rect_context} inView");
            assert_bits(radio_station_drop(rect, metrics), f(&rect_case["stationDrop"]), &format!("{rect_context} drop"));
        }
    }
}
