use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::OnceLock;

pub const FOLIUM_SVG_NS: &str = "http://www.w3.org/2000/svg";

fn icon_names() -> &'static HashSet<String> {
    static NAMES: OnceLock<HashSet<String>> = OnceLock::new();
    NAMES.get_or_init(|| serde_json::from_str::<Vec<String>>(include_str!("folium-icon-names.json")).expect("icon names").into_iter().collect())
}

pub fn has_folium_icon(name: &str) -> bool {
    icon_names().contains(name)
}

fn positive(value: Option<&Value>, fallback: f64) -> f64 {
    value.and_then(Value::as_f64).filter(|value| value.is_finite() && *value > 0.0).unwrap_or(fallback)
}

fn js_number_string(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value >= i64::MIN as f64 && value <= i64::MAX as f64 {
        (value as i64).to_string()
    } else {
        value.to_string()
    }
}

/// Builds the SVG element data upstream draws into the DOM. DOM construction and asynchronous lucide module
/// loading are host boundaries; the produced attribute/node model is exact.
pub fn build_folium_icon_spec(name: &str, node: &Value, options: Option<&Value>) -> Result<Value, String> {
    let empty = json!({});
    let options = options.unwrap_or(&empty);
    let size = positive(options.get("size"), 24.0);
    let stroke_width = positive(options.get("strokeWidth"), 2.0);
    let color = options.get("color").and_then(Value::as_str).filter(|color| !color.is_empty()).unwrap_or("currentColor");
    let size_text = js_number_string(size);
    let attrs = json!({
        "xmlns":FOLIUM_SVG_NS,
        "width":size_text,
        "height":size_text,
        "viewBox":"0 0 24 24",
        "fill":"none",
        "stroke":color,
        "stroke-width":js_number_string(stroke_width),
        "stroke-linecap":"round",
        "stroke-linejoin":"round",
        "class":format!("lucide lucide-{name}"),
        "aria-hidden":"true",
    });
    let mut children = Vec::new();
    for child in node.as_array().ok_or_else(|| "icon node must be an array".to_owned())? {
        let pair = child.as_array().ok_or_else(|| "icon child must be a pair".to_owned())?;
        let tag = pair.first().and_then(Value::as_str).ok_or_else(|| "icon child tag must be a string".to_owned())?;
        let input_attrs = pair.get(1).and_then(Value::as_object).ok_or_else(|| "icon child attributes must be an object".to_owned())?;
        let mut child_attrs = Map::new();
        for (key, value) in input_attrs {
            if key == "key" { continue; }
            child_attrs.insert(key.clone(), json!(match value {
                Value::String(text) => text.clone(),
                Value::Null => "null".to_owned(),
                Value::Bool(value) => value.to_string(),
                Value::Number(value) => value.to_string(),
                Value::Array(_) | Value::Object(_) => "[object Object]".to_owned(),
            }));
        }
        children.push(json!({"tag":tag,"attrs":Value::Object(child_attrs)}));
    }
    Ok(json!({"attrs":attrs,"children":children}))
}

pub fn create_folium_icon_spec_with(
    name: &str,
    options: Option<&Value>,
    mut load_node: impl FnMut(&str) -> Option<Value>,
) -> Option<Value> {
    if !has_folium_icon(name) { return None; }
    load_node(name).and_then(|node| build_folium_icon_spec(name, &node, options).ok())
}
