use folia_mods::{
    available_update_of, build_mod_view_items, compare_mod_versions, is_mod_on, matches_mods_query,
    search_mod_view_items, section_mod_view_items, sort_mod_view_items,
};
use serde_json::{Value, json};
fn norm(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(a) => Value::Array(a.iter().map(norm).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), norm(v))).collect()),
        v => v.clone(),
    }
}
fn owner(login: &str) -> Value {
    json!({"login":login,"url":format!("https://github.com/{login}")})
}
fn module(id: &str, over: Value) -> Value {
    let mut x = json!({"id":id,"name":format!("Name {id}"),"version":"1.0.0","enabled":true,"sourcesOff":false,"tier":"user","signature":{"status":"unsigned"},"kind":"visualizer"});
    for (k, v) in over.as_object().unwrap() {
        x[k] = v.clone()
    }
    x
}
fn market(id: &str, over: Value) -> Value {
    let mut x = json!({"id":id,"name":format!("Market {id}"),"version":"1.1.0","description":"mdesc","author":"mauthor","category":"visual","tags":["red"],"owners":[owner("mo")],"kind":"visualizer","channel":"stable","updatedAt":"2026-01-02","hostRange":"ok"});
    for (k, v) in over.as_object().unwrap() {
        x[k] = v.clone()
    }
    x
}
fn awesome(id: &str, over: Value) -> Value {
    let mut x = json!({"id":id,"name":format!("Awesome {id}"),"description":"adesc","owners":[owner("ao"),owner("bo")],"category":"tool","tags":["blue"],"kind":"visualizer","updatedAt":"2026-01-03"});
    for (k, v) in over.as_object().unwrap() {
        x[k] = v.clone()
    }
    x
}
fn inputs() -> (Vec<Value>, Value, Vec<Value>) {
    let installed = vec![
        module("a", json!({"description":"idesc","author":"iauthor"})),
        module(
            "b",
            json!({"tier":"builtin","signature":{"status":"builtin"},"version":"2.0.0","enabled":false,"error":"host-range-expired"}),
        ),
        module("c", json!({})),
        module("d", json!({"signature":{"status":"signed"}})),
    ];
    let catalog = json!({"mods":[market("a",json!({})),market("e",json!({"version":"0.9.0","category":"other","kind":"source","channel":"beta","updatedAt":"2026-01-04"}))],"awesome":[awesome("c",json!({"download":{"version":"1.2.0","url":"https://example.com/c.zip"}})),awesome("d",json!({"download":{"version":"1.2.0","url":"https://example.com/d.zip"}})),awesome("f",json!({"download":{"version":"1.0.0","url":"https://example.com/f.zip"}})),awesome("g",json!({}))]});
    (installed, catalog, vec![json!({"id":"visual","label":"Visual"}), json!({"id":"other","label":"Other"})])
}
fn keys(items: &[Value]) -> Value {
    json!(items.iter().map(|item| item["key"].clone()).collect::<Vec<_>>())
}
#[test]
fn market_model_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/market-model-fixture.json")).unwrap();
    for (key, want) in fixture["compare"].as_object().unwrap() {
        let mut parts = key.split('|');
        let left = parts.next().unwrap();
        let right = parts.next().unwrap();
        assert_eq!(
            compare_mod_versions(Some(left), if right == "null" { None } else { Some(right) }),
            want.as_i64().unwrap(),
            "{key}"
        )
    }
    let (installed, catalog, categories) = inputs();
    for module in &installed {
        assert_eq!(available_update_of(module, Some(&catalog)), fixture["updates"][module["id"].as_str().unwrap()])
    }
    for (module, key) in [
        (module("x", json!({})), "x"),
        (module("y", json!({"enabled":false})), "y"),
        (module("z", json!({"sourcesOff":true})), "z"),
    ] {
        assert_eq!(is_mod_on(&module), fixture["isOn"][key].as_bool().unwrap())
    }
    let label = |id: &str| match id {
        "visual" => "Visual label".into(),
        "other" => "Other label".into(),
        _ => id.into(),
    };
    let items = build_mod_view_items(&installed, Some(&catalog), &label);
    assert_eq!(norm(&json!(items)), norm(&fixture["items"]));
    let query = json!({"filters":["installed"],"words":["name"],"category":null});
    for item in &items {
        let key = item["key"].as_str().unwrap();
        for (name, q) in [
            ("installedName", query.clone()),
            ("updates", json!({"filters":["updates"],"words":[],"category":null})),
            ("visual", json!({"filters":[],"words":[],"category":"visual"})),
        ] {
            assert_eq!(matches_mods_query(item, &q), fixture["matches"][key][name].as_bool().unwrap(), "{key}.{name}")
        }
    }
    assert_eq!(keys(&sort_mod_view_items(&items, "name")), fixture["sortedName"]);
    assert_eq!(keys(&sort_mod_view_items(&items, "updated")), fixture["sortedUpdated"]);
    assert_eq!(
        keys(&search_mod_view_items(&items, &json!({"filters":[],"words":["market"],"category":null}), "name")),
        fixture["search"]
    );
    let sections = section_mod_view_items(&items, &categories, "updated");
    let projected:Vec<Value>=sections.iter().map(|section|{let mut row=json!({"id":section["id"],"items":section["items"].as_array().unwrap().iter().map(|item|item["key"].clone()).collect::<Vec<_>>() });row["category"]=section.get("category").cloned().unwrap_or(Value::Null);row}).collect();
    assert_eq!(norm(&json!(projected)), norm(&json!(fixture["sections"])));
}
