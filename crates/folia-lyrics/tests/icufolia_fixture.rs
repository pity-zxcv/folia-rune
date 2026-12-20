//! Fixture test for icu-folia segmentation: expected values produced by
//! running upstream `segmenter.ts` under node/jiti with engines built from
//! the same dictionary/HMM/BudouX data the rust port embeds.

use folia_lyrics::segment_with_icu_folia;

#[test]
fn segmentation_matches_upstream() {
    let expected: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/icufolia_expected.json")).unwrap(),
    )
    .unwrap();
    let mut failures = Vec::new();
    for (text, pieces) in &expected {
        let expected_pieces: Vec<String> = pieces.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
        let actual = segment_with_icu_folia(text);
        if actual != expected_pieces {
            failures.push(format!("{text}: upstream {expected_pieces:?} vs rust {actual:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
