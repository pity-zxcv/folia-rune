use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceState {
    Enabled,
    Matching,
    Disabled,
}

impl SourceState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Matching => "matching",
            Self::Disabled => "disabled",
        }
    }

    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "enabled" => Some(Self::Enabled),
            "matching" => Some(Self::Matching),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct SourceStates {
    states: Vec<(String, SourceState)>,
    onboarding_owed: bool,
    version: u64,
    next_listener: u64,
    listeners: Vec<(u64, Box<dyn FnMut() + Send>)>,
}

impl SourceStates {
    pub fn get(&self, source_id: &str) -> SourceState {
        self.states.iter().find(|(id, _)| id == source_id).map(|(_, state)| *state).unwrap_or(SourceState::Enabled)
    }

    pub fn states_json(&self) -> Value {
        self.states.iter().map(|(id, state)| (id.clone(), json!(state.as_str()))).collect::<Map<String, Value>>().into()
    }

    pub fn set(&mut self, next: &[(String, Value)], sources_onboarding: Option<bool>) {
        let cleaned: Vec<(String, SourceState)> =
            next.iter().filter_map(|(id, value)| SourceState::parse(value).map(|state| (id.clone(), state))).collect();
        let before_states = self.states.clone();
        let owed_before = self.onboarding_owed;
        self.states = cleaned;
        if let Some(owed) = sources_onboarding {
            self.onboarding_owed = owed;
        }
        if self.states == before_states && self.onboarding_owed == owed_before {
            return;
        }
        self.version += 1;
        self.announce();
    }

    pub fn onboarding_owed(&self) -> bool {
        self.onboarding_owed
    }

    pub fn hold_until_arrive(&mut self) {
        if self.onboarding_owed {
            return;
        }
        self.onboarding_owed = true;
        self.version += 1;
        self.announce();
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn subscribe(&mut self, listener: Box<dyn FnMut() + Send>) -> u64 {
        self.next_listener += 1;
        let token = self.next_listener;
        self.listeners.push((token, listener));
        token
    }

    pub fn unsubscribe(&mut self, token: u64) {
        self.listeners.retain(|(id, _)| *id != token);
    }

    fn announce(&mut self) {
        for (_, listener) in &mut self.listeners {
            listener();
        }
    }
}

pub fn declares_match_only(declaration: &Value) -> bool {
    (declaration.pointer("/lyrics/crossSource").is_some_and(|value| !value.is_null())
        && declaration.pointer("/lyrics/access").and_then(Value::as_str) == Some("anonymous"))
        || (declaration.pointer("/songs/metadataMatch").and_then(Value::as_bool) == Some(true)
            && declaration.pointer("/songs/access").and_then(Value::as_str) == Some("anonymous"))
}

pub fn read_remembered_match_only(raw: Option<&str>) -> Value {
    let Some(raw) = raw else { return json!({}) };
    let Ok(parsed) = serde_json::from_str::<Value>(raw) else { return json!({}) };
    let Some(object) = parsed.as_object() else { return json!({}) };
    object
        .iter()
        .filter_map(|(key, value)| value.as_bool().map(|value| (key.clone(), json!(value))))
        .collect::<Map<String, Value>>()
        .into()
}

pub fn can_source_match_only(
    source_id: &str,
    declaration: Option<&Value>,
    remembered: Option<&Value>,
    host_lyric_source: Option<(bool, bool, bool)>,
) -> bool {
    if let Some(declaration) = declaration {
        return declares_match_only(declaration);
    }
    if let Some(value) = remembered.and_then(|remembered| remembered.get(source_id)).and_then(Value::as_bool) {
        return value;
    }
    host_lyric_source
        .is_some_and(|(platform, metadata_match, needs_account)| platform && (metadata_match || !needs_account))
}

pub fn knows_whether_source_matches_only(
    source_id: &str,
    declaration_present: bool,
    remembered: Option<&Value>,
    host_platform: bool,
) -> bool {
    declaration_present
        || remembered.and_then(|remembered| remembered.get(source_id)).is_some_and(Value::is_boolean)
        || host_platform
}
