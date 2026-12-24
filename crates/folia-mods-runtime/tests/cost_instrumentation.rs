//! End-to-end fixture for the runtime cost instrumentation (cost.rs): a real activation
//! records upstream's start state, listener work feeds listenerMs/listenerSeconds in distinct
//! wall-clock seconds, a throwing listener lands on the failure record under its place, and
//! the snapshot feeds `describe_mod_cost` exactly as upstream's cost lines read it.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use folia_mods::validate_manifest;
use folia_mods_runtime::{ModRuntime, RuntimeRegistries};
use serde_json::json;

fn write_mod() -> (PathBuf, folia_mods::Manifest) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-costfix-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"costfix\",\"name\":\"CostFix\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"permissions\":[]}",
    )
    .unwrap();
    // One listener spins a little (measurable synchronous cost); the 'boom' listener throws.
    std::fs::write(
        root.join("client.mjs"),
        "export default function activate(folium) {
        folium.events.on('playback.songChanged', () => { let x = 0; for (let i = 0; i < 200000; i++) { x += i; } return x; });
        folium.events.on('playback.failed', () => { throw new Error('listener exploded'); });
        }
",
    )
    .unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    (root, validation.manifest.unwrap())
}

#[test]
fn activation_and_listener_costs_reach_the_cost_book() {
    let (root, manifest) = write_mod();
    let registries = RuntimeRegistries::default();
    let cost = registries.cost();
    let config = folia_mods_runtime::RuntimeConfig::new(Arc::new(folia_mods_runtime::NullHost), registries);
    let (runtime, _report) = ModRuntime::start(manifest, root, config).unwrap();

    // The activation itself: upstream's started state with the whole span in milliseconds.
    let start = cost.start_json("costfix").expect("start state recorded");
    assert_eq!(start["state"], json!("started"));
    assert!(start["ms"].as_f64().unwrap() >= 0.0);

    // A listener that works: counted in calls and in listenerMs, one distinct second.
    // Both calls have to fall in one second of the clock: begin early in one.
    let into = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_millis();
    if into > 200 {
        std::thread::sleep(std::time::Duration::from_millis(u64::from(1005 - into)));
    }
    runtime.emit("playback.songChanged", json!({})).unwrap();
    runtime.emit("playback.songChanged", json!({})).unwrap();
    let stats = cost.client_stats_json("costfix").expect("client stats recorded");
    assert!(stats["calls"].as_u64().unwrap() >= 2, "{stats}");
    assert!(stats["listenerMs"].as_f64().unwrap() > 0.0, "listener time measured: {stats}");
    assert_eq!(stats["listenerSeconds"], json!(1), "both emits fell in one wall-clock second");

    // A listener that throws: failure counted and recorded under the event's place.
    let _ = runtime.emit("playback.failed", json!({}));
    let stats = cost.client_stats_json("costfix").unwrap();
    assert!(stats["failures"].as_u64().unwrap() >= 1, "{stats}");
    let issues = cost.issues_json("costfix");
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0]["where"], json!("event playback.failed"));
    assert!(issues[0]["message"].as_str().unwrap().contains("listener exploded"), "{issues:?}");

    // The snapshot feeds describe_mod_cost in the exact shape upstream's cost lines read.
    let inputs = cost.cost_inputs("costfix");
    let costed = folia_mods::describe_mod_cost(
        inputs.get("start"),
        inputs.get("stats"),
        &inputs["issues"].as_array().cloned().unwrap_or_default(),
        inputs.get("main"),
    );
    assert_eq!(costed["failures"], json!(1.0));
    assert_eq!(costed["failurePlaces"], json!(1));
    assert!(costed["runningMs"].as_f64().unwrap() > 0.0, "{costed}");

    let _ = runtime.stop();
}

#[test]
fn a_failed_activation_records_the_failed_start_state() {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-costfail-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"costfail\",\"name\":\"CostFail\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"permissions\":[]}",
    )
    .unwrap();
    std::fs::write(root.join("client.mjs"), "export default function activate(folium) { throw new Error('activate died'); }
").unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    let manifest = validation.manifest.unwrap();
    let registries = RuntimeRegistries::default();
    let cost = registries.cost();
    let config = folia_mods_runtime::RuntimeConfig::new(Arc::new(folia_mods_runtime::NullHost), registries);
    let outcome = ModRuntime::start(manifest, root, config);
    assert!(outcome.is_err(), "a throwing activate fails the start");
    assert_eq!(cost.start_json("costfail").unwrap()["state"], json!("failed"));
    let issues = cost.issues_json("costfail");
    assert!(issues.iter().any(|issue| issue["where"] == json!("client activate")), "{issues:?}");
}
