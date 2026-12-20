// awlrc/enhanced-lrc fixture comparison, same harness as qrc_krc_fixture.

use std::fs;

#[derive(serde::Deserialize)]
struct Fixture {
    inputs: std::collections::HashMap<String, String>,
    cases: std::collections::HashMap<String, Case>,
}

#[derive(serde::Deserialize)]
struct Case {
    lines: Vec<FixtureLine>,
}

#[derive(serde::Deserialize)]
struct FixtureLine {
    #[serde(rename = "startTime")]
    start_time: f64,
    #[serde(rename = "endTime")]
    end_time: f64,
    #[serde(rename = "fullText")]
    full_text: String,
    translation: Option<String>,
    words: Vec<FixtureWord>,
}

#[derive(serde::Deserialize)]
struct FixtureWord {
    text: String,
    #[serde(rename = "startTime")]
    start_time: f64,
    #[serde(rename = "endTime")]
    end_time: f64,
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn compare(case: &str, expected: &Case, lyrics: &folia_core::Lyrics, failures: &mut Vec<String>) {
    if expected.lines.len() != lyrics.lines.len() {
        failures.push(format!("{case}: line count {} vs upstream {}", lyrics.lines.len(), expected.lines.len()));
        return;
    }
    for (index, (want, got)) in expected.lines.iter().zip(lyrics.lines.iter()).enumerate() {
        if !close(want.start_time, got.start) {
            failures.push(format!("{case} line {index}: start {} vs upstream {}", got.start, want.start_time));
        }
        if !close(want.end_time, got.end) {
            failures.push(format!("{case} line {index}: end {} vs upstream {}", got.end, want.end_time));
        }
        if want.full_text != got.text {
            failures.push(format!("{case} line {index}: text {:?} vs upstream {:?}", got.text, want.full_text));
        }
        let translation = got.translation.clone().unwrap_or_default();
        if want.translation.clone().unwrap_or_default() != translation {
            failures.push(format!("{case} line {index}: translation {translation:?} vs upstream {:?}", want.translation));
        }
        if want.words.len() != got.words.len() {
            failures.push(format!("{case} line {index}: word count {} vs upstream {}", got.words.len(), want.words.len()));
            continue;
        }
        for (wi, (ww, gw)) in want.words.iter().zip(got.words.iter()).enumerate() {
            if ww.text != gw.text {
                failures.push(format!("{case} line {index} word {wi}: text {:?} vs upstream {:?}", gw.text, ww.text));
            }
            if !close(ww.start_time, gw.start) || !close(ww.end_time, gw.end) {
                failures.push(format!("{case} line {index} word {wi}: times {}..{} vs upstream {}..{}", gw.start, gw.end, ww.start_time, ww.end_time));
            }
        }
    }
}

#[test]
fn awlrc_enhanced_match_upstream() {
    let fixture: Fixture = serde_json::from_str(&fs::read_to_string("tests/fixtures/awlrc_enhanced.json").unwrap()).unwrap();
    let inputs = &fixture.inputs;
    let mut failures = Vec::new();
    for (case, content, translation) in [
        ("awlrc-simple", inputs["AWLRC_SIMPLE"].as_str(), ""),
        ("awlrc-padded", inputs["AWLRC_PADDED"].as_str(), ""),
        ("awlrc-with-tags", inputs["AWLRC_WITH_TAGS"].as_str(), ""),
        ("awlrc-translation", inputs["AWLRC_SIMPLE"].as_str(), inputs["LRC_TRANSLATION"].as_str()),
    ] {
        // awlrc is not extension-routed in parse_local_file (the container
        // is); the bare format parser is the worker-path equivalent upstream.
        let lyrics = folia_lyrics::parse_awlrc(content, translation, "");
        compare(case, &fixture.cases[case], &lyrics, &mut failures);
    }
    for (case, content, translation) in [
        ("enhanced-simple", inputs["ENHANCED_SIMPLE"].as_str(), ""),
        ("enhanced-mixed", inputs["ENHANCED_MIXED"].as_str(), ""),
        ("enhanced-translation", inputs["ENHANCED_SIMPLE"].as_str(), inputs["LRC_TRANSLATION"].as_str()),
    ] {
        let lyrics = folia_lyrics::parse_local_file("enhanced-lrc", content, translation);
        compare(case, &fixture.cases[case], &lyrics, &mut failures);
    }
    assert!(failures.is_empty(), "{} divergences:
{}", failures.len(), failures.iter().take(30).cloned().collect::<Vec<_>>().join("
"));
}
