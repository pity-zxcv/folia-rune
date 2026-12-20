use serde_json::{Map, Value, json};

fn pct(value: f64) -> String {
    format!("{}%", value * 100.0)
}

fn insert_number_percent(out: &mut Map<String, Value>, key: &str, rect: &Value) {
    if let Some(value) = rect.get(key).and_then(Value::as_f64) {
        out.insert(key.to_owned(), json!(pct(value)));
    }
}

/// Relative rectangle -> CSS positioning object, exactly `relativeRectStyle.ts`.
pub fn relative_rect_style(rect: &Value) -> Value {
    let mut out = Map::new();
    out.insert("position".to_owned(), json!("absolute"));
    insert_number_percent(&mut out, "left", rect);
    insert_number_percent(&mut out, "right", rect);
    insert_number_percent(&mut out, "top", rect);
    insert_number_percent(&mut out, "bottom", rect);
    insert_number_percent(&mut out, "width", rect);
    if rect.get("square") == Some(&Value::Bool(true)) {
        out.insert("aspectRatio".to_owned(), json!("1 / 1"));
    } else if let Some(aspect) = rect.get("aspect").and_then(Value::as_f64) {
        out.insert("aspectRatio".to_owned(), json!(format!("1 / {aspect}")));
    } else {
        insert_number_percent(&mut out, "height", rect);
    }
    Value::Object(out)
}
