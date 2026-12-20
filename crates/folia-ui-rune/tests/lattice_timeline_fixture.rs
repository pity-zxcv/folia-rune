//! Fixture verification of the lattice timeline machine (latticeLyricTimeline
//! + buildMonetVisibleLineEntries + the runtime resolvers) against upstream
//! output captured by executing the production TypeScript.

use folia_core::{Line, Word};
use folia_ui_rune::lattice_lyrics::*;
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("lattice_timeline_fixtures.json")).expect("fixture json parses")
}

fn lines(json: &Value) -> Vec<Line> {
    json["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| Line {
            text: line["text"].as_str().expect("text").to_owned(),
            start: line["start"].as_f64().expect("start"),
            end: line["end"].as_f64().expect("end"),
            words: line["words"]
                .as_array()
                .expect("words")
                .iter()
                .map(|w| Word {
                    text: w["text"].as_str().expect("wtext").to_owned(),
                    start: w["start"].as_f64().expect("wstart"),
                    end: w["end"].as_f64().expect("wend"),
                    syllables: None,
                })
                .collect(),
            ..Line::default()
        })
        .collect()
}

#[test]
fn timeline_entries_match_upstream() {
    let json = fixtures();
    let lines = lines(&json);
    let canonical = json["canonical"].as_array().expect("canonical");
    let mut timeline = LatticeTimeline::new(&lines);
    let mut mismatches = 0;
    for probe in canonical {
        let time = probe["time"].as_f64().expect("time");
        let got = timeline.entries_at(&lines, time);
        let want = probe["entries"].as_array().expect("entries");
        if got.len() != want.len() {
            mismatches += 1;
            eprintln!("time {time}: count {} vs {}", got.len(), want.len());
            continue;
        }
        for (g, w) in got.iter().zip(want.iter()) {
            let wkey = w["key"].as_str().expect("key");
            if g.key != wkey
                || g.index != w["index"].as_u64().expect("index") as usize
                || g.offset != w["offset"].as_i64().expect("offset") as i32
                || g.status != w["status"].as_str().expect("status")
            {
                mismatches += 1;
                eprintln!(
                    "time {time}: entry {:?} vs want key={wkey} index={} offset={} status={}",
                    (g.key.clone(), g.index, g.offset, g.status),
                    w["index"], w["offset"], w["status"]
                );
            }
        }
    }
    assert_eq!(mismatches, 0, "{mismatches} timeline mismatches");
}

/// The caching machine itself: entries must be identical (same vec, not
/// recomputed) within a boundary span, and change exactly at boundaries —
/// verified here by repeating every probe twice and requiring equal output.
#[test]
fn timeline_stamp_caching_stable() {
    let json = fixtures();
    let lines = lines(&json);
    let canonical = json["canonical"].as_array().expect("canonical");
    let mut timeline = LatticeTimeline::new(&lines);
    let mut first_pass: Vec<Vec<(String, usize, i32, &str)>> = Vec::new();
    for probe in canonical {
        let time = probe["time"].as_f64().expect("time");
        first_pass.push(
            timeline
                .entries_at(&lines, time)
                .iter()
                .map(|e| (e.key.clone(), e.index, e.offset, e.status))
                .collect(),
        );
    }
    // Second sweep over the same ascending times must reproduce the first
    // exactly — the stamp machine rebuilds deterministically.
    for (probe, want) in canonical.iter().zip(first_pass.iter()) {
        let time = probe["time"].as_f64().expect("time");
        let got: Vec<(String, usize, i32, &str)> = timeline
            .entries_at(&lines, time)
            .iter()
            .map(|e| (e.key.clone(), e.index, e.offset, e.status))
            .collect();
        assert_eq!(&got, want, "time {time} second pass diverged");
    }
}
