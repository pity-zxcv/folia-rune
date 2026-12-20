// QRC/KRC/YRC fixture comparison: upstream parserCore.ts executed in node
// captured these outputs; the rust tagged-format parsers must match them
// field by field. Fixture: fixtures/qrc_krc.json.

use std::fs;

#[derive(serde::Deserialize)]
struct Fixture {
    inputs: std::collections::HashMap<String, String>,
    cases: std::collections::HashMap<String, Case>,
}

#[derive(serde::Deserialize)]
struct Case {
    #[serde(rename = "wordByWord")]
    word_by_word: Option<bool>,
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
    romanization: Option<String>,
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
        let romanization = got.romanization.clone().unwrap_or_default();
        if want.romanization.clone().unwrap_or_default() != romanization {
            failures.push(format!("{case} line {index}: romanization {romanization:?} vs upstream {:?}", want.romanization));
        }
        if want.words.len() != got.words.len() {
            failures.push(format!("{case} line {index}: word count {} vs upstream {}", got.words.len(), want.words.len()));
            continue;
        }
        for (wi, (ww, gw)) in want.words.iter().zip(got.words.iter()).enumerate() {
            if ww.text != gw.text {
                failures.push(format!("{case} line {index} word {wi}: text {:?} vs upstream {:?}", gw.text, ww.text));
            }
            if !close(ww.start_time, gw.start) {
                failures.push(format!("{case} line {index} word {wi}: start {} vs upstream {}", gw.start, ww.start_time));
            }
            if !close(ww.end_time, gw.end) {
                failures.push(format!("{case} line {index} word {wi}: end {} vs upstream {}", gw.end, ww.end_time));
            }
        }
    }
}

#[test]
fn qrc_krc_yrc_match_upstream() {
    let fixture: Fixture = serde_json::from_str(&fs::read_to_string("tests/fixtures/qrc_krc.json").unwrap()).unwrap();
    let inputs = &fixture.inputs;
    let mut failures = Vec::new();
    let mut run = |case: &str, format: &str, content: &str, translation: &str| {
        let expected = &fixture.cases[case];
        let lyrics = folia_lyrics::parse_local_file(format, content, translation);
        compare(case, expected, &lyrics, &mut failures);
    };
    run("qrc-simple", "qrc", &inputs["QRC_SIMPLE"], "");
    run("qrc-tags-first", "qrc", &inputs["QRC_TAGS_FIRST"], "");
    run("qrc-plain-line", "qrc", &inputs["QRC_PLAIN_LINE"], "");
    run("qrc-unsorted", "qrc", &inputs["QRC_UNSORTED"], "");
    run("qrc-three-param", "qrc", &inputs["QRC_THREE_PARAM"], "");
    run("qrc-malformed", "qrc", &inputs["QRC_MALFORMED"], "");
    run("qrc-translation-qrc", "qrc", &inputs["QRC_SIMPLE"], &inputs["QRC_TRANSLATION_QRC"]);
    run("qrc-translation-lrc", "qrc", &inputs["QRC_SIMPLE"], &inputs["QRC_TRANSLATION_LRC"]);
    run("krc-simple", "krc", &inputs["KRC_SIMPLE"], "");
    run("krc-plain", "krc", &inputs["KRC_PLAIN"], "");
    run("krc-language", "krc", &inputs["KRC_LANGUAGE"], "");
    run("krc-unsorted", "krc", &inputs["KRC_UNSORTED"], "");
    run("yrc-simple", "yrc", &inputs["YRC_SIMPLE"], "");
    assert!(failures.is_empty(), "{} divergences:
{}", failures.len(), failures.iter().take(30).cloned().collect::<Vec<_>>().join("
"));
}
