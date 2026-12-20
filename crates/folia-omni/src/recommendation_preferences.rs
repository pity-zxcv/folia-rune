use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const RECOMMENDATION_PREFERENCE_ENTRIES: [&str; 3] = ["explore", "personal-fm", "daily"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationPreferenceLabel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_key: Option<String>,
    pub label_fallback: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecommendationPreferenceOption {
    pub value: String,
    pub label: RecommendationPreferenceLabel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RecommendationPreferenceItem {
    Choice {
        key: String,
        label: RecommendationPreferenceLabel,
        options: Vec<RecommendationPreferenceOption>,
        value: String,
        #[serde(rename = "defaultValue")]
        default_value: String,
    },
    Ratio {
        key: String,
        label: RecommendationPreferenceLabel,
        min: f64,
        max: f64,
        #[serde(rename = "defaultValue")]
        default_value: f64,
        #[serde(rename = "snapWithin", default, skip_serializing_if = "Option::is_none")]
        snap_within: Option<f64>,
        value: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecommendationPreferences {
    pub items: Vec<RecommendationPreferenceItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<RecommendationPreferenceLabel>,
}

fn label_of(value: Option<&Value>) -> Option<RecommendationPreferenceLabel> {
    let object = value?.as_object()?;
    let fallback = object.get("labelFallback")?.as_str()?.to_owned();
    let label_key = object.get("labelKey").and_then(Value::as_str).filter(|key| !key.is_empty()).map(str::to_owned);
    Some(RecommendationPreferenceLabel { label_key, label_fallback: fallback })
}

fn finite(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|number| number.is_finite())
}

fn valid_option_text<'a>(value: Option<&'a Value>, options: &[RecommendationPreferenceOption]) -> Option<&'a str> {
    let text = value?.as_str()?;
    options.iter().any(|option| option.value == text).then_some(text)
}

fn choice_of(
    raw: &serde_json::Map<String, Value>,
    key: &str,
    label: RecommendationPreferenceLabel,
) -> Option<RecommendationPreferenceItem> {
    let raw_options = raw.get("options")?.as_array()?;
    let mut options = Vec::new();
    for option in raw_options {
        let Some(option_object) = option.as_object() else { continue };
        let Some(value) = option_object.get("value").and_then(Value::as_str) else { continue };
        let Some(option_label) = label_of(option_object.get("label")) else { continue };
        if options.iter().any(|kept: &RecommendationPreferenceOption| kept.value == value) {
            continue;
        }
        options.push(RecommendationPreferenceOption { value: value.to_owned(), label: option_label });
    }
    if options.len() < 2 {
        return None;
    }
    let default_value = valid_option_text(raw.get("defaultValue"), &options)?;
    let value = valid_option_text(raw.get("value"), &options).unwrap_or(default_value);
    Some(RecommendationPreferenceItem::Choice {
        key: key.to_owned(),
        label,
        options,
        value: value.to_owned(),
        default_value: default_value.to_owned(),
    })
}

fn ratio_of(
    raw: &serde_json::Map<String, Value>,
    key: &str,
    label: RecommendationPreferenceLabel,
) -> Option<RecommendationPreferenceItem> {
    let low = finite(raw.get("min"))?;
    let high = finite(raw.get("max"))?;
    let middle = finite(raw.get("defaultValue"))?;
    if !(low < high) || middle < low || middle > high {
        return None;
    }
    let value = finite(raw.get("value")).map_or(middle, |value| value.clamp(low, high));
    let snap_within = finite(raw.get("snapWithin")).filter(|snap| *snap > 0.0);
    Some(RecommendationPreferenceItem::Ratio {
        key: key.to_owned(),
        label,
        min: low,
        max: high,
        default_value: middle,
        snap_within,
        value,
    })
}

/// Keeps recognized complete items once, drops unknown/malformed rows, and clamps ratio values.
pub fn normalize_recommendation_preferences(answer: &Value) -> RecommendationPreferences {
    let mut items = Vec::new();
    let raw_items = answer.as_object().and_then(|object| object.get("items")).and_then(Value::as_array);
    if let Some(raw_items) = raw_items {
        for raw in raw_items {
            let Some(object) = raw.as_object() else { continue };
            let Some(key) = object.get("key").and_then(Value::as_str).filter(|key| !key.is_empty()) else { continue };
            if items.iter().any(|item: &RecommendationPreferenceItem| match item {
                RecommendationPreferenceItem::Choice { key: kept, .. } => kept == key,
                RecommendationPreferenceItem::Ratio { key: kept, .. } => kept == key,
            }) {
                continue;
            }
            let Some(label) = label_of(object.get("label")) else { continue };
            let item = match object.get("kind").and_then(Value::as_str) {
                Some("choice") => choice_of(object, key, label),
                Some("ratio") => ratio_of(object, key, label),
                _ => None,
            };
            if let Some(item) = item {
                items.push(item);
            }
        }
    }
    let note = answer.as_object().and_then(|object| label_of(object.get("note")));
    RecommendationPreferences { items, note }
}

pub fn read_recommendation_preference_entries(declared: &Value) -> Vec<&'static str> {
    let list = declared.as_array().cloned().unwrap_or_default();
    RECOMMENDATION_PREFERENCE_ENTRIES
        .into_iter()
        .filter(|entry| list.iter().any(|value| value.as_str() == Some(*entry)))
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum RecommendationPreferenceChangeValue {
    Text(String),
    Number(f64),
    Other,
}

pub type RecommendationPreferenceChanges = Vec<(String, RecommendationPreferenceChangeValue)>;

fn check_entries(changes: RecommendationPreferenceChanges) -> Result<RecommendationPreferenceChanges, String> {
    for (key, value) in &changes {
        if key.is_empty() {
            return Err("TypeError: A recommendation preference change has no key".to_owned());
        }
        match value {
            RecommendationPreferenceChangeValue::Text(_) => {}
            RecommendationPreferenceChangeValue::Number(number) if number.is_finite() => {}
            _ => {
                return Err(format!(
                    "TypeError: Recommendation preference change {key} is neither a string nor a finite number"
                ));
            }
        }
    }
    Ok(changes)
}

pub fn check_recommendation_preference_changes_json(
    changes: &Value,
) -> Result<RecommendationPreferenceChanges, String> {
    let Some(object) = changes.as_object() else {
        return Err("TypeError: Recommendation preference changes must be an object".to_owned());
    };
    let entries = object
        .iter()
        .map(|(key, value)| {
            let value = match value {
                Value::String(text) => RecommendationPreferenceChangeValue::Text(text.clone()),
                Value::Number(number) => {
                    RecommendationPreferenceChangeValue::Number(number.as_f64().unwrap_or(f64::NAN))
                }
                _ => RecommendationPreferenceChangeValue::Other,
            };
            (key.clone(), value)
        })
        .collect();
    check_entries(entries)
}

pub fn check_recommendation_preference_changes(
    changes: RecommendationPreferenceChanges,
) -> Result<RecommendationPreferenceChanges, String> {
    check_entries(changes)
}
