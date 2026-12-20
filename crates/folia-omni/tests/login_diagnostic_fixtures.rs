use folia_omni::{
    DiagnosticValue, LOGIN_TIMELINE_LIMIT, build_login_issue_url, diagnostic_line, format_diagnostic_clock,
    format_login_diagnostic_report, format_login_self_check,
};
use serde_json::{Value, json};

fn self_check() -> Value {
    json!({
        "status": "done",
        "verdict": { "kind": "proxy-problem", "detail": "backend said no\nreally", "proxy": "system" },
        "result": {
            "runtime": "desktop",
            "durationMs": 123,
            "backend": { "status": "running", "url": "http://127.0.0.1:8787", "port": 8787, "probe": { "ok": true, "httpStatus": 200, "durationMs": 4 } },
            "credentialStore": { "encryptionAvailable": true, "backend": "wincred" },
            "proxy": { "env": { "HTTPS_PROXY": "http://user:secret@proxy.local:8080", "NO_PROXY": "localhost,127.0.0.1" }, "system": "http://user:secret@system.proxy:443" },
            "hosts": [
                {
                    "host": "music.example.test",
                    "dns": { "durationMs": 11, "addresses": [{ "address": "1.2.3.4", "family": 4 }, { "address": "::1", "family": 6 }], "fakeIp": true },
                    "connections": [
                        { "family": 4, "address": "1.2.3.4", "tcpMs": 10, "tlsMs": 20, "protocol": "TLSv1.3" },
                        { "family": 6, "address": "::1", "tcpMs": null, "error": { "code": "ECONNREFUSED", "phase": "tcp", "message": "refused\nnow" } }
                    ],
                    "https": { "durationMs": 30, "httpStatus": 200, "remote": { "address": "1.2.3.4", "family": 4 }, "clockSkewMs": 1234 }
                },
                {
                    "host": "broken.example.test",
                    "dns": { "durationMs": 5, "addresses": [], "error": { "code": "ENOTFOUND", "phase": "lookup", "message": "not found" } },
                    "connections": [],
                    "https": { "durationMs": 8, "error": { "phase": "tls", "message": "bad certificate" } }
                }
            ]
        }
    })
}

fn report_input(own_text: &str, ordinary_text: &str) -> Value {
    json!({
        "generatedAt": 1766000002123i64,
        "appVersion": "1.2.3",
        "build": "official repo",
        "origin": "https://folia.example",
        "userAgent": "Fixture Agent/1.0",
        "providerId": "fixture",
        "methodId": "qr",
        "failure": "expired-after-scan",
        "loginFailure": {
            "case": { "id": "expired-after-scan", "kind": "retry" },
            "facts": { "case": "expired-after-scan", "step": "wait scan", "scanned": true, "detail": { "reason": "too slow" } },
            "at": 1766000001999i64
        },
        "timeline": [
            { "at": 1766000000123i64, "event": "open", "detail": { "step": "qr", "spaces": "a b", "empty": "", "number": 1.5, "yes": true, "nothing": null, "object": { "a": 1 }, "array": [1, "x"] } },
            { "at": 1766000001999i64, "event": "error", "detail": { "message": "line one\n line two" } }
        ],
        "selfCheck": self_check(),
        "providerLines": [own_text, "raw mod line\nnext", ordinary_text]
    })
}

#[test]
fn login_diagnostic_report_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/login-diagnostic-fixture.json")).unwrap();
    assert_eq!(LOGIN_TIMELINE_LIMIT, fixture["constants"]["timelineLimit"].as_u64().unwrap() as usize);
    assert_eq!(format_diagnostic_clock(1766000000123.0), fixture["clock"].as_str().unwrap());

    let nested = diagnostic_line(&["nested ", " line"], &[DiagnosticValue::Number(42.0)], true);
    let own = diagnostic_line(
        &["token ", " count ", " ok ", " none ", " part ", ""],
        &[
            DiagnosticValue::Text("one\ntwo".to_owned()),
            DiagnosticValue::Number(3.0),
            DiagnosticValue::Bool(true),
            DiagnosticValue::Null,
            DiagnosticValue::Line(nested),
        ],
        true,
    );
    assert_eq!(own.text, fixture["lineText"].as_str().unwrap());
    let ordinary = diagnostic_line(&["plain ", " text\nnext"], &[DiagnosticValue::Number(7.0)], false);
    assert_eq!(ordinary.text, fixture["ordinaryText"].as_str().unwrap());

    let input = report_input(&own.text, &ordinary.text);
    let mut expected_report = fixture["report"].as_str().unwrap().to_owned();
    // serde_json has no distinct undefined value. The one observable upstream case is documented
    // and canonicalized out here; the Rust input omits that key entirely.
    expected_report = expected_report.replace(" missing=undefined", "");
    assert_eq!(format_login_diagnostic_report(&input), expected_report);

    let minimal_input = json!({
        "generatedAt": 0,
        "appVersion": null,
        "userAgent": "",
        "providerId": "fixture",
        "methodId": null,
        "failure": null,
        "timeline": [],
        "providerLines": []
    });
    assert_eq!(format_login_diagnostic_report(&minimal_input), fixture["minimal"].as_str().unwrap());

    assert_eq!(
        format_login_self_check(None),
        serde_json::from_value::<Vec<String>>(fixture["selfCheckVariants"]["missing"].clone()).unwrap()
    );
    assert_eq!(
        format_login_self_check(Some(&json!({"status":"running"}))),
        serde_json::from_value::<Vec<String>>(fixture["selfCheckVariants"]["running"].clone()).unwrap()
    );
    assert_eq!(
        format_login_self_check(Some(&json!({"status":"failed","message":"exploded\nbadly"}))),
        serde_json::from_value::<Vec<String>>(fixture["selfCheckVariants"]["failed"].clone()).unwrap()
    );

    for (key, report, hint) in [
        ("short", "short report body", "paste it"),
        ("empty", "", "paste it"),
        ("longIsLonger", &"x".repeat(7000), "paste it"),
        ("paste", "", "paste it"),
    ] {
        assert_eq!(build_login_issue_url("fixture", report, hint), fixture["issue"][key].as_str().unwrap(), "{key}");
    }
}
