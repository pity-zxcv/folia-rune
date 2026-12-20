// Policy gate for offering the press-G Ponder hint.

use std::collections::HashSet;

#[allow(clippy::too_many_arguments)]
pub fn should_offer_ponder_hint(
    visibility: &str,
    target_id: &str,
    seen_ids: &HashSet<String>,
    has_blocking_window: bool,
    is_inside_blocking_window: bool,
    supports_fine_pointer: bool,
) -> bool {
    if visibility == "off" || !supports_fine_pointer {
        return false;
    }
    if has_blocking_window && !is_inside_blocking_window {
        return false;
    }
    if visibility == "unseen" && seen_ids.contains(target_id) {
        return false;
    }
    true
}
