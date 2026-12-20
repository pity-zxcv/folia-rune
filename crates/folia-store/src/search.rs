// Full-screen search preferences: durable recent queries (`folia_search_history_v1`).

use serde::{Deserialize, Serialize};

use crate::Domain;

/// At most this many recent queries survive; the oldest falls off the tail.
pub const SEARCH_HISTORY_LIMIT: usize = 12;
/// Longer queries are searchable but are not kept in history.
pub const SEARCH_HISTORY_MAX_QUERY_LENGTH: usize = 100;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchSettings {
    pub history: Vec<String>,
}

impl Domain for SearchSettings {
    const FILE: &'static str = "search.toml";
    const SCHEMA_VERSION: u32 = 1;
}

/// Trims the ends and collapses every run of whitespace to one space.
pub fn normalize_history_query(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn same_query(a: &str, b: &str) -> bool {
    normalize_history_query(a).to_lowercase() == normalize_history_query(b).to_lowercase()
}

/// Puts a query first, case-insensitively replacing older spellings, and bounds the list.
pub fn with_history_query(history: &[String], query: &str) -> Vec<String> {
    let normalized = normalize_history_query(query);
    if normalized.is_empty() || normalized.chars().count() > SEARCH_HISTORY_MAX_QUERY_LENGTH {
        return history.to_vec();
    }
    let mut next = vec![normalized.clone()];
    next.extend(history.iter().filter(|item| !same_query(item, &normalized)).cloned());
    next.truncate(SEARCH_HISTORY_LIMIT);
    next
}

/// Removes a query in any capitalization or whitespace spelling.
pub fn without_history_query(history: &[String], query: &str) -> Vec<String> {
    history.iter().filter(|item| !same_query(item, query)).cloned().collect()
}

/// Cleans data read from an edited or older settings file with the same rules used when writing.
pub fn sanitize_history(values: &[String]) -> Vec<String> {
    let mut history = Vec::new();
    for item in values {
        let normalized = normalize_history_query(item);
        if normalized.is_empty()
            || normalized.chars().count() > SEARCH_HISTORY_MAX_QUERY_LENGTH
            || history.iter().any(|existing: &String| same_query(existing, &normalized))
        {
            continue;
        }
        history.push(normalized);
        if history.len() >= SEARCH_HISTORY_LIMIT {
            break;
        }
    }
    history
}

impl SearchSettings {
    pub fn remember(&mut self, query: &str) {
        self.history = with_history_query(&self.history, query);
    }

    pub fn forget(&mut self, query: &str) {
        self.history = without_history_query(&self.history, query);
    }

    pub fn normalized(mut self) -> Self {
        self.history = sanitize_history(&self.history);
        self
    }
}
