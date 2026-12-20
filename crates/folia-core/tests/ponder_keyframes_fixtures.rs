use folia_core::{
    PonderKeyframe, PonderTimelineEntry, PonderTimelinePlan, keyframe_index_at, keyframe_settle_at, keyframe_ticks,
    next_keyframe_at, prev_keyframe_at,
};
use serde_json::Value;

fn plan() -> PonderTimelinePlan {
    PonderTimelinePlan {
        total_ms: 5000.0,
        keyframes: vec![
            PonderKeyframe { step_id: "a".into(), at_ms: 1000.0 },
            PonderKeyframe { step_id: "b".into(), at_ms: 2000.0 },
            PonderKeyframe { step_id: "c".into(), at_ms: 3500.0 },
        ],
        entries: vec![
            PonderTimelineEntry { step_kind: "caption".into(), at_ms: 1000.0, duration_ms: 3000.0 },
            PonderTimelineEntry { step_kind: "highlight".into(), at_ms: 1000.0, duration_ms: 300.0 },
            PonderTimelineEntry { step_kind: "pause".into(), at_ms: 1500.0, duration_ms: 200.0 },
            PonderTimelineEntry { step_kind: "focus".into(), at_ms: 1800.0, duration_ms: 900.0 },
            PonderTimelineEntry { step_kind: "caption".into(), at_ms: 2000.0, duration_ms: 2600.0 },
            PonderTimelineEntry { step_kind: "pause".into(), at_ms: 3500.0, duration_ms: 100.0 },
        ],
    }
}

fn pair(row: &Value) -> (f64, f64) {
    (row[0].as_f64().unwrap(), row[1].as_f64().unwrap())
}

#[test]
fn ponder_keyframes_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ponder-keyframes-fixture.json")).unwrap();
    let plan = plan();
    assert_eq!(
        keyframe_ticks(&plan),
        fixture["ticks"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>()
    );
    assert!(keyframe_ticks(&PonderTimelinePlan::default()).is_empty());
    for row in fixture["index"].as_array().unwrap() {
        let (now, expected) = pair(row);
        assert_eq!(keyframe_index_at(&plan, now) as f64, expected);
    }
    for row in fixture["next"].as_array().unwrap() {
        let (now, expected) = pair(row);
        assert_eq!(next_keyframe_at(&plan, now), expected);
    }
    for row in fixture["prev"].as_array().unwrap() {
        let (now, expected) = pair(row);
        assert_eq!(prev_keyframe_at(&plan, now), expected);
    }
    for row in fixture["settle"].as_array().unwrap() {
        let (at, expected) = pair(row);
        assert_eq!(keyframe_settle_at(&plan, at, 520.0), expected);
    }
}
