#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use folia_mods::validate_manifest;
use folia_mods_runtime::{HostCall, HostError, ModRuntime, RuntimeConfig, RuntimeHost, RuntimeRegistries};
use serde_json::{Value, json};

struct ProbeHost;

impl RuntimeHost for ProbeHost {
    fn invoke(&self, call: HostCall) -> Result<Value, HostError> {
        match (call.service.as_str(), call.action.as_str()) {
            ("net", "fetch") => Ok(json!({"status":200,"statusText":"OK","headers":{},"body":"ok"})),
            ("storage", "set") => Ok(Value::Null),
            _ => Err(HostError::unavailable(&call.service)),
        }
    }
}

fn write_mod(register: bool) -> (folia_mods::Manifest, PathBuf) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let id = format!("source-exempt-{}-{register}-{unique}", std::process::id());
    let root = std::env::temp_dir().join(format!("folium-{id}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        format!(
            r#"{{"folium":2,"id":"{id}","name":"source exemption probe","version":"1.0.0","client":"client.mjs","sources":[{{"id":"fixture","name":"Fixture","requires":["search@1"]}}]}}"#
        ),
    )
    .unwrap();
    let registration = if register {
        r#"folium.sources.register({
  id: 'fixture', displayName: 'Fixture', capabilities: {
    'search@1': { searchSongs: async () => ({ items: [], total: 0, hasMore: false }) },
  },
});"#
    } else {
        ""
    };
    std::fs::write(
        root.join("client.mjs"),
        format!(
            r#"export default function activate(folium) {{
  {registration}
  folium.registries.commands.register({{ id: 'probe', label: 'Probe', run: async () => {{
    const out = {{}};
    try {{ await folium.net.fetch('https://example.test/'); out.net = 'ok'; }} catch (error) {{ out.net = error && error.message ? error.message : String(error); }}
    try {{ await folium.storage.set('x', 1); out.storage = 'ok'; }} catch (error) {{ out.storage = error && error.message ? error.message : String(error); }}
    return out;
  }} }});
}}
"#
        ),
    )
    .unwrap();
    let validation = validate_manifest(&std::fs::read_to_string(root.join("mod.json")).unwrap());
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    (validation.manifest.unwrap(), root)
}

fn probe(register: bool) -> (Value, Vec<String>) {
    let (manifest, root) = write_mod(register);
    let registries = RuntimeRegistries::default();
    let config = RuntimeConfig::new(Arc::new(ProbeHost), registries.clone());
    let (runtime, report) = ModRuntime::start(manifest, root.clone(), config).unwrap();
    let entry = registries.entries("commands").into_iter().find(|entry| entry.local_id == "probe").unwrap();
    let answer = runtime.invoke_command_token(&entry.token, json!({"values":{}})).unwrap();
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root);
    (answer, report.warnings)
}

#[test]
fn source_mod_registering_a_source_keeps_client_exemptions() {
    let (answer, warnings) = probe(true);
    assert_eq!(answer["net"], json!("ok"), "{answer}");
    assert_eq!(answer["storage"], json!("ok"), "{answer}");
    assert!(!warnings.iter().any(|warning| warning.contains("exemptions are taken back")), "{warnings:?}");
}

#[test]
fn source_mod_registering_none_loses_client_exemptions_but_stays_active() {
    let (answer, warnings) = probe(false);
    assert_eq!(answer["net"], json!("permission-denied:net.fetch"), "{answer}");
    assert_eq!(answer["storage"], json!("permission-denied:filesystem.data"), "{answer}");
    assert!(warnings.iter().any(|warning| warning.contains("activate ended without folium.sources.register")), "{warnings:?}");
    assert!(warnings.iter().any(|warning| warning.contains("exemptions are taken back")), "{warnings:?}");
}
