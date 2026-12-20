//! require(esm) fixtures: upstream loads the pinned vendor bundle (`vendor.<hash>.mjs` beside
//! index.cjs) through Node 22's require(esm). These tests drive generated mods whose main entries
//! require .mjs modules and report what they see through the log bridge — namespace shape, caching,
//! builtin shim imports, relative ESM chains, rejection of top-level-await graphs and escapes.
#![allow(clippy::unwrap_used)]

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
            _ => err_envelope(format!("{service}.{action} unavailable")),
        }
    }
}

fn boot_with_files(
    tag: &str,
    main_source: &str,
    extra_files: &[(&str, &str)],
) -> (Result<ModRuntime, String>, Arc<RecordingHost>) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-esm-{tag}-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"esm\",\"name\":\"Esm\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\"}",
    )
    .unwrap();
    std::fs::write(root.join("client.mjs"), "export default function activate() {}\n").unwrap();
    std::fs::write(root.join("index.cjs"), main_source).unwrap();
    for (name, content) in extra_files {
        std::fs::write(root.join(name), content).unwrap();
    }
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let host = Arc::new(RecordingHost { logs: Mutex::new(Vec::new()) });
    let mut config = RuntimeConfig::new(Arc::new(NullHost), RuntimeRegistries::default());
    config.main_host = host.clone();
    let outcome = ModRuntime::start(validation.manifest.unwrap(), root, config).map(|(runtime, _report)| runtime).map_err(|error| format!("{error}"));
    (outcome, host)
}

fn logs(host: &RecordingHost) -> Vec<String> {
    host.logs.lock().unwrap().clone()
}

#[test]
fn require_esm_returns_the_module_namespace_with_named_and_default_exports() {
    let main = r#"
        module.exports = function activate(api) {
            const vendor = require('./vendor.0123456789abcdef.mjs');
            api.log.info('answer:' + vendor.answer);
            api.log.info('label:' + vendor.default.label);
            api.log.info('same-namespace:' + (require('./vendor.0123456789abcdef.mjs') === vendor));
        };
    "#;
    let vendor = "export const answer = 42;\nexport default { label: 'youtubei-shaped' };\n";
    let (outcome, host) = boot_with_files("namespace", main, &[("vendor.0123456789abcdef.mjs", vendor)]);
    outcome.unwrap();
    let logs = logs(&host);
    assert!(logs.contains(&"info:answer:42".to_owned()), "{logs:?}");
    assert!(logs.contains(&"info:label:youtubei-shaped".to_owned()), "{logs:?}");
    // Node caches ES modules: a second require of the same file is the same namespace object.
    assert!(logs.contains(&"info:same-namespace:true".to_owned()), "{logs:?}");
}

#[test]
fn esm_modules_evaluate_once_per_mod() {
    let main = r#"
        module.exports = function activate(api) {
            require('./vendor.once.mjs');
            require('./vendor.once.mjs');
            const again = require('./vendor.once.mjs');
            api.log.info('evaluations:' + again.evaluations);
        };
    "#;
    let vendor = "globalThis.__evaluations = (globalThis.__evaluations || 0) + 1;\nexport const evaluations = globalThis.__evaluations;\n";
    let (outcome, host) = boot_with_files("once", main, &[("vendor.once.mjs", vendor)]);
    outcome.unwrap();
    assert!(logs(&host).contains(&"info:evaluations:1".to_owned()), "{:?}", logs(&host));
}

#[test]
fn esm_may_import_node_builtins_by_default_and_named_exports() {
    // youtubei.js's bundle keeps node builtins external; bundler output mixes
    // `import crypto from 'node:crypto'` and named members off them.
    let main = r#"
        module.exports = function activate(api) {
            const vendor = require('./vendor.builtins.mjs');
            api.log.info('digest:' + vendor.digestOf('abc'));
            api.log.info('named:' + vendor.namedWorks);
            api.log.info('buffered:' + vendor.buffered);
        };
    "#;
    let vendor = r#"import crypto from 'node:crypto';
import { createHash } from 'node:crypto';
import bufferDefault, { Buffer } from 'buffer';
export function digestOf(text) {
    return crypto.createHash('sha256').update(text).digest('hex');
}
export const namedWorks = typeof createHash === 'function';
export const buffered = bufferDefault.Buffer.from('ok', 'utf8').toString('utf8') + ':' + Buffer.byteLength('abc');
"#;
    let (outcome, host) = boot_with_files("builtins", main, &[("vendor.builtins.mjs", vendor)]);
    if let Err(error) = &outcome {
        panic!("activation failed: {error} (logs: {:?})", logs(&host));
    }
    let logs = logs(&host);
    assert!(
        logs.contains(&"info:digest:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_owned()),
        "{logs:?}"
    );
    assert!(logs.contains(&"info:named:true".to_owned()), "{logs:?}");
    assert!(logs.contains(&"info:buffered:ok:3".to_owned()), "{logs:?}");
}

#[test]
fn esm_relative_imports_resolve_inside_the_mod_tree() {
    let main = r#"
        module.exports = function activate(api) {
            const vendor = require('./vendor.chain.mjs');
            api.log.info('chained:' + vendor.chained);
        };
    "#;
    let vendor = "import { inner } from './helper.mjs';\nexport const chained = inner + '-outer';\n";
    let helper = "export const inner = 'inner-value';\n";
    let (outcome, host) = boot_with_files("chain", main, &[("vendor.chain.mjs", vendor), ("helper.mjs", helper)]);
    outcome.unwrap();
    assert!(logs(&host).contains(&"info:chained:inner-value-outer".to_owned()), "{:?}", logs(&host));
}

#[test]
fn top_level_await_graphs_are_rejected_like_nodes_err_require_async_module() {
    let main = r#"
        module.exports = function activate(api) {
            try {
                require('./vendor.tla.mjs');
                api.log.info('tla:not-rejected');
            } catch (error) {
                api.log.info('tla:' + error.message);
            }
        };
    "#;
    let vendor = "await Promise.resolve();\nexport const never = 1;\n";
    let (outcome, host) = boot_with_files("tla", main, &[("vendor.tla.mjs", vendor)]);
    outcome.unwrap();
    let logs = logs(&host);
    assert!(logs.iter().any(|line| line.starts_with("info:tla:") && line.contains("top-level await")), "{logs:?}");
    assert!(!logs.contains(&"info:tla:not-rejected".to_owned()), "{logs:?}");
}

#[test]
fn require_esm_cannot_escape_the_mod_directory() {
    let main = r#"
        module.exports = function activate(api) {
            try {
                require('../outside.mjs');
                api.log.info('escape:not-rejected');
            } catch (error) {
                api.log.info('escape:rejected');
            }
        };
    "#;
    let (outcome, host) = boot_with_files("escape", main, &[]);
    outcome.unwrap();
    assert!(logs(&host).contains(&"info:escape:rejected".to_owned()), "{:?}", logs(&host));
}

#[test]
fn import_of_an_unshimmed_builtin_fails_the_require() {
    let main = r#"
        module.exports = function activate(api) {
            try {
                require('./vendor.wt.mjs');
                api.log.info('wt:not-rejected');
            } catch (error) {
                api.log.info('wt:rejected');
            }
        };
    "#;
    let vendor = "import wt from 'node:worker_threads';
export const x = wt;
";
    let (outcome, host) = boot_with_files("unshimmed", main, &[("vendor.wt.mjs", vendor)]);
    outcome.unwrap();
    assert!(logs(&host).contains(&"info:wt:rejected".to_owned()), "{:?}", logs(&host));
}

#[test]
fn require_of_a_missing_mjs_throws_cannot_find_module() {
    let main = r#"
        module.exports = function activate(api) {
            try {
                require('./vendor.missing.mjs');
                api.log.info('missing:not-rejected');
            } catch (error) {
                api.log.info('missing:' + (error.message.indexOf('Cannot find module') >= 0));
            }
        };
    "#;
    let (outcome, host) = boot_with_files("missing", main, &[]);
    outcome.unwrap();
    assert!(logs(&host).contains(&"info:missing:true".to_owned()), "{:?}", logs(&host));
}
