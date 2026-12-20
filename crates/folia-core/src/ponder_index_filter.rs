// Ponder lesson-index category/seen/search filtering.

use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq)]
pub struct PonderIndexGroup<T> {
    pub category: String,
    pub targets: Vec<T>,
}

/// Upstream `filterPonderIndex`; empty groups are dropped and query matching is case-insensitive.
pub fn filter_ponder_index<T: Clone>(
    groups: &[PonderIndexGroup<T>],
    filter: &str,
    query: &str,
    seen: &HashSet<String>,
    id_of: impl Fn(&T) -> String,
    text_of: impl Fn(&T) -> String,
) -> Vec<PonderIndexGroup<T>> {
    let needle = query.trim().to_lowercase();
    groups
        .iter()
        .filter(|group| filter == "all" || filter == "unseen" || group.category == filter)
        .map(|group| PonderIndexGroup {
            category: group.category.clone(),
            targets: group
                .targets
                .iter()
                .filter(|target| {
                    (filter != "unseen" || !seen.contains(&id_of(target)))
                        && (needle.is_empty() || text_of(target).to_lowercase().contains(&needle))
                })
                .cloned()
                .collect(),
        })
        .filter(|group| !group.targets.is_empty())
        .collect()
}
