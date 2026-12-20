use folia_core::{
    RemoteLyricLayout, default_remote_lyric_layout, parse_remote_lyric_layout, read_remote_lyric_layout,
    serialize_remote_lyric_layout, with_remote_lyric_pairs, with_remote_lyric_row,
};
use serde_json::Value;

fn custom() -> RemoteLyricLayout {
    RemoteLyricLayout {
        pairs: 2,
        rows: ["translation".into(), "none".into(), "romanization".into(), "original".into()],
    }
}

#[test]
fn remote_lyric_layout_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/remote-lyric-layout-fixture.json")).unwrap();
    assert_eq!(
        serialize_remote_lyric_layout(&default_remote_lyric_layout()),
        fixture["serializedDefault"].as_str().unwrap()
    );
    assert_eq!(serialize_remote_lyric_layout(&custom()), fixture["serializedCustom"].as_str().unwrap());
    for row in fixture["parsed"].as_array().unwrap() {
        let input = &row[0];
        let actual = parse_remote_lyric_layout(input);
        if row[1].is_null() {
            assert_eq!(actual, None);
        } else {
            assert_eq!(serde_json::to_value(actual.unwrap()).unwrap(), row[1]);
        }
    }
    for row in fixture["read"].as_array().unwrap() {
        assert_eq!(serde_json::to_value(read_remote_lyric_layout(&row[0])).unwrap(), row[1]);
    }
    assert_eq!(with_remote_lyric_pairs(&custom(), 2), custom());
    assert_eq!(serde_json::to_value(with_remote_lyric_pairs(&custom(), 1)).unwrap(), fixture["pairsChanged"]);
    assert_eq!(with_remote_lyric_row(&custom(), 0, "translation"), custom());
    assert_eq!(serde_json::to_value(with_remote_lyric_row(&custom(), 0, "original")).unwrap(), fixture["rowMain"]);
    assert_eq!(serde_json::to_value(with_remote_lyric_row(&custom(), 1, "romanization")).unwrap(), fixture["rowSub"]);
}
