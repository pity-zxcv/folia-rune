use folia_omni::without_credentials;
use serde_json::{Value, json};

#[test]
fn raw_response_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/raw-response-fixture.json")).unwrap();
    let mut deep = json!({});
    for depth in 0..70 {
        deep = json!({"next": {"depth": depth + 1}, "tail": deep});
    }
    // The fixture builds the deep chain by mutation rather than nesting `tail`; reproduce that exact chain.
    let mut chain = json!({});
    for depth in (0..70).rev() {
        chain = json!({"depth": depth + 1, "next": chain["next"].clone()});
    }
    drop(deep);
    let mut deep_input = json!({});
    let mut at = &mut deep_input;
    for depth in 0..70 {
        at["next"] = json!({"depth": depth + 1});
        at = at.get_mut("next").unwrap();
    }
    let input = json!({
        "cookie": "secret", "Cookie": "secret", "accessToken": "secret", "csrf_token": "secret", "password": "x", "passwd": "x", "secret": "x", "credential": "x", "customSecret": "x",
        "ok": true, "nil": null, "text": "hello", "integer": 1, "decimal": 1.5,
        "arr": [null, null, null, {"token": "drop", "keep": 2}],
        "nested": {"TOKEN": "drop", "valid": [{"password": "drop", "keep": "yes"}]},
        "deep": deep_input,
    });
    let plain = without_credentials(&input, &[]);
    assert_eq!(plain["ok"], fixture["plain"]["ok"]);
    assert_eq!(plain["arr"], fixture["plain"]["arr"]);
    assert_eq!(plain["nested"], fixture["plain"]["nested"]);
    assert_eq!(plain["deep"], fixture["plain"]["deep"]);
    assert!(plain.get("cookie").is_none());
    assert!(plain.get("accessToken").is_none());
    assert!(plain.get("passwd").is_none());
    assert!(plain.get("customSecret").is_none());
    let platform = without_credentials(
        &json!({"keep":1,"platformKey":"drop","PLATFORMKEY2":"drop2"}),
        &["platformKey", "platformkey2"],
    );
    assert_eq!(platform, fixture["platform"]);
    assert_eq!(without_credentials(&json!(false), &[]), fixture["primitive"]["bool"]);
    assert_eq!(without_credentials(&json!(null), &[]), fixture["primitive"]["nil"]);
    let array = without_credentials(&json!([null, null, {"cookie":"x", "keep":1}]), &[]);
    assert_eq!(array, fixture["arrayRoot"]);
}
