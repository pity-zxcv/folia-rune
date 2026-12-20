//! Fixture comparison of the cover-url logic against captured upstream truth.

use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("coverUrlFixture.json")).expect("fixture parses")
}

fn show(value: &Value) -> String {
    value.as_str().unwrap_or("<null>").to_string()
}

#[test]
fn sized_matches() {
    let fixture = fixture();
    let mut failures = Vec::new();
    for case in fixture["sized"].as_array().unwrap() {
        let url = case["url"].as_str().unwrap();
        let size = case["size"].as_u64().unwrap() as u32;
        let got = folia_ui_rune::cover_url::sized_cover_url(url, size);
        let expected = show(&case["result"]);
        if got != expected {
            failures.push(format!("sized({url:?}, {size}): got {got:?} want {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn identity_matches() {
    let fixture = fixture();
    let mut failures = Vec::new();
    for case in fixture["identity"].as_array().unwrap() {
        let url = case["url"].as_str().unwrap();
        let got = folia_ui_rune::cover_url::cover_identity(url);
        let expected = show(&case["result"]);
        if got != expected {
            failures.push(format!("identity({url:?}): got {got:?} want {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn steps_match() {
    let fixture = fixture();
    for case in fixture["steps"].as_array().unwrap() {
        let size = case["size"].as_f64().unwrap();
        let got = folia_ui_rune::cover_url::resolve_cover_size_step(size);
        let expected = case["result"].as_str().unwrap();
        let got_text = if got.is_infinite() { "Infinity".to_string() } else { format!("{}", got as u64) };
        assert_eq!(got_text, expected, "step({size})");
    }
}

#[test]
fn same_artwork_matches() {
    let fixture = fixture();
    let mut failures = Vec::new();
    for case in fixture["same"].as_array().unwrap() {
        let a = case["a"].as_str();
        let b = case["b"].as_str();
        let got = folia_ui_rune::cover_url::same_artwork(a, b);
        let expected = case["result"].as_bool().unwrap();
        if got != expected {
            failures.push(format!("same({a:?}, {b:?}): got {got} want {expected}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
