use folia_mods::{ARTIST_NO_ALIASES_KEPT_MS, FoliumMatchAliasCache, is_near_alias_candidate};
use serde_json::{json, Value};

fn song(ids: &[&str]) -> Value {
    json!({"artists": ids.iter().map(|id| json!({"id": id})).collect::<Vec<_>>()})
}

fn dynamic_song(id: String) -> Value {
    json!({"artists": [{"id": id}]})
}

fn near(duration: Option<bool>, title: bool, artist: bool) -> bool {
    is_near_alias_candidate(duration, title, artist)
}

#[test]
fn match_alias_cache_rules_match_upstream_fixture() {
    let f: Value = serde_json::from_str(include_str!("fixtures/matchaliases-fixture.json")).unwrap();
    for row in f["nearMatrix"].as_array().unwrap() {
        let duration = if row["durationMatched"].is_null() { None } else { Some(row["durationMatched"].as_bool().unwrap()) };
        assert_eq!(
            near(duration, row["titleMatched"].as_bool().unwrap(), row["artistMatched"].as_bool().unwrap()),
            row["out"].as_bool().unwrap(),
            "{row}"
        );
    }

    let mut cache = FoliumMatchAliasCache::default();
    let plan = cache.plan("demo", &[song(&["a"])], 0);
    assert_eq!(plan.missing, vec!["a"]);
    let token = cache.start_pending("demo", "a");
    cache.finish_pending("demo", "a", token, Some(vec!["alias a".into()]), 0);
    let plan = cache.plan("demo", &[song(&["a"])], 0);
    assert_eq!(plan.known, vec![("a".into(), vec!["alias a".into()])]);
    assert!(plan.missing.is_empty());
    assert_eq!(f["first"]["out"]["artists"], json!([["a", ["alias a"]]]));
    assert_eq!(f["cached"]["calls"], json!([["a"]]));
    assert_eq!(f["constants"]["candidates"], json!(10));

    let many = (0..12).map(|index| {
        let id = format!("m{index}");
        let leaked: &'static str = Box::leak(id.into_boxed_str());
        song(&[leaked])
    }).collect::<Vec<_>>();
    let mut cache = FoliumMatchAliasCache::default();
    let plan = cache.plan("demo", &many, 0);
    assert_eq!(plan.missing, (0..10).map(|index| format!("m{index}")).collect::<Vec<_>>());
    assert_eq!(plan.asked_song_indices, (0..10).collect::<Vec<_>>());
    assert_eq!(f["limit"]["calls"][0], json!(["m0","m1","m2","m3","m4","m5","m6","m7","m8","m9"]));

    let mut cache = FoliumMatchAliasCache::default();
    cache.keep("demo", "none", vec![], 0);
    assert_eq!(cache.plan("demo", &[song(&["none"])], 0).missing.len(), 0);
    assert_eq!(cache.plan("demo", &[song(&["none"])], ARTIST_NO_ALIASES_KEPT_MS - 1).missing.len(), 0);
    assert_eq!(cache.plan("demo", &[song(&["none"])], ARTIST_NO_ALIASES_KEPT_MS).missing, vec!["none"]);

    let mut cache = FoliumMatchAliasCache::default();
    let plan = cache.plan("demo", &[song(&["join"])], 0);
    assert_eq!(plan.missing, vec!["join"]);
    let token = cache.start_pending("demo", "join");
    let plan = cache.plan("demo", &[song(&["join"])], 0);
    assert_eq!(plan.joined, vec!["join"]);
    assert!(plan.missing.is_empty());
    cache.finish_pending("demo", "join", token, Some(vec!["joined".into()]), 0);
    assert_eq!(cache.plan("demo", &[song(&["join"])], 0).known, vec![("join".into(), vec!["joined".into()])]);

    let mut cache = FoliumMatchAliasCache::default();
    let token = cache.start_pending("demo", "bad");
    cache.finish_pending("demo", "bad", token, None, 0);
    assert!(cache.plan("demo", &[song(&["bad"])], 0).missing.contains(&"bad".into()));
}
