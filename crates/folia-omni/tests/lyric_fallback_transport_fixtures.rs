use folia_omni::{
    lyric_fallback_host_of, lyric_fallback_network_error, lyric_fallback_relay_web_url, lyric_fallback_request_init,
    settle_lyric_fallback_response,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/lyric-fallback-transport-fixture.json")).expect("fixture")
}

fn settle(status: u64, relay: Option<&str>, text: &str) -> Value {
    match settle_lyric_fallback_response("music.example.test", status, relay, text) {
        Ok(ok) => json!({"ok":ok}),
        Err(error) => {
            json!({"error":{"name":"LyricFallbackRequestError","kind":error.kind,"message":error.message,"httpStatus":error.http_status}})
        }
    }
}

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number
            .as_f64()
            .and_then(|number| (number.fract() == 0.0).then(|| Value::from(number as i64)))
            .unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect())
        }
        _ => value.clone(),
    }
}

#[test]
fn lyric_fallback_transport_matches_upstream_fixture() {
    let fixture = fixture();
    let actual = vec![
        settle(200, None, "ok"),
        settle(204, None, ""),
        settle(429, None, "rate"),
        settle(403, None, "forbidden"),
        settle(500, None, "down"),
        settle(302, None, "redirect"),
        settle(404, None, "missing"),
        settle(199, None, "odd"),
        settle(555, Some("refused"), "reason line\nmore"),
        settle(502, Some("failed"), "cannot reach\nmore"),
    ];
    assert_eq!(normalize_numbers(&json!(actual)), fixture[0][1]);

    assert_eq!(
        lyric_fallback_relay_web_url("https://music.example.test/x"),
        "/api/lyric-proxy?url=https%3A%2F%2Fmusic.example.test%2Fx&use=fallback"
    );
    let init = lyric_fallback_request_init(Some("POST"), Some(&json!({"h":"v"})), Some("body"));
    assert_eq!(init.get("method"), Some(&json!("POST")));
    assert_eq!(init.get("headers"), Some(&json!({"h":"v"})));
    assert_eq!(init.get("body"), Some(&json!("body")));
    assert_eq!(fixture[1][1]["answer"], json!({"status":200,"text":"web answer"}));

    let error = lyric_fallback_network_error(&lyric_fallback_host_of("bad-url"));
    assert_eq!(json!({"kind":error.kind,"message":error.message}), fixture[2][1]);
}
