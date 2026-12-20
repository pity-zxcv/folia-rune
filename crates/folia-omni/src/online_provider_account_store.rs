use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::rc::Rc;

pub type ProviderCollectionRef = Rc<Value>;
pub type ProviderCollections = Rc<Vec<ProviderCollectionRef>>;

fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::Array(_) | Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn collection_key(collection: &Value) -> String {
    format!(
        "{}:{}:{}",
        collection.get("providerId").map(js_string).unwrap_or_else(|| "undefined".to_owned()),
        collection.get("type").map(js_string).unwrap_or_else(|| "undefined".to_owned()),
        collection.get("id").map(js_string).unwrap_or_else(|| "undefined".to_owned())
    )
}

fn object_is(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(left), Value::Bool(right)) => left == right,
        (Value::Number(left), Value::Number(right)) => left == right,
        (Value::String(left), Value::String(right)) => left == right,
        _ => false,
    }
}

fn collection_snapshots_equal(left: &Value, right: &Value) -> bool {
    let (Some(left_object), Some(right_object)) = (left.as_object(), right.as_object()) else { return false };
    left_object.len() == right_object.len()
        && left_object.iter().all(|(key, left_value)| {
            let Some(right_value) = right_object.get(key) else { return false };
            if object_is(left_value, right_value) {
                return true;
            }
            let left_objectish = matches!(left_value, Value::Array(_) | Value::Object(_));
            let right_objectish = matches!(right_value, Value::Array(_) | Value::Object(_));
            left_objectish
                && right_objectish
                && serde_json::to_string(left_value).ok() == serde_json::to_string(right_value).ok()
        })
}

/// Reuses unchanged collection object references, and the previous array itself when every item reconciled.
pub fn reconcile_provider_collections(
    previous: &ProviderCollections,
    incoming: Vec<ProviderCollectionRef>,
) -> ProviderCollections {
    let mut previous_by_key: HashMap<String, ProviderCollectionRef> = HashMap::new();
    for collection in previous.iter() {
        previous_by_key.insert(collection_key(collection), collection.clone());
    }
    let reconciled: Vec<ProviderCollectionRef> = incoming
        .into_iter()
        .map(|collection| {
            let existing = previous_by_key.get(&collection_key(&collection));
            if existing.is_some_and(|existing| collection_snapshots_equal(existing, &collection)) {
                existing.unwrap().clone()
            } else {
                collection
            }
        })
        .collect();
    if reconciled.len() == previous.len()
        && reconciled.iter().zip(previous.iter()).all(|(left, right)| Rc::ptr_eq(left, right))
    {
        return previous.clone();
    }
    Rc::new(reconciled)
}

/// Places the cloud collection second, with listening-rank entries after it.
pub fn place_account_entries_second(collections: Vec<ProviderCollectionRef>) -> Vec<ProviderCollectionRef> {
    let cloud =
        collections.iter().find(|collection| collection.get("type").and_then(Value::as_str) == Some("cloud")).cloned();
    let ranks: Vec<ProviderCollectionRef> = collections
        .iter()
        .filter(|collection| collection.get("type").and_then(Value::as_str) == Some("listening_rank"))
        .cloned()
        .collect();
    if cloud.is_none() && ranks.is_empty() {
        return collections;
    }
    let mut entries = Vec::new();
    if let Some(cloud) = &cloud {
        entries.push(cloud.clone());
    }
    entries.extend(ranks);
    let rest: Vec<ProviderCollectionRef> = collections
        .iter()
        .filter(|collection| {
            cloud.as_ref().is_none_or(|cloud| !Rc::ptr_eq(collection, cloud))
                && collection.get("type").and_then(Value::as_str) != Some("listening_rank")
        })
        .cloned()
        .collect();
    if rest.is_empty() {
        return entries;
    }
    let mut placed = Vec::with_capacity(collections.len());
    placed.push(rest[0].clone());
    placed.extend(entries);
    placed.extend(rest.into_iter().skip(1));
    placed
}

/// Resolves the platform in effect from the stored choice and registered ids.
pub fn resolve_effective_provider_id(chosen: &str, registered: &[&str], current: &str) -> String {
    if registered.contains(&chosen) {
        return chosen.to_owned();
    }
    if registered.contains(&current) {
        return current.to_owned();
    }
    registered.first().map_or_else(|| chosen.to_owned(), |first| (*first).to_owned())
}

#[derive(Clone, Debug, PartialEq)]
pub struct OnlineProviderAccountState {
    pub status: String,
    pub user: Value,
    pub collections: ProviderCollections,
    pub liked_song_ids: Vec<Value>,
    pub wanted_likes: Map<String, Value>,
    pub error: Option<String>,
    pub hydration: String,
    pub freshness: String,
    pub last_updated_at: Option<f64>,
}

impl Default for OnlineProviderAccountState {
    fn default() -> Self {
        Self {
            status: "unknown".to_owned(),
            user: Value::Null,
            collections: Rc::new(Vec::new()),
            liked_song_ids: Vec::new(),
            wanted_likes: Map::new(),
            error: None,
            hydration: "loading".to_owned(),
            freshness: "stale".to_owned(),
            last_updated_at: None,
        }
    }
}

impl OnlineProviderAccountState {
    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("status".to_owned(), json!(self.status));
        object.insert("user".to_owned(), self.user.clone());
        object.insert(
            "collections".to_owned(),
            Value::Array(self.collections.iter().map(|value| (**value).clone()).collect()),
        );
        object.insert("likedSongIds".to_owned(), Value::Array(self.liked_song_ids.clone()));
        object.insert("wantedLikes".to_owned(), Value::Object(self.wanted_likes.clone()));
        if let Some(error) = &self.error {
            object.insert("error".to_owned(), json!(error));
        }
        object.insert("hydration".to_owned(), json!(self.hydration));
        object.insert("freshness".to_owned(), json!(self.freshness));
        if let Some(last_updated_at) = self.last_updated_at {
            object.insert("lastUpdatedAt".to_owned(), json!(last_updated_at));
        }
        Value::Object(object)
    }
}

#[derive(Clone, Debug, Default)]
pub struct OnlineProviderAccountPatch {
    pub status: Option<String>,
    pub user: Option<Value>,
    pub collections: Option<Vec<ProviderCollectionRef>>,
    pub liked_song_ids: Option<Vec<Value>>,
    pub error: Option<Option<String>>,
    pub hydration: Option<String>,
    pub freshness: Option<String>,
    pub last_updated_at: Option<Option<f64>>,
}

/// In-memory port of the renderer account store. localStorage persistence is a host boundary.
#[derive(Clone, Debug, Default)]
pub struct OnlineProviderAccountStore {
    pub accounts: HashMap<String, OnlineProviderAccountState>,
    pub active_provider_id: String,
    pub chosen_provider_id: String,
}

impl OnlineProviderAccountStore {
    pub fn new(initial_provider_id: impl Into<String>) -> Self {
        let initial = initial_provider_id.into();
        Self { accounts: HashMap::new(), active_provider_id: initial.clone(), chosen_provider_id: initial }
    }

    pub fn set_active_provider_id(&mut self, provider_id: impl Into<String>) {
        let provider_id = provider_id.into();
        self.active_provider_id = provider_id.clone();
        self.chosen_provider_id = provider_id;
    }

    pub fn settle_active_provider(&mut self, registered_ids: &[&str]) {
        let next = resolve_effective_provider_id(&self.chosen_provider_id, registered_ids, &self.active_provider_id);
        if next != self.active_provider_id {
            self.active_provider_id = next;
        }
    }

    pub fn update_account(&mut self, provider_id: &str, patch: OnlineProviderAccountPatch) {
        let previous = self.accounts.get(provider_id).cloned().unwrap_or_default();
        let collections = patch.collections.map(|collections| {
            reconcile_provider_collections(&previous.collections, place_account_entries_second(collections))
        });
        let next = OnlineProviderAccountState {
            status: patch.status.unwrap_or(previous.status),
            user: patch.user.unwrap_or(previous.user),
            collections: collections.unwrap_or(previous.collections),
            liked_song_ids: patch.liked_song_ids.unwrap_or(previous.liked_song_ids),
            wanted_likes: previous.wanted_likes,
            error: patch.error.unwrap_or(previous.error),
            hydration: patch.hydration.unwrap_or(previous.hydration),
            freshness: patch.freshness.unwrap_or(previous.freshness),
            last_updated_at: patch.last_updated_at.unwrap_or(previous.last_updated_at),
        };
        self.accounts.insert(provider_id.to_owned(), next);
    }

    pub fn clear_account(&mut self, provider_id: &str, error: Option<String>) {
        self.accounts.insert(
            provider_id.to_owned(),
            OnlineProviderAccountState {
                status: "anonymous".to_owned(),
                hydration: "ready".to_owned(),
                freshness: "fresh".to_owned(),
                error,
                ..OnlineProviderAccountState::default()
            },
        );
    }

    pub fn account_json(&self, provider_id: &str) -> Option<Value> {
        self.accounts.get(provider_id).map(OnlineProviderAccountState::to_json)
    }
}
