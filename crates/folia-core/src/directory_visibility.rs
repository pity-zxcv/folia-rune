//! Upstream `core/directory/directoryVisibility.ts` exact: the home directory's hidden-entry
//! rules. Only playlist-class entries hide — online playlist/cloud/listening_rank/radio/
//! daily_recommendations cards and local custom playlists; albums, artists and folders never
//! do. Hiding is scoped by source (`online:{provider}`, `local`, `navidrome`), affects only
//! the home directory's display — nothing is deleted, nothing upstream changes, search and
//! open collections are untouched. Storage mirrors upstream's localStorage shape
//! (`Record<scope, id[]>`, key `hidden_grid_playlists`); the port persists it file-backed.

use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const HIDDEN_COLLECTIONS_STORAGE_KEY: &str = "hidden_grid_playlists";

/// Upstream HIDEABLE_DIRECTORY_ITEM_TYPES.
pub const HIDEABLE_TYPES: [&str; 5] = ["playlist", "cloud", "listening_rank", "radio", "daily_recommendations"];

/// Upstream LibraryDirectoryVisibilityMode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisibilityMode {
    Browse,
    Manage,
    ManageHiddenOnly,
}

/// Upstream isHideableDirectoryItem: an explicit `hideable` flag wins over the type rule.
pub fn is_hideable(type_string: &str, hideable: Option<bool>) -> bool {
    hideable.unwrap_or_else(|| HIDEABLE_TYPES.contains(&type_string))
}

pub fn is_hidden(type_string: &str, hideable: Option<bool>, id: &str, hidden_ids: &HashSet<String>) -> bool {
    is_hideable(type_string, hideable) && hidden_ids.contains(id)
}

/// Upstream onlineHiddenScope.
pub fn online_hidden_scope(provider: &str) -> String {
    format!("online:{provider}")
}

/// The scope and entry id of one of the seam's collection keys
/// (`online:{provider}:{type}:{id}`), or `local`/`navidrome` keyed entries. Keys that name
/// no known scope fall into `default` exactly as upstream's undeclared directories do.
pub fn scope_and_id_of_key(key: &str) -> (String, String) {
    if let Some(rest) = key.strip_prefix("online:") {
        let mut parts = rest.splitn(3, ':');
        if let (Some(provider), Some(_type), Some(id)) = (parts.next(), parts.next(), parts.next()) {
            return (online_hidden_scope(provider), id.to_owned());
        }
    }
    for scope in ["local", "navidrome"] {
        if let Some(rest) = key.strip_prefix(&format!("{scope}:")) {
            let id = rest.rsplit(':').next().unwrap_or(rest);
            return (scope.to_owned(), id.to_owned());
        }
    }
    ("default".to_owned(), key.rsplit(':').next().unwrap_or(key).to_owned())
}

/// The type string one of the seam's collection keys carries, for the hideable rule.
pub fn type_of_key(key: &str) -> &str {
    let mut parts = key.split(':');
    match parts.next() {
        Some("online") => parts.nth(1).unwrap_or_default(),
        _ => key.split(':').nth(1).unwrap_or_default(),
    }
}

/// Upstream hiddenByScope table: scope → hidden ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HiddenCollections {
    pub by_scope: HashMap<String, Vec<String>>,
}

/// Upstream parseHiddenCollections: only string-array values of string keys survive.
pub fn parse_hidden_collections(raw: &Value) -> HiddenCollections {
    let mut by_scope = HashMap::new();
    if let Some(object) = raw.as_object() {
        for (scope, ids) in object {
            if let Some(list) = ids.as_array() {
                let clean: Vec<String> = list.iter().filter_map(Value::as_str).map(str::to_owned).collect();
                by_scope.insert(scope.clone(), clean);
            }
        }
    }
    HiddenCollections { by_scope }
}

impl HiddenCollections {
    pub fn serialize(&self) -> Value {
        Value::Object(
            self.by_scope
                .iter()
                .map(|(scope, ids)| (scope.clone(), Value::Array(ids.iter().map(|id| Value::from(id.as_str())).collect())))
                .collect(),
        )
    }

    pub fn ids_of(&self, scope: &str) -> HashSet<String> {
        self.by_scope.get(scope).cloned().unwrap_or_default().into_iter().collect()
    }

    /// Upstream setHiddenCollection: hiding appends once, unhiding drops every copy; a scope
    /// that empties stays behind as an empty array exactly as upstream keeps it.
    pub fn set_hidden(&mut self, scope: &str, id: &str, hidden: bool) {
        let ids = self.by_scope.entry(scope.to_owned()).or_default();
        ids.retain(|existing| existing != id);
        if hidden {
            ids.push(id.to_owned());
        }
    }

    pub fn toggle_hidden(&mut self, scope: &str, id: &str) {
        let now = self.by_scope.get(scope).is_some_and(|ids| ids.iter().any(|existing| existing == id));
        self.set_hidden(scope, id, !now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_playlist_class_entries_hide() {
        for hideable in HIDEABLE_TYPES {
            assert!(is_hideable(hideable, None), "{hideable}");
        }
        for never in ["album", "artist_songs", "folder", "explore_song", "personal_fm"] {
            assert!(!is_hideable(never, None), "{never}");
        }
        // An explicit flag wins over the type rule either way.
        assert!(is_hideable("album", Some(true)));
        assert!(!is_hideable("playlist", Some(false)));
    }

    #[test]
    fn online_keys_split_into_scope_and_id() {
        assert_eq!(
            scope_and_id_of_key("online:ytm:playlist:pl-1"),
            ("online:ytm".to_owned(), "pl-1".to_owned())
        );
        assert_eq!(type_of_key("online:netease:cloud:cloud-1"), "cloud");
    }

    #[test]
    fn hide_unhide_roundtrip_keeps_empty_scope() {
        let mut table = HiddenCollections::default();
        table.toggle_hidden("online:ytm", "pl-1");
        assert!(table.ids_of("online:ytm").contains("pl-1"));
        // Toggling twice in a row never duplicates the id.
        table.set_hidden("online:ytm", "pl-1", true);
        assert_eq!(table.by_scope["online:ytm"].len(), 1);
        table.toggle_hidden("online:ytm", "pl-1");
        assert!(!table.ids_of("online:ytm").contains("pl-1"));
        assert!(table.by_scope.contains_key("online:ytm"), "the empty scope stays");
    }

    #[test]
    fn parse_drops_malformed_values() {
        let raw = serde_json::json!({"online:ytm": ["a", 1, "b"], "bad": "not-array"});
        let table = parse_hidden_collections(&raw);
        assert_eq!(table.by_scope["online:ytm"], vec!["a".to_owned(), "b".to_owned()]);
        assert!(!table.by_scope.contains_key("bad"));
    }
}
