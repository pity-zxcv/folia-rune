//! Lyric line rules regression fixtures, verified against upstream
//! lyricLineRules.ts running under node/jiti. linerules_expected.json holds
//! the exact upstream hit matrices, mid-song edges and applyLyricLineRules output.

use folia_core::{Line, Lyrics};
use folia_lyrics::{LineRule, RuleShape, apply_line_rules, compile_rule, compile_rules};

fn expected() -> serde_json::Value {
    let content =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/linerules_expected.json")).unwrap();
    serde_json::from_str(&content).unwrap()
}

fn rule(shape: RuleShape, text: &str, colon: bool) -> LineRule {
    LineRule { id: "r".into(), on: true, shape, text: text.into(), colon: colon.then_some(true), edges_only: None }
}

#[test]
fn hit_matrix_matches_upstream() {
    let expected = expected();
    let lines: Vec<&str> = expected["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
    let cases: &[(&str, LineRule)] = &[
        ("starts_plain", rule(RuleShape::Starts, "op", false)),
        ("starts_colon", rule(RuleShape::Starts, "op", true)),
        ("whole", rule(RuleShape::Whole, "full line", false)),
        ("ends", rule(RuleShape::Ends, "tail", false)),
        ("contains", rule(RuleShape::Contains, "mid", false)),
        ("preset_copyright", rule(RuleShape::Preset, "copyright", false)),
        ("written_regex", rule(RuleShape::Written, "^(?=.*[：:（）()])(?=.*(?:词|曲|制作|发行)).*$", false)),
        ("fullwidth", rule(RuleShape::Starts, "ＯＰ", false)),
    ];
    for (name, rule) in cases {
        let compiled = compile_rule(rule).expect("rule compiles");
        let upstream = expected["hits"][name].as_array().unwrap();
        for (line, want) in lines.iter().zip(upstream) {
            let seen = if rule.shape == RuleShape::Written {
                compiled.find(line).ok().flatten().is_some()
            } else {
                // Non-written rules test the width-folded line.
                compiled.find(&folia_lyrics::fold_width(line)).ok().flatten().is_some()
            };
            assert_eq!(seen, want.as_bool().unwrap(), "{name} on {line:?}");
        }
    }
}

#[test]
fn apply_rebuilds_interludes_like_upstream() {
    let song = Lyrics {
        lines: vec![
            Line { text: "OP：credit line".into(), start: 0.0, end: 2.0, ..Line::default() },
            Line { text: "first real line".into(), start: 2.0, end: 6.0, ..Line::default() },
            Line { text: "second real line".into(), start: 30.0, end: 34.0, ..Line::default() },
            Line { text: "third real line".into(), start: 60.0, end: 64.0, ..Line::default() },
        ],
        ..Lyrics::default()
    };
    let mut credit_rule = rule(RuleShape::Starts, "op", true);
    credit_rule.id = "x".into();
    let compiled = compile_rules(&[credit_rule]);
    let applied = apply_line_rules(&song, &compiled);
    let expected = expected();
    let upstream = expected["applied"].as_array().unwrap();
    assert_eq!(applied.lines.len(), upstream.len(), "line count");
    for (line, want) in applied.lines.iter().zip(upstream) {
        assert_eq!(line.text, want["text"].as_str().unwrap(), "text");
        assert!((line.start - want["start"].as_f64().unwrap()).abs() < 1e-9, "start of {}", line.text);
        assert!((line.end - want["end"].as_f64().unwrap()).abs() < 1e-9, "end of {}", line.text);
    }
}

#[test]
fn mid_song_edges_match_upstream() {
    let expected = expected();
    for total in [4usize, 10, 20, 40] {
        let upstream = expected["mid"][total.to_string()].as_array().unwrap();
        for (index, want) in upstream.iter().enumerate() {
            assert_eq!(folia_lyrics::is_mid_song_line(index, total), want.as_bool().unwrap(), "mid {index}/{total}");
        }
    }
}
