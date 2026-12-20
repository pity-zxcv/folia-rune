use folia_lyrics::{
    get_subtitle_overlay_row_count, get_subtitle_overlay_rows, parse_subtitle_overlay_layout,
    subtitle_overlay_layout_from_content_mode, subtitle_overlay_previews_upcoming, with_subtitle_overlay_row,
    with_subtitle_overlay_row_count, with_subtitle_overlay_upcoming_preview,
};
use serde_json::{json, Value};

#[test]
fn subtitle_overlay_layout_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/overlaylayout-fixture.json")).unwrap();
    for row in fixture["parse"].as_array().unwrap() {
        let got = row.get("input").and_then(Value::as_str).and_then(parse_subtitle_overlay_layout);
        assert_eq!(json!(got), row["out"], "parse {:?}", row);
    }
    for row in fixture["flags"].as_array().unwrap() {
        let input = row["input"].as_str().unwrap();
        assert_eq!(subtitle_overlay_previews_upcoming(input), row["previews"].as_bool().unwrap());
        assert_eq!(json!(get_subtitle_overlay_rows(input)), row["rows"]);
        assert_eq!(get_subtitle_overlay_row_count(input) as u64, row["count"].as_u64().unwrap());
        assert_eq!(with_subtitle_overlay_upcoming_preview(input, true), row["withPreviewOn"].as_str().unwrap());
        assert_eq!(with_subtitle_overlay_upcoming_preview(input, false), row["withPreviewOff"].as_str().unwrap());
    }
    for row in fixture["counts"].as_array().unwrap() {
        assert_eq!(
            with_subtitle_overlay_row_count(row["input"].as_str().unwrap(), row["count"].as_u64().unwrap() as usize),
            row["out"].as_str().unwrap(),
            "count {:?}", row,
        );
    }
    for row in fixture["rows"].as_array().unwrap() {
        assert_eq!(
            with_subtitle_overlay_row(
                row["input"].as_str().unwrap(),
                row["index"].as_i64().unwrap() as isize,
                row["source"].as_str().unwrap(),
            ),
            row["out"].as_str().unwrap(),
            "row {:?}", row,
        );
    }
    for row in fixture["contentMode"].as_array().unwrap() {
        assert_eq!(subtitle_overlay_layout_from_content_mode(row["input"].as_str().unwrap()), row["out"].as_str().unwrap());
    }
}
