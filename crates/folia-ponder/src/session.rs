//! The lesson-session persistence and gating pure logic: `ponderSeenRecord.ts`,
//! `ponderHintGate.ts`, `ponderIndexFilter.ts`. The storage write itself stays host-side
//! (upstream's localStorage call lives in the store; here it is the embedding app's).

use std::collections::BTreeSet;

const SEPARATOR: char = ',';
/// Guards the key against pathological writes; upstream's first batch had 6 targets, 64 is ample.
const MAX_ENTRIES: usize = 64;

/// Parse the serialized seen record. The failure direction is deliberate: a corrupt read counts as
/// "not seen" rather than "seen" — over-offering is merely chatty, while wrongly counting as seen
/// makes the feature vanish for that user.
pub fn parse_ponder_seen(raw: Option<&str>) -> BTreeSet<String> {
    let Some(raw) = raw else {
        return BTreeSet::new();
    };
    raw.split(SEPARATOR)
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .take(MAX_ENTRIES)
        .map(str::to_owned)
        .collect()
}

pub fn serialize_ponder_seen(seen: &BTreeSet<String>) -> String {
    seen.iter().take(MAX_ENTRIES).cloned().collect::<Vec<_>>().join(&SEPARATOR.to_string())
}

/// Add one target, or None when already present — sparing a meaningless write, as upstream.
pub fn with_ponder_seen(seen: &BTreeSet<String>, target_id: &str) -> Option<BTreeSet<String>> {
    if seen.contains(target_id) {
        return None;
    }
    let mut next = seen.clone();
    next.insert(target_id.to_owned());
    Some(next)
}

/// The three-way visibility setting, the seen record, and the runtime environment meeting in one
/// place — the only policy decision in the whole UX, everything else is mechanics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PonderHintVisibility {
    Always,
    Unseen,
    Off,
}

/// Whether to offer the "press G to ponder" hint for this target right now.
///
/// The modal exception is narrow on purpose: only when the hovered target itself sits inside the
/// window that owns the keyboard does the hint survive — upstream's only case being the command
/// palette's question button. A coarse pointer (touch) never offers: a cursor-following capsule is
/// meaningless there.
pub fn should_offer_ponder_hint(
    visibility: PonderHintVisibility,
    target_id: &str,
    seen_ids: &BTreeSet<String>,
    has_blocking_window: bool,
    is_inside_blocking_window: bool,
    supports_fine_pointer: bool,
) -> bool {
    if visibility == PonderHintVisibility::Off || !supports_fine_pointer {
        return false;
    }
    if has_blocking_window && !is_inside_blocking_window {
        return false;
    }
    if visibility == PonderHintVisibility::Unseen && seen_ids.contains(target_id) {
        return false;
    }
    true
}

/// What the lesson index lists: everything, only the unwatched, or one category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PonderIndexFilter<'a> {
    All,
    Unseen,
    Category(&'a str),
}

/// The groups a filter and search text leave, in order; a group with nothing left is dropped.
/// `text_of` gives what the search looks through per lesson (its title and its line, as shown);
/// matching ignores case. Category names compare verbatim, as upstream's type equality does.
pub fn filter_ponder_index<T, F>(
    groups: &[(String, Vec<T>)],
    filter: PonderIndexFilter<'_>,
    query: &str,
    seen: &BTreeSet<String>,
    text_of: F,
) -> Vec<(String, Vec<T>)>
where
    T: Clone,
    F: Fn(&T) -> String,
    T: HasPonderId,
{
    let needle = query.trim().to_lowercase();
    groups
        .iter()
        .filter(|(category, _)| match filter {
            PonderIndexFilter::All | PonderIndexFilter::Unseen => true,
            PonderIndexFilter::Category(wanted) => category == wanted,
        })
        .map(|(category, targets)| {
            let targets = targets
                .iter()
                .filter(|target| {
                    (filter != PonderIndexFilter::Unseen || !seen.contains(target.ponder_id()))
                        && (needle.is_empty() || text_of(target).to_lowercase().contains(&needle))
                })
                .cloned()
                .collect::<Vec<_>>();
            (category.clone(), targets)
        })
        .filter(|(_, targets)| !targets.is_empty())
        .collect()
}

/// The filter needs the lesson id for the unseen check.
pub trait HasPonderId {
    fn ponder_id(&self) -> &str;
}

impl HasPonderId for String {
    fn ponder_id(&self) -> &str {
        self
    }
}
