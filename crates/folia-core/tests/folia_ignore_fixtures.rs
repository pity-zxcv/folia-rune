use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/folia-ignore-fixture.json")).unwrap()
}

#[test]
fn folia_ignore_matcher_matches_upstream_fixture() {
    let fixture = fixture();
    let contents = "\u{feff}# comment\n*.log\nbuild/\n/rooted.txt\n!keep.log\n**/temp?\ndocs/**/*.md\n\\#literal.txt\n\\!literal.txt\n";
    let matcher = folia_core::create_folia_ignore_matcher(contents, "");
    assert_eq!(matcher.rule_count(), fixture["ruleCount"].as_u64().unwrap() as usize);
    for row in fixture["decisions"].as_array().unwrap() {
        let path = row["path"].as_str().unwrap();
        let directory = row["directory"].as_bool().unwrap();
        let expected_decision = row["decision"].as_bool();
        assert_eq!(matcher.decision(path, directory), expected_decision, "decision {path}");
        assert_eq!(matcher.is_ignored(path, directory), row["ignored"].as_bool().unwrap(), "ignored {path}");
    }

    let base = folia_core::create_folia_ignore_matcher("*.log\n", "root/sub");
    assert_eq!(base.rule_count(), fixture["baseRuleCount"].as_u64().unwrap() as usize);
    for row in fixture["base"].as_array().unwrap() {
        let path = row["path"].as_str().unwrap();
        assert_eq!(base.decision(path, false), row["decision"].as_bool(), "base decision {path}");
        assert_eq!(base.is_ignored(path, false), row["ignored"].as_bool().unwrap(), "base ignored {path}");
    }

    let first = folia_core::create_folia_ignore_matcher("*.tmp\n", "");
    let second = folia_core::create_folia_ignore_matcher("!restore.tmp\n", "");
    for row in fixture["layered"].as_array().unwrap() {
        let path = row["path"].as_str().unwrap();
        assert_eq!(folia_core::is_ignored_by_folia_matchers(&[&first, &second], path, false), row["ignored"].as_bool().unwrap(), "layered {path}");
    }

    for row in fixture["normalization"].as_array().unwrap() {
        let path = row["path"].as_str().unwrap();
        assert_eq!(matcher.decision(path, false), row["decision"].as_bool(), "normalization {path}");
    }
}
