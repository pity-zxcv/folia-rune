// Dependency-plan driven lifecycle for activated mods. This module executes no discovery or trust
// decision itself; it consumes the verified output of folia-mods.

use std::collections::BTreeMap;

use folia_mods::{Discovery, LoadPlan, Manifest};

use crate::error::RuntimeError;
use crate::registry::RuntimeRegistries;
use crate::runtime::{ActivationReport, ModRuntime, RuntimeConfig};

#[derive(Debug, Default)]
pub struct ManagerReport {
    pub started: BTreeMap<String, ActivationReport>,
    pub failed: BTreeMap<String, String>,
    pub skipped: BTreeMap<String, String>,
}

/// Owns active runtimes. Shutdown is reverse activation order, so dependent clients are torn down
/// before the libraries and sources they may call.
pub struct ModRuntimeManager {
    config: RuntimeConfig,
    active: BTreeMap<String, ModRuntime>,
    activation_order: Vec<String>,
}

impl ModRuntimeManager {
    pub fn new(config: RuntimeConfig) -> Self {
        Self { config, active: BTreeMap::new(), activation_order: Vec::new() }
    }

    pub fn registries(&self) -> RuntimeRegistries {
        self.config.registries.clone()
    }

    /// Starts the loadable part of a verified load plan. Source mods are activated as a stable first
    /// group, matching the original client loader; relative order inside each group remains the
    /// dependency-first order produced by folia-mods.
    pub fn start_plan(&mut self, discoveries: &BTreeMap<String, Discovery>, plan: &LoadPlan) -> ManagerReport {
        self.start_plan_with(discoveries, plan, |_mod_id, _manifest, _config| {})
    }

    /// Starts a plan while letting the embedding host specialize each mod's
    /// runtime config. Source ids/states are per-mod facts upstream; sharing
    /// one config would collide whenever two manifests use the same local id.
    pub fn start_plan_with<F>(
        &mut self,
        discoveries: &BTreeMap<String, Discovery>,
        plan: &LoadPlan,
        mut configure: F,
    ) -> ManagerReport
    where
        F: FnMut(&str, &Manifest, &mut RuntimeConfig),
    {
        let mut report = ManagerReport::default();
        let by_id: BTreeMap<&str, &Discovery> = discoveries
            .values()
            .filter_map(|discovery| discovery.manifest.as_ref().map(|manifest| (manifest.id.as_str(), discovery)))
            .collect();
        let mut ordered = Vec::new();
        ordered.extend(plan.order.iter().filter(|id| by_id.get(id.as_str()).and_then(|d| d.manifest.as_ref()).is_some_and(|m| m.is_source_mod())));
        ordered.extend(plan.order.iter().filter(|id| !by_id.get(id.as_str()).and_then(|d| d.manifest.as_ref()).is_some_and(|m| m.is_source_mod())));
        for (mod_id, failures) in &plan.failures {
            report.skipped.insert(mod_id.clone(), failures.join("; "));
        }
        for mod_id in ordered {
            let Some(discovery) = by_id.get(mod_id.as_str()).copied() else {
                report.skipped.insert(mod_id.clone(), "mod was not discovered".to_owned());
                continue;
            };
            let Some(manifest) = discovery.manifest.clone() else {
                report.skipped.insert(mod_id.clone(), "mod has no valid manifest".to_owned());
                continue;
            };
            if self.active.contains_key(&manifest.id) {
                report.skipped.insert(manifest.id.clone(), "mod is already active".to_owned());
                continue;
            }
            let mut config = self.config.clone();
            configure(&manifest.id, &manifest, &mut config);
            match ModRuntime::start(manifest.clone(), discovery.dir_path.clone(), config) {
                Ok((runtime, activation)) => {
                    self.active.insert(manifest.id.clone(), runtime);
                    self.activation_order.push(manifest.id.clone());
                    report.started.insert(manifest.id, activation);
                }
                Err(error) => {
                    report.failed.insert(manifest.id, error.to_string());
                }
            }
        }
        report
    }

    /// Dispatches one Folium hook through the registry's global priority order.
    /// Every registration receives the event produced by the previous registration.
    /// `await_handlers` is upstream's beforePlay behavior; synchronous hooks pass false.
    pub fn dispatch_hook(
        &self,
        name: &str,
        event: serde_json::Value,
        await_handlers: bool,
        stop: &dyn Fn(&serde_json::Value) -> bool,
    ) -> (serde_json::Value, Vec<String>) {
        let (event, errors, _) = self.dispatch_hook_with_state(name, event, await_handlers, stop);
        (event, errors)
    }

    /// Hook dispatch plus function-backed hook state. `playback.beforePlay`'s cancel/replaceWith
    /// closures cannot cross a JSON worker boundary; the bootstrap reduces them to this state object
    /// and the manager threads it through later registrations exactly as the shared upstream event does.
    pub fn dispatch_hook_with_state(
        &self,
        name: &str,
        event: serde_json::Value,
        await_handlers: bool,
        stop: &dyn Fn(&serde_json::Value) -> bool,
    ) -> (serde_json::Value, Vec<String>, serde_json::Value) {
        let mut event = event;
        let mut errors = Vec::new();
        let mut hook_state = serde_json::Map::new();
        for registration in self.config.registries.event_registrations(name) {
            if stop(&event) {
                break;
            }
            let Some(runtime) = self.active.get(&registration.mod_id) else { continue };
            let mut transport = event.clone();
            if !hook_state.is_empty()
                && let Some(object) = transport.as_object_mut()
            {
                object.insert("__foliumHookState".to_owned(), serde_json::Value::Object(hook_state.clone()));
            }
            match runtime.invoke_hook_token(&registration.token, transport, await_handlers) {
                Ok(report) => {
                    if let Some(mut next) = report.get("event").cloned() {
                        if let Some(object) = next.as_object_mut() {
                            object.remove("__foliumHookState");
                        }
                        event = next;
                    }
                    if let Some(state) = report.get("hookState").and_then(serde_json::Value::as_object) {
                        if state.get("cancelled") == Some(&serde_json::Value::Bool(true)) {
                            hook_state.insert("cancelled".to_owned(), serde_json::Value::Bool(true));
                        }
                        if let Some(replacement) = state.get("replacement") {
                            hook_state.insert("replacement".to_owned(), replacement.clone());
                        }
                    }
                    errors.extend(
                        report
                            .get("errors")
                            .and_then(serde_json::Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(serde_json::Value::as_str)
                            .map(|error| format!("{}: {error}", registration.mod_id)),
                    );
                }
                Err(error) => errors.push(format!("{}: {error}", registration.mod_id)),
            }
            if hook_state.get("cancelled") == Some(&serde_json::Value::Bool(true)) {
                break;
            }
        }
        (event, errors, serde_json::Value::Object(hook_state))
    }

    pub fn has_event_handlers(&self, name: &str) -> bool {
        self.config.registries.has_event_handlers(name)
    }

    pub fn runtime(&self, mod_id: &str) -> Option<&ModRuntime> {
        self.active.get(mod_id)
    }

    pub fn active_ids(&self) -> Vec<String> {
        self.activation_order.clone()
    }

    pub fn stop_mod(&mut self, mod_id: &str) -> Result<Vec<String>, RuntimeError> {
        let Some(runtime) = self.active.remove(mod_id) else { return Ok(Vec::new()) };
        self.activation_order.retain(|id| id != mod_id);
        runtime.stop()
    }

    /// Stops in reverse activation order and returns teardown errors by mod id.
    pub fn shutdown(&mut self) -> BTreeMap<String, Vec<String>> {
        let mut errors = BTreeMap::new();
        for mod_id in self.activation_order.iter().rev().cloned().collect::<Vec<_>>() {
            if let Some(runtime) = self.active.remove(&mod_id) {
                match runtime.stop() {
                    Ok(mod_errors) if !mod_errors.is_empty() => {
                        errors.insert(mod_id, mod_errors);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        errors.insert(mod_id, vec![error.to_string()]);
                    }
                }
            }
        }
        self.activation_order.clear();
        errors
    }
}

impl Drop for ModRuntimeManager {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ModRuntime, RuntimeConfig, RuntimeRegistries};
    use folia_mods::validate_manifest;
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn write_mod(name: &str, client: &str) -> PathBuf {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("folia-hook-test-{name}-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("mod.json"), format!(r#"{{"folium":1,"id":"{name}","name":"{name}","version":"1.0.0","client":"client.mjs"}}"#)).unwrap();
        std::fs::write(root.join("client.mjs"), client).unwrap();
        root
    }

    fn manifest(root: &Path) -> Manifest {
        validate_manifest(&std::fs::read_to_string(root.join("mod.json")).unwrap()).manifest.unwrap()
    }

    #[test]
    fn hook_dispatch_uses_global_priority_order_even_within_one_mod() {
        let registries = RuntimeRegistries::default();
        let host = Arc::new(crate::NullHost);
        let mut manager = ModRuntimeManager::new(RuntimeConfig::new(host.clone(), registries.clone()));
        let root_a = write_mod("hook-a", r#"export default function activate(folium) {
    folium.events.on('lyrics.transform', (event) => { event.order += 'A-high;'; }, { priority: 'highest' });
    folium.events.on('lyrics.transform', (event) => { event.order += 'A-low;'; }, { priority: 'low' });
}
"#);
        let root_b = write_mod("hook-b", r#"export default function activate(folium) {
    folium.events.on('lyrics.transform', (event) => { event.order += 'B-normal;'; });
}
"#);
        let (runtime_a, _) = ModRuntime::start(manifest(&root_a), root_a.clone(), RuntimeConfig::new(host.clone(), registries.clone())).unwrap();
        let (runtime_b, _) = ModRuntime::start(manifest(&root_b), root_b.clone(), RuntimeConfig::new(host, registries.clone())).unwrap();
        manager.active.insert("hook-a".to_owned(), runtime_a);
        manager.activation_order.push("hook-a".to_owned());
        manager.active.insert("hook-b".to_owned(), runtime_b);
        manager.activation_order.push("hook-b".to_owned());
        assert!(manager.has_event_handlers("lyrics.transform"));
        let (event, errors) = manager.dispatch_hook("lyrics.transform", json!({"order":""}), false, &|_| false);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(event.get("order").and_then(serde_json::Value::as_str), Some("A-high;B-normal;A-low;"));
        let _ = manager.shutdown();
        let _ = std::fs::remove_dir_all(root_a);
        let _ = std::fs::remove_dir_all(root_b);
    }

    #[test]
    fn before_play_state_cancels_the_remaining_chain() {
        let registries = RuntimeRegistries::default();
        let host = Arc::new(crate::NullHost);
        let mut manager = ModRuntimeManager::new(RuntimeConfig::new(host.clone(), registries.clone()));
        let root_a = write_mod("before-a", r#"export default function activate(folium) {
    folium.events.on('playback.beforePlay', async (event) => {
        event.replaceWith({ title: 'Replacement', ref: 'replacement-ref' });
        await Promise.resolve();
        event.cancel();
    });
}
"#);
        let root_b = write_mod("before-b", r#"export default function activate(folium) {
    folium.events.on('playback.beforePlay', (event) => { event.ranLow = true; }, { priority: 'low' });
}
"#);
        let (runtime_a, _) = ModRuntime::start(manifest(&root_a), root_a.clone(), RuntimeConfig::new(host.clone(), registries.clone())).unwrap();
        let (runtime_b, _) = ModRuntime::start(manifest(&root_b), root_b.clone(), RuntimeConfig::new(host, registries.clone())).unwrap();
        manager.active.insert("before-a".to_owned(), runtime_a);
        manager.activation_order.push("before-a".to_owned());
        manager.active.insert("before-b".to_owned(), runtime_b);
        manager.activation_order.push("before-b".to_owned());
        let (event, errors, state) = manager.dispatch_hook_with_state("playback.beforePlay", json!({"song":{"title":"Original"}}), true, &|_| false);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(state.get("cancelled"), Some(&json!(true)));
        assert_eq!(state.pointer("/replacement/ref").and_then(serde_json::Value::as_str), Some("replacement-ref"));
        assert!(event.get("ranLow").is_none(), "{event}");
        let _ = manager.shutdown();
        let _ = std::fs::remove_dir_all(root_a);
        let _ = std::fs::remove_dir_all(root_b);
    }
}
