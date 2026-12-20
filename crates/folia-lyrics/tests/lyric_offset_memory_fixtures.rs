use folia_lyrics::LyricOffsetMemory;
use serde_json::Value;

#[test]
fn lyric_offset_memory_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyricoffset-fixture.json")).unwrap();
    for (case_index, row) in fixture.as_array().unwrap().iter().enumerate() {
        let initial = row["initial"].as_str();
        let mut memory = LyricOffsetMemory::hydrate(initial);
        for action in row["actions"].as_array().unwrap() {
            match action["op"].as_str().unwrap() {
                "read" => assert_eq!(memory.read(&action["key"]), action["out"].as_f64().unwrap(), "case {case_index} read {}", action["key"]),
                "write" => {
                    memory.write(&action["key"], action["value"].as_f64().unwrap());
                    assert_eq!(memory.persisted(), action["stored"].as_str().unwrap(), "case {case_index} write {}", action["key"]);
                }
                other => panic!("unknown action {other}"),
            }
        }
    }
}
