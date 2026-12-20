// Shared, runtime-neutral registry metadata. Executable JavaScript objects never leave their worker;
// these entries carry the validated declarative half plus a token only that worker can resolve.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use folia_mods::Manifest;
use serde_json::Value;

use crate::error::RuntimeError;

pub const REGISTRY_KINDS: [&str; 11] = [
    "visualizers",
    "tunings",
    "commands",
    "backgrounds",
    "stageLayers",
    "settingsSections",
    "playerPanelTabs",
    "homeTabs",
    "progressButtons",
    "progressLayers",
    "styles",
];

#[derive(Debug, Clone, PartialEq)]
pub struct RegistryEntry {
    pub kind: String,
    /// `modid:name`, the public Folium id.
    pub id: String,
    pub mod_id: String,
    pub local_id: String,
    pub token: String,
    pub generation: u64,
    pub definition: Value,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SourceRuntimeState {
    #[default]
    Enabled,
    Matching,
    Disabled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SourceRegistration {
    pub token: String,
    pub generation: u64,
    pub mod_id: String,
    pub local_id: String,
    /// The host-wide source id, normally `folium.<mod>.<source>` or a resolved takeover/override id.
    pub host_id: String,
    pub display_name: String,
    pub short_name: String,
    /// Capability key (`search@1`) -> member names present in the registered object.
    pub capabilities: BTreeMap<String, Vec<String>>,
    /// Standard capabilities this host implements at the requested version. Unknown/unsupported ones are absent.
    pub supported_capabilities: BTreeSet<String>,
    pub state: SourceRuntimeState,
    pub definition: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EventRegistration {
    pub event: String,
    pub mod_id: String,
    pub token: String,
    pub generation: u64,
    pub priority: String,
    pub sequence: u64,
}

impl EventRegistration {
    fn rank(&self) -> u8 {
        match self.priority.as_str() {
            "highest" => 0,
            "high" => 1,
            "normal" => 2,
            "low" => 3,
            "lowest" => 4,
            _ => 2,
        }
    }
}


fn executable_flag(executable: Option<&Value>, key: &str) -> bool {
    executable.and_then(|value| value.get(key)).and_then(Value::as_bool) == Some(true)
}

fn validation_error(error: Value) -> RuntimeError {
    RuntimeError::Protocol(error.get("message").and_then(Value::as_str).unwrap_or("invalid registration").to_owned())
}

fn sonnet_tunables() -> Value {
    let tunable = serde_json::json!({"min":0,"max":3,"identity":1});
    serde_json::json!({
        "cameraScale": tunable,
        "motionScale": tunable,
        "breathScale": tunable,
        "parallaxScale": tunable,
        "mgSwimScale": tunable,
        "driftScale": tunable,
        "caScale": tunable,
        "ghostScale": tunable,
        "transitionMotionScale": tunable,
        "transitionBlurScale": tunable,
        "transitionGlitchScale": tunable,
    })
}

#[derive(Default)]
struct RegistryState {
    entries: BTreeMap<(String, String), RegistryEntry>,
    tokens: BTreeMap<(String, String), (String, String)>,
    sources: BTreeMap<String, SourceRegistration>,
    events: Vec<EventRegistration>,
    tuning_owners: folia_mods::FoliumTuningKeyOwners,
    next_event_sequence: u64,
}

/// Cloneable registry database shared by every mod worker and the embedding application.
#[derive(Clone, Default)]
pub struct RuntimeRegistries {
    inner: Arc<Mutex<RegistryState>>,
    /// The shared cost record every runtime of these registries feeds; the shell reads
    /// upstream's cost-line inputs from it. Outside the registry mutex: failures are
    /// counted on hot paths and must never queue behind registry reads.
    cost: crate::cost::CostBook,
}

impl RuntimeRegistries {
    /// The shared cost record (upstream guard.ts / guard.cjs / status.ts counters).
    pub fn cost(&self) -> crate::cost::CostBook {
        self.cost.clone()
    }

    pub fn register(
        &self,
        kind: &str,
        manifest: &Manifest,
        token: &str,
        generation: u64,
        definition: Value,
        executable: Option<&Value>,
    ) -> Result<RegistryEntry, RuntimeError> {
        if !REGISTRY_KINDS.contains(&kind) {
            return Err(RuntimeError::Protocol(format!("unknown registry kind {kind}")));
        }
        if kind == "stageLayers" && !manifest.permissions.iter().any(|permission| permission == "stageLayers") {
            return Err(RuntimeError::PermissionDenied("stageLayers".to_owned()));
        }
        let local_id = definition.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
        if !valid_local_id(&local_id) {
            return Err(RuntimeError::Protocol(format!("[Folium] {kind}.register: id must match /^[a-z0-9][a-z0-9-]*$/")));
        }
        let id = format!("{}:{local_id}", manifest.id);
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (kind.to_owned(), id.clone());
        if state.entries.contains_key(&key) {
            return Err(RuntimeError::Protocol(format!("[Folium] {kind}.register: duplicate id \"{id}\"")));
        }
        let mut definition = definition;
        if kind == "commands" {
            if executable.and_then(|value| value.get("run")).and_then(Value::as_bool) != Some(true) {
                return Err(RuntimeError::Protocol("commands.register: run must be a function".to_owned()));
            }
            // Upstream validates the schema once at registration and stores the
            // sanitized copy; malformed entries never reach a command surface.
            let params = folia_mods::sanitize_folium_params(definition.get("params").unwrap_or(&Value::Null), false, |_, _| {});
            let ignored_shortcut = definition.get("globalShortcut") == Some(&Value::Bool(true)) && !params.is_empty();
            definition["params"] = Value::Array(params);
            if ignored_shortcut {
                definition["globalShortcut"] = Value::Bool(false);
            }
        }
        if kind == "settingsSections" {
            let settings = folia_mods::sanitize_folium_params(definition.get("settings").unwrap_or(&Value::Null), true, |_, _| {});
            if settings.is_empty() {
                return Err(RuntimeError::Protocol("settingsSections.register: settings must declare at least one valid field".to_owned()));
            }
            if executable.and_then(|value| value.get("settingsPanel")).and_then(Value::as_bool) == Some(false) {
                return Err(RuntimeError::Protocol("settingsSections.register: settingsPanel must be a mount function".to_owned()));
            }
            definition["settings"] = Value::Array(settings);
        }
        if kind == "visualizers" {
            let settings = folia_mods::sanitize_folium_params(definition.get("settings").unwrap_or(&Value::Null), false, |_, _| {});
            if let Err(error) = folia_mods::validate_visualizer_registration(
                executable_flag(executable, "mount"),
                executable_flag(executable, "settingsPanelPresent"),
                executable_flag(executable, "settingsPanelFunction"),
                settings.len(),
            ) {
                return Err(validation_error(error));
            }
            definition["settings"] = Value::Array(settings);
        }
        if kind == "backgrounds" {
            let settings = folia_mods::sanitize_folium_params(definition.get("settings").unwrap_or(&Value::Null), false, |_, _| {});
            if let Err(error) = folia_mods::validate_background_registration(
                executable_flag(executable, "mount"),
                executable_flag(executable, "settingsPanelTruthy"),
                settings.len(),
            ) {
                return Err(validation_error(error));
            }
            definition["settings"] = Value::Array(settings);
        }
        if kind == "playerPanelTabs"
            && let Err(error) = folia_mods::validate_player_panel_tab(executable_flag(executable, "mount"))
        {
            return Err(validation_error(error));
        }
        if kind == "homeTabs" {
            if !executable_flag(executable, "mount") {
                return Err(RuntimeError::Protocol("homeTabs.register: mount must be a function".to_owned()));
            }
            if !executable_flag(executable, "homeLabelValid") {
                return Err(RuntimeError::Protocol("homeTabs.register: label must contain localized text".to_owned()));
            }
            if executable_flag(executable, "homeOrderInvalid") {
                return Err(RuntimeError::Protocol("homeTabs.register: order must be finite".to_owned()));
            }
        }
        if kind == "progressButtons" {
            let slot = definition.get("slot").and_then(Value::as_str).unwrap_or("");
            let hide_present_nonbool = executable_flag(executable, "progressHideNonBoolean");
            if let Err(error) = folia_mods::validate_progress_button(slot, executable_flag(executable, "mount"), None, hide_present_nonbool) {
                return Err(validation_error(error));
            }
        }
        if kind == "progressLayers"
            && let Err(error) = folia_mods::validate_progress_layer(executable_flag(executable, "mount"))
        {
            return Err(validation_error(error));
        }
        if kind == "stageLayers" {
            let slot = definition.get("slot").and_then(Value::as_str).unwrap_or("");
            if let Err(error) = folia_mods::validate_stage_layer(slot, executable_flag(executable, "mount")) {
                return Err(validation_error(error));
            }
        }
        if kind == "styles" {
            let css = definition.get("css").and_then(Value::as_str);
            if css.is_none() {
                return Err(RuntimeError::Protocol("styles.register: css must be a string".to_owned()));
            }
            if css.is_some_and(|css| css.encode_utf16().count() > 64 * 1024) {
                return Err(RuntimeError::Protocol("styles.register: css is limited to 65536 characters".to_owned()));
            }
        }
        if kind == "tunings" {
            let target = definition.get("target").and_then(Value::as_str).unwrap_or("");
            let tunables = (target == "sonnet").then(sonnet_tunables);
            let settings_input = definition.get("settings").cloned().unwrap_or(Value::Null);
            match folia_mods::validate_folium_tuning(&id, target, &settings_input, tunables.as_ref(), &state.tuning_owners, |_, _| {}) {
                Ok(settings) => definition["settings"] = Value::Array(settings),
                Err(error) => return Err(validation_error(error)),
            }
        }
        let entry = RegistryEntry {
            kind: kind.to_owned(),
            id: id.clone(),
            mod_id: manifest.id.clone(),
            local_id,
            token: token.to_owned(),
            generation,
            definition,
        };
        if kind == "tunings" {
            let target = entry.definition.get("target").and_then(Value::as_str).unwrap_or("");
            let keys = entry
                .definition
                .get("settings")
                .and_then(Value::as_array)
                .map(|settings| settings.iter().filter_map(|setting| setting.get("key").and_then(Value::as_str).map(str::to_owned)).collect::<Vec<_>>())
                .unwrap_or_default();
            state.tuning_owners.claim_keys(target, &id, &keys);
        }
        state.tokens.insert((manifest.id.clone(), token.to_owned()), (kind.to_owned(), id.clone()));
        state.entries.insert(key, entry.clone());
        Ok(entry)
    }

    /// Records one event handler subscription. The executable handler stays in its worker;
    /// this row only gives the host upstream's global priority/registration ordering.
    pub fn register_event(&self, mod_id: &str, generation: u64, event: &str, token: &str, priority: &str) {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        state.events.retain(|entry| !(entry.mod_id == mod_id && entry.token == token));
        state.next_event_sequence += 1;
        let sequence = state.next_event_sequence;
        state.events.push(EventRegistration {
            event: event.to_owned(),
            mod_id: mod_id.to_owned(),
            token: token.to_owned(),
            generation,
            priority: priority.to_owned(),
            sequence,
        });
    }

    pub fn unregister_event(&self, mod_id: &str, token: &str) {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        state.events.retain(|entry| !(entry.mod_id == mod_id && entry.token == token));
    }

    /// Upstream handler ordering for one event: priority rank first, registration order inside a rank.
    pub fn event_registrations(&self, event: &str) -> Vec<EventRegistration> {
        let state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let mut registrations = state.events.iter().filter(|entry| entry.event == event).cloned().collect::<Vec<_>>();
        registrations.sort_by_key(|entry| (entry.rank(), entry.sequence));
        registrations
    }

    pub fn has_event_handlers(&self, event: &str) -> bool {
        let state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        state.events.iter().any(|entry| entry.event == event)
    }

    pub fn unregister(&self, mod_id: &str, token: &str) -> bool {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((kind, id)) = state.tokens.remove(&(mod_id.to_owned(), token.to_owned())) else { return false };
        let is_tuning = kind == "tunings";
        let removed = state.entries.remove(&(kind, id.clone()));
        if is_tuning && let Some(entry) = &removed {
            let target = entry.definition.get("target").and_then(Value::as_str).unwrap_or("");
            state.tuning_owners.release_keys(target, &id);
        }
        removed.is_some()
    }

    pub fn unregister_mod(&self, mod_id: &str) {
        self.unregister_matching(mod_id, None);
    }

    /// Removes only one activation generation. A stale worker must never tear down a newer activation
    /// of the same mod that already reused its registry ids.
    pub fn unregister_mod_generation(&self, mod_id: &str, generation: u64) {
        self.unregister_matching(mod_id, Some(generation));
    }

    fn unregister_matching(&self, mod_id: &str, generation: Option<u64>) {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let owned = |entry_generation: u64| generation.is_none_or(|wanted| wanted == entry_generation);
        let keys: Vec<(String, String)> = state
            .entries
            .values()
            .filter(|entry| entry.mod_id == mod_id && owned(entry.generation))
            .map(|entry| (entry.kind.clone(), entry.id.clone()))
            .collect();
        for key in keys {
            if key.0 == "tunings" && let Some(entry) = state.entries.get(&key) {
                let target = entry.definition.get("target").and_then(Value::as_str).unwrap_or("").to_owned();
                state.tuning_owners.release_keys(&target, &key.1);
            }
            state.entries.remove(&key);
        }
        let live_tokens: std::collections::BTreeSet<(String, String)> = state
            .entries
            .values()
            .filter(|entry| entry.mod_id == mod_id)
            .map(|entry| (entry.mod_id.clone(), entry.token.clone()))
            .collect();
        state.tokens.retain(|key, _| key.0 != mod_id || live_tokens.contains(key));
        let sources: Vec<String> = state
            .sources
            .values()
            .filter(|source| source.mod_id == mod_id && owned(source.generation))
            .map(|source| source.host_id.clone())
            .collect();
        for host_id in sources {
            state.sources.remove(&host_id);
        }
        state.events.retain(|entry| entry.mod_id != mod_id || !owned(entry.generation));
    }

    pub fn entries(&self, kind: &str) -> Vec<RegistryEntry> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .values()
            .filter(|entry| entry.kind == kind)
            .cloned()
            .collect()
    }

    pub fn entry(&self, kind: &str, id: &str) -> Option<RegistryEntry> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .get(&(kind.to_owned(), id.to_owned()))
            .cloned()
    }

    pub fn register_source(
        &self,
        manifest: &Manifest,
        token: &str,
        generation: u64,
        definition: Value,
        capabilities: BTreeMap<String, Vec<String>>,
        host_ids: &BTreeMap<String, String>,
        states: &BTreeMap<String, SourceRuntimeState>,
    ) -> Result<SourceRegistration, RuntimeError> {
        if !manifest.is_source_mod() {
            return Err(RuntimeError::Protocol("not-a-source-mod: sources.register is for a mod that declares sources".to_owned()));
        }
        let local_id = definition
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| RuntimeError::Protocol("sources.register: id must be the id of a source in mod.json".to_owned()))?
            .to_owned();
        let _declared = manifest
            .sources
            .as_ref()
            .and_then(|sources| sources.iter().find(|source| source.id == local_id))
            .ok_or_else(|| {
                RuntimeError::Protocol(format!("sources.register: \"{local_id}\" is not a source of this mod's mod.json"))
            })?;
        if capabilities.is_empty() {
            return Err(RuntimeError::Protocol("sources.register: capabilities must not be empty".to_owned()));
        }
        for (capability, members) in &capabilities {
            if !valid_capability_key(capability, &manifest.id) {
                return Err(RuntimeError::Protocol(format!("sources.register: unsupported capability key \"{capability}\"")));
            }
            if members.is_empty() {
                return Err(RuntimeError::Protocol(format!("sources.register: capability \"{capability}\" has no members")));
            }
        }
        let host_id = host_ids.get(&local_id).cloned().unwrap_or_else(|| manifest.full_source_id(&local_id));
        let state = states.get(&local_id).copied().unwrap_or_default();
        if !is_folium_text(definition.get("displayName")) {
            return Err(RuntimeError::Protocol("sources.register: displayName must be a FoliumText".to_owned()));
        }
        if definition.get("shortName").is_some_and(|value| !is_folium_text(Some(value))) {
            return Err(RuntimeError::Protocol("sources.register: shortName must be a FoliumText".to_owned()));
        }
        let display_name = folium_text_to_string(definition.get("displayName")).unwrap_or_else(|| host_id.clone());
        let short_name = folium_text_to_string(definition.get("shortName")).unwrap_or_else(|| display_name.clone());
        let supported_capabilities = capabilities
            .iter()
            .filter(|(capability, members)| {
                standard_capability_supported(capability)
                    && required_members(capability).iter().all(|member| members.iter().any(|present| present == member))
            })
            .map(|(capability, _)| capability.clone())
            .collect::<BTreeSet<_>>();
        if supported_capabilities.is_empty() {
            return Err(RuntimeError::Protocol("sources.register: no capability is implemented by this host".to_owned()));
        }
        // `requires` is the host support a source asks for, not an upper bound on what it may implement.
        // Exposure is decided solely by the registered object and the host-supported capability table.
        let registration = SourceRegistration {
            token: token.to_owned(),
            generation,
            mod_id: manifest.id.clone(),
            local_id,
            host_id: host_id.clone(),
            display_name,
            short_name,
            capabilities,
            supported_capabilities,
            state,
            definition,
        };
        let mut state_lock = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if state != SourceRuntimeState::Disabled {
            if state_lock.sources.contains_key(&host_id) {
                return Err(RuntimeError::Protocol(format!("sources.register: \"{host_id}\" is registered already")));
            }
            state_lock.sources.insert(host_id, registration.clone());
        }
        Ok(registration)
    }


    /// Re-reads the mutable declarative half after `handle.changed()`. Upstream does not rerun registration
    /// validation here: the adapter reads whatever the object now holds, so an empty or narrowed capability
    /// set is a valid changed state. The host id, owner and enablement never move.
    pub fn change_source(&self, mod_id: &str, token: &str, definition: Value, capabilities: BTreeMap<String, Vec<String>>) -> bool {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(host_id) = state
            .sources
            .values()
            .find(|source| source.mod_id == mod_id && source.token == token)
            .map(|source| source.host_id.clone())
        else {
            return false;
        };
        let Some(source) = state.sources.get_mut(&host_id) else { return false };
        let display_name = folium_text_to_string(definition.get("displayName")).unwrap_or_else(|| source.display_name.clone());
        let short_name = folium_text_to_string(definition.get("shortName")).unwrap_or_else(|| display_name.clone());
        let supported_capabilities = capabilities
            .iter()
            .filter(|(capability, members)| {
                standard_capability_supported(capability)
                    && required_members(capability).iter().all(|member| members.iter().any(|present| present == member))
            })
            .map(|(capability, _)| capability.clone())
            .collect::<BTreeSet<_>>();
        source.definition = definition;
        source.capabilities = capabilities;
        source.supported_capabilities = supported_capabilities;
        source.display_name = display_name;
        source.short_name = short_name;
        true
    }

    pub fn source_by_token(&self, mod_id: &str, token: &str) -> Option<SourceRegistration> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sources
            .values()
            .find(|source| source.mod_id == mod_id && source.token == token)
            .cloned()
    }


    pub fn source_by_host_id(&self, host_id: &str) -> Option<SourceRegistration> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).sources.get(host_id).cloned()
    }

    pub fn unregister_source(&self, mod_id: &str, token: &str) -> bool {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(host_id) = state
            .sources
            .values()
            .find(|source| source.mod_id == mod_id && source.token == token)
            .map(|source| source.host_id.clone())
        else {
            return false;
        };
        state.sources.remove(&host_id).is_some()
    }

    pub fn source(&self, host_id: &str) -> Option<SourceRegistration> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).sources.get(host_id).cloned()
    }

    pub fn sources(&self) -> Vec<SourceRegistration> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).sources.values().cloned().collect()
    }

    pub fn sources_of(&self, mod_id: &str) -> Vec<SourceRegistration> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sources
            .values()
            .filter(|source| source.mod_id == mod_id)
            .cloned()
            .collect()
    }
}

fn valid_local_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit())
        && id.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

pub fn standard_capability_supported(key: &str) -> bool {
    matches!(
        key,
        "search@1"
            | "songs@1"
            | "playback.audio@1"
            | "playback.external@1"
            | "playback.surface@1"
            | "reports@1"
            | "lyrics@1"
            | "auth@1"
            | "library@1"
            | "catalog@1"
            | "recommendations@1"
            | "explore@1"
            | "mutations@1"
            | "covers@1"
            | "raw@1"
    )
}

fn valid_capability_key(key: &str, mod_id: &str) -> bool {
    if standard_capability_supported(key) {
        return true;
    }
    let Some(rest) = key.strip_prefix("x.") else { return false };
    let Some((owner, tail)) = rest.split_once('.') else { return false };
    if owner != mod_id || tail.is_empty() {
        return false;
    }
    let Some((name, version)) = tail.rsplit_once('@') else { return false };
    !name.is_empty()
        && name.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
        && !version.is_empty()
        && version.chars().all(|ch| ch.is_ascii_digit())
        && !version.starts_with('0')
}

fn required_members(capability: &str) -> &'static [&'static str] {
    match capability {
        "search@1" => &["searchSongs"],
        "songs@1" => &["getSong"],
        "playback.audio@1" => &["getAudioSource"],
        "playback.external@1" => &["play", "pause", "resume", "seek", "getStatus", "isStatusForSong"],
        "playback.surface@1" => &["play", "pause", "resume", "seek", "getStatus", "isStatusForSong", "mount"],
        "reports@1" => &["report"],
        "lyrics@1" => &["getLyrics"],
        "auth@1" => &["getLoginStatus", "logout"],
        "library@1" => &["getUserPlaylists"],
        "explore@1" => &["getFeed"],
        "covers@1" => &["hosts", "sized", "identity"],
        "raw@1" => &["backend", "reservedParams", "describeEndpoint", "request"],
        _ => &[],
    }
}

fn is_folium_text(value: Option<&Value>) -> bool {
    match value {
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Object(map)) => {
            map.get("i18nKey").and_then(Value::as_str).is_some_and(|key| !key.is_empty())
                || map.values().any(|entry| entry.as_str().is_some_and(|text| !text.is_empty()))
        }
        _ => false,
    }
}

fn folium_text_to_string(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Object(map) => {
            if let Some(key) = map.get("i18nKey").and_then(Value::as_str).filter(|key| !key.is_empty()) {
                return Some(key.to_owned());
            }
            for key in ["en", "zh-CN", "zh-TW", "in", "ja", "vi"] {
                if let Some(text) = map.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()) {
                    return Some(text.to_owned());
                }
            }
            map.values().find_map(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned)
        }
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn registry_enforces_duplicate_and_stage_permission() {
        let registries = RuntimeRegistries::default();
        let manifest = Manifest { id: "mod".to_owned(), ..Manifest::default() };
        let definition = json!({"id":"entry"});
        assert!(registries.register("commands", &manifest, "1", 1, definition.clone(), Some(&serde_json::json!({"run":true}))).is_ok());
        assert!(registries.register("commands", &manifest, "2", 1, definition, Some(&serde_json::json!({"run":true}))).is_err());
        assert!(registries.register("stageLayers", &manifest, "3", 1, json!({"id":"layer"}), None).is_err());
    }
}
