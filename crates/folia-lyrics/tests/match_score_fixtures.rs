use folia_lyrics::{
    MatchAliases, MatchScorePurpose, MatchTarget, calculate_match_score_details, is_same_title_version,
    normalize_lyric_match_text, read_song_title,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn target(value: &Value) -> MatchTarget {
    MatchTarget {
        title: value["title"].as_str().unwrap().to_string(),
        artist: value["artist"].as_str().unwrap().to_string(),
        duration_ms: value["durationMs"].as_f64().unwrap_or(0.0),
        album: value.get("album").and_then(Value::as_str).map(str::to_string),
    }
}
fn aliases(value: &Value) -> Option<MatchAliases> {
    if value.is_null() {
        return None;
    }
    let artists = value["artists"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, names)| {
            (
                id.clone(),
                names.as_array().unwrap().iter().map(|name| name.as_str().unwrap().to_string()).collect::<Vec<_>>(),
            )
        })
        .collect::<HashMap<_, _>>();
    Some(MatchAliases { artists })
}
fn purpose(value: &Value) -> MatchScorePurpose {
    if value.as_str().unwrap() == "lyrics" { MatchScorePurpose::Lyrics } else { MatchScorePurpose::Metadata }
}
fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}
fn set(value: &Value) -> HashSet<String> {
    value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_string()).collect()
}

#[test]
fn match_score_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/matchscore-fixture.json")).unwrap();
    for row in fixture["normalize"].as_array().unwrap() {
        assert_eq!(
            normalize_lyric_match_text(row["text"].as_str().unwrap()),
            row["out"].as_str().unwrap(),
            "normalize {}",
            row["text"]
        );
    }
    for row in fixture["versions"].as_array().unwrap() {
        assert_eq!(
            is_same_title_version(row["a"].as_str().unwrap(), row["b"].as_str().unwrap()),
            row["out"].as_bool().unwrap(),
            "version {} / {}",
            row["a"],
            row["b"]
        );
    }
    for row in fixture["readings"].as_array().unwrap() {
        let actual = read_song_title(row["title"].as_str().unwrap(), row["artist"].as_str().unwrap());
        let expected = &row["reading"];
        assert_eq!(actual.title, expected["title"].as_str().unwrap(), "{} title", row["title"]);
        assert_eq!(
            actual.performer,
            if expected["performer"].is_null() { None } else { Some(set(&expected["performer"])) },
            "{} performer",
            row["title"]
        );
        assert_eq!(
            actual.coverless.as_deref(),
            if expected["coverless"].is_null() { None } else { expected["coverless"].as_str() },
            "{} coverless",
            row["title"]
        );
        assert_eq!(actual.cover_singer, set(&expected["coverSinger"]), "{} coverSinger", row["title"]);
        assert_eq!(actual.cover_original, set(&expected["coverOriginal"]), "{} coverOriginal", row["title"]);
    }

    for row in fixture["rows"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let alias_values = aliases(&row["aliases"]);
        let actual = calculate_match_score_details(
            &target(&row["target"]),
            &row["result"],
            purpose(&row["purpose"]),
            alias_values.as_ref(),
        );
        let expected = &row["out"];
        macro_rules! boolean {
            ($actual:expr,$key:literal) => {
                assert_eq!($actual, expected[$key].as_bool().unwrap(), "{label} {}", $key)
            };
        }
        macro_rules! number {
            ($actual:expr,$key:literal) => {
                assert!(
                    close($actual, expected[$key].as_f64().unwrap()),
                    "{label} {} actual={} expected={}",
                    $key,
                    $actual,
                    expected[$key]
                )
            };
        }
        assert_eq!(actual.score, expected["score"].as_i64().unwrap(), "{label} score");
        number!(actual.title_score, "titleScore");
        number!(actual.artist_score, "artistScore");
        number!(actual.album_score, "albumScore");
        number!(actual.duration_score, "durationScore");
        number!(actual.duration_multiplier, "durationMultiplier");
        number!(actual.title_similarity, "titleSimilarity");
        number!(actual.artist_similarity, "artistSimilarity");
        assert_eq!(
            actual.album_similarity,
            if expected["albumSimilarity"].is_null() { None } else { expected["albumSimilarity"].as_f64() },
            "{label} albumSimilarity"
        );
        boolean!(actual.title_matched, "titleMatched");
        boolean!(actual.artist_matched, "artistMatched");
        assert_eq!(
            actual.album_matched,
            if expected["albumMatched"].is_null() { None } else { expected["albumMatched"].as_bool() },
            "{label} albumMatched"
        );
        boolean!(actual.identity_matched, "identityMatched");
        assert_eq!(
            actual.duration_matched,
            if expected["durationMatched"].is_null() { None } else { expected["durationMatched"].as_bool() },
            "{label} durationMatched"
        );
        boolean!(actual.artist_alias_used, "artistAliasUsed");
        boolean!(actual.title_alias_used, "titleAliasUsed");
        boolean!(actual.cover_timing_matched, "coverTimingMatched");
    }
}
