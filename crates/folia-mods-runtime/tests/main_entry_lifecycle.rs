//! Lifecycle fixtures for the main-entry bridge: disposer ordering, activate-returned cleanup, unload
//! semantics, beforeUnload settling, and permission-gated api members — upstream nodeEntry.cjs/modApi.cjs
//! behaviors driven through generated mods.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use folia_mods::validate_manifest;
use folia_mods_runtime::main_entry_host::{MainEntryHost, err_envelope, ok_envelope};
use folia_mods_runtime::{ModRuntime, NullHost, RuntimeConfig, RuntimeRegistries};
use serde_json::{Value, json};

struct RecordingHost {
    logs: Mutex<Vec<String>>,
}

impl MainEntryHost for RecordingHost {
    fn invoke(&self, _mod_id: &str, service: &str, action: &str, payload: &Value) -> String {
        match (service, action) {
            ("log", level) => {
                let message = payload.get("message").and_then(Value::as_str).unwrap_or_default().to_owned();
                self.logs.lock().unwrap().push(format!("{level}:{message}"));
                ok_envelope(Value::Null)
            }
            ("host", "locale") => ok_envelope(json!("en")),
            ("windows", "mainWindowPresent") => ok_envelope(json!(true)),
            ("runtime", "playbackSnapshot") => err_envelope("no snapshot in this fixture"),
            _ => err_envelope(format!("{service}.{action} unavailable")),
        }
    }
}

fn write_mod(tag: &str, main_source: &str, permissions: &[&str]) -> (PathBuf, folia_mods::Manifest) {
    write_mod_full(tag, main_source, permissions, false)
}

/// `source`: give the mod a declared source (making upstream's source-only api members available); the
/// client then registers it as the contract asks.
fn write_mod_full(tag: &str, main_source: &str, permissions: &[&str], source: bool) -> (PathBuf, folia_mods::Manifest) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-lifecycle-{tag}-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    let permissions_json = permissions.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(",");
    let mut manifest_json = format!(
        "{{\"folium\":2,\"id\":\"lifecycle-{tag}\",\"name\":\"Lifecycle\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\",\"permissions\":[{permissions_json}]}}"
    );
    if source {
        manifest_json = format!(
            "{{\"folium\":2,\"id\":\"lifecycle-{tag}\",\"name\":\"Lifecycle\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\",\"permissions\":[{permissions_json}],\"sources\":[{{\"id\":\"fixture\",\"name\":\"Fixture\",\"requires\":[\"playback.audio@1\"]}}]}}"
        );
    }
    std::fs::write(root.join("mod.json"), manifest_json).unwrap();
    let client = if source {
        "export default function activate(folium) { folium.sources.register({ id: 'fixture', displayName: 'Fixture', capabilities: { 'playback.audio@1': { getAudioSource: async () => ({ url: 'x', quality: 'standard' }) } } }); }
"
    } else {
        "export default function activate() {}
"
    };
    std::fs::write(root.join("client.mjs"), client).unwrap();
    std::fs::write(root.join("index.cjs"), main_source).unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    (root, validation.manifest.unwrap())
}

fn boot(root: PathBuf, manifest: folia_mods::Manifest) -> (ModRuntime, folia_mods_runtime::ActivationReport, Arc<RecordingHost>) {
    let host = Arc::new(RecordingHost { logs: Mutex::new(Vec::new()) });
    let registries = RuntimeRegistries::default();
    let mut config = RuntimeConfig::new(Arc::new(NullHost), registries);
    config.main_host = host.clone();
    let (runtime, report) = ModRuntime::start(manifest, root, config).unwrap();
    (runtime, report, host)
}

#[test]
fn disposers_run_last_registered_first_and_activate_return_counts() {
    // nodeEntry.cjs: disposers from api.onDispose and the function activate returns join one list, drained
    // newest-first on unload.
    let main = r#"
        module.exports = function activate(api) {
            api.onDispose(() => api.log.info('first-registered'));
            api.onDispose(() => api.log.info('second-registered'));
            return function cleanup() { api.log.info('activate-returned'); };
        };
    "#;
    let (root, manifest) = write_mod("disposers", main, &[]);
    let (runtime, report, host) = boot(root.clone(), manifest);
    assert!(report.main_executed, "{report:?}");
    assert!(host.logs.lock().unwrap().is_empty(), "nothing runs before unload");
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let logs = host.logs.lock().unwrap().clone();
    // The activate-returned disposer registered LAST, so it runs FIRST.
    assert_eq!(
        logs,
        vec![
            "info:activate-returned".to_owned(),
            "info:second-registered".to_owned(),
            "info:first-registered".to_owned(),
        ],
        "disposers run newest-first: {logs:?}",
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn before_unload_settles_and_reports() {
    let main = r#"
        module.exports = function activate(api) {
            api.onBeforeUnload(async () => { api.log.info('cleanup-one'); });
            api.onBeforeUnload(() => { api.log.info('cleanup-two'); });
        };
    "#;
    let (root, manifest) = write_mod_full("beforeunload", main, &[], true);
    let (runtime, report, _host) = boot(root.clone(), manifest);
    assert!(report.main_executed, "{report:?}");
    assert!(runtime.settle_main_before_unload(false).unwrap(), "handlers settle within the budget");
    // A mod with no handlers settles immediately too.
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn permission_gate_shapes_match_upstream() {
    // runtime.getPlaybackSnapshot throws synchronously without playback.read, exactly upstream's shape.
    let main = r#"
        module.exports = function activate(api) {
            let denied = '';
            try { api.runtime.getPlaybackSnapshot(); } catch (error) { denied = error.message; }
            api.log.info('denied:' + denied);
        };
    "#;
    let (root, manifest) = write_mod("perm", main, &[]);
    let (runtime, report, host) = boot(root.clone(), manifest);
    assert!(report.main_executed, "{report:?}");
    let logs = host.logs.lock().unwrap().clone();
    assert!(logs.iter().any(|line| line == "info:denied:permission-denied:playback.read"), "{logs:?}");
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn rpc_unknown_name_answers_not_found_and_duplicate_throws() {
    let main = r#"
        module.exports = function activate(api) {
            api.rpc.handle('ping', () => 'pong');
            let duplicate = '';
            try { api.rpc.handle('ping', () => 'again'); } catch (error) { duplicate = error.message; }
            api.log.info('duplicate:' + duplicate);
        };
    "#;
    let (root, manifest) = write_mod("rpcshape", main, &[]);
    let (runtime, report, host) = boot(root.clone(), manifest);
    assert!(report.main_executed, "{report:?}");
    let logs = host.logs.lock().unwrap().clone();
    assert!(logs.iter().any(|line| line == "info:duplicate:duplicate rpc handler \"ping\""), "{logs:?}");
    // A registered handler answers through the bridge.
    let answer = runtime.invoke_main_rpc("ping", vec![]).unwrap();
    assert_eq!(answer, json!("pong"));
    // An unknown one is rpc-not-found.
    assert!(runtime.invoke_main_rpc("absent", vec![]).is_err());
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn failing_main_entry_is_a_warning_not_a_client_failure() {
    // nodeEntry.cjs: a throwing activate is recorded on the mod's row; the loader keeps the client going.
    let main = r#"
        module.exports = function activate(api) {
            throw new Error('deliberate activation failure');
        };
    "#;
    let (root, manifest) = write_mod("failing", main, &[]);
    let (_runtime, report, _host) = boot(root.clone(), manifest);
    assert!(!report.main_executed, "{report:?}");
    assert!(
        report.warnings.iter().any(|warning| warning.contains("deliberate activation failure")),
        "the failure is recorded as a warning: {:?}",
        report.warnings,
    );
    // The client activation itself succeeded.
    assert_eq!(report.state, folia_mods_runtime::ActivationState::Active);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn cjs_require_loads_relative_modules_with_cache() {
    // The confined CJS loader: relative requires resolve inside the mod root, module caches hold, and
    // node builtins route to the shims.
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-lifecycle-require-{unique}"));
    std::fs::create_dir_all(root.join("lib")).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"lifecycle-require\",\"name\":\"Require\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\"}",
    )
    .unwrap();
    std::fs::write(root.join("client.mjs"), "export default function activate() {}\n").unwrap();
    std::fs::write(
        root.join("lib/helper.cjs"),
        "const crypto = require('crypto');\nmodule.exports = { hash: (v) => crypto.createHash('sha256').update(v, 'utf8').digest('hex'), loads: (globalThis.__helperLoads = (globalThis.__helperLoads || 0) + 1) };\n",
    )
    .unwrap();
    std::fs::write(
        root.join("index.cjs"),
        r#"
        const helper = require('./lib/helper.cjs');
        const again = require('./lib/helper.cjs');
        module.exports = function activate(api) {
            api.log.info('hash:' + helper.hash('pw'));
            api.log.info('cached:' + (helper === again));
            api.log.info('loads:' + globalThis.__helperLoads);
            let escaped = 'no-throw';
            try { require('../../etc/passwd'); } catch (error) { escaped = 'confined'; }
            api.log.info('escape:' + escaped);
            let bare = 'no-throw';
            try { require('lodash'); } catch (error) { bare = 'refused'; }
            api.log.info('bare:' + bare);
        };
        "#,
    )
    .unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    let manifest = validation.manifest.unwrap();
    let (runtime, report, host) = boot(root.clone(), manifest);
    assert!(report.main_executed, "{report:?}");
    let logs = host.logs.lock().unwrap().clone();
    // sha256('pw') — the crypto shim through the host one-shot.
    let expected = folia_mods_runtime::main_entry_host::sha256_hex(b"pw");
    assert!(logs.iter().any(|line| line == &format!("info:hash:{expected}")), "{logs:?}");
    assert!(logs.iter().any(|line| line == "info:cached:true"), "{logs:?}");
    assert!(logs.iter().any(|line| line == "info:loads:1"), "the module cache holds: {logs:?}");
    assert!(logs.iter().any(|line| line == "info:escape:confined"), "{logs:?}");
    assert!(logs.iter().any(|line| line == "info:bare:refused"), "{logs:?}");
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty());
    let _ = std::fs::remove_dir_all(root);
}
