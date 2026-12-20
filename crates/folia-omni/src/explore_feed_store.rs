use crate::BoxFuture;
use crate::explore_feed_memory::ExploreFeedMemory;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub const MAX_EMPTY_PAGES: usize = 3;
pub const READ_ALREADY: &str = "read-already";

pub fn explore_page_key(provider_id: &str, account_id: &str, language: &str) -> String {
    format!("{provider_id}:{account_id}:{language}")
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExploreFeedError {
    Overtaken,
    Message(String),
}

impl ExploreFeedError {
    pub fn words(&self) -> String {
        match self {
            Self::Overtaken => "The read was overtaken".to_owned(),
            Self::Message(message) => message.clone(),
        }
    }
}

pub trait ExploreMemoryOps: Send + Sync {
    fn in_kept_order(&self, page_key: &str, sections: Vec<Value>, now: i64) -> Vec<Value>;
    fn without_taken_out(&self, items: Vec<Value>, now: i64) -> Vec<Value>;
    fn note_collection_saved(&self, collection: &Value, saved: bool, now: i64);
}

type FeedCall = dyn Fn(Option<String>, Vec<Value>) -> BoxFuture<'static, Result<Value, ExploreFeedError>> + Send + Sync;
type SectionCall = dyn Fn(String) -> BoxFuture<'static, Result<Value, ExploreFeedError>> + Send + Sync;
type LogCall = dyn Fn(&str) + Send + Sync;

#[derive(Clone)]
pub struct ExploreFeedDeps {
    pub memory: Arc<dyn ExploreMemoryOps>,
    pub get_explore_feed: Arc<FeedCall>,
    pub get_explore_section_items: Arc<SectionCall>,
    pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
    pub log: Arc<LogCall>,
    pub warn: Arc<LogCall>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct KeptSection {
    pub pool: Vec<Value>,
    pub from: usize,
    pub size: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    pub batch: u64,
    #[serde(rename = "wentRound")]
    pub went_round: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ExploreFeed {
    pub read: u64,
    pub sections: Vec<Value>,
    pub kept: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "nextCursor")]
    pub next_cursor: Option<String>,
    pub pages: usize,
    #[serde(skip_serializing_if = "is_false")]
    #[serde(rename = "refreshReadsAnew")]
    pub refresh_reads_anew: bool,
    pub status: String,
    pub refreshing: bool,
    #[serde(rename = "refreshFailed")]
    pub refresh_failed: bool,
    #[serde(rename = "loadingMore")]
    pub loading_more: bool,
    #[serde(rename = "moreFailed")]
    pub more_failed: bool,
    #[serde(rename = "loadingSectionIds")]
    pub loading_section_ids: Vec<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn blank(status: &str, read: u64) -> ExploreFeed {
    ExploreFeed {
        read,
        sections: Vec::new(),
        kept: Map::new(),
        next_cursor: None,
        pages: 0,
        refresh_reads_anew: false,
        status: status.to_owned(),
        refreshing: false,
        refresh_failed: false,
        loading_more: false,
        more_failed: false,
        loading_section_ids: Vec::new(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct ExploreFeedStoreState {
    pub key: Option<String>,
    pub feed: Option<ExploreFeed>,
}

fn items_of(section: &Value) -> Vec<Value> {
    section.get("items").and_then(Value::as_array).cloned().unwrap_or_default()
}

fn name_of(item: &Value) -> String {
    if item.get("kind").and_then(Value::as_str) == Some("song") {
        format!("song:{}", item.pointer("/song/id").and_then(Value::as_str).unwrap_or("undefined"))
    } else {
        format!(
            "{}:{}",
            item.pointer("/collection/type").and_then(Value::as_str).unwrap_or("undefined"),
            item.pointer("/collection/id").and_then(Value::as_str).unwrap_or("undefined")
        )
    }
}

fn names_in(items: &[Value]) -> HashSet<String> {
    items.iter().map(name_of).collect()
}

fn has_others(section: &Value, known: &HashSet<String>, deps: &ExploreFeedDeps) -> bool {
    let items = deps.memory.without_taken_out(items_of(section), (deps.now)());
    items.iter().filter(|item| !known.contains(&name_of(item))).count() * 2 > items.len()
}

fn are_same(left: &[Value], right: &[Value]) -> bool {
    let names = names_in(right);
    left.len() == right.len() && left.iter().all(|item| names.contains(&name_of(item)))
}

fn taken(section: &Value, batch: u64, deps: &ExploreFeedDeps) -> KeptSection {
    KeptSection {
        pool: deps.memory.without_taken_out(items_of(section), (deps.now)()),
        from: 0,
        size: items_of(section).len(),
        cursor: section.get("moreCursor").and_then(Value::as_str).map(str::to_owned),
        batch,
        went_round: false,
    }
}

fn shown_of(section: &Value, kept: &KeptSection, count: usize) -> Value {
    let end = kept.from + count;
    let mut object = Map::new();
    object.insert("id".to_owned(), section.get("id").cloned().unwrap_or(Value::Null));
    object.insert("title".to_owned(), section.get("title").cloned().unwrap_or(Value::Null));
    object.insert(
        "items".to_owned(),
        Value::Array(kept.pool.get(kept.from..end.min(kept.pool.len())).unwrap_or(&[]).to_vec()),
    );
    if end < kept.pool.len() || kept.cursor.is_some() {
        object.insert("moreCursor".to_owned(), json!(kept.cursor.clone().unwrap_or_else(|| READ_ALREADY.to_owned())));
    }
    if section.get("changesWithRead").and_then(Value::as_bool) == Some(true) {
        object.insert("changesWithRead".to_owned(), json!(true));
    }
    Value::Object(object)
}

fn arrived(sections: Vec<Value>, deps: &ExploreFeedDeps) -> (Vec<Value>, Map<String, Value>) {
    let mut kept = Map::new();
    let mut kept_typed = HashMap::new();
    for section in &sections {
        let id = section.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
        let entry = taken(section, 0, deps);
        kept.insert(id.clone(), serde_json::to_value(&entry).unwrap());
        kept_typed.insert(id, entry);
    }
    let shown = sections
        .iter()
        .map(|section| {
            let id = section.get("id").and_then(Value::as_str).unwrap_or("");
            let entry = &kept_typed[id];
            shown_of(section, entry, entry.size)
        })
        .collect();
    (shown, kept)
}

fn kept_of(feed: &ExploreFeed, section_id: &str) -> KeptSection {
    serde_json::from_value(feed.kept.get(section_id).cloned().unwrap_or(Value::Null)).unwrap_or_default()
}

fn put_kept(feed: &mut ExploreFeed, section_id: &str, kept: &KeptSection) {
    feed.kept.insert(section_id.to_owned(), serde_json::to_value(kept).unwrap());
}

fn joined(pool: &[Value], items: Vec<Value>, deps: &ExploreFeedDeps) -> Vec<Value> {
    let known = names_in(pool);
    let mut joined = pool.to_vec();
    joined.extend(
        deps.memory.without_taken_out(items, (deps.now)()).into_iter().filter(|item| !known.contains(&name_of(item))),
    );
    joined
}

fn without_taken_out_of(feed: &ExploreFeed, deps: &ExploreFeedDeps) -> ExploreFeed {
    let mut next = feed.clone();
    for section in feed.sections.clone() {
        let id = section.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
        let kept = kept_of(feed, &id);
        let filtered_pool = deps.memory.without_taken_out(kept.pool.clone(), (deps.now)());
        let prefix =
            deps.memory.without_taken_out(kept.pool.iter().take(kept.from).cloned().collect(), (deps.now)()).len();
        let filtered = KeptSection { pool: filtered_pool, from: prefix, ..kept };
        put_kept(&mut next, &id, &filtered);
    }
    next.sections = feed
        .sections
        .iter()
        .map(|section| {
            let id = section.get("id").and_then(Value::as_str).unwrap_or("");
            let kept = kept_of(&next, id);
            let visible_count = deps.memory.without_taken_out(items_of(section), (deps.now)()).len();
            shown_of(section, &kept, visible_count)
        })
        .collect();
    next
}

#[derive(Clone)]
struct Exchange {
    kept: KeptSection,
    count: usize,
}

fn started_over(section: &Value, kept: &KeptSection, fresh: Option<&Value>, deps: &ExploreFeedDeps) -> Exchange {
    let again = if let Some(fresh) = fresh {
        taken(fresh, kept.batch + 1, deps)
    } else {
        KeptSection { from: 0, batch: kept.batch + 1, went_round: true, ..kept.clone() }
    };
    if !are_same(&again.pool.iter().take(again.size).cloned().collect::<Vec<_>>(), &items_of(section)) {
        return Exchange { count: again.size, kept: again };
    }
    if fresh.is_some() {
        Exchange {
            kept: KeptSection { pool: items_of(section), batch: kept.batch, ..again },
            count: items_of(section).len(),
        }
    } else {
        Exchange { kept: kept.clone(), count: items_of(section).len() }
    }
}

struct WentResult {
    exchange: Exchange,
    further: &'static str,
}

async fn read_page_with_sections(
    cursor: Option<String>,
    listened: Vec<Value>,
    deps: &ExploreFeedDeps,
) -> Result<(Vec<Value>, Option<String>, bool), ExploreFeedError> {
    let mut sections = Vec::new();
    let mut reads_anew = false;
    let mut cursor = cursor;
    for _ in 0..MAX_EMPTY_PAGES {
        let page =
            (deps.get_explore_feed)(cursor.clone(), if cursor.is_some() { Vec::new() } else { listened.clone() })
                .await?;
        sections = page.get("sections").and_then(Value::as_array).cloned().unwrap_or_default();
        reads_anew |= page.get("refreshReadsAnew").and_then(Value::as_bool) == Some(true);
        let next = page.get("nextCursor").and_then(Value::as_str).map(str::to_owned);
        cursor = if next == cursor { None } else { next };
        if !sections.is_empty() || cursor.is_none() {
            break;
        }
    }
    Ok((sections.clone(), if sections.is_empty() { None } else { cursor }, reads_anew))
}

async fn went_on(section: &Value, kept: &KeptSection, deps: &ExploreFeedDeps) -> Result<WentResult, ExploreFeedError> {
    let start = kept.from + items_of(section).len();
    let mut pool = kept.pool.clone();
    let mut cursor = kept.cursor.clone();
    let mut has_failed = false;
    if pool.len().saturating_sub(start) < kept.size && cursor.is_some() {
        match (deps.get_explore_section_items)(cursor.clone().unwrap()).await {
            Ok(page) => {
                pool = joined(&pool, page.get("items").and_then(Value::as_array).cloned().unwrap_or_default(), deps);
                let next = page.get("moreCursor").and_then(Value::as_str).map(str::to_owned);
                cursor = if next == cursor { None } else { next };
            }
            Err(error @ ExploreFeedError::Overtaken) => return Err(error),
            Err(error) => {
                (deps.warn)(&format!("[Explore] Further items of a section could not be read: {}", error.words()));
                has_failed = true;
            }
        }
    }
    if pool.len() <= start {
        return Ok(WentResult {
            exchange: Exchange {
                kept: KeptSection { pool, cursor: cursor.clone(), ..kept.clone() },
                count: items_of(section).len(),
            },
            further: if has_failed {
                "failed"
            } else if cursor.is_some() {
                "ahead"
            } else {
                "none"
            },
        });
    }
    Ok(WentResult {
        exchange: Exchange {
            kept: KeptSection { pool: pool.clone(), cursor, from: start, batch: kept.batch + 1, ..kept.clone() },
            count: kept.size.min(pool.len() - start),
        },
        further: "shown",
    })
}

async fn read_anew(
    pages: usize,
    goes_on: &(dyn Fn() -> bool + Send + Sync),
    listened: Vec<Value>,
    deps: &ExploreFeedDeps,
) -> Result<(Vec<Value>, Option<String>, usize, bool), ExploreFeedError> {
    let first = read_page_with_sections(None, listened, deps).await?;
    let (mut sections, mut next_cursor, first_anew) = first;
    let mut read = 1;
    while read < pages && next_cursor.is_some() && goes_on() {
        match read_page_with_sections(next_cursor.clone(), Vec::new(), deps).await {
            Ok((further_sections, further_cursor, _)) => {
                sections.extend(further_sections);
                next_cursor = further_cursor;
                read += 1;
            }
            Err(error @ ExploreFeedError::Overtaken) => return Err(error),
            Err(error) => {
                (deps.warn)(&format!("[Explore] Further sections could not be read: {}", error.words()));
                break;
            }
        }
    }
    if !goes_on() {
        return Err(ExploreFeedError::Overtaken);
    }
    Ok((sections, next_cursor, read, first_anew))
}

fn fresh_indices(feed: &ExploreFeed, page: &[Value], deps: &ExploreFeedDeps) -> (Vec<Option<usize>>, Vec<usize>) {
    let mut pairs = Vec::new();
    for (at, section) in feed.sections.iter().enumerate() {
        if section.get("title").and_then(Value::as_str) == Some("")
            || section.get("changesWithRead").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let id = section.get("id").and_then(Value::as_str).unwrap_or("");
        let known = names_in(&kept_of(feed, id).pool);
        for (candidate_index, candidate) in page.iter().enumerate() {
            if candidate.get("title") == section.get("title")
                && candidate.get("changesWithRead").and_then(Value::as_bool) != Some(true)
            {
                let shared = items_of(candidate).iter().filter(|item| known.contains(&name_of(item))).count();
                pairs.push((at, candidate_index, shared));
            }
        }
    }
    pairs.sort_by(|left, right| right.2.cmp(&left.2));
    let mut fresh = vec![None; feed.sections.len()];
    let mut claimed = HashSet::new();
    for (at, section) in feed.sections.iter().enumerate() {
        if section.get("changesWithRead").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        if let Some((candidate_index, _)) = page.iter().enumerate().find(|(_, candidate)| {
            candidate.get("id") == section.get("id")
                && candidate.get("changesWithRead").and_then(Value::as_bool) != Some(true)
        }) {
            fresh[at] = Some(candidate_index);
            claimed.insert(candidate_index);
        }
    }
    for (at, candidate_index, _) in pairs {
        if fresh[at].is_some() || claimed.contains(&candidate_index) {
            continue;
        }
        fresh[at] = Some(candidate_index);
        claimed.insert(candidate_index);
    }
    let made_anew: Vec<usize> = page
        .iter()
        .enumerate()
        .filter(|(_, section)| section.get("changesWithRead").and_then(Value::as_bool) == Some(true))
        .map(|(index, _)| index)
        .collect();
    let mut made_at = 0;
    for (at, section) in feed.sections.iter().enumerate() {
        if section.get("changesWithRead").and_then(Value::as_bool) == Some(true) && made_at < made_anew.len() {
            let index = made_anew[made_at];
            made_at += 1;
            fresh[at] = Some(index);
            claimed.insert(index);
        }
    }
    let others = page
        .iter()
        .enumerate()
        .filter(|(index, section)| section.get("title").and_then(Value::as_str) != Some("") && !claimed.contains(index))
        .map(|(index, _)| index)
        .collect();
    let _ = deps;
    (fresh, others)
}

fn settled(
    feed: &ExploreFeed,
    exchanges: &[Exchange],
    headings: &[Option<String>],
) -> (Vec<Value>, Map<String, Value>) {
    let sections = exchanges
        .iter()
        .enumerate()
        .map(|(index, exchange)| {
            let mut base = feed.sections[index].clone();
            if let Some(Some(title)) = headings.get(index) {
                base["title"] = json!(title);
            }
            shown_of(&base, &exchange.kept, exchange.count)
        })
        .collect();
    let mut kept = Map::new();
    for (index, exchange) in exchanges.iter().enumerate() {
        let id = feed.sections[index].get("id").and_then(Value::as_str).unwrap_or("");
        kept.insert(id.to_owned(), serde_json::to_value(&exchange.kept).unwrap());
    }
    (sections, kept)
}

async fn exchanged(
    key: &str,
    feed: &ExploreFeed,
    goes_on: &(dyn Fn() -> bool + Send + Sync),
    listened: Vec<Value>,
    deps: &ExploreFeedDeps,
) -> Result<(Vec<Value>, Map<String, Value>, Option<String>, usize, bool), ExploreFeedError> {
    let mut went = Vec::new();
    if feed.refresh_reads_anew {
        for section in &feed.sections {
            let id = section.get("id").and_then(Value::as_str).unwrap_or("");
            went.push(WentResult {
                exchange: Exchange { kept: kept_of(feed, id), count: items_of(section).len() },
                further: "none",
            });
        }
    } else {
        // Rust awaits each section in turn. Upstream runs at most three concurrently; this executor-boundary
        // adaptation preserves outcomes and call order for deterministic providers, not their overlap in time.
        for section in &feed.sections {
            if !goes_on() {
                return Err(ExploreFeedError::Overtaken);
            }
            let id = section.get("id").and_then(Value::as_str).unwrap_or("");
            went.push(went_on(section, &kept_of(feed, id), deps).await?);
        }
    }
    let round = |section: &Value, result: &WentResult| {
        if result.further == "none" {
            started_over(section, &result.exchange.kept, None, deps)
        } else {
            result.exchange.clone()
        }
    };
    let has_unseen = went.iter().enumerate().any(|(index, result)| {
        result.further == "ahead"
            || (result.further == "shown" && {
                let id = feed.sections[index].get("id").and_then(Value::as_str).unwrap_or("");
                !kept_of(feed, id).went_round
            })
    });
    if has_unseen {
        let exchanges: Vec<Exchange> =
            went.iter().enumerate().map(|(index, result)| round(&feed.sections[index], result)).collect();
        let (sections, kept) = settled(feed, &exchanges, &[]);
        return Ok((sections, kept, feed.next_cursor.clone(), feed.pages, false));
    }

    let (page_sections, page_next, page_count, reads_anew) = read_anew(feed.pages, goes_on, listened, deps).await?;
    let (fresh, others) = fresh_indices(feed, &page_sections, deps);
    let exchanges: Vec<Exchange> = went
        .iter()
        .enumerate()
        .map(|(index, result)| {
            if let Some(fresh_index) = fresh[index] {
                let id = feed.sections[index].get("id").and_then(Value::as_str).unwrap_or("");
                started_over(&feed.sections[index], &kept_of(feed, id), Some(&page_sections[fresh_index]), deps)
            } else {
                let mut exchange = result.exchange.clone();
                exchange.kept.cursor = None;
                round(&feed.sections[index], &WentResult { exchange, further: result.further })
            }
        })
        .collect();
    let headings: Vec<Option<String>> = fresh
        .iter()
        .map(|index| {
            index.map(|index| page_sections[index].get("title").and_then(Value::as_str).unwrap_or_default().to_owned())
        })
        .collect();
    let (next_sections, next_kept) = settled(feed, &exchanges, &headings);
    let other_sections: Vec<Value> = others
        .iter()
        .map(|index| {
            let mut section = page_sections[*index].clone();
            section["__foliaOther"] = json!(true);
            section
        })
        .collect();
    let ordered =
        deps.memory.in_kept_order(key, [feed.sections.clone(), other_sections.clone()].concat(), (deps.now)());
    // The temporary marker preserves object identity through serde cloning; `arrived` drops it from shown sections.
    let joining_values: Vec<Value> = ordered
        .into_iter()
        .filter(|section| section.get("__foliaOther").and_then(Value::as_bool) == Some(true))
        .collect();
    let (joining_sections, joining_kept) = arrived(joining_values, deps);
    let mut kept = next_kept;
    kept.extend(joining_kept);
    Ok(([next_sections, joining_sections].concat(), kept, page_next, page_count, reads_anew))
}

fn stands_on(feed: &ExploreFeed, section: &Value, deps: &ExploreFeedDeps) -> bool {
    feed.sections.iter().any(|other| {
        if other.get("id") == section.get("id") {
            return true;
        }
        if other.get("title").and_then(Value::as_str) == Some("") || other.get("title") != section.get("title") {
            return false;
        }
        let id = other.get("id").and_then(Value::as_str).unwrap_or("");
        !has_others(section, &names_in(&kept_of(feed, id).pool), deps)
    })
}

/// Shared adapter for the ported `ExploreFeedMemory`.
pub struct SharedExploreMemory(pub Arc<Mutex<ExploreFeedMemory>>);

impl ExploreMemoryOps for SharedExploreMemory {
    fn in_kept_order(&self, page_key: &str, sections: Vec<Value>, now: i64) -> Vec<Value> {
        self.0.lock().unwrap().in_kept_order(page_key, sections, now)
    }

    fn without_taken_out(&self, items: Vec<Value>, now: i64) -> Vec<Value> {
        self.0.lock().unwrap().without_taken_out(items, now)
    }

    fn note_collection_saved(&self, collection: &Value, saved: bool, now: i64) {
        self.0.lock().unwrap().note_collection_saved(collection, saved, now);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExploreScroll {
    pub top: f64,
    pub rows: HashMap<String, f64>,
}

pub struct ExploreFeedStore {
    state: Arc<Mutex<(ExploreFeedStoreState, u64)>>,
    /// Scroll position kept outside rendering state. Instance-owned at the Rust boundary.
    pub scroll: Arc<Mutex<ExploreScroll>>,
    deps: ExploreFeedDeps,
}

impl ExploreFeedStore {
    pub fn new(deps: ExploreFeedDeps) -> Self {
        Self {
            state: Arc::new(Mutex::new((ExploreFeedStoreState::default(), 0))),
            scroll: Arc::new(Mutex::new(ExploreScroll::default())),
            deps,
        }
    }

    pub fn state(&self) -> ExploreFeedStoreState {
        self.state.lock().unwrap().0.clone()
    }

    fn reads(&self) -> u64 {
        self.state.lock().unwrap().1
    }

    fn set_state(&self, state: ExploreFeedStoreState) {
        self.state.lock().unwrap().0 = state;
    }

    fn forget_scroll(&self) {
        let mut scroll = self.scroll.lock().unwrap();
        scroll.top = 0.0;
        scroll.rows.clear();
    }

    fn patch_feed(&self, read: u64, change: impl FnOnce(&mut ExploreFeed)) {
        let mut locked = self.state.lock().unwrap();
        if locked.1 == read {
            if let Some(feed) = locked.0.feed.as_mut() {
                change(feed);
            }
        }
    }

    /// Fire-and-forget page display, matching the zustand action. Returns the spawned task at the Rust boundary.
    pub fn show(self: &Arc<Self>, key: &str, listened: Vec<Value>) -> Option<tokio::task::JoinHandle<()>> {
        if self.state().key.as_deref() == Some(key) {
            return None;
        }
        let store = self.clone();
        let key = key.to_owned();
        Some(tokio::spawn(async move { store.load(&key, listened).await }))
    }

    /// Fire-and-forget refresh of the page currently shown.
    pub fn refresh(self: &Arc<Self>, listened: Vec<Value>) -> Option<tokio::task::JoinHandle<()>> {
        let key = self.state().key?;
        let store = self.clone();
        Some(tokio::spawn(async move { store.load(&key, listened).await }))
    }

    pub async fn load(&self, key: &str, listened: Vec<Value>) {
        let (shown, read, forget_scroll) = {
            let mut locked = self.state.lock().unwrap();
            let current_key = locked.0.key.clone();
            let key_changed = current_key.as_deref() != Some(key);
            let shown = if current_key.as_deref() == Some(key)
                && locked.0.feed.as_ref().is_some_and(|feed| feed.status == "ready" && !feed.sections.is_empty())
            {
                locked.0.feed.clone().map(|mut feed| {
                    feed.refresh_failed = false;
                    feed.loading_more = false;
                    feed.loading_section_ids.clear();
                    feed
                })
            } else {
                None
            };
            locked.1 += 1;
            let read = locked.1;
            if shown.is_some() {
                if let Some(feed) = locked.0.feed.as_mut() {
                    feed.refreshing = true;
                }
            } else {
                locked.0.key = Some(key.to_owned());
                locked.0.feed = Some(blank("loading", read));
            }
            (shown.clone(), read, key_changed && shown.is_none())
        };
        if forget_scroll {
            self.forget_scroll();
        }
        let result = if let Some(shown) = shown.clone() {
            let reads = self.reads();
            exchanged(key, &shown, &|| self.reads() == reads, listened.clone(), &self.deps).await
        } else {
            match read_page_with_sections(None, listened.clone(), &self.deps).await {
                Ok((sections, next_cursor, reads_anew)) => {
                    let ordered = self.deps.memory.in_kept_order(key, sections, (self.deps.now)());
                    let (sections, kept) = arrived(ordered, &self.deps);
                    Ok((sections, kept, next_cursor, 1, reads_anew))
                }
                Err(error) => Err(error),
            }
        };
        if read != self.reads() {
            return;
        }
        match result {
            Ok((sections, kept, next_cursor, pages, reads_anew)) => {
                let mut feed = blank("ready", read);
                feed.sections = sections;
                feed.kept = kept;
                feed.next_cursor = next_cursor;
                feed.pages = pages;
                feed.refresh_reads_anew = reads_anew;
                feed = without_taken_out_of(&feed, &self.deps);
                if shown.is_some() {
                    self.scroll.lock().unwrap().rows.clear();
                }
                let mut state = self.state();
                state.key = Some(key.to_owned());
                state.feed = Some(feed.clone());
                self.set_state(state);
                let was_shown = shown.is_some();
                let others = if let Some(ref shown) = shown {
                    feed.sections
                        .iter()
                        .filter(|section| {
                            let id = section.get("id").and_then(Value::as_str).unwrap_or("");
                            kept_of(&feed, id).batch
                                != shown
                                    .kept
                                    .get(id)
                                    .and_then(|value| serde_json::from_value::<KeptSection>(value.clone()).ok())
                                    .map(|kept| kept.batch)
                                    .unwrap_or(u64::MAX)
                        })
                        .count()
                } else {
                    0
                };
                if was_shown {
                    (self.deps.log)(&format!(
                        "[Explore] Refresh {read}: {} sections, {others} with other entries",
                        feed.sections.len()
                    ));
                } else {
                    (self.deps.log)(&format!("[Explore] Page {read}: {} sections", feed.sections.len()));
                }
            }
            Err(ExploreFeedError::Overtaken) => {
                self.set_state(ExploreFeedStoreState::default());
            }
            Err(error) => {
                (self.deps.warn)(&format!("[Explore] The page could not be read: {}", error.words()));
                let mut state = self.state();
                state.feed = if shown.is_some() {
                    state.feed.map(|mut current| {
                        current.refreshing = false;
                        current.refresh_failed = true;
                        current
                    })
                } else {
                    Some(blank("error", read))
                };
                self.set_state(state);
            }
        }
    }

    pub async fn load_more(&self) {
        let (feed, read) = {
            let locked = self.state.lock().unwrap();
            (locked.0.feed.clone(), locked.1)
        };
        let Some(feed) = feed else { return };
        if feed.next_cursor.is_none() || feed.loading_more || feed.status != "ready" || feed.refreshing {
            return;
        }
        self.patch_feed(read, |current| {
            current.loading_more = true;
            current.more_failed = false;
        });
        match read_page_with_sections(feed.next_cursor.clone(), Vec::new(), &self.deps).await {
            Ok((sections, next_cursor, _)) => {
                let key = self.state().key.unwrap_or_default();
                let current = self.state().feed.unwrap_or_else(|| blank("ready", read));
                let filtered: Vec<Value> =
                    sections.into_iter().filter(|section| !stands_on(&current, section, &self.deps)).collect();
                let ordered = self.deps.memory.in_kept_order(&key, filtered, (self.deps.now)());
                let (further_sections, further_kept) = arrived(ordered, &self.deps);
                self.patch_feed(read, |current| {
                    current.sections.extend(further_sections.clone());
                    current.kept.extend(further_kept.clone());
                    current.next_cursor = next_cursor.clone();
                    current.pages += 1;
                    current.loading_more = false;
                });
            }
            Err(error) => {
                if error != ExploreFeedError::Overtaken {
                    (self.deps.warn)(&format!("[Explore] Further sections could not be read: {}", error.words()));
                }
                self.patch_feed(read, |current| {
                    current.loading_more = false;
                    current.more_failed = error != ExploreFeedError::Overtaken;
                });
            }
        }
    }

    pub async fn load_more_of(&self, section_id: &str) {
        let (feed, read) = {
            let locked = self.state.lock().unwrap();
            (locked.0.feed.clone(), locked.1)
        };
        let Some(feed) = feed else { return };
        let Some(section) =
            feed.sections.iter().find(|section| section.get("id").and_then(Value::as_str) == Some(section_id)).cloned()
        else {
            return;
        };
        let kept = kept_of(&feed, section_id);
        if section.get("moreCursor").is_none()
            || feed.refreshing
            || feed.loading_section_ids.iter().any(|id| id == section_id)
        {
            return;
        }
        let settle = |store: &Self, read: u64, change: &dyn Fn(KeptSection, usize) -> (KeptSection, usize)| {
            store.patch_feed(read, |current| {
                let now = kept_of(current, section_id);
                let shown = current
                    .sections
                    .iter()
                    .find(|candidate| candidate.get("id").and_then(Value::as_str) == Some(section_id))
                    .map(items_of)
                    .unwrap_or_default()
                    .len();
                let (next, count) = change(now, shown);
                current.sections = current
                    .sections
                    .iter()
                    .map(|candidate| {
                        if candidate.get("id").and_then(Value::as_str) == Some(section_id) {
                            shown_of(candidate, &next, count)
                        } else {
                            candidate.clone()
                        }
                    })
                    .collect();
                put_kept(current, section_id, &next);
                current.loading_section_ids.retain(|id| id != section_id);
            });
        };
        if kept.from + items_of(&section).len() < kept.pool.len() || kept.cursor.is_none() {
            settle(self, read, &|now, shown| {
                let count = (shown + now.size).min(now.pool.len().saturating_sub(now.from));
                (now, count)
            });
            return;
        }
        self.patch_feed(read, |current| current.loading_section_ids.push(section_id.to_owned()));
        match (self.deps.get_explore_section_items)(kept.cursor.clone().unwrap()).await {
            Ok(page) => {
                let deps = self.deps.clone();
                settle(self, read, &move |now, _shown| {
                    let pool = joined(
                        &now.pool,
                        page.get("items").and_then(Value::as_array).cloned().unwrap_or_default(),
                        &deps,
                    );
                    let count = pool.len().saturating_sub(now.from);
                    let cursor = page.get("moreCursor").and_then(Value::as_str).map(str::to_owned);
                    (KeptSection { pool, cursor, ..now }, count)
                });
            }
            Err(error) => {
                if error != ExploreFeedError::Overtaken {
                    (self.deps.warn)(&format!(
                        "[Explore] Further items of a section could not be read: {}",
                        error.words()
                    ));
                }
                settle(self, read, &|now, shown| (now, shown));
            }
        }
    }

    pub fn note_saved(&self, collection: &Value, saved: bool) {
        self.deps.memory.note_collection_saved(collection, saved, (self.deps.now)());
        if !saved {
            let mut locked = self.state.lock().unwrap();
            if let Some(feed) = locked.0.feed.clone() {
                locked.0.feed = Some(without_taken_out_of(&feed, &self.deps));
            }
        }
    }

    pub fn clear(&self) {
        let mut locked = self.state.lock().unwrap();
        locked.1 += 1;
        locked.0 = ExploreFeedStoreState::default();
        drop(locked);
        self.forget_scroll();
    }
}
