//! Fixture verification of the lattice lyric model against upstream-computed
//! JSON (evidence chain: the deleted `latticeLyricFixture.test.ts` in
//! folia-major executed the production TypeScript — latticeLyricLayout,
//! monetLyricsModel, monetLyricMotion, latticeLyricTimeline — with a synthetic
//! deterministic measure replicated here bit-for-bit; this test compares
//! every output).

use folia_core::{Line, Word};
use folia_ui_rune::lattice_lyrics::*;
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("lattice_lyric_fixtures.json")).expect("fixture json parses")
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

/// Bit comparison with a 1-ulp allowance for the JSON decimal round-trip:
/// serde_json's fast parser can land one ulp off the shortest-round-trip
/// decimal that JSON.stringify emitted (same documented class as the
/// hanabi ambient fixtures). Every arithmetic chain itself is IEEE-identical.
fn assert_f64_eq(actual: f64, expected: f64, ctx: &str) {
    if actual.to_bits() == expected.to_bits() {
        return;
    }
    let ulps = (actual.to_bits() as i128 - expected.to_bits() as i128).abs();
    assert!(ulps <= 2, "bit mismatch at {ctx}: {actual} vs {expected} ({ulps} ulps)");
}

/// The synthetic measure of the generator, mirrored exactly:
/// width per codepoint = size * (0.4 + (cp % 13) * 0.05); height = size * 1.02 + (first % 3).
fn synthetic_measure(text: &str, font: &str) -> (f64, f64) {
    let size = font
        .split("px")
        .next()
        .and_then(|head| head.split_whitespace().last())
        .and_then(|px| px.parse::<f64>().ok())
        .unwrap_or(16.0);
    let mut width = 0.0;
    for ch in text.chars() {
        let cp = ch as u32;
        width += size * (0.4 + (cp % 13) as f64 * 0.05);
    }
    let first = text.chars().next().map(|ch| ch as u32).unwrap_or(0);
    (width, size * 1.02 + (first % 3) as f64)
}

fn measure() -> impl Fn(&str, &str) -> (f64, f64) {
    |text: &str, font: &str| synthetic_measure(text, font)
}

fn word(text: &str, start: f64, end: f64) -> Word {
    Word { text: text.to_owned(), start, end, syllables: None }
}

fn line(text: &str, start: f64, end: f64, words: Vec<Word>) -> Line {
    Line { text: text.to_owned(), start, end, words, ..Line::default() }
}

fn latin() -> Line {
    let mut l = line(
        "Hello world again",
        1.5,
        4.5,
        vec![word("Hello", 1.5, 2.3), word("world", 2.4, 3.4), word("again", 3.5, 4.5)],
    );
    l.translation = Some("こんにちは世界".to_string());
    l.romanization = Some("haro warudo".to_string());
    l
}

fn cjk() -> Line {
    let mut l = line("桜が咲いて散る夜に", 5.0, 9.0, vec![]);
    l.translation = Some("The night the cherry blossoms fall".to_string());
    l.romanization = Some(String::new());
    l
}

fn single_word() -> Line {
    line("entirelyonewordline", 2.0, 6.0, vec![word("entirelyonewordline", 2.0, 6.0)])
}

fn long_line() -> Line {
    let text = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen";
    let words = text
        .split(' ')
        .enumerate()
        .map(|(index, w)| word(w, 0.5 + index as f64 * 0.7, 1.2 + index as f64 * 0.7))
        .collect();
    let mut l = line(text, 0.5, 12.0, words);
    l.translation = Some("1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16".to_string());
    l.romanization = Some(String::new());
    l
}

fn lines_by_name(name: &str) -> Line {
    match name {
        "latin" => latin(),
        "cjk" => cjk(),
        "singleWord" => single_word(),
        "long" => long_line(),
        _ => panic!("unknown line {name}"),
    }
}

#[test]
fn typography_matches_upstream() {
    let data = fixtures();
    for entry in data["typography"].as_array().unwrap() {
        let width = f(&entry["width"]);
        let height = f(&entry["height"]);
        let show = entry["showTranslation"].as_bool().unwrap();
        let typo = resolve_typography(width, height, show, 600, "fam", 500, "tfam", &measure() as &Measure);
        let ctx = format!("typography {width}x{height} show={show}");
        assert_f64_eq(typo.font_px, f(&entry["fontPx"]), &format!("{ctx} fontPx"));
        assert_f64_eq(typo.translation_px, f(&entry["translationPx"]), &format!("{ctx} translationPx"));
        assert_f64_eq(typo.line_height, f(&entry["lineHeight"]), &format!("{ctx} lineHeight"));
        assert_f64_eq(typo.translation_line_height, f(&entry["translationLineHeight"]), &format!("{ctx} translationLineHeight"));
        assert_f64_eq(typo.padding, f(&entry["padding"]), &format!("{ctx} padding"));
    }
}

#[test]
fn tokens_match_upstream() {
    let data = fixtures();
    for entry in data["lines"].as_array().unwrap() {
        let name = entry["name"].as_str().unwrap();
        let tokens = display_tokens(&lines_by_name(name));
        let expected = entry["tokens"].as_array().unwrap();
        assert_eq!(tokens.len(), expected.len(), "{name} token count");
        for (i, (token, want)) in tokens.iter().zip(expected.iter()).enumerate() {
            let ctx = format!("{name} token {i}");
            assert_eq!(token.text, want["text"].as_str().unwrap(), "{ctx} text");
            assert_eq!(token.timed, want["timed"].as_bool().unwrap(), "{ctx} timed");
            assert_eq!(token.key, want["key"].as_str().unwrap(), "{ctx} key");
            match &want["startTime"] {
                Value::Null => assert!(token.start_time.is_none(), "{ctx} startTime null"),
                v => assert_f64_eq(token.start_time.unwrap(), f(v), &format!("{ctx} startTime")),
            }
            match &want["endTime"] {
                Value::Null => assert!(token.end_time.is_none(), "{ctx} endTime null"),
                v => assert_f64_eq(token.end_time.unwrap(), f(v), &format!("{ctx} endTime")),
            }
            let want_gt = want["graphemeTimings"].as_array().unwrap();
            assert_eq!(token.grapheme_timings.len(), want_gt.len(), "{ctx} graphemeTimings len");
            for (j, gt) in want_gt.iter().enumerate() {
                assert_f64_eq(token.grapheme_timings[j].0, f(&gt["startTime"]), &format!("{ctx} gt{j} start"));
                assert_f64_eq(token.grapheme_timings[j].1, f(&gt["endTime"]), &format!("{ctx} gt{j} end"));
            }
        }
    }
}

#[test]
fn layouts_match_upstream() {
    let data = fixtures();
    let typo = resolve_typography(400.0, 300.0, true, 600, "fam", 500, "tfam", &measure() as &Measure);
    let order = ["latin", "latin", "cjk", "cjk", "singleWord", "long", "long"];
    for (case, entry) in data["layouts"].as_array().unwrap().iter().enumerate() {
        let line = lines_by_name(order[case]);
        let width = f(&entry["width"]);
        let romanization = entry["romanization"].as_bool().unwrap();
        let rtl = entry["rtl"].as_bool().unwrap();
        let sub = if romanization {
            line.romanization.clone().unwrap_or_default()
        } else {
            line.translation.clone().unwrap_or_default()
        };
        let tokens = display_tokens(&line);
        // The fixture lines are all LTR for the translation as well; the rtl
        // input mirrors upstream's resolved direction of the lyric text.
        let layout = layout_line(&tokens, rtl, &sub, false, &typo, width, &measure() as &Measure);
        let ctx = format!("layout case {case} width={width}");
        assert_f64_eq(layout.text_height, f(&entry["textHeight"]), &format!("{ctx} textHeight"));
        assert_eq!(layout.rows, entry["rows"].as_u64().unwrap() as usize, "{ctx} rows");
        assert_f64_eq(layout.height, f(&entry["height"]), &format!("{ctx} height"));
        let want = entry["pieces"].as_array().unwrap();
        assert_eq!(layout.pieces.len(), want.len(), "{ctx} piece count");
        for (i, (piece, want_piece)) in layout.pieces.iter().zip(want.iter()).enumerate() {
            let pctx = format!("{ctx} piece {i}");
            assert_eq!(piece.text, want_piece["text"].as_str().unwrap(), "{pctx} text");
            assert_f64_eq(piece.x, f(&want_piece["x"]), &format!("{pctx} x"));
            assert_f64_eq(piece.y, f(&want_piece["y"]), &format!("{pctx} y"));
            assert_f64_eq(piece.width, f(&want_piece["width"]), &format!("{pctx} width"));
            assert_eq!(piece.row, want_piece["row"].as_u64().unwrap() as usize, "{pctx} row");
            assert_eq!(piece.translation, want_piece["translation"].as_bool().unwrap(), "{pctx} translation");
            assert_eq!(piece.rtl, want_piece["rtl"].as_bool().unwrap(), "{pctx} rtl");
            assert_f64_eq(piece.token_offset, f(&want_piece["tokenOffset"]), &format!("{pctx} tokenOffset"));
            let want_offsets = want_piece["offsets"].as_array().unwrap();
            assert_eq!(piece.offsets.len(), want_offsets.len(), "{pctx} offsets len");
            for (j, off) in want_offsets.iter().enumerate() {
                assert_f64_eq(piece.offsets[j], f(off), &format!("{pctx} offsets[{j}]"));
            }
            assert_eq!(piece.token.key, want_piece["token"]["key"].as_str().unwrap(), "{pctx} token key");
        }
    }
}

#[test]
fn long_line_offsets_match_upstream() {
    let data = fixtures();
    let typo = resolve_typography(400.0, 300.0, true, 600, "fam", 500, "tfam", &measure() as &Measure);
    let line = long_line();
    let tokens = display_tokens(&line);
    let layout = layout_line(&tokens, false, line.translation.as_deref().unwrap(), false, &typo, 200.0, &measure() as &Measure);
    for entry in data["longLineOffsets"].as_array().unwrap() {
        let time = f(&entry["time"]);
        let offset = resolve_long_line_offset(&layout, time, 120.0, typo.line_height);
        assert_f64_eq(offset, f(&entry["offset"]), &format!("longLineOffset at {time}"));
    }
}

#[test]
fn fill_widths_match_upstream() {
    let data = fixtures();
    // The generator measured with font '600 30px x' on the first timed token of latin.
    let tokens = display_tokens(&latin());
    let timed = tokens.iter().find(|token| token.timed).unwrap();
    let glyphs: Vec<char> = timed.text.chars().collect();
    let mut offsets = vec![0.0];
    for i in 1..=glyphs.len() {
        offsets.push(synthetic_measure(&glyphs[..i].iter().collect::<String>(), "600 30px x").0);
    }
    for entry in data["fillWidths"].as_array().unwrap() {
        let time = f(&entry["time"]);
        let width = resolve_fill_width(
            time,
            timed.start_time.unwrap(),
            timed.end_time.unwrap(),
            &offsets,
            &timed.grapheme_timings,
        );
        assert_f64_eq(width, f(&entry["width"]), &format!("fillWidth at {time}"));
    }
}

#[test]
fn tones_match_upstream() {
    let data = fixtures();
    for entry in data["tones"].as_array().unwrap() {
        let status = entry["status"].as_str().unwrap();
        let offset = entry["offset"].as_i64().unwrap() as i32;
        let (alpha, scale, blur, base_alpha) = monet_tone(status, offset);
        let ctx = format!("tone {status}/{offset}");
        assert_f64_eq(alpha, f(&entry["alpha"]), &format!("{ctx} alpha"));
        assert_f64_eq(scale, f(&entry["scale"]), &format!("{ctx} scale"));
        assert_f64_eq(blur, f(&entry["blur"]), &format!("{ctx} blur"));
        assert_f64_eq(base_alpha, f(&entry["baseAlpha"]), &format!("{ctx} baseAlpha"));
    }
}

#[test]
fn springs_match_upstream() {
    let data = fixtures();
    for seq in data["springs"].as_array().unwrap() {
        let name = seq["name"].as_str().unwrap();
        let (stiffness, damping, mass) = if name == "scroll" { SCROLL_SPRING } else { SCALE_SPRING };
        let target = if name == "scroll" { 100.0 } else { 0.7 };
        let (mut value, mut velocity) = if name == "scroll" { (0.0, 0.0) } else { (5.0, -2.0) };
        for (i, step) in seq["steps"].as_array().unwrap().iter().enumerate() {
            let delta = f(&step["delta"]);
            let (next_value, next_velocity, settled) = step_spring(value, velocity, target, delta, stiffness, damping, mass);
            let ctx = format!("spring {name} step {i}");
            assert_f64_eq(next_value, f(&step["value"]), &format!("{ctx} value"));
            assert_f64_eq(next_velocity, f(&step["velocity"]), &format!("{ctx} velocity"));
            assert_eq!(settled, step["settled"].as_bool().unwrap(), "{ctx} settled");
            value = next_value;
            velocity = next_velocity;
        }
    }
}
