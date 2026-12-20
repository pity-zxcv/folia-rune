use folia_omni::read_external_web_source_config;
use serde_json::{Value, json};

fn run(runtime: Value, build: Option<&str>, base_url: Option<&str>) -> Value {
    serde_json::to_value(read_external_web_source_config(&runtime, build, base_url)).unwrap()
}

#[test]
fn external_web_source_config_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/external-web-config-fixture.json")).unwrap();
    let output = json!({
        "mixed": run(json!([
            {"module":"/mods/one.js","apiBase":"/api/one//"},
            {"module":"https://sources.example/two.js?x=1#hash","apiBase":"https://api.example/root///"},
            {"module":"https://sources.example/two.js?x=1#hash","apiBase":"/duplicate"}
        ]), Some(&serde_json::to_string(&json!([
            {"module":"three.js","apiBase":"/build-api"},
            {"module":"/mods/one.js","apiBase":"/duplicate-runtime"}
        ])).unwrap()), Some("https://folia.example/app/index.html")),
        "invalidEntries": run(json!([
            null,
            [],
            "x",
            {},
            {"module":" ","apiBase":"/x"},
            {"module":"/ok.js"},
            {"module":"/ok.js","apiBase":7},
            {"module":"ftp://bad.example/mod.js","apiBase":"/x"},
            {"module":"not a url","apiBase":"/x"},
            {"module":"/ok.js","apiBase":"//evil.example/api"},
            {"module":"/ok.js","apiBase":"ftp://evil.example/api"}
        ]), Some(""), Some("https://folia.example/app/")),
        "runtimeNotArray": run(json!({"webSources":[]}), Some(""), Some("https://folia.example/")),
        "runtimeIgnored": run(Value::Null, Some(""), Some("https://folia.example/")),
        "buildInvalidJson": run(Value::Null, Some("{bad"), Some("https://folia.example/")),
        "buildNotArray": run(Value::Null, Some("{\"module\":\"/x.js\",\"apiBase\":\"/x\"}"), Some("https://folia.example/")),
        "buildEmpty": run(Value::Null, Some("  "), Some("https://folia.example/")),
        "noBaseRelative": run(json!([{"module":"relative.js","apiBase":"/x"}]), Some(""), None),
        "urlNormalization": run(json!([{"module":"HTTP://EXAMPLE.COM/a/../b.js","apiBase":"https://EXAMPLE.COM/api//"}]), Some(""), Some("https://folia.example/"))
    });
    assert_eq!(output, fixture);
}
