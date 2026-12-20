use serde_json::{Map, Value, json};
use std::collections::HashSet;

#[derive(Default)]
pub struct AccountReads {
    read_provider_ids: HashSet<String>,
}

impl AccountReads {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply_provider_summaries(&mut self, providers: &[Value]) -> Vec<String> {
        let mut reads = Vec::new();
        for provider in providers {
            let Some(provider_id) = provider.get("providerId").and_then(Value::as_str) else { continue };
            if provider.get("requiresAccount").and_then(Value::as_bool) != Some(true)
                || self.read_provider_ids.contains(provider_id)
            {
                continue;
            }
            self.read_provider_ids.insert(provider_id.to_owned());
            reads.push(provider_id.to_owned());
        }
        reads
    }
}

pub fn account_reads_at_home(view: &str, collection_stack_length: usize) -> bool {
    view == "home" && collection_stack_length == 0
}

pub fn home_entered_status(account_moment_result: &str, provider_id: Option<&str>) -> Option<Value> {
    if account_moment_result != "ran out" {
        return None;
    }
    let mut object = Map::new();
    object.insert("type".to_owned(), json!("error"));
    object.insert("text".to_owned(), json!("login.signInRanOut"));
    if let Some(provider_id) = provider_id {
        object.insert("providerId".to_owned(), json!(provider_id));
    }
    Some(Value::Object(object))
}

pub fn should_read_on_window_return(visibility_state: &str) -> bool {
    visibility_state == "visible"
}

pub fn songs_in_play(current_song: Option<&Value>, play_queue: &[Value]) -> Vec<Value> {
    current_song.into_iter().cloned().chain(play_queue.iter().cloned()).collect()
}
