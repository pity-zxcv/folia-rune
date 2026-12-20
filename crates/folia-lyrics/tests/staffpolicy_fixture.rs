//! Fixture test for the staff credit policy pipeline: the expected values
//! were produced by running upstream `staffCredits{,Absorb,Decision,Rewrite}.ts`
//! under node/jiti in folia-major. Cases mirror the generator exactly.

use folia_core::{BackgroundVocal, Line, LyricRuby, LyricSyllable, Word};
use folia_lyrics::{
    AbsorbMode, StaffVerdict, absorb_adjacent_lines, detect_leading_staff_block, rebuild_staff_lines, resolve_staff_decision,
};

fn mk(text: &str, start: f64, end: f64) -> Line {
    Line { text: text.to_owned(), start, end, ..Line::default() }
}

fn case_lines(which: &str) -> (Vec<Line>, Option<&'static str>, Option<&'static str>) {
    match which {
        "c1" => (
            vec![
                mk("Test Song - Test Artist", 0.0, 3.0),
                mk("作词：张三", 0.5, 2.0),
                mk("作曲：李四", 2.0, 3.5),
                mk("#", 3.5, 4.0),
                mk("编曲 Arranger：王五", 4.0, 5.5),
                mk("混音 Engineer：赵六", 5.5, 7.0),
                mk("第一家歌词在这里", 20.0, 24.0),
                mk("第二句歌词", 24.0, 28.0),
            ],
            Some("Test Song"),
            Some("Test Artist"),
        ),
        "c2" => (
            vec![
                mk("作词：张三", 0.0, 1.0),
                mk("作曲：李四", 1.0, 2.0),
                mk("编曲：王五", 2.0, 3.0),
                mk("歌词第一句", 4.0, 8.0),
                mk("歌词第二句", 8.0, 12.0),
            ],
            None,
            None,
        ),
        "c3" => (
            vec![mk("作词：张三", 0.0, 2.0), mk("歌词第一句", 4.0, 8.0), mk("歌词第二句", 8.0, 12.0)],
            None,
            None,
        ),
        "c4" => (
            vec![
                mk("作词：张三", 0.0, 2.0),
                mk("作曲：李四", 2.0, 4.0),
                mk("他说：我爱你", 4.0, 6.0),
                mk("歌词第一句", 8.0, 12.0),
            ],
            None,
            None,
        ),
        "c5" => (
            vec![
                mk("intro哼唱", 0.0, 0.8),
                mk("Produced by Someone", 1.0, 2.0),
                mk("作词：张三", 2.0, 3.0),
                mk("短行", 3.0, 3.5),
                mk("歌词第一句", 10.0, 14.0),
                mk("歌词第二句", 14.0, 18.0),
            ],
            None,
            None,
        ),
        _ => panic!("unknown case"),
    }
}

fn expected() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/staffpolicy_expected.json")).unwrap()).unwrap()
}

fn opt_index(value: &serde_json::Value) -> Option<usize> {
    if value.is_null() { None } else { Some(value.as_u64().unwrap() as usize) }
}

fn indexes(value: &serde_json::Value) -> Vec<usize> {
    value.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect()
}

#[test]
fn detect_absorb_decide_match_upstream() {
    let expected = expected();
    for case in ["c1", "c2", "c3", "c4", "c5"] {
        let (lines, title, artist) = case_lines(case);
        let fixture = &expected[case];

        let detected = detect_leading_staff_block(&lines, title, artist);
        let detected_json = &fixture["detected"];
        if detected_json.is_null() {
            assert!(detected.is_none(), "{case}: upstream detects no block");
            continue;
        }
        let detected = detected.unwrap_or_else(|| panic!("{case}: upstream detects a block"));
        assert_eq!(detected.staff_indexes, indexes(&detected_json["staffIndexes"]), "{case} staff indexes");
        assert_eq!(detected.member_indexes, indexes(&detected_json["memberIndexes"]), "{case} member indexes");
        assert_eq!(detected.first_lyric_index, opt_index(&detected_json["firstLyricIndex"]), "{case} first lyric");
        assert_eq!(detected.header_line_count, detected_json["headerLineCount"].as_u64().unwrap() as usize, "{case} headers");

        let absorbed = absorb_adjacent_lines(&lines, &detected, AbsorbMode::Both, 1.5);
        let absorbed_json = &fixture["absorbed"];
        assert_eq!(absorbed.member_indexes, indexes(&absorbed_json["memberIndexes"]), "{case} absorbed members");
        assert_eq!(absorbed.absorbed_indexes, indexes(&absorbed_json["absorbedIndexes"]), "{case} absorbed indexes");
        assert_eq!(absorbed.first_lyric_index, opt_index(&absorbed_json["firstLyricIndex"]), "{case} absorbed first lyric");

        let decision = resolve_staff_decision(&lines, &absorbed, 1.5);
        let decision_json = &fixture["decision"];
        let verdict = match decision_json["verdict"].as_str().unwrap() {
            "keep" => StaffVerdict::Keep,
            "retime" => StaffVerdict::Retime,
            "hide" => StaffVerdict::Hide,
            other => panic!("unknown verdict {other}"),
        };
        assert_eq!(decision.verdict, verdict, "{case} verdict");
        assert!((decision.window_seconds - decision_json["windowSeconds"].as_f64().unwrap()).abs() < 1e-9, "{case} window");
        assert!((decision.required_seconds - decision_json["requiredSeconds"].as_f64().unwrap()).abs() < 1e-9, "{case} required");

        let rebuilt = rebuild_staff_lines(&lines, &absorbed, &decision, 1.5);
        let rebuilt_json = fixture["rebuilt"].as_array().unwrap();
        assert_eq!(rebuilt.len(), rebuilt_json.len(), "{case} rebuilt line count");
        for (line, json) in rebuilt.iter().zip(rebuilt_json) {
            assert_eq!(line.text, json["t"].as_str().unwrap(), "{case} rebuilt text");
            assert!((line.start - json["s"].as_f64().unwrap()).abs() < 1e-9, "{case} rebuilt start");
            assert!((line.end - json["e"].as_f64().unwrap()).abs() < 1e-9, "{case} rebuilt end");
        }
    }
}

#[test]
fn retime_scales_nested_timings_like_upstream() {
    let expected = expected();
    let rich = Line {
        text: "作词：张三".to_owned(),
        start: 0.0,
        end: 2.0,
        words: vec![Word {
            text: "作词：张三".to_owned(),
            start: 0.0,
            end: 2.0,
            syllables: Some(vec![LyricSyllable {
                text: "a".to_owned(),
                start: 0.5,
                end: 1.5,
                ruby: Some(vec![LyricRuby { text: "r".to_owned(), start: 0.6, end: 0.9 }]),
                ends_with_space: None,
                obscene: None,
                empty_beat: None,
            }]),
        }],
        background_vocals: vec![BackgroundVocal {
            text: "bg".to_owned(),
            start: 0.2,
            end: 1.8,
            words: vec![Word { text: "bg".to_owned(), start: 0.2, end: 1.8, syllables: None }],
            ..BackgroundVocal::default()
        }],
        ..Line::default()
    };
    let lines = vec![rich, mk("l2", 2.0, 4.0), mk("l3", 4.0, 30.0), mk("lyric", 30.0, 34.0)];
    let block = folia_lyrics::StaffCreditBlock {
        staff_indexes: vec![0, 1],
        member_indexes: vec![0, 1],
        first_lyric_index: Some(3),
        header_line_count: 0,
        absorbed_indexes: vec![],
    };
    let decision = folia_lyrics::StaffDecision { verdict: StaffVerdict::Retime, ..Default::default() };
    let rebuilt = rebuild_staff_lines(&lines, &block, &decision, 1.5);
    let fixture = expected["retimeNested"].as_array().unwrap();

    let first = &rebuilt[0];
    let json = &fixture[0];
    assert!((first.start - json["s"].as_f64().unwrap()).abs() < 1e-9);
    assert!((first.end - json["e"].as_f64().unwrap()).abs() < 1e-9);
    let word = &first.words[0];
    let word_json = &json["w"][0];
    assert!((word.start - word_json["s"].as_f64().unwrap()).abs() < 1e-9, "word start scaled");
    let syllable = &word.syllables.as_ref().unwrap()[0];
    let syllable_json = &word_json["sy"][0];
    assert!((syllable.start - syllable_json["s"].as_f64().unwrap()).abs() < 1e-9, "syllable scaled");
    let ruby = &syllable.ruby.as_ref().unwrap()[0];
    let ruby_json = &syllable_json["rb"][0];
    assert!((ruby.start - ruby_json["s"].as_f64().unwrap()).abs() < 1e-9, "ruby scaled");
    let vocal = &first.background_vocals[0];
    let vocal_json = &json["bg"][0];
    assert!((vocal.start - vocal_json["s"].as_f64().unwrap()).abs() < 1e-9, "vocal scaled");
    assert!((rebuilt[1].start - fixture[1]["s"].as_f64().unwrap()).abs() < 1e-9);
}
