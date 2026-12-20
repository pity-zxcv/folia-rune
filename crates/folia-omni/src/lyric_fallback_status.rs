use serde_json::{Map, Value, json};

pub fn lyric_fallback_platform_status(
    carried: bool,
    switched_off: bool,
    routes: &[Option<&str>],
    paused_until: Option<f64>,
) -> Value {
    let kind = if switched_off {
        "switched-off"
    } else if !carried {
        if routes.contains(&Some("source")) { "source" } else { "not-in-build" }
    } else if routes.contains(&Some("fallback")) {
        "fallback"
    } else {
        let source_answers_all = !routes.is_empty() && routes.iter().all(|route| *route == Some("source"));
        if paused_until.is_some() && !source_answers_all {
            "paused"
        } else if routes.contains(&Some("source")) {
            "source"
        } else {
            "waiting"
        }
    };
    let mut object = Map::new();
    object.insert("kind".to_owned(), json!(kind));
    if kind == "paused" {
        object.insert("until".to_owned(), json!(paused_until.unwrap()));
    }
    Value::Object(object)
}
