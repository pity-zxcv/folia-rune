//! Port of the seam filter's matching semantics (`useBravaisSeamFilter` +
//! the core session query it writes). The filter narrows the current wall —
//! no requests, no navigation: upstream writes the layer's session query and
//! the layer re-items itself; the port's funnel is the wall's item list, so
//! filtering there is the same narrowing. Matching is upstream's library
//! query rule: case-insensitive substring over the title and the artist line
//! (the card subtitle carries artist/secondary text in both layers).

/// Whether one wall item survives the query. Empty queries match everything —
/// upstream treats an empty query as "no filter" (the wall leaves finite mode).
pub fn seam_filter_matches(query: &str, title: &str, subtitle: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    title.to_lowercase().contains(&needle) || subtitle.to_lowercase().contains(&needle)
}

/// The key semantics inside the filter input (`BravaisSeamFilterField`'s
/// onKeyDown): what a keypress should do. IME composition, Alt/Ctrl/Meta pass
/// through untouched upstream — the caller never consults this table then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKeyOutcome {
    /// Escape with a query: clear it, keep editing (focus stays).
    ClearQuery,
    /// Escape without a query: end input — focus leaves for the wall.
    EndEditing,
    /// ↓ or Enter: hand keyboard focus to the wall's first rank, query kept.
    HandToWall,
    /// Anything else: the input's own business (typing, cursor motion).
    PassThrough,
}

/// Upstream's exact branch order: Escape first, then ↓/Enter, and the query
/// decides which Escape outcome applies.
pub fn filter_key_outcome(key: &rune::Key, has_query: bool) -> FilterKeyOutcome {
    if *key == rune::Key::Escape {
        return if has_query { FilterKeyOutcome::ClearQuery } else { FilterKeyOutcome::EndEditing };
    }
    if *key == rune::Key::Down || *key == rune::Key::Enter {
        return FilterKeyOutcome::HandToWall;
    }
    FilterKeyOutcome::PassThrough
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_query_matches_everything() {
        assert!(seam_filter_matches("", "anything", ""));
        assert!(seam_filter_matches("   ", "anything", ""));
    }

    #[test]
    fn matching_is_case_insensitive_over_title_and_subtitle() {
        assert!(seam_filter_matches("Midnight", "midnight city", ""));
        assert!(!seam_filter_matches("zzz", "midnight city", "m83"));
        assert!(seam_filter_matches("M83", "midnight city", "m83"));
    }

    #[test]
    fn escape_clears_then_ends() {
        assert_eq!(filter_key_outcome(&rune::Key::Escape, true), FilterKeyOutcome::ClearQuery);
        assert_eq!(filter_key_outcome(&rune::Key::Escape, false), FilterKeyOutcome::EndEditing);
    }

    #[test]
    fn down_and_enter_hand_to_wall() {
        assert_eq!(filter_key_outcome(&rune::Key::Down, true), FilterKeyOutcome::HandToWall);
        assert_eq!(filter_key_outcome(&rune::Key::Enter, false), FilterKeyOutcome::HandToWall);
        assert_eq!(filter_key_outcome(&rune::Key::Up, false), FilterKeyOutcome::PassThrough);
    }
}
