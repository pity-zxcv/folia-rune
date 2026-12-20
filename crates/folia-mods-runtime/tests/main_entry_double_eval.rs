//! Reproduction fixture for the production stall in the BotGuard eval chain: an rpc-driven main
//! handler performing TWO sequential hidden-webview evaluations inside one async chain — the exact
//! shape of createYtmTokenMinter's setUp (interpreter eval, then program eval). The host fixture
//! answers synchronously, as the production host does once the webview round-trip completes.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use folia_mods::validate_manifest;
use folia_mods_runtime::main_entry_host::{MainEntryHost, MainRpcRouter, err_envelope, ok_envelope};
use folia_mods_runtime::{ModRuntime, NullHost, RuntimeConfig, RuntimeRegistries};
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
            ("windows", "mainWindowPresent") => ok_envelope(json!(true)),
            ("windows", "createHidden") => ok_envelope(json!({ "id": 7 })),
            ("windows", "navigateHidden") => ok_envelope(Value::Null),
            ("windows", "evaluateHidden") => {
                // Mirror production: the first script (interpreter) yields true, the second
                // (program) a string answer — both synchronous once the round-trip ends.
                let code = payload.get("code").and_then(Value::as_str).unwrap_or_default();
                let result = if code.len() > 20000 { "true".to_owned() } else { json!("answer-token").to_string() };
                ok_envelope(json!({ "resultJson": result }))
            }
            ("windows", "hiddenIsDestroyed") => ok_envelope(json!(false)),
            ("windows", "destroyHidden") => ok_envelope(Value::Null),
            _ => err_envelope(format!("{service}.{action} unavailable")),
        }
    }
}

fn write_mod() -> (PathBuf, folia_mods::Manifest) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-doubleeval-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"doubleeval\",\"name\":\"DoubleEval\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\",\"permissions\":[],\"sources\":[{\"id\":\"fixture\",\"name\":\"Fixture\",\"requires\":[\"playback.audio@1\"]}]}",
    )
    .unwrap();
    std::fs::write(root.join("client.mjs"), "export default function activate(folium) { folium.sources.register({ id: 'fixture', displayName: 'Fixture', capabilities: { 'playback.audio@1': { getAudioSource: async () => ({ url: 'x', quality: 'standard' }) } } }); }
").unwrap();
    let main = r#"
        module.exports = function activate(api) {
            const evaluate = async (code) => {
                const window = api.windows.hidden({ session: 's', backgroundThrottling: false });
                await window.loadURL('https://www.youtube.com/');
                let timer;
                try {
                    return await Promise.race([
                        window.webContents.executeJavaScript(code, false),
                        new Promise((_resolve, reject) => { timer = setTimeout(() => reject(new Error('no answer')), 15000); }),
                    ]);
                } finally {
                    clearTimeout(timer);
                }
            };
            api.rpc.handle('mint', async () => {
                api.log.info('step:start');
                const first = await evaluate('x'.repeat(30000));
                api.log.info('step:first:' + String(first));
                const second = await evaluate('small');
                api.log.info('step:second:' + String(second));
                return { done: true };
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
fn two_sequential_hidden_evaluates_complete_inside_one_rpc() {
    let (root, manifest) = write_mod();
    let mod_id = manifest.id.clone();
    let host = Arc::new(FixtureHost { logs: Mutex::new(Vec::new()) });
    let router = Arc::new(MainRpcRouter::new());
    let mut config = RuntimeConfig::new(Arc::new(NullHost), RuntimeRegistries::default());
    config.main_host = host.clone();
    config.main_rpc_router = Some(router.clone());
    let (runtime, report) = ModRuntime::start(manifest, root, config).unwrap();
    assert!(report.main_executed);

    // Drive the handler cross-thread, the shell's exact shape.
    let (tx, rx) = std::sync::mpsc::channel();
    let router_thread = router.clone();
    std::thread::spawn(move || {
        tx.send(router_thread.call(&mod_id, "mint", vec![])).unwrap();
    });
    let answer = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
    assert_eq!(answer, json!({ "done": true }));
    let logs = host.logs.lock().unwrap().clone();
    assert!(logs.contains(&"info:step:first:true".to_owned()), "{logs:?}");
    assert!(logs.contains(&"info:step:second:answer-token".to_owned()), "{logs:?}");
    drop(runtime);
}
