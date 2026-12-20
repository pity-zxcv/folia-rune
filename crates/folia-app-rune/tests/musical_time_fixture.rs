//! musicalTime.ts fixture comparison — every pure function of the tempo/grid
//! arithmetic against upstream TypeScript executing in node, at 1e-9.

use folia_player::automix::musical_time::{
    Grid, TempoRelation, align_entry, bar_grid, quantise_to_music, settled_bpm, snap_to_grid, tempo_match,
};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/musical_time.json")).expect("fixture json")
}

fn opt(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn close(a: f64, b: f64, label: &str) {
    assert!((a - b).abs() < 1e-9, "{label}: rust {a} vs upstream {b}");
}

fn relation_name(relation: TempoRelation) -> &'static str {
    match relation {
        TempoRelation::Locked => "locked",
        TempoRelation::Near => "near",
        TempoRelation::Stretchable => "stretchable",
        TempoRelation::Drifting => "drifting",
        TempoRelation::Far => "far",
        TempoRelation::Unknown => "unknown",
    }
}

#[test]
fn tempo_match_zero_diff() {
    let fixture = fixture();
    for case in fixture["tempoMatch"].as_array().unwrap() {
        let input = &case["in"];
        let result = tempo_match(opt(&input[0]), opt(&input[1]));
        let expected = &case["out"];
        assert_eq!(
            relation_name(result.relation),
            expected["relation"].as_str().unwrap(),
            "relation for {input}"
        );
        close(result.stretch, expected["stretch"].as_f64().unwrap(), "stretch");
        close(result.ratio, expected["ratio"].as_f64().unwrap(), "ratio");
    }
}

#[test]
fn settled_bpm_zero_diff() {
    let fixture = fixture();
    for case in fixture["settledBpm"].as_array().unwrap() {
        let input = &case["in"];
        let result = settled_bpm(opt(&input[0]), opt(&input[1]));
        match (result, opt(&case["out"])) {
            (Some(got), Some(want)) => close(got, want, "settled"),
            (None, None) => {}
            (got, want) => panic!("settled presence mismatch for {input}: rust {got:?} vs upstream {want:?}"),
        }
    }
}

#[test]
fn quantise_zero_diff() {
    let fixture = fixture();
    for case in fixture["quantise"].as_array().unwrap() {
        let input = &case["in"];
        let result = quantise_to_music(input[0].as_f64().unwrap(), opt(&input[1]), input[2].as_f64().unwrap());
        close(result, case["out"].as_f64().unwrap(), &format!("quantise {input}"));
    }
}

#[test]
fn bar_grid_zero_diff() {
    let fixture = fixture();
    for case in fixture["barGrid"].as_array().unwrap() {
        let input = &case["in"];
        // Upstream's default parameter: null beats-per-bar means BEATS_PER_BAR.
        let beats = opt(&input[2]).unwrap_or(4.0);
        let result = bar_grid(opt(&input[0]), opt(&input[1]), beats);
        match (result, &case["out"]) {
            (Some(got), out) if out.is_object() => {
                close(got.offset, out["offset"].as_f64().unwrap(), "grid offset");
                close(got.period, out["period"].as_f64().unwrap(), "grid period");
            }
            (None, out) if out.is_null() => {}
            (got, want) => panic!("grid presence mismatch for {input}: rust {got:?} vs upstream {want}"),
        }
    }
}

fn grid_of(v: &Value) -> Option<Grid> {
    if v.is_null() {
        return None;
    }
    Some(Grid { offset: v["offset"].as_f64().unwrap(), period: v["period"].as_f64().unwrap() })
}

#[test]
fn snap_zero_diff() {
    let fixture = fixture();
    for case in fixture["snap"].as_array().unwrap() {
        let input = &case["in"];
        let result = snap_to_grid(input[0].as_f64().unwrap(), grid_of(&input[1]), input[2].as_f64().unwrap());
        close(result, case["out"].as_f64().unwrap(), &format!("snap {input}"));
    }
}

#[test]
fn align_zero_diff() {
    let fixture = fixture();
    for case in fixture["align"].as_array().unwrap() {
        let input = &case["in"];
        let result = align_entry(input[0].as_f64().unwrap(), grid_of(&input[1]), opt(&input[2]));
        close(result, case["out"].as_f64().unwrap(), &format!("align {input}"));
    }
}

#[test]
fn length_scales_exact() {
    let fixture = fixture();
    let scales = &fixture["lengthScale"];
    for (name, relation) in [
        ("locked", TempoRelation::Locked),
        ("near", TempoRelation::Near),
        ("stretchable", TempoRelation::Stretchable),
        ("drifting", TempoRelation::Drifting),
        ("far", TempoRelation::Far),
        ("unknown", TempoRelation::Unknown),
    ] {
        close(relation.length_scale(), scales[name].as_f64().unwrap(), name);
    }
}
