use std::collections::HashSet;

use serde_json::{Map, Value, json};

pub const PRESS_GRACE_MS: f64 = 5_000.0;

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => {
            let number = number.as_f64().unwrap_or_default();
            if number.fract() == 0.0 && number.abs() < 9.007_199_254_740_992e15 {
                format!("{number:.0}")
            } else {
                number.to_string()
            }
        }
        Value::String(value) => value.clone(),
        Value::Array(_) => "[object Array]".to_owned(),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn refused(reason: &str) -> Value {
    json!({"refused":reason})
}

pub fn kept_after_read<F>(
    read: &Value,
    answer_ids: &[Value],
    answer_whole: bool,
    not_kept: &[Value],
    held: &[Value],
    signed_in_user_id: Option<&Value>,
    newest_applied: f64,
    mut touched_since: F,
) -> Value
where
    F: FnMut(&str, f64) -> bool,
{
    if read.get("order").and_then(Value::as_f64).unwrap_or_default() < newest_applied {
        return refused("a whole read begun after it was applied before it");
    }
    if signed_in_user_id.is_none_or(|user| user.is_null())
        || signed_in_user_id.map(js_string) != read.get("userId").map(js_string)
    {
        return refused("its user is no longer the one signed in");
    }
    if answer_whole
        && answer_ids.is_empty()
        && !held.is_empty()
        && read.get("countedEmpty").and_then(Value::as_bool) != Some(true)
    {
        return refused("it is empty while items are held");
    }

    let since = read.get("beganAt").and_then(Value::as_f64).unwrap_or_default() - PRESS_GRACE_MS;
    let mut pressed = Vec::new();
    let mut pressed_keys = HashSet::new();
    let mut is_pressed = |id: &Value| {
        let key = js_string(id);
        let touched = touched_since(&key, since);
        if touched && pressed_keys.insert(key.clone()) {
            pressed.push(json!(key));
        }
        touched
    };

    let mut ids: Vec<Value> = Vec::new();
    let mut keys = HashSet::new();
    let mut take = |id: &Value| {
        if keys.insert(js_string(id)) {
            ids.push(id.clone());
        }
    };

    if !answer_whole {
        let taken: HashSet<String> = not_kept.iter().filter(|id| !is_pressed(id)).map(js_string).collect();
        for id in held.iter().filter(|id| !taken.contains(&js_string(id))) {
            take(id);
        }
    }
    for id in answer_ids {
        if !is_pressed(id) {
            take(id);
        }
    }
    if answer_whole {
        for id in held {
            if is_pressed(id) {
                take(id);
            }
        }
    }

    let held_keys: HashSet<String> = held.iter().map(js_string).collect();
    let added = keys.iter().filter(|key| !held_keys.contains(*key)).count();
    let removed = held_keys.iter().filter(|key| !keys.contains(*key)).count();
    let mut result = Map::new();
    result.insert("ids".to_owned(), json!(ids));
    result.insert("added".to_owned(), json!(added));
    result.insert("removed".to_owned(), json!(removed));
    result.insert("pressed".to_owned(), json!(pressed));
    Value::Object(result)
}
