use crate::{changes_of, draft_of};
use serde_json::{Map, Value};
use std::collections::HashSet;

pub fn current_preferences_owner(
    active_provider_id: &str,
    status: Option<&str>,
    user_id: Option<&str>,
    supports: bool,
) -> Option<String> {
    if status != Some("authenticated") || user_id.is_none() || !supports {
        return None;
    }
    Some(format!("{}:{}", active_provider_id, user_id.unwrap()))
}

pub fn select_preferences_account_key(active_provider_id: &str, status: Option<&str>, user_id: Option<&str>) -> String {
    format!("{}:{}:{}", active_provider_id, status.unwrap_or("unknown"), user_id.unwrap_or(""))
}

pub fn is_recommendation_preferences_offered(owner: Option<&str>) -> bool {
    owner.is_some()
}

pub fn offers_recommendation_preferences_at(entries: &[&str], entry: &str, offered: bool) -> bool {
    offered && entries.contains(&entry)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationPreferencesState {
    pub open_ticket: u64,
    pub owner: Option<String>,
    pub phase: String,
    pub preferences: Option<Value>,
    pub draft: Value,
    pub saving: bool,
}

impl Default for RecommendationPreferencesState {
    fn default() -> Self {
        Self {
            open_ticket: 0,
            owner: None,
            phase: "idle".to_owned(),
            preferences: None,
            draft: Value::Object(Map::new()),
            saving: false,
        }
    }
}

pub struct RecommendationPreferencesStore {
    pub state: RecommendationPreferencesState,
    pending_saves: HashSet<String>,
}

impl Default for RecommendationPreferencesStore {
    fn default() -> Self {
        Self::new()
    }
}

impl RecommendationPreferencesStore {
    pub fn new() -> Self {
        Self { state: RecommendationPreferencesState::default(), pending_saves: HashSet::new() }
    }

    pub fn begin_open(&mut self, owner: Option<String>) -> (u64, Option<String>, bool) {
        let ticket = self.state.open_ticket + 1;
        let pending = owner.as_ref().is_some_and(|owner| self.pending_saves.contains(owner));
        self.state.open_ticket = ticket;
        self.state.owner = owner.clone();
        self.state.phase = if owner.is_some() { "loading" } else { "idle" }.to_owned();
        self.state.preferences = None;
        self.state.draft = Value::Object(Map::new());
        self.state.saving = pending;
        (ticket, owner, pending)
    }

    pub fn finish_pending_before_open_read(&mut self, ticket: u64, owner: &str, current_owner: Option<&str>) -> bool {
        if ticket != self.state.open_ticket || current_owner != Some(owner) {
            return false;
        }
        self.state.saving = false;
        true
    }

    pub fn resolve_open_success(
        &mut self,
        ticket: u64,
        owner: &str,
        current_owner: Option<&str>,
        preferences: Value,
    ) -> bool {
        if ticket != self.state.open_ticket || current_owner != Some(owner) {
            return false;
        }
        let items = preferences.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        self.state.phase = "ready".to_owned();
        self.state.draft = draft_of(&items, false);
        self.state.preferences = Some(preferences);
        true
    }

    pub fn resolve_open_error(&mut self, ticket: u64, owner: &str, current_owner: Option<&str>, abort: bool) -> bool {
        if ticket != self.state.open_ticket || current_owner != Some(owner) || abort {
            return false;
        }
        self.state.phase = "failed".to_owned();
        true
    }

    pub fn set_value(&mut self, key: &str, value: Value) {
        if self.state.saving {
            return;
        }
        let valid = self
            .state
            .preferences
            .as_ref()
            .and_then(|preferences| preferences.get("items"))
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().any(|item| item.get("key").and_then(Value::as_str) == Some(key)));
        if !valid {
            return;
        }
        if let Some(object) = self.state.draft.as_object_mut() {
            object.insert(key.to_owned(), value);
        }
    }

    pub fn begin_save(&mut self, intent: Option<&str>, current_owner: Option<&str>) -> BeginSaveOutcome {
        if self.state.saving || self.state.owner.as_ref().is_some_and(|owner| self.pending_saves.contains(owner)) {
            return BeginSaveOutcome::Immediate("busy");
        }
        let Some(owner) = self.state.owner.clone() else { return BeginSaveOutcome::Immediate("stale") };
        let Some(preferences) = self.state.preferences.clone() else { return BeginSaveOutcome::Immediate("stale") };
        if current_owner != Some(owner.as_str()) {
            return BeginSaveOutcome::Immediate("stale");
        }
        let items = preferences.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let next_draft = if intent == Some("reset") { draft_of(&items, true) } else { self.state.draft.clone() };
        let changes = changes_of(&items, &next_draft);
        if changes.as_object().is_none_or(|object| object.is_empty()) {
            if intent == Some("reset") {
                self.state.draft = next_draft;
            }
            return BeginSaveOutcome::Immediate("unchanged");
        }
        self.pending_saves.insert(owner.clone());
        self.state.saving = true;
        self.state.draft = next_draft;
        BeginSaveOutcome::Started(SaveStart { ticket: self.state.open_ticket, owner, preferences, changes })
    }

    pub fn resolve_save(
        &mut self,
        mut start: SaveStart,
        resolution: SaveResolution,
        current_owner: Option<&str>,
    ) -> &'static str {
        self.pending_saves.remove(&start.owner);
        if start.ticket == self.state.open_ticket {
            self.state.saving = false;
        }
        match resolution {
            SaveResolution::Failed { abort } => {
                if abort || current_owner != Some(start.owner.as_str()) {
                    "stale"
                } else {
                    "failed"
                }
            }
            SaveResolution::Saved { confirmed } => {
                if current_owner != Some(start.owner.as_str()) {
                    return "stale";
                }
                if start.ticket == self.state.open_ticket && confirmed {
                    if let Some(changes) = start.changes.as_object() {
                        if let Some(items) = start.preferences.get_mut("items").and_then(Value::as_array_mut) {
                            for item in items {
                                if let Some(key) = item.get("key").and_then(Value::as_str) {
                                    if let Some(value) = changes.get(key) {
                                        if let Some(object) = item.as_object_mut() {
                                            object.insert("value".to_owned(), value.clone());
                                        }
                                    }
                                }
                            }
                        }
                    }
                    self.state.preferences = Some(start.preferences);
                }
                if confirmed { "confirmed" } else { "unconfirmed" }
            }
        }
    }
}

pub enum BeginSaveOutcome {
    Immediate(&'static str),
    Started(SaveStart),
}

pub struct SaveStart {
    pub ticket: u64,
    pub owner: String,
    pub preferences: Value,
    pub changes: Value,
}

pub enum SaveResolution {
    Saved { confirmed: bool },
    Failed { abort: bool },
}
