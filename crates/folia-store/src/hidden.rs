// Hidden home-directory collections (`hidden_grid_playlists`): the scopes' hidden ids.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Domain;

/// `LibraryHiddenCollections`: scope (`online:<provider>`, `local`, `navidrome`, `default`) to the ids hidden
/// in it. Hiding only affects the home directory's display: nothing is deleted and the upstream is never
/// touched; it is not a setting and does not join the visual config transfer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenCollections {
    pub scopes: BTreeMap<String, Vec<String>>,
}

impl HiddenCollections {
    /// `hiddenIdsOf`: the scope's hidden ids; a scope without a record hides nothing.
    pub fn ids_of(&self, scope: &str) -> std::collections::HashSet<&str> {
        self.scopes.get(scope).map(|ids| ids.iter().map(String::as_str).collect()).unwrap_or_default()
    }

    /// Hides or unhides the id in the scope; an emptied scope keeps its empty record, as upstream does.
    pub fn set_hidden(&mut self, scope: &str, id: &str, hidden: bool) {
        let ids = self.scopes.entry(scope.to_owned()).or_default();
        if hidden {
            if !ids.iter().any(|kept| kept == id) {
                ids.push(id.to_owned());
            }
        } else {
            ids.retain(|kept| kept != id);
        }
    }
}

impl Domain for HiddenCollections {
    const FILE: &'static str = "hidden.toml";
    const SCHEMA_VERSION: u32 = 1;
}
