use folia_lyrics::{
    apply_lyric_word_segmentation_json, build_segmentation_boundaries_json, build_segmentation_export_text_json,
    count_applied_segmentation_lines_json, create_lyric_segmentation_record, get_lyric_line_segmentation_key_json,
    has_word_segmentation_override_json, is_lyric_segmentation_record, is_valid_word_segmentation,
    parse_segmentation_import_json, realign_segments_to_text, segment_lyric_words_json, segment_text_words,
    segments_from_boundaries, word_segmentation_key_json,
};
use serde_json::{json, Value};

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_string()).collect()
}

#[test]
fn lyric_segmentation_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/segmentation-fixture.json")).unwrap();

    for row in fixture["texts"].as_array().unwrap() {
        assert_eq!(json!(segment_text_words(row["text"].as_str().unwrap())), row["segments"], "text {:?}", row["text"]);
    }
    for row in fixture["boundaries"].as_array().unwrap() {
        let input = strings(&row["input"]);
        assert_eq!(json!(segments_from_boundaries(&input)), row["segments"], "boundaries {:?}", input);
        assert_eq!(is_valid_word_segmentation(&input.concat(), Some(&input)), row["validAbc"].as_bool().unwrap());
    }

    let lyric_lines = fixture["lyricSegments"].as_array().unwrap()[0]["line"].clone();
    assert_eq!(get_lyric_line_segmentation_key_json(&lyric_lines), fixture["lineKey"].as_str().unwrap());

    let record = &fixture["record"];
    let lines_map = record["lines"].as_object().unwrap().clone();
    let created = create_lyric_segmentation_record("song", "manual", lines_map);
    assert_eq!(created.version, 1);
    assert_eq!(created.song_key, "song");
    assert_eq!(created.source, "manual");
    assert_eq!(json!(created.lines), record["lines"]);
    assert!(created.updated_at > 0.0);

    for row in fixture["isRecord"].as_array().unwrap() {
        assert_eq!(is_lyric_segmentation_record(&row["input"]), row["out"].as_bool().unwrap(), "record {:?}", row["input"]);
    }

    let lyric = json!({"lines": fixture["lyricSegments"].as_array().unwrap().iter().map(|row| row["line"].clone()).collect::<Vec<_>>()});
    let apply_record = json!({"version":1,"songKey":"s","updatedAt":1,"source":"manual","lines":{"5500|abc def":["abc ","def"],"bad":["x"]}});
    assert_eq!(apply_lyric_word_segmentation_json(&lyric, Some(&apply_record)), fixture["apply"], "apply");
    assert_eq!(count_applied_segmentation_lines_json(&lyric, Some(&apply_record)) as u64, fixture["count"].as_u64().unwrap());
    assert_eq!(json!(build_segmentation_boundaries_json(&lyric)), fixture["boundariesOut"], "boundaries out");
    assert_eq!(build_segmentation_export_text_json(&lyric), fixture["exportText"].as_str().unwrap());

    for row in fixture["importRows"].as_array().unwrap() {
        let out = parse_segmentation_import_json(row["input"].as_str().unwrap(), &lyric);
        match (out, row["out"].get("ok")) {
            (Ok(result), Some(expected)) => {
                assert_eq!(json!(result.lines), expected["lines"], "import lines {:?}", row["input"]);
                assert_eq!(result.applied_count as u64, expected["appliedCount"].as_u64().unwrap());
            }
            (Err(error), None) => {
                assert_eq!(error.message, row["out"]["error"]["message"].as_str().unwrap(), "import error {:?}", row["input"]);
                assert_eq!(error.row.map(|row| row as u64), row["out"]["error"]["row"].as_u64());
            }
            (got, expected) => panic!("import mismatch {:?}: {:?} vs {:?}", row["input"], got.map(|_| "ok"), expected),
        }
    }

    for row in fixture["realign"].as_array().unwrap() {
        let boundaries = strings(&row["boundaries"]);
        let got = realign_segments_to_text(&boundaries, row["text"].as_str().unwrap());
        if row["out"].is_null() { assert_eq!(got, None, "realign {:?}", row); } else { assert_eq!(json!(got.unwrap()), row["out"], "realign {:?}", row); }
    }

    for row in fixture["lyricSegments"].as_array().unwrap() {
        assert_eq!(json!(segment_lyric_words_json(&row["line"])), row["out"], "line segments {:?}", row["line"]);
        assert_eq!(word_segmentation_key_json(&row["line"]), row["key"].as_str().unwrap());
        assert_eq!(has_word_segmentation_override_json(&row["line"]), row["override"].as_bool().unwrap());
    }
}
