use serde_json::{Map, Value};

pub fn draft_of(items: &[Value], default_values: bool) -> Value {
    let mut object = Map::new();
    for item in items {
        let Some(key) = item.get("key").and_then(Value::as_str) else { continue };
        let field = if default_values { "defaultValue" } else { "value" };
        if let Some(value) = item.get(field) {
            object.insert(key.to_owned(), value.clone());
        }
    }
    Value::Object(object)
}

pub fn snap_ratio(item: &Value, value: f64) -> f64 {
    let min = item.get("min").and_then(Value::as_f64).unwrap_or(f64::NEG_INFINITY);
    let max = item.get("max").and_then(Value::as_f64).unwrap_or(f64::INFINITY);
    let in_range = max.min(min.max(value));
    let default = item.get("defaultValue").and_then(Value::as_f64).unwrap_or(0.0);
    if let Some(snap_within) = item.get("snapWithin").and_then(Value::as_f64) {
        if (in_range - default).abs() <= snap_within {
            return default;
        }
    }
    in_range
}

fn is_value_of(item: &Value, value: &Value) -> bool {
    if item.get("kind").and_then(Value::as_str) == Some("choice") {
        value.as_str().is_some_and(|value| {
            item.get("options").and_then(Value::as_array).is_some_and(|options| {
                options.iter().any(|option| option.get("value").and_then(Value::as_str) == Some(value))
            })
        })
    } else {
        value.as_f64().is_some_and(|number| {
            number.is_finite()
                && number >= item.get("min").and_then(Value::as_f64).unwrap_or(f64::NEG_INFINITY)
                && number <= item.get("max").and_then(Value::as_f64).unwrap_or(f64::INFINITY)
        })
    }
}

pub fn changes_of(items: &[Value], draft: &Value) -> Value {
    let mut result = Map::new();
    let Some(draft_object) = draft.as_object() else { return Value::Object(result) };
    for item in items {
        let Some(key) = item.get("key").and_then(Value::as_str) else { continue };
        let Some(value) = draft_object.get(key) else { continue };
        if value == item.get("value").unwrap_or(&Value::Null) || !is_value_of(item, value) {
            continue;
        }
        result.insert(key.to_owned(), value.clone());
    }
    Value::Object(result)
}

pub fn ratio_side(item: &Value, value: f64) -> &'static str {
    let default = item.get("defaultValue").and_then(Value::as_f64).unwrap_or(0.0);
    if value < default {
        "less"
    } else if value > default {
        "more"
    } else {
        "default"
    }
}
