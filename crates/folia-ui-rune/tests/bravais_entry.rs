//! entry.ts manifest data: action lists, chrome actions, storage keys.

use folia_ui_rune::bravais_entry::*;

#[test]
fn manifest_action_lists_match_upstream_counts() {
    assert_eq!(BRAVAIS_COLLECTION_ACTIONS.len(), 31);
    assert_eq!(BRAVAIS_HOME_ACTIONS.len(), 17);
    assert_eq!(BRAVAIS_ARTIST_ACTIONS.len(), 12);
    assert_eq!(BRAVAIS_COLLECTION_EXTRA_ACTIONS, &["toggle-edit-mode"]);
}

#[test]
fn action_ids_are_kebab_case_and_unique() {
    for list in [BRAVAIS_COLLECTION_ACTIONS, BRAVAIS_HOME_ACTIONS, BRAVAIS_ARTIST_ACTIONS] {
        let mut seen = std::collections::HashSet::new();
        for id in list {
            assert!(id.chars().all(|c| c.is_ascii_lowercase() || c == '-'), "{id}");
            assert!(seen.insert(id), "duplicate {id}");
        }
    }
}

#[test]
fn chrome_actions_have_unique_ids_and_valid_shortcuts() {
    assert_eq!(BRAVAIS_CHROME_ACTIONS.len(), 10);
    let mut seen = std::collections::HashSet::new();
    for action in BRAVAIS_CHROME_ACTIONS {
        assert!(action.id.chars().all(|c| c.is_ascii_lowercase() || c == '-'), "{}", action.id);
        assert!(seen.insert(action.id));
        assert!(!action.title.is_empty() && !action.description.is_empty());
        assert!(!action.keywords.is_empty());
    }
    // Only locate-playing takes `c` and wall-look takes `p`.
    let shortcuts: Vec<_> = BRAVAIS_CHROME_ACTIONS.iter().filter_map(|a| a.execute_shortcut.map(|s| (a.id, s))).collect();
    assert_eq!(shortcuts, vec![("locate-playing", 'c'), ("wall-look", 'p')]);
}

#[test]
fn suite_flags_match_entry() {
    assert_eq!(BRAVAIS_SUITE_ID, "bravais");
    assert!(BRAVAIS_STAGE_WALL_HANDOFF);
    assert!(BRAVAIS_DECLARES_HOME && BRAVAIS_DECLARES_COLLECTION && BRAVAIS_DECLARES_ARTIST);
    assert!(!BRAVAIS_DECLARES_ACCOUNT);
}

#[test]
fn layout_storage_key_prefixes_session() {
    assert_eq!(bravais_layout_storage_key("abc"), "folia_bravais_layout:v1:abc");
}
