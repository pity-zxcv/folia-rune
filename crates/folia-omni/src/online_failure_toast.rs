//! Online playback failure status toast (`components/app/playback/source/onlineFailureToast.ts`).

use crate::online_failure_texts::online_failure_message_with;
use serde_json::{Map, Value, json};

pub const FAILURE_TOAST_MS: u64 = 6000;

pub fn online_failure_toast_with<F, P>(shown: &Value, translate: F, provider_label: P) -> Value
where
    F: Fn(&str, Option<&Map<String, Value>>) -> String,
    P: Fn(&str) -> String,
{
    let message = online_failure_message_with(shown, &translate, provider_label);
    let preview_only = shown.get("case").and_then(Value::as_str) == Some("preview-only");
    let title = message.get("title").and_then(Value::as_str).unwrap_or_default().to_owned();
    let mut result = Map::new();
    result.insert("type".to_owned(), json!("error"));
    result.insert(
        "text".to_owned(),
        json!(if preview_only { translate("status.accountLimited", None) } else { title.clone() }),
    );
    if preview_only {
        result.insert("subtitle".to_owned(), json!(title));
    }
    if let Some(note) = message.get("note") {
        result.insert("note".to_owned(), note.clone());
    }
    if let Some(quote) = message.get("quote") {
        result.insert("quote".to_owned(), quote.clone());
    }
    if let Some(provider_id) = shown.get("providerId") {
        result.insert("providerId".to_owned(), provider_id.clone());
    }
    result.insert("durationMs".to_owned(), json!(FAILURE_TOAST_MS));
    Value::Object(result)
}
