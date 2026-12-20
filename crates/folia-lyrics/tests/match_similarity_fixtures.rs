use folia_lyrics::{
    ArtistCreditForMatch, ArtistNameForMatch, are_written_alike, is_same_artist_credit, is_same_artist_name,
    normalized_text_similarity, read_artist_name,
};
use serde_json::Value;
use std::collections::HashSet;

fn chars(value: &Value) -> HashSet<char> {
    value.as_array().unwrap().iter().filter_map(|c| c.as_str().and_then(|s| s.chars().next())).collect()
}
fn credit(whole: ArtistNameForMatch) -> ArtistCreditForMatch {
    ArtistCreditForMatch { names: vec![whole.clone()], whole }
}

#[test]
fn match_similarity_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/matchsimilarity-fixture.json")).unwrap();
    let rows = fixture["names"].as_array().unwrap();
    let read = |text: &str| -> ArtistNameForMatch {
        let row = rows
            .iter()
            .find(|row| row["written"].as_str().unwrap() == text)
            .unwrap_or_else(|| panic!("no fixture row for {text}"));
        read_artist_name(row["written"].as_str().unwrap(), row["normalized"].as_str().unwrap())
    };

    for row in fixture["similarity"].as_array().unwrap() {
        assert_eq!(
            normalized_text_similarity(row["a"].as_str().unwrap(), row["b"].as_str().unwrap()),
            row["out"].as_f64().unwrap(),
            "{} / {}",
            row["a"],
            row["b"]
        );
    }
    for row in rows {
        let actual = read(row["written"].as_str().unwrap());
        assert_eq!(actual.key, row["key"].as_str().unwrap(), "{} key", row["written"]);
        assert_eq!(actual.han, chars(&row["han"]), "{} han", row["written"]);
        assert_eq!(actual.has_kana, row["hasKana"].as_bool().unwrap(), "{} kana", row["written"]);
        let expected_characters = if row["characters"].is_null() { None } else { Some(chars(&row["characters"])) };
        assert_eq!(actual.characters, expected_characters, "{} characters", row["written"]);
    }
    for row in fixture["same"].as_array().unwrap() {
        let a = row["a"].as_str().unwrap();
        let b = row["b"].as_str().unwrap();
        let an = read(a);
        let bn = read(b);
        assert_eq!(is_same_artist_name(&an, &bn), row["name"].as_bool().unwrap(), "name {a}/{b}");
        assert_eq!(is_same_artist_credit(&an, &bn), row["credit"].as_bool().unwrap(), "credit {a}/{b}");
    }
    for row in fixture["written"].as_array().unwrap() {
        let a = row["a"].as_str().unwrap();
        let b = row["b"].as_str().unwrap();
        assert_eq!(
            are_written_alike(&credit(read(a)), &credit(read(b))),
            row["out"].as_bool().unwrap(),
            "written {a}/{b}"
        );
    }
}
