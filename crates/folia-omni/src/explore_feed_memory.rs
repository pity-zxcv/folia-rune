use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::Arc;

pub const STORAGE_KEY: &str = "folia_explore_memory";
pub const MAX_HEADINGS: usize = 200;
pub const TAKEN_OUT_MS: i64 = 7 * 24 * 60 * 60 * 1000;

type ReadStorage = dyn Fn(&str, &str) -> String + Send + Sync;
type WriteStorage = dyn Fn(&str, &str) + Send + Sync;

#[derive(Clone, Debug, Default, PartialEq)]
struct ExploreMemory {
    orders: Map<String, Value>,
    taken_out: Map<String, Value>,
}

impl ExploreMemory {
    fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("orders".to_owned(), Value::Object(self.orders.clone()));
        object.insert("takenOut".to_owned(), Value::Object(self.taken_out.clone()));
        Value::Object(object)
    }
}

fn finite_number(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_u64().and_then(|number| i64::try_from(number).ok()))
}

/// Explore-feed memory with storage and clock injected. One instance replaces upstream module-global memory.
pub struct ExploreFeedMemory {
    memory: Option<ExploreMemory>,
    read_storage: Arc<ReadStorage>,
    write_storage: Arc<WriteStorage>,
}

impl ExploreFeedMemory {
    pub fn new(read_storage: Arc<ReadStorage>, write_storage: Arc<WriteStorage>) -> Self {
        Self { memory: None, read_storage, write_storage }
    }

    pub fn reset(&mut self) {
        self.memory = None;
    }

    fn read(&self) -> ExploreMemory {
        let mut memory = ExploreMemory::default();
        let Ok(kept) = serde_json::from_str::<Value>(&(self.read_storage)(STORAGE_KEY, "null")) else { return memory };
        let Some(kept) = kept.as_object() else { return memory };
        if let Some(orders) = kept.get("orders").and_then(Value::as_object) {
            for (page, order) in orders {
                let Some(entries) = order.as_array() else { continue };
                let mut valid = Vec::new();
                for entry in entries {
                    let Some(pair) = entry.as_array() else { continue };
                    if pair.len() >= 2 && pair[0].is_string() && finite_number(&pair[1]).is_some() {
                        valid.push(json!([pair[0].clone(), pair[1].clone()]));
                    }
                }
                memory.orders.insert(page.clone(), Value::Array(valid));
            }
        }
        if let Some(taken_out) = kept.get("takenOut").and_then(Value::as_object) {
            for (key, at) in taken_out {
                if finite_number(at).is_some() {
                    memory.taken_out.insert(key.clone(), at.clone());
                }
            }
        }
        memory
    }

    fn recall(&mut self) -> &mut ExploreMemory {
        if self.memory.is_none() {
            self.memory = Some(self.read());
        }
        self.memory.as_mut().unwrap()
    }

    fn keep(&mut self) {
        let memory = self.recall().clone();
        if let Ok(text) = serde_json::to_string(&memory.to_json()) {
            (self.write_storage)(STORAGE_KEY, &text);
        }
    }

    /// Keeps sections in the order their headings were first seen, updating seen times.
    pub fn in_kept_order(&mut self, page_key: &str, sections: Vec<Value>, now: i64) -> Vec<Value> {
        let known: Vec<(String, i64)> = self
            .recall()
            .orders
            .get(page_key)
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| {
                        let pair = entry.as_array()?;
                        Some((pair.first()?.as_str()?.to_owned(), finite_number(pair.get(1)?)?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut seen = HashSet::new();
        for section in &sections {
            if let Some(title) = section.get("title").and_then(Value::as_str) {
                seen.insert(title.to_owned());
            }
        }
        let mut fresh = Vec::new();
        let mut fresh_seen = HashSet::new();
        for section in &sections {
            let Some(title) = section.get("title").and_then(Value::as_str) else { continue };
            if !known.iter().any(|(kept, _)| kept == title) && fresh_seen.insert(title.to_owned()) {
                fresh.push(title.to_owned());
            }
        }
        let mut order: Vec<(String, i64)> = known
            .into_iter()
            .map(|(heading, seen_at)| {
                let seen_at = if seen.contains(&heading) { now } else { seen_at };
                (heading, seen_at)
            })
            .collect();
        order.extend(fresh.into_iter().map(|heading| (heading, now)));
        if order.len() > MAX_HEADINGS {
            let mut indexed: Vec<(String, i64, usize)> =
                order.iter().cloned().enumerate().map(|(index, (h, t))| (h, t, index)).collect();
            indexed.sort_by(|left, right| left.1.cmp(&right.1).then(right.2.cmp(&left.2)));
            let forgotten: HashSet<String> =
                indexed.into_iter().take(order.len() - MAX_HEADINGS).map(|entry| entry.0).collect();
            order.retain(|(heading, _)| !forgotten.contains(heading));
        }
        self.recall().orders.insert(
            page_key.to_owned(),
            Value::Array(order.iter().map(|(heading, seen_at)| json!([heading, seen_at])).collect()),
        );
        self.keep();
        let order_len = order.len() as i64;
        let mut indexed: Vec<(usize, Value)> = sections.into_iter().enumerate().collect();
        indexed.sort_by(|(left_index, left), (right_index, right)| {
            let rank_of = |section: &Value| {
                section
                    .get("title")
                    .and_then(Value::as_str)
                    .and_then(|title| order.iter().position(|(heading, _)| heading == title).map(|index| index as i64))
                    .unwrap_or(order_len)
            };
            rank_of(left).cmp(&rank_of(right)).then(left_index.cmp(right_index))
        });
        indexed.into_iter().map(|(_, section)| section).collect()
    }
}

fn collection_key(collection: &Value) -> String {
    let text = |key: &str| collection.get(key).and_then(Value::as_str).unwrap_or("undefined");
    format!("{}:{}:{}", text("providerId"), text("type"), text("id"))
}

fn holds(at: Option<i64>, now: i64) -> bool {
    at.is_some_and(|at| at <= now && now - at < TAKEN_OUT_MS)
}

impl ExploreFeedMemory {
    /// Filters out collections whose library removal is still within the one-week suppression window.
    pub fn without_taken_out(&mut self, items: Vec<Value>, now: i64) -> Vec<Value> {
        items
            .into_iter()
            .filter(|item| {
                if item.get("kind").and_then(Value::as_str) != Some("collection") {
                    return true;
                }
                let Some(collection) = item.get("collection") else { return true };
                let key = collection_key(collection);
                let at = self.recall().taken_out.get(&key).and_then(finite_number);
                !holds(at, now)
            })
            .collect()
    }

    /// Records a collection saved to or removed from the library, pruning expired removal records first.
    pub fn note_collection_saved(&mut self, collection: &Value, saved: bool, now: i64) {
        let keys: Vec<(String, Option<i64>)> =
            self.recall().taken_out.iter().map(|(key, at)| (key.clone(), finite_number(at))).collect();
        for (key, at) in keys {
            if !holds(at, now) {
                self.recall().taken_out.remove(&key);
            }
        }
        let key = collection_key(collection);
        if saved {
            self.recall().taken_out.remove(&key);
        } else {
            self.recall().taken_out.insert(key, json!(now));
        }
        self.keep();
    }
}
