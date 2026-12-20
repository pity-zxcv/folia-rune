// Resolve the Ponder page target for the current app view.

pub const PAGE_SCOPE_TARGETS: [&str; 8] = [
    "grid-page",
    "grid-view-page",
    "local-grid-map-page",
    "player-page",
    "lattice-page",
    "help-page",
    "settings-page",
    "bravais-wall",
];

fn page_target_by_view(view: &str) -> Option<&'static str> {
    match view {
        "home" => Some("grid-page"),
        "player" => Some("player-page"),
        "lattice" => Some("lattice-page"),
        _ => None,
    }
}

/// A rendered page scope wins only when it is a known target; `none` explicitly opts out.
pub fn resolve_page_ponder_target(view: &str, visible_scope_target_id: Option<&str>) -> Option<String> {
    if visible_scope_target_id == Some("none") {
        return None;
    }
    if let Some(target) = visible_scope_target_id {
        if !target.is_empty() && PAGE_SCOPE_TARGETS.contains(&target) {
            return Some(target.to_owned());
        }
    }
    page_target_by_view(view).map(str::to_owned)
}
