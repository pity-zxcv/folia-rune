use serde_json::{Map, Value, json};

pub const EXTERNAL_SOURCE_NOTICE_ANSWERS_KEY: &str = "folia_external_source_notices";

pub fn held_by_row(rows: &[Value], source_id: &str) -> bool {
    rows.iter().any(|row| row.get("sourceId").and_then(Value::as_str) == Some(source_id))
}

pub fn replacement_installed(mods: &[Value], source_id: &str, awesome: &str) -> bool {
    mods.iter().any(|entry| {
        entry.get("id").and_then(Value::as_str) == Some(awesome)
            || entry.get("sources").and_then(Value::as_array).is_some_and(|sources| {
                sources.iter().any(|source| source.get("claims").and_then(Value::as_str) == Some(source_id))
            })
    })
}

pub fn unheld_external_sources(external_sources: &Value, rows: &[Value], mods: &[Value]) -> Vec<Value> {
    let mut result = Vec::new();
    let Some(object) = external_sources.as_object() else { return result };
    for (source_id, external) in object {
        let Some(awesome) = external.get("awesome").and_then(Value::as_str) else { continue };
        if held_by_row(rows, source_id) || replacement_installed(mods, source_id, awesome) {
            continue;
        }
        result.push(json!({"sourceId":source_id,"awesome":awesome}));
    }
    result
}

pub fn listed_unheld_external_sources(
    mod_system_enabled: bool,
    mods_read: bool,
    external_sources: &Value,
    rows: &[Value],
    mods: &[Value],
) -> Vec<Value> {
    if mod_system_enabled && mods_read { unheld_external_sources(external_sources, rows, mods) } else { Vec::new() }
}

fn used_page_store(traces: &Value) -> bool {
    let page_store = traces.get("pageStore").and_then(Value::as_array).cloned().unwrap_or_default();
    if traces.get("recordedState").and_then(Value::as_str) == Some("matching") {
        page_store.iter().filter_map(Value::as_str).any(|name| !name.starts_with("anonymous"))
    } else {
        !page_store.is_empty()
    }
}

pub fn has_used_external_source(traces: &Value) -> bool {
    used_page_store(traces)
        || traces.get("recordedState").and_then(Value::as_str) == Some("enabled")
        || traces.get("chosen").and_then(Value::as_bool) == Some(true)
        || traces.get("queued").and_then(Value::as_bool) == Some(true)
}

pub fn external_sources_footer_hint(installing: bool, failed: bool, reason: Option<&str>) -> &'static str {
    if installing {
        "externalSources.closeWhileInstallingHint"
    } else if failed && reason == Some("used") {
        "externalSources.askAgainHint"
    } else {
        "externalSources.laterHint"
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalSourceNoticeItem {
    pub source_id: String,
    pub awesome: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalSourcesNoticeState {
    pub status: String,
    pub items: Vec<ExternalSourceNoticeItem>,
    pub is_open: bool,
    pub installing: bool,
    pub error: Option<String>,
    pub removing: bool,
    pub remove_error: Option<String>,
}

impl Default for ExternalSourcesNoticeState {
    fn default() -> Self {
        Self {
            status: "unknown".to_owned(),
            items: Vec::new(),
            is_open: false,
            installing: false,
            error: None,
            removing: false,
            remove_error: None,
        }
    }
}

pub struct ExternalSourcesNotice {
    pub state: ExternalSourcesNoticeState,
    answers: Map<String, Value>,
    installing_unseen: Vec<String>,
}

impl Default for ExternalSourcesNotice {
    fn default() -> Self {
        Self::new()
    }
}

impl ExternalSourcesNotice {
    pub fn new() -> Self {
        Self { state: ExternalSourcesNoticeState::default(), answers: Map::new(), installing_unseen: Vec::new() }
    }

    pub fn read_answers_from(&mut self, stored: &str) {
        self.answers =
            serde_json::from_str::<Value>(stored).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    }

    pub fn clear_answers(&mut self) {
        self.answers.clear();
    }

    pub fn answers_json(&self) -> String {
        serde_json::to_string(&Value::Object(self.answers.clone())).unwrap()
    }

    fn record_answer(&mut self, source_id: &str, answer: &str) {
        self.answers.insert(source_id.to_owned(), json!(answer));
    }

    fn enqueue(&mut self, item: ExternalSourceNoticeItem) {
        if self.state.items.iter().any(|known| known.source_id == item.source_id) {
            return;
        }
        self.state.items.push(item);
        self.state.status = "owed".to_owned();
    }

    pub fn report_install_failure(&mut self, source_id: &str, awesome: &str, error: &str) {
        self.enqueue(ExternalSourceNoticeItem {
            source_id: source_id.to_owned(),
            awesome: awesome.to_owned(),
            reason: "onboarding".to_owned(),
        });
        if self.state.items.first().is_some_and(|item| item.source_id == source_id) {
            self.state.error = Some(error.to_owned());
        }
    }

    pub fn open(&mut self) {
        self.state.is_open = true;
    }

    fn advance(&mut self) {
        self.state.items.remove(0);
        self.state.is_open = false;
        self.state.installing = false;
        self.state.error = None;
        self.state.removing = false;
        self.state.remove_error = None;
        self.state.status = if self.state.items.is_empty() { "none" } else { "owed" }.to_owned();
    }

    pub fn close(&mut self) {
        let Some(item) = self.state.items.first().cloned() else { return };
        if self.state.removing {
            return;
        }
        if self.state.installing {
            if !self.installing_unseen.contains(&item.source_id) {
                self.installing_unseen.push(item.source_id.clone());
            }
            self.advance();
            return;
        }
        if self.state.error.is_none() && self.state.remove_error.is_none() {
            self.record_answer(&item.source_id, "closed");
        }
        self.advance();
    }

    pub fn installing_unseen_contains(&self, source_id: &str) -> bool {
        self.installing_unseen.iter().any(|id| id == source_id)
    }
}
