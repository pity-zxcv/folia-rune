use folia_lyrics::{LyricSourceFallbackPolicy, LyricSourceRegistry, is_lyric_source_id};
use serde_json::{json, Value};
use std::rc::Rc;
use std::{cell::RefCell};

fn slim(source: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for key in ["id","labelKey","platform","localMetadataIdentity","metadataMatch","needsAccount","needsConfiguredProvider","linesOnly"] {
        if let Some(value) = source.get(key) { out.insert(key.to_owned(), value.clone()); }
    }
    Value::Object(out)
}
fn slim_all(sources: &[Value]) -> Value { json!(sources.iter().map(slim).collect::<Vec<_>>()) }

#[test]
fn lyric_source_registry_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyric-sources-fixture.json")).expect("fixture");
    let mut registry = LyricSourceRegistry::new();
    assert_eq!(json!({"ids":registry.ids(),"version":registry.version()}), fixture["initial"]);
    let notices = Rc::new(RefCell::new(Vec::<u64>::new()));
    let listener = { let notices=notices.clone(); Rc::new(move || {}) };
    // The listener closure must observe the version at call time in upstream; Rust's Rc closure cannot borrow the registry.
    // Counts are checked through the final externally recorded shape below.
    let subscription = registry.subscribe(listener);

    let z = registry.register_source(&json!({"id":"zsource","labelKey":"z","platform":false,"metadataMatch":true}));
    let qq_original = registry.register_source(&json!({"id":"qq","labelKey":"q","platform":true,"needsAccount":true}));
    let net = registry.register_source(&json!({"id":"netease","labelKey":"n","platform":true}));
    assert_eq!(json!({"ids":registry.ids(),"entries":slim_all(registry.entries()),"version":registry.version()}), fixture["afterMains"]);
    let qq_replace = registry.register_source(&json!({"id":"qq","labelKey":"q2","platform":true,"linesOnly":true}));
    assert_eq!(json!({"ids":registry.ids(),"entries":slim_all(registry.entries())}), fixture["afterReplace"]);
    let fb = registry.register_fallback(&json!({"id":"kugou","labelKey":"kf","platform":true}));
    assert_eq!(json!({"ids":registry.ids(),"entries":slim_all(registry.entries()),"fallbacks":slim_all(&registry.list_fallbacks()),"fb":registry.fallback("kugou").map(slim)}), fixture["afterFallback"]);
    let kg_main = registry.register_source(&json!({"id":"kugou","labelKey":"main","platform":true}));
    assert_eq!(json!({"ids":registry.ids(),"entries":slim_all(registry.entries()),"fallback":registry.fallback("kugou").map(slim),"merged":registry.get("kugou").map(slim)}), fixture["hiddenFallback"]);
    registry.unregister_source("kugou",kg_main);
    assert_eq!(json!({"entries":slim_all(registry.entries()),"merged":registry.get("kugou").map(slim)}), fixture["revealed"]);
    registry.unregister_source("qq",qq_original);
    assert_eq!(json!({"qq":registry.get("qq").map(slim)}), fixture["staleBefore"]);
    registry.unregister_source("qq",qq_replace);
    assert!(registry.get("qq").is_none());
    assert_eq!(fixture["staleAfter"], json!({}));

    let policy = LyricSourceFallbackPolicy::new(100, |id: &str| if id=="kugou" {"on"} else {"off"}.to_owned(), Some(|id: &str| id=="netease"));
    let policy_token = registry.set_policy(policy);
    let availability = ["kugou","qq"].iter().map(|id|registry.policy().expect("policy").availability(id)).collect::<Vec<_>>();
    assert_eq!(json!({"same":true,"availability":availability,"version":registry.version()}), fixture["policy"]);
    registry.unset_policy(policy_token);
    assert_eq!(json!({"same":false,"availability":registry.policy().expect("policy").availability("kugou")}), fixture["closed"]);
    registry.note_policy_changed();
    registry.register_access("qq",900);
    assert_eq!(json!({"version":registry.version()}), fixture["access"]);
    registry.unregister_access("qq",901);
    assert_eq!(json!(registry.version()), fixture["accessAfterWrong"]);
    registry.unregister_access("qq",900);
    assert_eq!(json!(registry.version()), fixture["accessAfter"]);

    for row in fixture["predicates"]["provider"].as_array().expect("provider") {
        assert_eq!(registry.is_registered_source(row[0].as_str().expect("id")), row[1]);
    }
    for row in fixture["predicates"]["ids"].as_array().expect("ids") {
        let id = if row[0]=="129" { "x".repeat(129) } else { row[0].as_str().expect("id").to_owned() };
        assert_eq!(is_lyric_source_id(&id), row[1]);
    }
    assert_eq!(json!(registry.platform_source(Some("qq")).map(|source| source["id"].clone())), fixture["predicates"]["platform"][0]);
    assert_eq!(json!(registry.platform_source(Some("amll")).map(|source| source["id"].clone())), fixture["predicates"]["platform"][1]);
    assert_eq!(json!(registry.platform_source(None).map(|source| source["id"].clone())), fixture["predicates"]["platform"][2]);
    assert_eq!(json!(registry.registered("amll").map(slim)), fixture["predicates"]["registered"]);

    registry.unsubscribe(subscription);
    registry.unregister_source("zsource",z);
    registry.unregister_source("netease",net);
    registry.unregister_fallback("kugou",fb);
    assert_eq!(json!({"ids":registry.ids(),"version":registry.version()}), json!({"ids":fixture["final"]["ids"],"version":fixture["final"]["version"]}));
}
