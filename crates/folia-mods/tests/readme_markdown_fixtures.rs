use folia_mods::{parse_readme, parse_readme_inline};
use serde_json::{Value, json};
fn norm(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(a) => Value::Array(a.iter().map(norm).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), norm(v))).collect()),
        v => v.clone(),
    }
}
#[test]
fn readme_markdown_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/readme-markdown-fixture.json")).unwrap();
    let source=[
 "# Title **bold** ###","",
 "para *em* **strong** `code` [link](https://example.com/a) [bad](http://example.com) <https://example.com/auto> snake_case \\*escaped\\*","second line","",
 "- one","- two continued","  continuation","1. first","2. second","",
 "> quote *em*","> more","",
 "---","",
 "```js","const x=1;","// close ``` inside?","```","",
 "## After","",
 "![ok](https://market.example/img/a.png) ![evil](https://evil.example/a.png) ![relative](/img/r.png)","",
 "<div>html</div> _notword x_ *good* __strong__"
 ].join("\n");
    assert_eq!(
        norm(&json!(parse_readme(
            &source,
            Some("https://market.example/mods/m/readme.md"),
            Some("https://market.example")
        ))),
        norm(&fixture["blocks"])
    );
    assert_eq!(
        norm(&json!(parse_readme_inline(
            "[nested **x**](https://example.com) [deep [x]](https://e.co) ![alt](https://market.example/i.png) **a *b* c** `unclosed *no*",
            Some("https://market.example/base/"),
            Some("https://market.example"),
            0
        ))),
        norm(&fixture["inline"])
    );
    assert_eq!(
        norm(&json!(parse_readme_inline(
            "[rel](../img/x.png) [cred](https://u:p@example.com/x)",
            Some("https://market.example/dir/readme.md"),
            Some("https://market.example"),
            0
        ))),
        norm(&fixture["rel"])
    );
}
