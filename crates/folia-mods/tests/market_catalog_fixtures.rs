use serde_json::Value;

#[test]
fn market_catalog_normalization_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/market-catalog-fixture.json")).unwrap();
    let origin = fixture["origin"].as_str().unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let actual = folia_mods::normalize_catalog(&case["raw"], origin)
            .map(|catalog| serde_json::to_value(catalog).unwrap())
            .unwrap_or(Value::Null);
        assert_eq!(
            actual,
            case["expected"],
            "case {}\nactual:\n{}\nexpected:\n{}",
            case["name"].as_str().unwrap(),
            serde_json::to_string_pretty(&actual).unwrap(),
            serde_json::to_string_pretty(&case["expected"]).unwrap()
        );
    }

    for case in fixture["helpers"]["githubRepository"].as_array().unwrap() {
        assert_eq!(
            folia_mods::github_repository_of(case["input"].as_str().unwrap()).map_or(Value::Null, Value::String),
            case["expected"],
            "githubRepository {:?}",
            case["input"]
        );
    }
    for case in fixture["helpers"]["issuesUrl"].as_array().unwrap() {
        assert_eq!(
            folia_mods::market_issues_url_of(case["input"].as_str()).map_or(Value::Null, Value::String),
            case["expected"],
            "issuesUrl {:?}",
            case["input"]
        );
    }
    for case in fixture["helpers"]["feedbackUrl"].as_array().unwrap() {
        assert_eq!(
            folia_mods::feedback_url_of(&case["input"]).map_or(Value::Null, Value::String),
            case["expected"],
            "feedbackUrl {:?}",
            case["input"]
        );
    }
}
