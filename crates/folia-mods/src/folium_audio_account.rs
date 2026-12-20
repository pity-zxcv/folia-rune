use serde_json::{Map, Value, json};

/// Folium audio normalization: live analyser 0..255 becomes 0..1, already-normalized 0..1 stays.
pub fn normalize_folium_audio_value(value: Option<&Value>) -> f64 {
    let Some(value) = value.and_then(Value::as_f64) else { return 0.0 };
    if !value.is_finite() || value <= 0.0 {
        return 0.0;
    }
    if value > 1.0 { (value / 255.0).min(1.0) } else { value }
}

pub fn folium_audio_power(source: &Value) -> f64 {
    normalize_folium_audio_value(source.get("audioPower"))
}

pub fn folium_audio_bands(source: &Value) -> Value {
    let bands = source.get("audioBands").and_then(Value::as_object);
    let mut out = Map::new();
    for key in ["bass", "lowMid", "mid", "vocal", "treble"] {
        out.insert(key.to_owned(), json!(normalize_folium_audio_value(bands.and_then(|bands| bands.get(key)))));
    }
    Value::Object(out)
}

pub fn folium_audio_spectrum(source: &Value) -> Value {
    source
        .get("audioBands")
        .and_then(Value::as_object)
        .and_then(|bands| bands.get("spectrum"))
        .and_then(Value::as_array)
        .filter(|spectrum| !spectrum.is_empty())
        .map(|spectrum| json!(spectrum))
        .unwrap_or(Value::Null)
}

/// Read the installed account source; `None` models the export window / no installed source.
pub fn read_folium_account_state(
    source: Option<&dyn Fn(Option<&str>) -> Option<Value>>,
    provider_id: Option<&str>,
) -> Option<Value> {
    source.and_then(|source| source(provider_id))
}

/// `folium.account.getState` context gate and provider-id type check.
pub fn folium_account_get_state(
    context: &str,
    source: Option<&dyn Fn(Option<&str>) -> Option<Value>>,
    provider_id: Option<&Value>,
) -> Result<Option<Value>, String> {
    if context != "main" || source.is_none() {
        return Err(format!("account-unavailable-in-{context}-context"));
    }
    if provider_id.is_some_and(|provider_id| !provider_id.is_string()) {
        return Ok(None);
    }
    Ok(read_folium_account_state(source, provider_id.and_then(Value::as_str)))
}
