//! `resolvePonderAnchors.ts`: resolving declared anchors into viewport pixel rects. `read_rect` is
//! injected — upstream injects it for the same two reasons: node-testability, and the caller owning
//! the sampling moment (measure once on entry, never subscribe). Derived anchors may reference each
//! other; cycles throw upstream's exact error shape.

use std::collections::{BTreeMap, BTreeSet};

use crate::types::{AnchorEdgeX, AnchorEdgeY, PonderAnchorPoint, PonderAnchorSource, PonderRect, PonderRelativeRect, PonderViewportRect};

/// Viewport-proportioned rect → px rect. `aspect` locks the shape: height derives from width.
pub fn viewport_rect_to_px(rect: &PonderViewportRect, viewport: (f64, f64)) -> PonderRect {
    let width = rect.width * viewport.0;
    let height = rect.aspect.map_or(rect.height * viewport.1, |aspect| width * aspect);
    let anchored_left = rect.left * viewport.0;
    let anchored_top = rect.top * viewport.1;

    let left = match rect.anchor_x {
        Some(AnchorEdgeX::Center) => anchored_left - width / 2.0,
        Some(AnchorEdgeX::Right) => anchored_left - width,
        _ => anchored_left,
    };
    let top = match rect.anchor_y {
        Some(AnchorEdgeY::Center) => anchored_top - height / 2.0,
        Some(AnchorEdgeY::Bottom) => anchored_top - height,
        _ => anchored_top,
    };

    PonderRect { left, top, width, height, radius: None }
}

/// Relative rect → px rect: horizontal constraints come from two of left/right/width, vertical from
/// two of top/bottom/height; square derives height from width, aspect multiplies it — one-to-one with
/// CSS inset / aspect-square / aspect-ratio, as upstream documents.
pub fn relative_rect_to_px(base: &PonderRect, rect: &PonderRelativeRect) -> PonderRect {
    let width = rect.width.map_or_else(
        || base.width * (1.0 - rect.left.unwrap_or(0.0) - rect.right.unwrap_or(0.0)),
        |width| base.width * width,
    );
    let height = if rect.square == Some(true) {
        width
    } else if let Some(aspect) = rect.aspect {
        width * aspect
    } else {
        rect.height.map_or_else(
            || base.height * (1.0 - rect.top.unwrap_or(0.0) - rect.bottom.unwrap_or(0.0)),
            |height| base.height * height,
        )
    };
    let left = rect.left.map_or_else(
        || base.left + base.width * (1.0 - rect.right.unwrap_or(0.0)) - width,
        |left| base.left + base.width * left,
    );
    let top = rect.top.map_or_else(
        || base.top + base.height * (1.0 - rect.bottom.unwrap_or(0.0)) - height,
        |top| base.top + base.height * top,
    );
    PonderRect { left, top, width, height, radius: None }
}

/// Anchor point → viewport px. Where cursor landings and caption挂点 resolve.
pub fn anchor_point_to_px(point: &PonderAnchorPoint, rects: &BTreeMap<String, PonderRect>) -> Option<(f64, f64)> {
    let rect = rects.get(&point.anchor)?;
    Some((
        rect.left + rect.width * point.x.unwrap_or(0.5) + point.offset.map_or(0.0, |offset| offset.x),
        rect.top + rect.height * point.y.unwrap_or(0.5) + point.offset.map_or(0.0, |offset| offset.y),
    ))
}

/// Resolves a whole anchor set. A dom anchor that measures to nothing falls back to its declared
/// fallback rect, or is omitted entirely — a missing frame beats a wrongly placed one. Cycles in
/// derived anchors error with upstream's exact message shape.
pub fn resolve_ponder_anchors(
    anchors: &BTreeMap<String, PonderAnchorSource>,
    read_rect: &dyn Fn(&str) -> Option<PonderRect>,
    viewport: (f64, f64),
) -> Result<BTreeMap<String, PonderRect>, String> {
    let mut resolved: BTreeMap<String, PonderRect> = BTreeMap::new();
    let mut visiting: Vec<String> = Vec::new();

    fn resolve_one(
        name: &str,
        anchors: &BTreeMap<String, PonderAnchorSource>,
        read_rect: &dyn Fn(&str) -> Option<PonderRect>,
        viewport: (f64, f64),
        resolved: &mut BTreeMap<String, PonderRect>,
        visiting: &mut Vec<String>,
    ) -> Result<Option<PonderRect>, String> {
        if let Some(rect) = resolved.get(name) {
            return Ok(Some(rect.clone()));
        }
        if visiting.iter().any(|entry| entry == name) {
            let mut chain = visiting.clone();
            chain.push(name.to_owned());
            return Err(format!("[ponder] derived 锚点成环：{}", chain.join(" -> ")));
        }
        let Some(source) = anchors.get(name) else {
            return Ok(None);
        };
        visiting.push(name.to_owned());
        let mut rect: Option<PonderRect> = None;
        match source {
            PonderAnchorSource::Dom { selector, fallback, .. } => {
                rect = read_rect(selector).or_else(|| fallback.as_ref().map(|fallback| viewport_rect_to_px(fallback, viewport)));
            }
            PonderAnchorSource::Synthetic { rect: viewport_rect, .. } => {
                rect = Some(viewport_rect_to_px(viewport_rect, viewport));
            }
            PonderAnchorSource::Relative { from, rect: relative, .. } => {
                if let Some(base) = resolve_one(from, anchors, read_rect, viewport, resolved, visiting)? {
                    rect = Some(relative_rect_to_px(&base, relative));
                }
            }
            PonderAnchorSource::Derived { from, expand, at, size, .. } => {
                if let Some(base) = resolve_one(from, anchors, read_rect, viewport, resolved, visiting)? {
                    if let (Some(at), Some(size)) = (at, size) {
                        let mut scope = resolved.clone();
                        scope.insert((*from).to_owned(), base.clone());
                        rect = anchor_point_to_px(at, &scope).map(|(x, y)| PonderRect {
                            left: x - size.width / 2.0,
                            top: y - size.height / 2.0,
                            width: size.width,
                            height: size.height,
                            radius: None,
                        });
                    } else {
                        let expand = expand.unwrap_or_default();
                        rect = Some(PonderRect {
                            left: base.left - expand.left,
                            top: base.top - expand.top,
                            width: base.width + expand.left + expand.right,
                            height: base.height + expand.top + expand.bottom,
                            // An expanded frame keeps its source's corners: the rail grows out of the
                            // button, the shape is the same origin.
                            radius: base.radius.clone(),
                        });
                    }
                }
            }
        }
        visiting.pop();
        if let Some(rect) = &rect {
            // A declared radius beats a measured one: synthetic anchors have nothing to measure, a
            // capsule must say it is one.
            let final_rect = match source.common().radius.clone() {
                Some(radius) => {
                    let mut with_radius = rect.clone();
                    with_radius.radius = Some(radius);
                    with_radius
                }
                None => rect.clone(),
            };
            resolved.insert(name.to_owned(), final_rect);
        }
        Ok(rect)
    }

    let names: Vec<String> = anchors.keys().cloned().collect();
    for name in &names {
        resolve_one(name, anchors, read_rect, viewport, &mut resolved, &mut visiting)?;
    }
    let _ = BTreeSet::<String>::new();
    Ok(resolved)
}
