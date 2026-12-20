use folia_omni::FoliumHeldProviders;
use folia_omni::{OnlineMusicProviderRegistry, ProviderRegistration};
use serde_json::{json, Value};
use std::collections::HashMap;

#[test]
fn held_providers_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/held-providers-fixture.json")).expect("fixture");
    let mut registry=OnlineMusicProviderRegistry::default();let mut held=FoliumHeldProviders::default();
    assert_eq!(json!([held.holder("a").map(|_|Value::Null),held.capability("a","x.demo.cap@1")]),fixture["before"]);
    let token=held.hold(&mut registry,"m","sources",ProviderRegistration::new("a"),HashMap::from([("x.demo.cap@1".into(),json!({"v":1}))])).unwrap();
    assert!(registry.get("a").is_some());
    assert_eq!(json!([true,held.holder("a").map(|h|json!({"modId":h.mod_id,"origin":h.origin})),held.capability("a","x.demo.cap@1"),held.capability("a","missing")]),fixture["held"]);
    let mut errors=Vec::new();
    for (mod_id,origin) in [("other","sources"),("m","omni.providers")] {
        errors.push(held.hold(&mut registry,mod_id,origin,ProviderRegistration::new("a"),HashMap::new()).unwrap_err());
    }
    let btoken=held.hold(&mut registry,"m","sources",ProviderRegistration::new("b"),HashMap::new()).unwrap();
    assert_eq!(json!(registry.get("b").is_some()),fixture["replace"]);
    assert!(held.release(&mut registry,"a",token));
    assert_eq!(json!([registry.get("a").map(|_|Value::Null).unwrap_or(Value::Null),held.holder("a").map(|_|Value::Null)]),fixture["released"]);
    assert!(!held.release(&mut registry,"a",token));
    assert_eq!(json!(registry.get("a").map(|_|Value::Null).unwrap_or(Value::Null)),fixture["releaseTwice"]);
    assert_eq!(json!([held.capability("a","x"),held.capability("a","x")]),fixture["capType"]);
    registry.register(ProviderRegistration::new("netease"));
    errors.push(held.hold(&mut registry,"m","sources",ProviderRegistration::new("netease"),HashMap::new()).unwrap_err());
    registry.unregister("netease");
    assert_eq!(json!(errors),fixture["errors"]);
    assert!(held.release(&mut registry,"b",btoken));
}
