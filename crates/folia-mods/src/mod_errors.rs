use serde_json::{Map, Value, json};

fn plain_code(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

/// `translateModError`: split `code:detail`, translate only namespace-safe plain codes.
pub fn translate_mod_error(
    mut translate: impl FnMut(&str, &Value) -> String,
    error: Option<&str>,
    fallback_code: &str,
    extra: Option<&Value>,
) -> String {
    let code = error.unwrap_or(fallback_code);
    let split = code.find(':');
    let head =
        split.filter(|split| *split > 0 && plain_code(&code[..*split])).map(|split| &code[..split]).unwrap_or(code);
    let detail = if head == code { code } else { code[split.map(|split| split + 1).unwrap_or(code.len())..].trim() };
    if !plain_code(head) {
        return code.to_owned();
    }
    let mut options = Map::new();
    options.insert("value".to_owned(), json!(detail));
    options.insert("defaultValue".to_owned(), json!(code));
    if let Some(Value::Object(extra)) = extra {
        for (key, value) in extra {
            options.insert(key.clone(), value.clone());
        }
    }
    translate(&format!("mods.errors.{head}"), &Value::Object(options))
}
