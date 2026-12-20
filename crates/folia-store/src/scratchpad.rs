// Scratchpad entries: the durable cross-source song staging area (`folia_scratchpad_entries`).

use folia_core::Track;
use serde::{Deserialize, Serialize};

use crate::Domain;

/// Full means reject, never evict: these are songs the listener explicitly gathered.
pub const SCRATCHPAD_CAPACITY: usize = 1000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScratchpadEntry {
    pub key: String,
    pub song: Track,
    pub added_at_ms: i64,
    pub origin_label: Option<String>,
}

impl Default for ScratchpadEntry {
    fn default() -> Self {
        Self { key: String::new(), song: Track::default(), added_at_ms: 0, origin_label: None }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScratchpadEntries {
    pub entries: Vec<ScratchpadEntry>,
}

impl Domain for ScratchpadEntries {
    const FILE: &'static str = "scratchpad.toml";
    const SCHEMA_VERSION: u32 = 1;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScratchpadAddResult {
    pub added: usize,
    pub duplicates: usize,
    pub rejected: usize,
}

/// The durable song identity (`getPlaybackSongKey`): online songs carry provider and media id,
/// local library songs carry their stable row id, and unindexed files fall back to their path.
pub fn track_key(song: &Track) -> String {
    if let Some(online) = &song.online {
        return format!("online:{}:{}", online.provider, online.id);
    }
    if song.id != 0 {
        return format!("local:{}", song.id);
    }
    if !song.path.as_os_str().is_empty() {
        return format!("file:{}", song.path.to_string_lossy());
    }
    format!("ephemeral:{}:{}", song.title, song.artist.as_deref().unwrap_or_default())
}

/// The group an entry belongs to: online songs one per provider, local files one shared group.
pub fn scratchpad_group_key(song: &Track) -> String {
    song.online.as_ref().map_or_else(|| "local".to_owned(), |online| format!("online:{}", online.provider))
}

/// Appends songs after the existing entries. Duplicates and entries past capacity are rejected,
/// matching `appendScratchpadEntries` in the original app.
pub fn append_entries(
    entries: &[ScratchpadEntry],
    songs: &[Track],
    origin_label: Option<&str>,
    now_ms: i64,
) -> (Vec<ScratchpadEntry>, ScratchpadAddResult) {
    let mut keys: std::collections::HashSet<String> = entries.iter().map(|entry| entry.key.clone()).collect();
    let mut next = entries.to_vec();
    let mut result = ScratchpadAddResult::default();
    for song in songs {
        let key = track_key(song);
        if keys.contains(&key) {
            result.duplicates += 1;
            continue;
        }
        if next.len() >= SCRATCHPAD_CAPACITY {
            result.rejected += 1;
            continue;
        }
        keys.insert(key.clone());
        next.push(ScratchpadEntry {
            key,
            song: song.clone(),
            added_at_ms: now_ms,
            origin_label: origin_label.map(str::to_owned),
        });
        result.added += 1;
    }
    (next, result)
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScratchpadGroupRef<'a> {
    pub key: String,
    pub entries: Vec<&'a ScratchpadEntry>,
}

/// Groups entries by first appearance of their source, preserving the whole-book order inside each group.
pub fn group_entries(entries: &[ScratchpadEntry]) -> Vec<ScratchpadGroupRef<'_>> {
    let mut order = Vec::<String>::new();
    let mut groups: std::collections::HashMap<String, Vec<&ScratchpadEntry>> = std::collections::HashMap::new();
    for entry in entries {
        let key = scratchpad_group_key(&entry.song);
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(entry);
    }
    order.into_iter().filter_map(|key| groups.remove(&key).map(|entries| ScratchpadGroupRef { key, entries })).collect()
}

/// Moves `moving_keys` inside one source group. Other groups keep the exact positions they occupy
/// in the whole book, as `moveWithinGroup` does.
pub fn move_within_group(
    entries: &[ScratchpadEntry],
    group_key: &str,
    moving_keys: &[String],
    target_index: usize,
) -> Vec<ScratchpadEntry> {
    let mut slots = Vec::new();
    let mut group = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        if scratchpad_group_key(&entry.song) == group_key {
            slots.push(index);
            group.push(entry.clone());
        }
    }
    let moving: std::collections::HashSet<&str> = moving_keys.iter().map(String::as_str).collect();
    let moved: Vec<_> = group.iter().filter(|entry| moving.contains(entry.key.as_str())).cloned().collect();
    if moved.is_empty() {
        return entries.to_vec();
    }
    let rest: Vec<_> = group.into_iter().filter(|entry| !moving.contains(entry.key.as_str())).collect();
    let at = target_index.min(rest.len());
    let mut reordered = rest[..at].to_vec();
    reordered.extend(moved);
    reordered.extend(rest[at..].iter().cloned());
    let mut next = entries.to_vec();
    for (slot, entry) in slots.into_iter().zip(reordered) {
        next[slot] = entry;
    }
    next
}

impl ScratchpadEntries {
    /// Drops malformed rows an edited file may contain while keeping valid user data.
    pub fn normalized(mut self) -> Self {
        self.entries.retain(|entry| !entry.key.is_empty() && !entry.song.title.is_empty());
        self.entries.truncate(SCRATCHPAD_CAPACITY);
        self
    }
}
