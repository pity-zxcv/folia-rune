use folia_lyrics::{decode_lyric_file_bytes, decode_lyric_text, is_encrypted_krc};
use serde_json::Value;

fn bytes(row: &Value) -> Vec<u8> {
    row["bytes"].as_array().unwrap().iter().map(|byte| byte.as_u64().unwrap() as u8).collect()
}

#[test]
fn lyric_file_decoding_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyricdecoding-fixture.json")).unwrap();
    for row in fixture.as_array().unwrap() {
        let bytes = bytes(row);
        assert_eq!(is_encrypted_krc(&bytes), row["isKrc"].as_bool().unwrap(), "{} isKrc", row["name"]);
        assert_eq!(decode_lyric_text(&bytes), row["text"].as_str().unwrap(), "{} text", row["name"]);
        match decode_lyric_file_bytes(&bytes) {
            Ok(text) => assert_eq!(text, row["fileText"].as_str().unwrap(), "{} file", row["name"]),
            Err(error) => assert_eq!(error, row["fileError"].as_str().unwrap(), "{} error", row["name"]),
        }
    }
}
