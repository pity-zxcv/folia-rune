use folia_lyrics::{
    build_line_render_hints_json, migrate_local_songs_render_hints, migrate_lyric_data_render_hints,
    migrate_lyric_lines_render_hints, migrate_matched_lyrics_carrier_render_hints,
};
use serde_json::Value;

#[test]
fn render_hint_migration_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/rendermigration-fixture.json")).unwrap();
    for row in fixture["hints"].as_array().unwrap() {
        assert_eq!(build_line_render_hints_json(&row["input"]), row["out"], "hint {}", row["input"]);
    }
    assert_eq!(migrate_lyric_lines_render_hints(&fixture["linesInput"]), fixture["lines"], "line migration");
    assert_eq!(migrate_lyric_data_render_hints(&fixture["dataInput"]), fixture["data"], "data migration");
    assert_eq!(migrate_lyric_data_render_hints(&Value::Null), fixture["nullData"], "null migration");
    assert_eq!(migrate_matched_lyrics_carrier_render_hints(&fixture["carrierInput"]), fixture["carrier"], "carrier migration");
    assert_eq!(migrate_local_songs_render_hints(&fixture["songsInput"]), fixture["songs"], "songs migration");
}
