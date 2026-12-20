//! The `api.windows.hidden` JS facade: shape, evaluate JSON round-trip, destroy
//! semantics — driven through a generated mod against an in-memory fixture of
//! the host actions (the real WebView2 backing is integration-tested app-side
//! in `hidden_window_surface.rs`).
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use folia_mods::validate_manifest;
use folia_mods_runtime::main_entry_host::{MainEntryHost, err_envelope, ok_envelope};
use folia_mods_runtime::{ModRuntime, NullHost, RuntimeConfig, RuntimeRegistries};
use serde_json::{Value, json};

struct FixtureHost {
    logs: Mutex<Vec<String>>,
    destroyed: Mutex<bool>,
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
                // The real host answers the JSON-encoded script result; the
                // fixture echoes a shaped value so the facade's parse is tested.
                ok_envelope(json!({ "resultJson": "{\"answer\":42,\"tags\":[\"a\",\"b\"]}" }))
            }
            ("windows", "destroyHidden") => {
                *self.destroyed.lock().unwrap() = true;
                ok_envelope(Value::Null)
            }
            ("windows", "hiddenIsDestroyed") => {
                let gone = *self.destroyed.lock().unwrap();
                ok_envelope(json!(gone))
            }
            _ => err_envelope(format!("{service}.{action} unavailable")),
        }
    }
}

fn write_mod(main_source: &str) -> (PathBuf, folia_mods::Manifest) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-windows-facade-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"windows-facade\",\"name\":\"Windows\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\",\"permissions\":[],\"sources\":[{\"id\":\"fixture\",\"name\":\"Fixture\",\"requires\":[\"playback.audio@1\"]}]}",
    )
    .unwrap();
    // api.windows is source-only upstream (sourceApi.cjs); the mod must declare
    // and register a source for the surface to exist at all.
    std::fs::write(root.join("client.mjs"), "export default function activate(folium) { folium.sources.register({ id: 'fixture', displayName: 'Fixture', capabilities: { 'playback.audio@1': { getAudioSource: async () => ({ url: 'x', quality: 'standard' }) } } }); }\n").unwrap();
    std::fs::write(root.join("index.cjs"), main_source).unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    (root, validation.manifest.unwrap())
}

#[test]
fn hidden_facade_evaluates_and_destroys() {
    let main = r#"
        module.exports = function activate(api) {
            const window = api.windows.hidden({ session: 'folia-ytm-sandbox', backgroundThrottling: false });
            window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
            window.webContents.setWebRTCIPHandlingPolicy('disable_non_proxied_udp');
            window.loadURL('https://www.youtube.com/').then(() => {
                return window.webContents.executeJavaScript('(async () => ({}))()');
            }).then((result) => {
                api.log.info('result:' + JSON.stringify(result));
                api.log.info('destroyed-before:' + window.isDestroyed());
                window.destroy();
                api.log.info('destroyed-after:' + window.isDestroyed());
            }).catch((error) => api.log.error('facade-failed:' + error.message));
        };
    "#;
    let (root, manifest) = write_mod(main);
    let host = Arc::new(FixtureHost { logs: Mutex::new(Vec::new()), destroyed: Mutex::new(false) });
    let registries = RuntimeRegistries::default();
    let mut config = RuntimeConfig::new(Arc::new(NullHost), registries);
    config.main_host = host.clone();
    let (runtime, report) = ModRuntime::start(manifest, root.clone(), config).unwrap();
    assert!(report.main_executed, "{report:?}");
    // The promise chain settles on the worker's own pump; give it one beat.
    std::thread::sleep(std::time::Duration::from_millis(500));
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let logs = host.logs.lock().unwrap().clone();
    assert!(
        logs.contains(&"info:result:{\"answer\":42,\"tags\":[\"a\",\"b\"]}".to_owned()),
        "structured-clone-shaped result round-trips: {logs:?}"
    );
    assert!(logs.contains(&"info:destroyed-before:false".to_owned()), "{logs:?}");
    assert!(logs.contains(&"info:destroyed-after:true".to_owned()), "{logs:?}");
    assert!(!logs.iter().any(|line| line.starts_with("error:facade-failed")), "{logs:?}");
    let _ = std::fs::remove_dir_all(root);
}
