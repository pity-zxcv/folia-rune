use serde_json::{Map, Value};

pub const MAX_DEPTH: usize = 64;

fn credential_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("cookie")
        || lower.contains("token")
        || lower.contains("password")
        || lower.contains("passwd")
        || lower.contains("secret")
        || lower.contains("csrf")
        || lower.contains("credential")
}

fn strip(value: &Value, depth: usize, platform_fields: &[String]) -> Option<Value> {
    match value {
        Value::Null | Value::Bool(_) | Value::String(_) => Some(value.clone()),
        Value::Number(number) => number.as_f64().filter(|n| n.is_finite()).map(|_| value.clone()),
        Value::Array(items) => {
            if depth >= MAX_DEPTH {
                return None;
            }
            Some(Value::Array(
                items.iter().map(|item| strip(item, depth + 1, platform_fields).unwrap_or(Value::Null)).collect(),
            ))
        }
        Value::Object(object) => {
            if depth >= MAX_DEPTH {
                return None;
            }
            let mut result = Map::new();
            for (key, field) in object {
                if credential_name(key) || platform_fields.iter().any(|name| name == &key.to_ascii_lowercase()) {
                    continue;
                }
                if let Some(kept) = strip(field, depth + 1, platform_fields) {
                    result.insert(key.clone(), kept);
                }
            }
            Some(Value::Object(result))
        }
    }
}

pub fn without_credentials(answer: &Value, platform_fields: &[&str]) -> Value {
    let platform_fields: Vec<String> = platform_fields.iter().map(|name| name.to_ascii_lowercase()).collect();
    strip(answer, 0, &platform_fields).unwrap_or(Value::Null)
}
