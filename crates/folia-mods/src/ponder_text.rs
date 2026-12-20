use serde_json::{Map, Value, json};

pub fn ponder_text_namespace(target_id: &str) -> String {
    format!("folium-ponder/{}", target_id.replace(':', "/"))
}

fn is_text(value: &Value) -> bool {
    value.is_string()
        || value.as_object().is_some_and(|object| !object.is_empty() && object.values().any(Value::is_string))
}

pub fn resolve_folium_label(label: Option<&Value>, language: &str, fallback: &str) -> String {
    let Some(label) = label.and_then(Value::as_object) else { return fallback.to_owned() };
    label.get(language).or_else(|| label.get("zh-CN")).or_else(|| label.get("en")).and_then(Value::as_str).unwrap_or(fallback).to_owned()
}

pub fn localize_ponder_target(input: &Value, namespace: &str, supported_languages: &[&str]) -> Result<Value, String> {
    let languages: Vec<&str> = supported_languages.iter().copied().filter(|language| *language != "cimode").collect();
    let mut by_language = Map::new();
    for language in &languages {
        by_language.insert((*language).to_owned(), json!({}));
    }
    let mut count = 0usize;
    let mut to_key = |value: &Value, field: &str| -> Result<String, String> {
        if !is_text(value) {
            return Err(format!("ponder.targets.register: {field} must be a string or a {{ language: text }} label"));
        }
        let key = format!("t{count}");
        count += 1;
        for language in &languages {
            let text = if value.is_string() {
                value.as_str().unwrap_or_default().to_owned()
            } else {
                resolve_folium_label(Some(value), language, "")
            };
            by_language.get_mut(*language).and_then(Value::as_object_mut).expect("language").insert(key.clone(), json!(text));
        }
        Ok(format!("{namespace}:{key}"))
    };

    let object = input.as_object().cloned().unwrap_or_default();
    let mut target = object.clone();
    target.insert("titleKey".to_owned(), json!(to_key(object.get("titleKey").unwrap_or(&Value::Null), "titleKey")?));
    if let Some(summary) = object.get("summaryKey") {
        target.insert("summaryKey".to_owned(), json!(to_key(summary, "summaryKey")?));
    } else {
        target.remove("summaryKey");
    }
    let scenes_in = object.get("scenes").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut scenes = Vec::new();
    for (scene_index, scene_value) in scenes_in.iter().enumerate() {
        let where_ = format!("scenes[{scene_index}]");
        let scene_object = scene_value.as_object().cloned().unwrap_or_default();
        let mut scene = scene_object.clone();
        scene.insert("titleKey".to_owned(), json!(to_key(scene_object.get("titleKey").unwrap_or(&Value::Null), &format!("{where_}.titleKey"))?));
        if let Some(action_value) = scene_object.get("action") {
            if let Some(action_object) = action_value.as_object() {
                let mut action = action_object.clone();
                action.insert("labelKey".to_owned(), json!(to_key(action_object.get("labelKey").unwrap_or(&Value::Null), &format!("{where_}.action.labelKey"))?));
                scene.insert("action".to_owned(), Value::Object(action));
            } else {
                scene.insert("action".to_owned(), Value::Null);
            }
        }
        let anchors_in = scene_object.get("anchors").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut anchors = Map::new();
        for (name, anchor_value) in anchors_in {
            let anchor_object = anchor_value.as_object().cloned().unwrap_or_default();
            let mut anchor = anchor_object.clone();
            if let Some(label) = anchor_object.get("labelKey") {
                anchor.insert("labelKey".to_owned(), json!(to_key(label, &format!("{where_}.anchors.{name}.labelKey"))?));
            }
            if anchor_object.get("role").and_then(Value::as_str) == Some("surface") && !anchor_object.contains_key("surfaceKind") {
                anchor.insert("surfaceKind".to_owned(), json!("plain"));
            }
            anchors.insert(name, Value::Object(anchor));
        }
        scene.insert("anchors".to_owned(), Value::Object(anchors));
        let steps_in = scene_object.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut steps = Vec::new();
        for (step_index, step_value) in steps_in.iter().enumerate() {
            let mut step = step_value.as_object().cloned().unwrap_or_default();
            if step.get("kind").and_then(Value::as_str) == Some("caption") {
                step.insert("textKey".to_owned(), json!(to_key(step.get("textKey").unwrap_or(&Value::Null), &format!("{where_}.steps[{step_index}].textKey"))?));
            }
            steps.push(Value::Object(step));
        }
        scene.insert("steps".to_owned(), Value::Array(steps));
        scenes.push(Value::Object(scene));
    }
    target.insert("scenes".to_owned(), Value::Array(scenes));
    Ok(json!({"target":target,"resources":by_language}))
}
