use folia_mods::{localize_ponder_target, ponder_text_namespace};
use serde_json::{json, Value};

#[test]
fn ponder_text_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/pondertext-fixture.json")).expect("fixture");
    assert_eq!(ponder_text_namespace("mod:target"), fixture["namespace"]);
    let target = json!({
        "titleKey":"标题 {{mod}}",
        "summaryKey":{"zh-CN":"摘要","en":"Summary"},
        "scenes":[
            {"id":"s","titleKey":{"zh-CN":"场景","en":"Scene"},"action":{"type":"click","labelKey":"开始"},"anchors":{"panel":{"role":"surface","labelKey":"面板"},"point":{"role":"point","labelKey":{"zh-CN":"点"}}},"steps":[{"kind":"caption","textKey":"说明"},{"kind":"wait","ms":5}]},
            {"id":"empty","titleKey":"next"}
        ]
    });
    let languages: Vec<&str> = fixture["languages"].as_array().expect("languages").iter().filter_map(Value::as_str).collect();
    let actual = localize_ponder_target(&target, "ns:test", &languages).expect("localize");
    assert_eq!(actual, fixture["localized"]["ok"]);
    let first = localize_ponder_target(&json!({"titleKey":5,"scenes":[]}), "ns:test", &languages).expect_err("error");
    assert_eq!(first, fixture["errors"][0]["error"]);
    let second = localize_ponder_target(&json!({"titleKey":"x","scenes":[{"titleKey":{"bad":1}}]}), "ns:test", &languages).expect_err("error");
    assert_eq!(second, fixture["errors"][1]["error"]);
}
