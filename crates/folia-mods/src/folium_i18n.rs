use serde_json::{Map, Value};

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key.chars().next().is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && key.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
}

fn check_params(params: Option<&Value>, member: &str) -> Result<Option<Value>, String> {
    let Some(params) = params else { return Ok(None) };
    if params.is_null() || params.is_array() || !params.is_object() {
        return Err(format!("i18n.{member}: params must be an object of strings and numbers"));
    }
    let mut clean = Map::new();
    for (key, value) in params.as_object().map(|object| object.iter()).into_iter().flatten() {
        if value.is_string() || value.is_number() {
            clean.insert(key.clone(), value.clone());
        }
    }
    Ok(Some(Value::Object(clean)))
}

/// `folium.i18n.text` validation and parameter filtering.
pub fn folium_i18n_text(
    translate: impl FnOnce(&str, Option<&Value>) -> String,
    key: &Value,
    params: Option<&Value>,
) -> Result<String, String> {
    let Some(key) = key.as_str().filter(|key| valid_key(key)) else {
        return Err("i18n.text requires a key of letters, digits, _, . and -".to_owned());
    };
    let params = check_params(params, "text")?;
    Ok(translate(key, params.as_ref()))
}

/// `folium.i18n.key` validation and parameter filtering.
pub fn folium_i18n_key(key: &Value, params: Option<&Value>) -> Result<Value, String> {
    let Some(key_text) = key.as_str().filter(|key| valid_key(key)) else {
        return Err("i18n.key requires a key of letters, digits, _, . and -".to_owned());
    };
    if params.is_some_and(|params| params.is_null() || params.is_array() || !params.is_object()) {
        return Err("i18n.key: params must be an object of strings and numbers".to_owned());
    }
    let clean = check_params(params, "key")?;
    let mut out = Map::new();
    out.insert("i18nKey".to_owned(), Value::String(key_text.to_owned()));
    if let Some(clean) = clean {
        out.insert("params".to_owned(), clean);
    }
    Ok(Value::Object(out))
}
