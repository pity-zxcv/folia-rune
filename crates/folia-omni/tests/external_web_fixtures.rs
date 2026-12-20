use folia_omni::{
    ExternalWebModuleCheck, ExternalWebSourceEntry, check_external_web_source_module, resolve_external_web_source_load,
};
use serde_json::{Value, json};
use std::collections::HashSet;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/external-web-fixture.json")).expect("fixture")
}

fn valid_module() -> Value {
    json!({
        "foliaWebSource":1,
        "manifest":{"id":"outside-mod","name":"Outside Mod","version":"1.0.0","sources":[{"id":"outside","name":"Outside"}]},
        "locales":{"en":{"x":"y"},"zh-CN":{}},
        "createSource":"host-function-boundary"
    })
}

fn with_manifest(module: &Value, manifest: Value) -> Value {
    let mut object = module.as_object().unwrap().clone();
    object.insert("manifest".to_owned(), manifest);
    Value::Object(object)
}

fn with_field(module: &Value, key: &str, value: Option<Value>) -> Value {
    let mut object = module.as_object().unwrap().clone();
    if let Some(value) = value {
        object.insert(key.to_owned(), value);
    } else {
        object.remove(key);
    }
    Value::Object(object)
}

fn check(value: &Value, taken: &[&str], create_is_function: bool) -> Value {
    let taken = taken.iter().map(|id| (*id).to_owned()).collect::<HashSet<_>>();
    match check_external_web_source_module(value, &taken, |id| id == "netease", create_is_function) {
        ExternalWebModuleCheck::Accepted(module) => {
            let manifest = module.get("manifest").unwrap();
            json!({
                "ok":true,
                "id":manifest.get("id").unwrap(),
                "sourceIds":manifest.get("sources").unwrap().as_array().unwrap().iter().map(|source| source.get("id").unwrap().clone()).collect::<Vec<_>>()
            })
        }
        ExternalWebModuleCheck::Refused(error) => json!({"error":error}),
    }
}

fn assert_rows(actual: Vec<Value>, expected: &Value) {
    assert_eq!(json!(actual), *expected);
}

#[test]
fn external_web_module_validation_matches_upstream_fixture() {
    let fixture = fixture();
    let valid = valid_module();
    assert_eq!(check(&valid, &[], true), fixture[0][1]);

    assert_rows(
        vec![Value::Null, json!(1), json!("x")].into_iter().map(|value| check(&value, &[], true)).collect(),
        &json!([
            {"error":"not a module"},
            {"error":"not a module"},
            {"error":"not a module"}
        ]),
    );
    assert_rows(
        vec![
            check(&with_field(&valid, "foliaWebSource", None), &[], true),
            check(&with_field(&valid, "foliaWebSource", Some(json!(0))), &[], true),
            check(&with_field(&valid, "foliaWebSource", Some(json!(2))), &[], true),
            check(&with_field(&valid, "foliaWebSource", Some(json!("1"))), &[], true),
        ],
        &fixture[2][1],
    );
    assert_rows(
        vec![Value::Null, json!([]), json!("x")]
            .into_iter()
            .map(|manifest| check(&with_manifest(&valid, manifest), &[], true))
            .collect(),
        &fixture[3][1],
    );

    let base_manifest = valid.get("manifest").unwrap().as_object().unwrap().clone();
    let manifest_with = |key: &str, value: Value| {
        let mut object = base_manifest.clone();
        object.insert(key.to_owned(), value);
        Value::Object(object)
    };
    assert_rows(
        vec![
            check(&with_manifest(&valid, manifest_with("id", json!("Bad"))), &[], true),
            check(&with_manifest(&valid, manifest_with("id", json!(""))), &[], true),
            check(&with_manifest(&valid, manifest_with("name", json!(""))), &[], true),
            check(&with_manifest(&valid, manifest_with("version", json!(""))), &[], true),
            check(&with_manifest(&valid, manifest_with("sources", json!([]))), &[], true),
        ],
        &fixture[4][1],
    );

    let source = |patch: Value| {
        let mut object = json!({"id":"outside","name":"Outside"}).as_object().unwrap().clone();
        if let Value::Object(patch) = patch {
            for (key, value) in patch {
                object.insert(key, value);
            }
        }
        Value::Object(object)
    };
    let sources_manifest = |sources: Vec<Value>| manifest_with("sources", json!(sources));
    assert_rows(
        vec![
            check(&with_manifest(&valid, sources_manifest(vec![json!("x")])), &[], true),
            check(&with_manifest(&valid, sources_manifest(vec![source(json!({"id":"bad id"}))])), &[], true),
            check(&with_manifest(&valid, sources_manifest(vec![source(json!({"name":1}))])), &[], true),
            check(&with_manifest(&valid, sources_manifest(vec![source(json!({"requires":"x"}))])), &[], true),
            check(&with_manifest(&valid, sources_manifest(vec![source(json!({"requires":["x",1]}))])), &[], true),
            check(&with_manifest(&valid, sources_manifest(vec![source(json!({"keepForMatching":"yes"}))])), &[], true),
            check(&with_manifest(&valid, sources_manifest(vec![source(json!({})), source(json!({}))])), &[], true),
        ],
        &fixture[5][1],
    );

    assert_rows(
        vec![
            check(
                &with_manifest(
                    &valid,
                    sources_manifest(vec![source(
                        json!({"name":{"en":"Outside"},"requires":[],"keepForMatching":true}),
                    )]),
                ),
                &[],
                true,
            ),
            check(
                &with_manifest(&valid, sources_manifest(vec![source(json!({"id":"A-Z_09","requires":["a"]}))])),
                &[],
                true,
            ),
        ],
        &fixture[6][1],
    );
    assert_rows(
        vec![
            check(&with_field(&valid, "locales", Some(Value::Null)), &[], true),
            check(&with_field(&valid, "locales", Some(json!([]))), &[], true),
            check(&with_field(&valid, "locales", Some(json!({"en":null}))), &[], true),
        ],
        &fixture[7][1],
    );
    assert_rows(
        vec![
            check(&with_field(&valid, "createSource", None), &[], false),
            check(&with_field(&valid, "createSource", Some(Value::Null)), &[], false),
            check(&with_field(&valid, "createSource", Some(json!("x"))), &[], false),
        ],
        &fixture[8][1],
    );
    assert_rows(
        vec![
            check(&valid, &["outside-mod"], true),
            check(&valid, &["outside"], true),
            check(&with_manifest(&valid, manifest_with("id", json!("netease"))), &[], true),
        ],
        &fixture[9][1],
    );
}

fn load_fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/external-web-load-fixture.json")).expect("fixture")
}

fn module(id: &str, source_ids: &[&str]) -> Value {
    json!({
        "foliaWebSource":1,
        "manifest":{
            "id":id,
            "name":id,
            "version":"1",
            "sources":source_ids.iter().map(|source_id| json!({"id":source_id,"name":source_id})).collect::<Vec<_>>()
        },
        "locales":{},
        "createSource":"host-function-boundary"
    })
}

fn entry(module: &str) -> ExternalWebSourceEntry {
    ExternalWebSourceEntry { module: module.to_owned(), api_base: "/api".to_owned() }
}

fn registration_summary(registrations: &[Value]) -> Value {
    json!(registrations.iter().map(|manifest| {
        json!({
            "id":manifest.get("id").unwrap(),
            "sources":manifest.get("sources").unwrap().as_array().unwrap().iter().map(|source| source.get("id").unwrap().clone()).collect::<Vec<_>>()
        })
    }).collect::<Vec<_>>())
}

fn run_load(
    entries: Vec<ExternalWebSourceEntry>,
    imported: Vec<Result<Value, String>>,
    throw_for: Option<&str>,
) -> Value {
    let throw_for = throw_for.map(str::to_owned);
    let outcome = resolve_external_web_source_load(
        &entries,
        &imported,
        &["bundled"],
        |_| false,
        true,
        |manifest, _api_base| {
            let id = manifest.get("id").and_then(Value::as_str).unwrap();
            if throw_for.as_deref() == Some(id) {
                return Err("register failed".to_owned());
            }
            Ok(manifest
                .get("sources")
                .and_then(Value::as_array)
                .unwrap()
                .iter()
                .filter_map(|source| source.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect())
        },
    );
    json!({"registered":outcome.registered,"registrations":registration_summary(&outcome.registrations)})
}

#[test]
fn external_web_load_resolution_matches_upstream_fixture() {
    let fixture = load_fixture();
    let a = module("mod-a", &["a1", "a2"]);
    let b = module("mod-b", &["b1"]);
    let duplicate = module("mod-c", &["a1"]);
    let entries_ab = vec![entry("https://x/a.js"), entry("https://x/b.js")];
    let actual_two = run_load(entries_ab.clone(), vec![Ok(a.clone()), Ok(b.clone())], None);
    assert_eq!(actual_two, fixture[0][1]);

    let actual_rejected = run_load(entries_ab.clone(), vec![Ok(a.clone()), Err("network".to_owned())], None);
    assert_eq!(actual_rejected, fixture[1][1]);

    let entries_invalid = vec![entry("https://x/invalid.js"), entry("https://x/b.js")];
    let actual_invalid = run_load(entries_invalid, vec![Ok(json!({"foliaWebSource":2})), Ok(b.clone())], None);
    assert_eq!(actual_invalid, fixture[2][1]);

    let entries_ac = vec![entry("https://x/a.js"), entry("https://x/c.js")];
    let actual_taken = run_load(entries_ac.clone(), vec![Ok(a.clone()), Ok(duplicate.clone())], None);
    assert_eq!(actual_taken, fixture[3][1]);

    let actual_failed = run_load(entries_ac, vec![Ok(a), Ok(duplicate)], Some("mod-a"));
    assert_eq!(actual_failed, fixture[4][1]);

    let entries_bundled = vec![entry("https://x/bundled.js")];
    let actual_bundled = run_load(entries_bundled, vec![Ok(module("mod-z", &["bundled"]))], None);
    assert_eq!(actual_bundled, fixture[5][1]);
}
