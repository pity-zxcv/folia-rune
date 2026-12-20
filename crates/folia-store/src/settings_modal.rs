// Modal/palette UI state owned by `useSettingsModalStore`; platform storage and language application are injected.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

pub const PINNED_STORAGE_KEY: &str = "command_palette_pinned_commands_v1";
pub const GUIDE_STORAGE_KEY: &str = "folia_last_seen_ponder_onboarding_version";
pub const DEFAULT_PINNED_COMMAND_IDS: [&str; 3] = ["playback-prev", "playback-next", "panel-queue"];

pub type BoxFutureSend<T> = Pin<Box<dyn Future<Output = T> + Send>>;

#[derive(Clone)]
pub struct SettingsModalDeps {
    pub read_language_preference: Arc<dyn Fn() -> String + Send + Sync>,
    pub apply_language_preference: Arc<dyn Fn(String) -> BoxFutureSend<Result<(), String>> + Send + Sync>,
    /// Injected `i18n.t`; parameters are `(key, lng, language)` exactly where upstream supplies them.
    pub translate: Arc<dyn Fn(&str, Option<&str>, Option<&str>) -> String + Send + Sync>,
    pub set_status_info: Arc<dyn Fn(String) + Send + Sync>,
    pub read_storage: Arc<dyn Fn(&str) -> Option<String> + Send + Sync>,
    pub write_storage: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsAnchorRequest {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_id: Option<String>,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsModalState {
    pub is_open: bool,
    pub initial_tab: String,
    pub initial_subview: Option<String>,
    pub initial_visualizer_section: Option<String>,
    pub initial_anchor: Option<SettingsAnchorRequest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_seq: Option<u64>,
}

impl Default for SettingsModalState {
    fn default() -> Self {
        Self {
            is_open: false,
            initial_tab: "help".to_owned(),
            initial_subview: None,
            initial_visualizer_section: None,
            initial_anchor: None,
            request_seq: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsModalStoreState {
    pub app_language_preference: String,
    pub pinned_command_ids: [Option<String>; 3],
    pub is_sub_settings_view_open: bool,
    pub settings_modal_state: SettingsModalState,
    pub last_seen_guide_version: Option<String>,
    pub is_user_guide_modal_open: bool,
}

pub struct SettingsModalStore {
    state: Mutex<SettingsModalStoreState>,
    deps: SettingsModalDeps,
}

pub fn default_pinned_commands() -> [Option<String>; 3] {
    DEFAULT_PINNED_COMMAND_IDS.map(|id| Some(id.to_owned()))
}

/// Upstream `normalizePinnedCommands`: at most three slots, missing tail null,
/// and only the first occurrence of each non-null id survives.
pub fn normalize_pinned_commands(input: &[Option<String>]) -> [Option<String>; 3] {
    let mut out: [Option<String>; 3] = [None, None, None];
    for (index, item) in input.iter().take(3).enumerate() {
        out[index] = item.clone();
    }
    for index in 0..3 {
        if let Some(id) = out[index].clone() {
            if out[..index].iter().flatten().any(|earlier| *earlier == id) {
                out[index] = None;
            }
        }
    }
    out
}

pub fn parse_pinned_commands(raw: Option<&str>) -> [Option<String>; 3] {
    let Some(raw) = raw else { return default_pinned_commands() };
    let Ok(value) = serde_json::from_str::<Value>(raw) else { return default_pinned_commands() };
    let Some(items) = value.as_array() else { return default_pinned_commands() };
    let input: Vec<Option<String>> = items.iter().map(|item| item.as_str().map(str::to_owned)).collect();
    normalize_pinned_commands(&input)
}

impl SettingsModalStore {
    pub fn new(deps: SettingsModalDeps) -> Self {
        let stored = (deps.read_storage)(PINNED_STORAGE_KEY);
        let pinned = parse_pinned_commands(stored.as_deref());
        Self {
            state: Mutex::new(SettingsModalStoreState {
                app_language_preference: (deps.read_language_preference)(),
                pinned_command_ids: pinned,
                is_sub_settings_view_open: false,
                settings_modal_state: SettingsModalState::default(),
                last_seen_guide_version: (deps.read_storage)(GUIDE_STORAGE_KEY),
                is_user_guide_modal_open: false,
            }),
            deps,
        }
    }

    pub fn state(&self) -> SettingsModalStoreState {
        self.state.lock().unwrap().clone()
    }

    pub fn open_settings(
        &self,
        initial_tab: &str,
        initial_subview: Option<&str>,
        initial_visualizer_section: Option<&str>,
        initial_anchor_id: Option<&str>,
        initial_anchor_row_id: Option<&str>,
    ) {
        let mut state = self.state.lock().unwrap();
        let anchor_seq = state.settings_modal_state.initial_anchor.as_ref().map(|anchor| anchor.seq).unwrap_or(0) + 1;
        let initial_anchor = initial_anchor_id.map(|id| SettingsAnchorRequest {
            id: id.to_owned(),
            row_id: initial_anchor_row_id.filter(|row| !row.is_empty()).map(str::to_owned),
            seq: anchor_seq,
        });
        let request_seq = state.settings_modal_state.request_seq.unwrap_or(0) + 1;
        state.settings_modal_state = SettingsModalState {
            is_open: true,
            initial_tab: initial_tab.to_owned(),
            initial_subview: initial_subview.map(str::to_owned),
            initial_visualizer_section: initial_visualizer_section.map(str::to_owned),
            initial_anchor,
            request_seq: Some(request_seq),
        };
    }

    pub fn close_settings(&self) {
        self.state.lock().unwrap().settings_modal_state.is_open = false;
    }

    pub fn set_is_sub_settings_view_open(&self, open: bool) {
        self.state.lock().unwrap().is_sub_settings_view_open = open;
    }

    pub fn set_is_user_guide_modal_open(&self, open: bool) {
        self.state.lock().unwrap().is_user_guide_modal_open = open;
    }

    pub fn set_last_seen_guide_version(&self, version: &str) {
        (self.deps.write_storage)(GUIDE_STORAGE_KEY, version);
        self.state.lock().unwrap().last_seen_guide_version = Some(version.to_owned());
    }

    pub fn set_pinned_command_id(&self, slot: usize, id: Option<&str>) {
        if slot >= 3 {
            return;
        }
        let mut state = self.state.lock().unwrap();
        let mut input: Vec<Option<String>> = state.pinned_command_ids.to_vec();
        input[slot] = id.map(str::to_owned);
        let pinned = normalize_pinned_commands(&input);
        state.pinned_command_ids = pinned.clone();
        drop(state);
        (self.deps.write_storage)(PINNED_STORAGE_KEY, &serde_json::to_string(&pinned).unwrap());
    }

    pub async fn handle_set_app_language_preference(&self, preference: &str) -> Result<(), String> {
        (self.deps.apply_language_preference)(preference.to_owned()).await?;
        self.state.lock().unwrap().app_language_preference = preference.to_owned();
        let text = if preference == "system" {
            (self.deps.translate)("notifications.langFollowSystem", None, None)
        } else {
            let label_key = format!("options.appLanguage{}", language_label_suffix(preference));
            let language = (self.deps.translate)(&label_key, Some(preference), None);
            (self.deps.translate)("notifications.langManual", None, Some(&language))
        };
        (self.deps.set_status_info)(text);
        Ok(())
    }
}

fn language_label_suffix(preference: &str) -> String {
    preference
        .split('-')
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map(|first| first.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
        })
        .collect()
}

#[allow(dead_code)]
fn json_state(state: &SettingsModalStoreState) -> Value {
    json!(state)
}
