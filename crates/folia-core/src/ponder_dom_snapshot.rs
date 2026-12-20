// Refresh retained DOM rectangles used by Ponder scenes.

use crate::{PonderAnchorSource, PonderRect};
use std::collections::{BTreeMap, HashSet};

pub type PonderDomRectSnapshot = BTreeMap<String, PonderRect>;

/// Refresh every measurable DOM selector once, retaining prior rectangles for missing elements.
pub fn refresh_ponder_dom_rect_snapshot(
    scenes: &[BTreeMap<String, PonderAnchorSource>],
    read_rect: impl Fn(&str) -> Option<PonderRect>,
    previous: &PonderDomRectSnapshot,
) -> PonderDomRectSnapshot {
    let mut next = previous.clone();
    let mut visited = HashSet::new();
    for scene in scenes {
        for source in scene.values() {
            let PonderAnchorSource::Dom { selector, .. } = source else { continue };
            if !visited.insert(selector.clone()) {
                continue;
            }
            if let Some(rect) = read_rect(selector) {
                next.insert(selector.clone(), rect);
            }
        }
    }
    next
}
