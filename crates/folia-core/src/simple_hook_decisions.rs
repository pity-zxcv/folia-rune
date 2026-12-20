//! Small host-independent decisions of simple upstream React hooks.

use serde_json::Value;

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// `useWindowButtonsAtTopLeft` with window/Electron presence and native traffic-light state injected.
pub fn window_buttons_at_top_left(
    has_window: bool,
    has_electron: bool,
    titlebar_side: &str,
    native_traffic_lights: bool,
) -> bool {
    has_window && has_electron && (titlebar_side == "left" || native_traffic_lights)
}

/// The boolean result of `useUpdateIndicator` for one update-status snapshot.
pub fn update_indicator_visible(update_status: Option<&Value>) -> bool {
    truthy(update_status.and_then(|status| status.get("updateCheckEnabled")))
        && truthy(update_status.and_then(|status| status.get("availableVersion")))
        && !truthy(update_status.and_then(|status| status.get("updateSeen")))
}
