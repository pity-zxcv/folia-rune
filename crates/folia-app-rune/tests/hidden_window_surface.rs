//! `api.windows.hidden` slice-3 acceptance: the production main host's windows
//! actions, backed by the shell WebView2 ops, drive a real hidden page —
//! creation, navigation to the blank origin, evaluation round trip through the
//! exact dispatch the QuickJS bootstrap calls, destroy semantics. Windows-only.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use folia_app_rune::hidden_window_ops::WebviewWindowOps;
use folia_mods_runtime::main_entry_host::MainEntryHost;
use folia_mods_runtime::production_main_host::ProductionMainEntryHost;
use serde_json::{Value, json};

fn host_with_windows() -> Arc<ProductionMainEntryHost> {
    let dir = std::env::temp_dir().join(format!("folia-hw-test-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let host = ProductionMainEntryHost::new(dir.clone());
    host.set_hidden_window_ops(Arc::new(WebviewWindowOps::new(dir)));
    host
}

fn invoke(host: &ProductionMainEntryHost, action: &str, payload: Value) -> Value {
    let raw = host.invoke("test-mod", "windows", action, &payload);
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    if let Some(error) = parsed.get("error") {
        panic!("windows.{action} failed: {error}");
    }
    parsed.get("result").cloned().unwrap_or(Value::Null)
}

#[test]
fn hidden_window_evaluate_round_trip() {
    let host = host_with_windows();
    let created = invoke(&host, "createHidden", json!({ "partition": "folia-ytm-sandbox" }));
    let id = created.get("id").and_then(Value::as_u64).unwrap();
    assert!(id > 0);

    invoke(&host, "navigateHidden", json!({ "id": id, "url": "https://www.youtube.com/" }));
    // Navigation is fire-and-forget at the WebView2 layer; the blank page needs
    // a moment before scripts run in it.
    std::thread::sleep(std::time::Duration::from_millis(1500));

    let answer = invoke(&host, "evaluateHidden", json!({ "id": id, "code": "(async () => 21 * 2)()", "timeoutMs": 5000 }));
    let result_json = answer.get("resultJson").and_then(Value::as_str).unwrap();
    assert_eq!(serde_json::from_str::<Value>(result_json).unwrap(), json!(42));

    // Timers fire while hidden — the load-bearing slice-1 finding, re-proven
    // through the production surface.
    let timer = invoke(&host, "evaluateHidden", json!({
        "id": id,
        "code": "new Promise(resolve => setTimeout(() => resolve('timer-ok'), 120))",
        "timeoutMs": 5000
    }));
    let timer_json = timer.get("resultJson").and_then(Value::as_str).unwrap();
    assert_eq!(serde_json::from_str::<Value>(timer_json).unwrap(), json!("timer-ok"));

    let gone = invoke(&host, "hiddenIsDestroyed", json!({ "id": id }));
    assert_eq!(gone, json!(false));
    invoke(&host, "destroyHidden", json!({ "id": id }));
    let gone = invoke(&host, "hiddenIsDestroyed", json!({ "id": id }));
    assert_eq!(gone, json!(true));
}
