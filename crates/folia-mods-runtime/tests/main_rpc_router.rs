//! Client-to-main rpc routing through `MainRpcRouter`: the host-facing table a shell uses to deliver
//! `folium.rpc.call` into a mod's main entry from any thread. Verifies cross-thread delivery, unknown
//! name/mod shapes, unregister-on-stop, and that a dropped mod never stays alive through the table.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use folia_mods::validate_manifest;
use folia_mods_runtime::main_entry_host::MainRpcRouter;
use folia_mods_runtime::{ModRuntime, NullHost, RuntimeConfig, RuntimeRegistries};
use serde_json::{Value, json};

fn write_rpc_mod(tag: &str, main_source: &str) -> (PathBuf, folia_mods::Manifest) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-rpcrouter-{tag}-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    let manifest_json = format!(
        "{{\"folium\":2,\"id\":\"router-{tag}\",\"name\":\"Router\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\"}}"
    );
    std::fs::write(root.join("mod.json"), &manifest_json).unwrap();
    std::fs::write(root.join("client.mjs"), "export default function activate() {}\n").unwrap();
    std::fs::write(root.join("index.cjs"), main_source).unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    (root, validation.manifest.unwrap())
}

fn boot(root: PathBuf, manifest: folia_mods::Manifest, router: Arc<MainRpcRouter>) -> ModRuntime {
    let mut config = RuntimeConfig::new(Arc::new(NullHost), RuntimeRegistries::default());
    config.main_rpc_router = Some(router);
    let (runtime, report) = ModRuntime::start(manifest, root, config).unwrap();
    assert!(report.main_executed);
    runtime
}

#[test]
fn router_delivers_cross_thread_and_unregisters_on_stop() {
    let main = r#"
        module.exports = function activate(api) {
            api.rpc.handle('echo', (a, b) => ({ heard: [a, b] }));
            api.rpc.handle('fails', () => { throw new Error('handler blew up'); });
        };
    "#;
    let (root, manifest) = write_rpc_mod("xthread", main);
    let mod_id = manifest.id.clone();
    let router = Arc::new(MainRpcRouter::new());
    let runtime = boot(root, manifest, router.clone());

    // Call from a thread that is neither the test thread nor the runtime thread — the shell's shape.
    let (tx, rx) = std::sync::mpsc::channel();
    let router_thread = router.clone();
    let mod_id_thread = mod_id.clone();
    std::thread::spawn(move || {
        let answer = router_thread.call(&mod_id_thread, "echo", vec![json!("a"), json!({"n": 1})]);
        tx.send(answer).unwrap();
    });
    let answer = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
    assert_eq!(answer, json!({ "heard": ["a", { "n": 1 }] }));

    // A throwing handler surfaces as an error, never a panic across threads.
    let answer = router.call(&mod_id, "fails", vec![]);
    assert!(answer.is_err());
    // Unknown handler and unknown mod are both upstream's rpc-not-found.
    assert_eq!(router.call(&mod_id, "absent", vec![]).unwrap_err(), "rpc-not-found");
    assert_eq!(router.call("no-such-mod", "echo", vec![]).unwrap_err(), "rpc-not-found");

    // Stop unregisters: later calls do not reach the mod.
    runtime.stop().unwrap();
    assert_eq!(router.call(&mod_id, "echo", vec![]).unwrap_err(), "rpc-not-found");
}

#[test]
fn dropped_mod_does_not_stay_alive_through_the_router() {
    let main = "module.exports = function activate(api) { api.rpc.handle('ping', () => 'pong'); };";
    let (root, manifest) = write_rpc_mod("drop", main);
    let mod_id = manifest.id.clone();
    let router = Arc::new(MainRpcRouter::new());
    let runtime = boot(root, manifest, router.clone());
    assert_eq!(router.call(&mod_id, "ping", vec![]).unwrap(), Value::String("pong".to_owned()));
    drop(runtime);
    // The weak registration can no longer upgrade: the mod reads as absent, upstream's rpc-not-found,
    // and nothing keeps the worker thread alive.
    assert_eq!(router.call(&mod_id, "ping", vec![]).unwrap_err(), "rpc-not-found");
}

#[test]
fn args_cross_as_json_values_verbatim() {
    let main = r#"
        module.exports = function activate(api) {
            api.rpc.handle('types', (...args) => args.map((a) => typeof a));
            api.rpc.handle('count', (...args) => args.length);
        };
    "#;
    let (root, manifest) = write_rpc_mod("types", main);
    let mod_id = manifest.id.clone();
    let router = Arc::new(MainRpcRouter::new());
    let _runtime = boot(root, manifest, router.clone());
    let types = router
        .call(&mod_id, "types", vec![json!("s"), json!(4.5), json!(true), Value::Null, json!({"o": 1}), json!([1])])
        .unwrap();
    assert_eq!(types, json!(["string", "number", "boolean", "object", "object", "object"]));
    assert_eq!(router.call(&mod_id, "count", vec![]).unwrap(), json!(0));
}
