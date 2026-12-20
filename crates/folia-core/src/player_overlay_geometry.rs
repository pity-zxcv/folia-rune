//! `playerOverlayGeometry`: clipping, merging, ordering and comparing public player obstacles.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

fn finite_number(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|number| number.is_finite())
}

fn integer_number_json(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn rect_json(left: f64, top: f64, width: f64, height: f64) -> Value {
    json!({
        "left": integer_number_json(left),
        "top": integer_number_json(top),
        "width": integer_number_json(width),
        "height": integer_number_json(height),
    })
}

fn rect_parts(rect: &Value) -> Option<(f64, f64, f64, f64)> {
    Some((
        finite_number(rect.get("left"))?,
        finite_number(rect.get("top"))?,
        finite_number(rect.get("width"))?,
        finite_number(rect.get("height"))?,
    ))
}

/// `clipPlayerLayoutRect`: intersection with the player viewport; null outside or non-finite.
pub fn clip_player_layout_rect(rect: &Value, bounds: &Value) -> Option<Value> {
    let (rect_left, rect_top, rect_width, rect_height) = rect_parts(rect)?;
    let bounds_left = finite_number(bounds.get("left")).unwrap_or(0.0);
    let bounds_top = finite_number(bounds.get("top")).unwrap_or(0.0);
    let bounds_width = finite_number(bounds.get("width")).unwrap_or(0.0);
    let bounds_height = finite_number(bounds.get("height")).unwrap_or(0.0);
    let left = bounds_left.max(rect_left);
    let top = bounds_top.max(rect_top);
    let right = (bounds_left + bounds_width).min(rect_left + rect_width);
    let bottom = (bounds_top + bounds_height).min(rect_top + rect_height);
    if right <= left || bottom <= top {
        return None;
    }
    Some(rect_json(left, top, right - left, bottom - top))
}

fn inset(value: Option<&Value>, limit: f64) -> f64 {
    finite_number(value).map(|value| value.max(0.0).min(limit)).unwrap_or(0.0)
}

/// `freezePlayerLayout`: same-key exiting instances reserve their union; public entries sort by key.
pub fn freeze_player_layout(bounds: &Value, obstacles: &[Value], insets: Option<&Value>) -> Value {
    let mut by_key: BTreeMap<String, Value> = BTreeMap::new();
    for obstacle in obstacles {
        let Some(key) = obstacle.get("key").and_then(Value::as_str) else { continue };
        let Some(rect) = obstacle.get("rect").and_then(|rect| clip_player_layout_rect(rect, bounds)) else { continue };
        let merged = if let Some(previous) = by_key.get(key) {
            let previous_rect = previous.get("rect").cloned().unwrap_or(Value::Null);
            let (pl, pt, pw, ph) = rect_parts(&previous_rect).unwrap_or((0.0, 0.0, 0.0, 0.0));
            let (rl, rt, rw, rh) = rect_parts(&rect).unwrap_or((0.0, 0.0, 0.0, 0.0));
            let left = pl.min(rl);
            let top = pt.min(rt);
            rect_json(left, top, (pl + pw).max(rl + rw) - left, (pt + ph).max(rt + rh) - top)
        } else {
            rect
        };
        by_key.insert(
            key.to_owned(),
            json!({
                "role": obstacle.get("role").cloned().unwrap_or(Value::Null),
                "kind": obstacle.get("kind").cloned().unwrap_or(Value::Null),
                "rect": merged,
            }),
        );
    }
    let bounds_left = finite_number(bounds.get("left")).unwrap_or(0.0);
    let bounds_top = finite_number(bounds.get("top")).unwrap_or(0.0);
    let bounds_width = finite_number(bounds.get("width")).unwrap_or(0.0);
    let bounds_height = finite_number(bounds.get("height")).unwrap_or(0.0);
    let top = inset(insets.and_then(|value| value.get("top")), bounds_height);
    let left = inset(insets.and_then(|value| value.get("left")), bounds_width);
    json!({
        "bounds": rect_json(bounds_left, bounds_top, bounds_width, bounds_height),
        "insets": {
            "top": integer_number_json(top),
            "left": integer_number_json(left),
            "right": integer_number_json(inset(insets.and_then(|value| value.get("right")), bounds_width - left)),
            "bottom": integer_number_json(inset(insets.and_then(|value| value.get("bottom")), bounds_height - top)),
        },
        "obstacles": by_key.into_values().collect::<Vec<_>>(),
    })
}

fn canonical_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().map(integer_number_json).unwrap_or(Value::Null),
        Value::Array(items) => Value::Array(items.iter().map(canonical_numbers).collect()),
        Value::Object(object) => Value::Object(object.iter().map(|(key, value)| (key.clone(), canonical_numbers(value))).collect::<Map<_, _>>()),
        _ => value.clone(),
    }
}

/// `samePlayerLayout`: exact structural/numeric equality, independent of object identity.
pub fn same_player_layout(left: Option<&Value>, right: Option<&Value>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => canonical_numbers(left) == canonical_numbers(right),
        _ => false,
    }
}
