// Source enablement aggregation and default resolved ids for Folium source mods.

use crate::discovery::ModTier;
use crate::manifest::Manifest;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceMode {
    Active,
    Matching,
    Off,
}

/// Upstream: 'active' when one source is enabled; 'matching' when none is but
/// one is used for matching; else 'off'.
pub fn source_mode_of(states: &[&str]) -> SourceMode {
    if states.contains(&"enabled") {
        SourceMode::Active
    } else if states.contains(&"matching") {
        SourceMode::Matching
    } else {
        SourceMode::Off
    }
}

/// The no-takeover resolved source id. Built-in copies claim the short ids in
/// the trusted table; every other source is namespaced by its mod.
pub fn default_source_host_id(tier: ModTier, manifest: &Manifest, local_id: &str) -> String {
    if tier == ModTier::Builtin
        && crate::builtin_source_row(&manifest.id).is_some_and(|row| row.sources.contains(&local_id))
    {
        local_id.to_owned()
    } else {
        manifest.full_source_id(local_id)
    }
}

/// The persisted state of one source after the manifest's offByDefault seed.
pub fn source_state_or_default<'a>(stored: Option<&'a str>, off_by_default: bool) -> &'a str {
    stored.unwrap_or(if off_by_default { "disabled" } else { "enabled" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_mode_uses_the_first_matching_upstream_rank() {
        assert_eq!(source_mode_of(&["disabled", "enabled", "matching"]), SourceMode::Active);
        assert_eq!(source_mode_of(&["disabled", "matching"]), SourceMode::Matching);
        assert_eq!(source_mode_of(&["disabled"]), SourceMode::Off);
        assert_eq!(source_mode_of(&[]), SourceMode::Off);
    }
}
