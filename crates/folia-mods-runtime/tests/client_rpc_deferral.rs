//! Fixture for the client-to-main rpc boundary: upstream the renderer's `folium.rpc.call` crosses
//! a process boundary, so the answer always arrives in a later turn — never inline, never blocking
//! the caller's own job. Both entries share one runtime thread here, so the port defers the call
//! to the pump. Without the deferral every client rpc died `rpc-reentrant-on-runtime-thread` (the
//! ytm client's `login_status`/playback transport could never reach the desktop).
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use folia_mods::validate_manifest;
use folia_mods_runtime::main_entry_host::{MainEntryHost, MainRpcRouter, err_envelope, ok_envelope};
use folia_mods_runtime::{ModRuntime, RuntimeRegistries};
use serde_json::{Value, json};

struct FixtureHost {
    logs: Mutex<Vec<String>>,
}

impl MainEntryHost for FixtureHost {
    fn invoke(&self, _mod_id: &str, service: &str, action: &str, payload: &Value) -> String {
        match (service, action) {
            ("log", level) => {
                let message = payload.get("message").and_then(Value::as_str).unwrap_or_default().to_owned();
                self.logs.lock().unwrap().push(format!("{level}:{message}"));
                ok_envelope(Value::Null)
            }
            ("host", "locale") => ok_envelope(json!("en")),
            _ => err_envelope(format!("{service}.{action} unavailable")),
        }
    }
}

fn write_mod() -> (PathBuf, folia_mods::Manifest) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-clientrpc-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"clientrpc\",\"name\":\"ClientRpc\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\",\"permissions\":[],\"sources\":[{\"id\":\"fixture\",\"name\":\"Fixture\",\"requires\":[\"playback.audio@1\"]}]}",
    )
    .unwrap();
    // The capability handler awaits rpc.call mid-invocation — the exact ytm client transport shape:
    // the answer must arrive even though the invocation itself is executing on the runtime thread.
    std::fs::write(
        root.join("client.mjs"),
        "export default function activate(folium) { folium.sources.register({ id: 'fixture', displayName: 'Fixture', capabilities: { 'playback.audio@1': { getAudioSource: async (args) => { const answer = await folium.rpc.call('bridge', { echo: 'world' }); return { url: 'fixture://' + answer.echo, quality: 'standard' }; } } } }); }\n",
    )
    .unwrap();
    let main = r#"
        module.exports = function activate(api) {
            api.rpc.handle('bridge', async (args) => {
                api.log.info('bridge reached:' + String(args && args.echo));
                return { echo: args && args.echo };
            });
        };
    "#;
    std::fs::write(root.join("index.cjs"), main).unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    (root, validation.manifest.unwrap())
}

#[test]
fn client_rpc_call_inside_capability_invocation_reaches_main_and_back() {
    let (root, manifest) = write_mod();
    let host = Arc::new(FixtureHost { logs: Mutex::new(Vec::new()) });
    let router = Arc::new(MainRpcRouter::new());
    let mut config = folia_mods_runtime::RuntimeConfig::new(Arc::new(folia_mods_runtime::NullHost), RuntimeRegistries::default());
    config.main_host = host.clone();
    config.main_rpc_router = Some(router);
    let (runtime, report) = ModRuntime::start(manifest, root, config).unwrap();
    assert!(report.main_executed);

    // Invoke the capability as omni would: the invocation runs on the runtime thread, and the
    // rpc inside it must neither deadlock nor be refused.
    let source = runtime.source_registration_by_host_id("folium.clientrpc.fixture").expect("registered source");
    let result = runtime
        .invoke_source(&source, "playback.audio@1", "getAudioSource", vec![json!({"id":"x"}), json!("high")])
        .expect("capability invocation must not fail with rpc-reentrant");
    assert_eq!(result.get("url").and_then(Value::as_str), Some("fixture://world"), "{result}");
    let logs = host.logs.lock().unwrap().clone();
    assert!(logs.iter().any(|line| line == "info:bridge reached:world"), "{logs:?}");
    drop(runtime);
}
