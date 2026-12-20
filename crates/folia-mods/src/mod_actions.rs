use serde_json::{Map, Value, json};

fn truthy(value: Option<&Value>) -> bool {
    value.is_some_and(|value| !value.is_null() && *value != Value::Bool(false))
}

fn object(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

fn result(kind: &str, extra: &[(&str, Value)]) -> Value {
    let mut out = Map::new();
    out.insert("kind".to_owned(), json!(kind));
    for (key, value) in extra {
        out.insert((*key).to_owned(), value.clone());
    }
    Value::Object(out)
}

/// `primaryActionOf`: the one leading action of a mod row/detail.
pub fn primary_action_of(item: &Value, busy: bool) -> Value {
    let awesome = object(item.get("awesome"));
    let awesome_release = object(item.get("awesomeRelease"));
    if let (Some(awesome), None) = (awesome, awesome_release) {
        return result("open", &[("url", awesome.get("url").cloned().unwrap_or(Value::Null))]);
    }
    if busy {
        return result("busy", &[]);
    }
    let market = object(item.get("market"));
    if truthy(item.get("installed")) {
        if truthy(item.get("hasUpdate")) {
            return result("update", &[]);
        }
        if truthy(item.get("rangeExpired")) {
            return result("tryLoad", &[]);
        }
        return result("toggle", &[]);
    }
    let host_range = market.and_then(|market| market.get("hostRange")).and_then(Value::as_str);
    if host_range == Some("too-old") || host_range == Some("invalid") {
        return result("needsFolia", &[("range", market.and_then(|market| market.get("folia")).cloned().unwrap_or(Value::Null))]);
    }
    let community_blocked = market.and_then(|market| market.get("communityBlocked")) == Some(&Value::Bool(true))
        || (market.is_none() && awesome_release.and_then(|release| release.get("communityBlocked")) == Some(&Value::Bool(true)));
    if community_blocked {
        return result("needsCommunity", &[]);
    }
    result("install", &[])
}

/// Whether the mods window may uninstall this item.
pub fn can_uninstall(item: &Value) -> bool {
    object(item.get("installed")).and_then(|installed| installed.get("uninstallable")) == Some(&Value::Bool(true))
}
