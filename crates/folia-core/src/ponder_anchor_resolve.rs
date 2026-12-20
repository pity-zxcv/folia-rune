// Resolve declared Ponder anchors into viewport pixel rectangles.

use crate::{PonderRect, PonderViewport};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderViewportRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub aspect: Option<f64>,
    pub anchor_x: Option<String>,
    pub anchor_y: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderRelativeRect {
    pub left: Option<f64>,
    pub right: Option<f64>,
    pub top: Option<f64>,
    pub bottom: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub square: Option<bool>,
    pub aspect: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PonderAnchorPoint {
    pub anchor: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub offset: Option<PonderAnchorOffset>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PonderAnchorOffset {
    pub x: Option<f64>,
    pub y: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PonderSize {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PonderExpand {
    pub left: Option<f64>,
    pub right: Option<f64>,
    pub top: Option<f64>,
    pub bottom: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PonderAnchorSource {
    Dom {
        selector: String,
        fallback: Option<PonderViewportRect>,
        radius: Option<String>,
    },
    Synthetic {
        rect: PonderViewportRect,
        radius: Option<String>,
    },
    Relative {
        from: String,
        rect: PonderRelativeRect,
        radius: Option<String>,
    },
    Derived {
        from: String,
        expand: Option<PonderExpand>,
        at: Option<PonderAnchorPoint>,
        size: Option<PonderSize>,
        radius: Option<String>,
    },
}

pub fn viewport_rect_to_px(rect: &PonderViewportRect, viewport: PonderViewport) -> PonderRect {
    let width = rect.width * viewport.width;
    let height = rect.aspect.map(|aspect| width * aspect).unwrap_or(rect.height * viewport.height);
    let anchored_left = rect.left * viewport.width;
    let anchored_top = rect.top * viewport.height;
    let left = match rect.anchor_x.as_deref() {
        Some("center") => anchored_left - width / 2.0,
        Some("right") => anchored_left - width,
        _ => anchored_left,
    };
    let top = match rect.anchor_y.as_deref() {
        Some("center") => anchored_top - height / 2.0,
        Some("bottom") => anchored_top - height,
        _ => anchored_top,
    };
    PonderRect { left, top, width, height, radius: None }
}

pub fn relative_rect_to_px(base: &PonderRect, rect: &PonderRelativeRect) -> PonderRect {
    let width = rect
        .width
        .map(|width| base.width * width)
        .unwrap_or_else(|| base.width * (1.0 - rect.left.unwrap_or(0.0) - rect.right.unwrap_or(0.0)));
    let height = if rect.square == Some(true) {
        width
    } else if let Some(aspect) = rect.aspect {
        width * aspect
    } else if let Some(height) = rect.height {
        base.height * height
    } else {
        base.height * (1.0 - rect.top.unwrap_or(0.0) - rect.bottom.unwrap_or(0.0))
    };
    let left = rect
        .left
        .map(|left| base.left + base.width * left)
        .unwrap_or_else(|| base.left + base.width * (1.0 - rect.right.unwrap_or(0.0)) - width);
    let top = rect
        .top
        .map(|top| base.top + base.height * top)
        .unwrap_or_else(|| base.top + base.height * (1.0 - rect.bottom.unwrap_or(0.0)) - height);
    PonderRect { left, top, width, height, radius: None }
}

pub fn anchor_point_to_px(point: &PonderAnchorPoint, rects: &BTreeMap<String, PonderRect>) -> Option<(f64, f64)> {
    let rect = rects.get(&point.anchor)?;
    Some((
        rect.left
            + rect.width * point.x.unwrap_or(0.5)
            + point.offset.as_ref().and_then(|offset| offset.x).unwrap_or(0.0),
        rect.top
            + rect.height * point.y.unwrap_or(0.5)
            + point.offset.as_ref().and_then(|offset| offset.y).unwrap_or(0.0),
    ))
}

fn resolve_one(
    name: &str,
    anchors: &BTreeMap<String, PonderAnchorSource>,
    resolved: &mut BTreeMap<String, PonderRect>,
    visiting: &mut Vec<String>,
    read_rect: &dyn Fn(&str) -> Option<PonderRect>,
    viewport: PonderViewport,
) -> Result<Option<PonderRect>, String> {
    if let Some(rect) = resolved.get(name) {
        return Ok(Some(rect.clone()));
    }
    if visiting.iter().any(|item| item == name) {
        let chain = visiting.iter().cloned().chain(std::iter::once(name.to_owned())).collect::<Vec<_>>().join(" -> ");
        return Err(format!("[ponder] derived 锚点成环：{chain}"));
    }
    let Some(source) = anchors.get(name).cloned() else { return Ok(None) };
    visiting.push(name.to_owned());
    let mut rect = None;
    match &source {
        PonderAnchorSource::Dom { selector, fallback, .. } => {
            rect = read_rect(selector)
                .or_else(|| fallback.as_ref().map(|fallback| viewport_rect_to_px(fallback, viewport)));
        }
        PonderAnchorSource::Synthetic { rect: synthetic, .. } => {
            rect = Some(viewport_rect_to_px(synthetic, viewport));
        }
        PonderAnchorSource::Relative { from, rect: relative, .. } => {
            if let Some(base) = resolve_one(from, anchors, resolved, visiting, read_rect, viewport)? {
                rect = Some(relative_rect_to_px(&base, relative));
            }
        }
        PonderAnchorSource::Derived { from, expand, at, size, .. } => {
            if let Some(base) = resolve_one(from, anchors, resolved, visiting, read_rect, viewport)? {
                if let (Some(at), Some(size)) = (at, size) {
                    let mut scope = resolved.clone();
                    scope.insert(from.clone(), base.clone());
                    rect = anchor_point_to_px(at, &scope).map(|(x, y)| PonderRect {
                        left: x - size.width / 2.0,
                        top: y - size.height / 2.0,
                        width: size.width,
                        height: size.height,
                        radius: None,
                    });
                } else {
                    let expand =
                        expand.clone().unwrap_or(PonderExpand { left: None, right: None, top: None, bottom: None });
                    let left = expand.left.unwrap_or(0.0);
                    let right = expand.right.unwrap_or(0.0);
                    let top = expand.top.unwrap_or(0.0);
                    let bottom = expand.bottom.unwrap_or(0.0);
                    rect = Some(PonderRect {
                        left: base.left - left,
                        top: base.top - top,
                        width: base.width + left + right,
                        height: base.height + top + bottom,
                        radius: base.radius.clone(),
                    });
                }
            }
        }
    }
    visiting.pop();
    if let Some(mut found) = rect.clone() {
        let declared_radius = match &source {
            PonderAnchorSource::Dom { radius, .. }
            | PonderAnchorSource::Synthetic { radius, .. }
            | PonderAnchorSource::Relative { radius, .. }
            | PonderAnchorSource::Derived { radius, .. } => radius.clone(),
        };
        if let Some(radius) = declared_radius {
            found.radius = Some(radius);
        }
        resolved.insert(name.to_owned(), found);
    }
    Ok(rect)
}

pub fn resolve_ponder_anchors(
    anchors: &BTreeMap<String, PonderAnchorSource>,
    read_rect: impl Fn(&str) -> Option<PonderRect>,
    viewport: PonderViewport,
) -> Result<BTreeMap<String, PonderRect>, String> {
    let mut resolved = BTreeMap::new();
    let mut visiting = Vec::new();
    for name in anchors.keys() {
        resolve_one(name, anchors, &mut resolved, &mut visiting, &read_rect, viewport)?;
    }
    Ok(resolved)
}
