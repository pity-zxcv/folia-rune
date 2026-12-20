use folia_omni::{SourceStates, can_source_match_only, knows_whether_source_matches_only, read_remembered_match_only};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn json_state(pairs: &[(&str, &str)]) -> Value {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), json!(value)))
        .collect::<serde_json::Map<String, Value>>()
        .into()
}

#[test]
fn source_states_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/source-states-fixture.json")).unwrap();
    let mut states = SourceStates::default();
    let events = Arc::new(Mutex::new(Vec::<String>::new()));
    let listener_events = events.clone();
    let listener_token = states.subscribe(Box::new(move || {
        let mut events = listener_events.lock().unwrap();
        let len = events.len();
        events.push(format!("heard{len}"));
    }));
    let mut trace = Vec::new();
    macro_rules! snap {
        ($label:literal) => {{
            trace.push(json!({
                "label": $label,
                "states": states.states_json(),
                "netease": states.get("netease").as_str(),
                "unknown": states.get("unknown").as_str(),
                "version": states.version(),
                "owed": states.onboarding_owed(),
                "events": events.lock().unwrap().clone(),
            }));
        }};
    }
    let invalid_pairs = vec![
        ("netease".to_owned(), json!("matching")),
        ("bogus".to_owned(), json!("off")),
        ("qq".to_owned(), json!("disabled")),
        ("zero".to_owned(), json!(0)),
        ("empty".to_owned(), json!("")),
    ];
    snap!("initial");
    states.set(&invalid_pairs, None);
    snap!("mixedInvalidFiltered");
    states.set(&[("netease".to_owned(), json!("matching")), ("qq".to_owned(), json!("disabled"))], None);
    snap!("sameValuesSameOrder");
    states.set(&[("qq".to_owned(), json!("disabled")), ("netease".to_owned(), json!("matching"))], None);
    snap!("sameValuesReordered");
    states.set(&[("netease".to_owned(), json!("enabled"))], Some(true));
    snap!("onboardingTrue");
    states.set(&[("netease".to_owned(), json!("enabled"))], None);
    snap!("metaOmittedPreservesOwed");
    states.set(&[], Some(false));
    snap!("onboardingFalse");
    states.hold_until_arrive();
    snap!("holdOnce");
    states.hold_until_arrive();
    snap!("holdTwice");
    states.unsubscribe(listener_token);
    states.set(&[("netease".to_owned(), json!("disabled"))], None);
    snap!("afterUnsubscribe");
    assert_eq!(json!(trace), fixture["trace"]);

    let lyrics_declaration = json!({
        "checksAvailability": false,
        "lyrics": { "access": "anonymous", "crossSource": { "linesOnly": false } },
    });
    let songs_declaration = json!({
        "checksAvailability": false,
        "songs": { "access": "anonymous", "metadataMatch": true },
    });
    let account_declaration = json!({
        "checksAvailability": false,
        "lyrics": { "access": "account", "crossSource": { "linesOnly": false } },
    });
    let remembered = read_remembered_match_only(None);
    let matching = json!({
        "declaredLyrics": can_source_match_only("declaredLyrics", Some(&lyrics_declaration), Some(&remembered), None),
        "declaredSongs": can_source_match_only("declaredSongs", Some(&songs_declaration), Some(&remembered), None),
        "declaredAccount": can_source_match_only("declaredAccount", Some(&account_declaration), Some(&remembered), None),
        "hostAnon": can_source_match_only("hostAnon", None, Some(&remembered), Some((true, false, false))),
        "hostMeta": can_source_match_only("hostMeta", None, Some(&remembered), Some((true, true, true))),
        "hostAccount": can_source_match_only("hostAccount", None, Some(&remembered), Some((true, false, true))),
        "unknownSource": can_source_match_only("unknownSource", None, Some(&remembered), None),
    });
    assert_eq!(matching, fixture["matching"]);
    let known = json!({
        "declaredLyrics": knows_whether_source_matches_only("declaredLyrics", true, Some(&remembered), false),
        "hostAnon": knows_whether_source_matches_only("hostAnon", false, Some(&remembered), true),
        "unknown": knows_whether_source_matches_only("unknownSource", false, Some(&remembered), false),
    });
    assert_eq!(known, fixture["known"]);
    assert_eq!(json_state(&[]), json!({}));
}
