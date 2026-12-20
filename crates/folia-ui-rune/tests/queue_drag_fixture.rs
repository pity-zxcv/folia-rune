//! Fixture verification of `queue_drag_geometry` against the upstream
//! `queueDragGeometry.ts` — captured by executing the upstream module.

use folia_ui_rune::queue_drag_geometry::*;
use serde_json::Value;

#[test]
fn queue_drag_geometry_matches_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("queue_drag_fixture.json")).expect("fixture parses");
    let mut checked = 0usize;
    for case in fixture.as_array().expect("array") {
        match case["fn"].as_str().unwrap() {
            "drop" => {
                let center_y = case["centerY"].as_f64().unwrap_or(f64::NAN);
                let row_count = case["rowCount"].as_u64().unwrap() as usize;
                let got = resolve_drop_index(center_y, QUEUE_ISLAND_ROW_HEIGHT, row_count);
                assert_eq!(got, case["r"].as_u64().unwrap() as usize, "drop {case}");
                checked += 1;
            }
            "shift" => {
                let from = case["from"].as_u64().unwrap() as usize;
                let to = case["to"].as_u64().unwrap() as usize;
                for (index, want) in case["shifts"].as_array().unwrap().iter().enumerate() {
                    let got = queue_row_shift(index, from, to, QUEUE_ISLAND_ROW_HEIGHT);
                    assert_eq!(got, want.as_f64().unwrap(), "shift from {from} to {to} index {index}");
                    checked += 1;
                }
            }
            "scroll" => {
                let pointer_y = case["pointerY"].as_f64().unwrap();
                let want_edge = match case["edge"].as_str() {
                    Some("top") => Some(QueueAutoScrollEdge::Top),
                    Some("bottom") => Some(QueueAutoScrollEdge::Bottom),
                    _ => None,
                };
                assert_eq!(auto_scroll_edge_at(pointer_y, 100.0, 400.0, QUEUE_AUTOSCROLL_EDGE_PX), want_edge, "edge {case}");
                let got_v = auto_scroll_velocity(pointer_y, 100.0, 400.0, QUEUE_AUTOSCROLL_EDGE_PX, QUEUE_AUTOSCROLL_MAX_SPEED);
                let want_v = case["velocity"].as_f64().unwrap();
                assert!((got_v - want_v).abs() < 1e-9, "velocity {case}: {got_v} vs {want_v}");
                checked += 1;
            }
            "suppress" => {
                let mut suppressed = Some(QueueAutoScrollEdge::Top);
                for step in case["chain"].as_array().unwrap() {
                    let pointer_y = step["pointerY"].as_f64().unwrap();
                    let (velocity, next) = resolve_auto_scroll(
                        pointer_y, 100.0, 400.0, suppressed, QUEUE_AUTOSCROLL_EDGE_PX, QUEUE_AUTOSCROLL_MAX_SPEED,
                    );
                    assert!((velocity - step["velocity"].as_f64().unwrap()).abs() < 1e-9, "suppress velocity {step}");
                    let want_next = match step["suppressedEdge"].as_str() {
                        Some("top") => Some(QueueAutoScrollEdge::Top),
                        Some("bottom") => Some(QueueAutoScrollEdge::Bottom),
                        _ => None,
                    };
                    assert_eq!(next, want_next, "suppress edge {step}");
                    suppressed = next;
                    checked += 1;
                }
            }
            "tiny" => {
                let got_v = auto_scroll_velocity(0.0, 100.0, 140.0, QUEUE_AUTOSCROLL_EDGE_PX, QUEUE_AUTOSCROLL_MAX_SPEED);
                assert!((got_v - case["velocity"].as_f64().unwrap()).abs() < 1e-9, "tiny velocity: {got_v}");
                let want_edge = match case["edge"].as_str() {
                    Some("top") => Some(QueueAutoScrollEdge::Top),
                    Some("bottom") => Some(QueueAutoScrollEdge::Bottom),
                    _ => None,
                };
                assert_eq!(auto_scroll_edge_at(105.0, 100.0, 140.0, QUEUE_AUTOSCROLL_EDGE_PX), want_edge, "tiny edge");
                checked += 1;
            }
            other => panic!("unknown case {other}"),
        }
    }
    assert!(checked > 100, "fixture coverage sanity: {checked}");
    println!("queue drag geometry: {checked} assertions match upstream exactly");
}
