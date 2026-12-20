use folia_lyrics::{asks_before_own_word_timing, first_lyric_source_asked, settles_on_own_word_timing};
use serde_json::Value;

fn lines_only(source: &str) -> bool { source == "spotify" }
fn offered_anonymous(source: &str) -> bool { source != "spotify" }
fn offered_signed_in(_source: &str) -> bool { true }

fn settle(preferred: &str, signed_in: bool, word: bool, keep: bool, prefers: bool, own: Option<&str>, ids: &[&str]) -> bool {
    settles_on_own_word_timing(
        own,
        prefers,
        word,
        keep,
        Some(preferred),
        ids,
        lines_only,
        if signed_in { offered_signed_in } else { offered_anonymous },
    )
}

#[test]
fn own_word_timing_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ownwordtiming-fixture.json")).unwrap();
    let ids = fixture["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect::<Vec<_>>();

    for (preferred, signed_in, section) in [
        ("appleMusic", false, "anonymous"),
        ("kugou", false, "anonymous"),
        ("qq", false, "anonymous"),
        ("spotify", false, "anonymous"),
        ("appleMusic", true, "spotifySignedIn"),
        ("spotify", true, "spotifySignedIn"),
    ] {
        let Some(expected) = fixture[section].get(preferred) else { continue };
        let offered = if signed_in { offered_signed_in } else { offered_anonymous };
        assert_eq!(
            first_lyric_source_asked(Some(preferred), Some("appleMusic"), &ids, offered),
            expected["first"].as_str().unwrap(),
            "{section}/{preferred} first"
        );
        let offered = if signed_in { offered_signed_in } else { offered_anonymous };
        assert_eq!(
            asks_before_own_word_timing(Some("appleMusic"), Some(preferred), &ids, lines_only, offered),
            expected["asks"].as_bool().unwrap(),
            "{section}/{preferred} asks"
        );
        assert_eq!(
            settle(preferred, signed_in, true, true, true, Some("appleMusic"), &ids),
            expected["settles"].as_bool().unwrap(),
            "{section}/{preferred} settles"
        );
    }

    for row in fixture["matrix"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let (word, keep, prefers, own) = match label {
            "keepOff" => (true, false, true, Some("appleMusic")),
            "lineLevel" => (false, true, true, Some("appleMusic")),
            "prefersOff" => (true, true, false, Some("appleMusic")),
            _ => (true, true, true, None),
        };
        assert_eq!(settle("appleMusic", false, word, keep, prefers, own, &ids), row["out"].as_bool().unwrap(), "{label}");
    }
}
