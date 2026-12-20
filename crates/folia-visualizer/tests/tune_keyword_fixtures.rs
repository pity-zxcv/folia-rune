#![cfg(feature = "style-tune")]

use folia_core::{Line, Theme, WordColor};
use folia_visualizer::styles::tune::keywords::{
    build_word_color_ranges, contrast, keyword_tones, prepare_word_color_matchers, readable,
};
use folia_visualizer::styles::tune::lyrics::{Banner, prepare_lyrics, PixelFont};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/tune-keyword-fixtures.json")).unwrap()
}

fn nums(value: &Value) -> Vec<f64> {
    value.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
}

fn assert_rgb(actual: [f64; 3], expected: &Value, label: &str) {
    let expected = nums(expected);
    for index in 0..3 {
        assert!((actual[index] - expected[index]).abs() < 1e-9, "{label}[{index}]: {} vs {}", actual[index], expected[index]);
    }
}

fn line(text: &str, start: f64) -> Line {
    Line { words: Vec::new(), start, end: start + 3.0, text: text.into(), ..Line::default() }
}

fn word_colors() -> Vec<WordColor> {
    [
        ("爱你", "#0000ff"),
        ("love", "#ff0000"),
        ("lovely really", "#00aa44"),
        ("重叠", "#aaaaaa"),
        ("naïve", "#123456"),
    ]
    .into_iter()
    .map(|(word, color)| WordColor { word: word.into(), color: color.into() })
    .collect()
}

#[test]
fn tune_readable_matches_upstream_fixture() {
    for case in fixture()["readableCases"].as_array().unwrap() {
        let color = nums(&case["color"]);
        let paper = nums(&case["paper"]);
        let color = [color[0], color[1], color[2]];
        let paper = [paper[0], paper[1], paper[2]];
        let out = readable(color, paper);
        assert_rgb(out, &case["out"], "readable");
        let expected_contrast = case["contrast"].as_f64().unwrap();
        assert!((contrast(out, paper) - expected_contrast).abs() < 1e-9, "contrast {} vs {}", contrast(out, paper), expected_contrast);
    }
}

#[test]
fn tune_keyword_tones_match_upstream_fixture() {
    let lines = vec![
        line("我爱你 love me lovely LOVE!", 0.0),
        line("星と愛 really Love, ascii_2 naïve", 4.0),
        line("重叠重叠 love love", 8.0),
    ];
    let font = PixelFont::new(&[70, 80, 88, 49, 2, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    let prepared = prepare_lyrics(&lines, &font);
    let mut theme = Theme::DAYLIGHT.clone();
    theme.word_colors = word_colors();

    for case in fixture()["toneCases"].as_array().unwrap() {
        let enabled = case["name"].as_str().unwrap() != "off";
        let (paper, ink) = match case["name"].as_str().unwrap() {
            "night" => ([0.06, 0.08, 0.09], [0.87, 0.87, 0.87]),
            _ => ([1.0, 1.0, 1.0], [0.07, 0.07, 0.07]),
        };
        let mut tones = keyword_tones(&theme, &lines, paper, ink, enabled);
        assert_eq!(tones.key, case["key"].as_str().unwrap(), "{} key", case["name"]);
        assert_eq!(tones.ink, case["ink"].as_u64().unwrap() as u32, "{} ink", case["name"]);
        for banner_case in case["banners"].as_array().unwrap() {
            let index = banner_case["index"].as_u64().unwrap() as usize;
            let item = &prepared[index];
            let banner = Banner { prepared: item.clone(), spawn: 0.0, y: 0, lane: 0, exit: 0.0 };
            let actual = tones.of(&banner);
            if banner_case["colors"].is_null() {
                assert!(actual.is_none(), "{} banner {index} should be ink-only", case["name"]);
            } else {
                let expected: Vec<u32> = banner_case["colors"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
                assert_eq!(actual.unwrap(), expected, "{} banner {index}", case["name"]);
            }
        }
    }
}

#[test]
fn tune_keyword_matchers_and_ranges_match_upstream_fixture() {
    for case in fixture()["matcherCases"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        let colors: Vec<WordColor> = match text {
            "İ İstanbul love" => vec![
                WordColor { word: "i".into(), color: "#111111".into() },
                WordColor { word: "İ".into(), color: "#222222".into() },
            ],
            "ab cd abcd" => vec![
                WordColor { word: "ab".into(), color: "#111111".into() },
                WordColor { word: "abcd".into(), color: "#222222".into() },
                WordColor { word: "cd".into(), color: "#333333".into() },
            ],
            _ => word_colors(),
        };
        let mut theme = Theme::DAYLIGHT.clone();
        theme.word_colors = colors;
        let matchers = prepare_word_color_matchers(&theme, true);
        let expected_matchers = case["matchers"].as_array().unwrap();
        assert_eq!(matchers.len(), expected_matchers.len(), "matcher count for {text}");
        for (actual, expected) in matchers.iter().zip(expected_matchers) {
            assert_eq!(actual.color, expected["color"].as_str().unwrap());
            assert_eq!(actual.priority, expected["priority"].as_u64().unwrap() as usize);
            let cjk: Vec<_> = expected["cjkPhrases"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
            let english: Vec<_> = expected["englishWords"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
            assert_eq!(actual.cjk_phrases, cjk);
            assert_eq!(actual.english_words, english);
        }
        let ranges = build_word_color_ranges(text, &matchers);
        let expected_ranges = case["ranges"].as_array().unwrap();
        assert_eq!(ranges.len(), expected_ranges.len(), "range count for {text}");
        for (actual, expected) in ranges.iter().zip(expected_ranges) {
            assert_eq!(actual.start, expected["startOffset"].as_u64().unwrap() as usize);
            assert_eq!(actual.end, expected["endOffset"].as_u64().unwrap() as usize);
            assert_eq!(actual.color, expected["color"].as_str().unwrap());
            assert_eq!(actual.priority, expected["priority"].as_u64().unwrap() as usize);
        }
    }
}
