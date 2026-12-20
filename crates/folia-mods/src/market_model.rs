use serde_json::{Map, Value, json};
use std::cmp::Ordering;

fn object(entries: Vec<(&str, Value)>) -> Value {
    entries.into_iter().map(|(key, value)| (key.to_owned(), value)).collect::<Map<String, Value>>().into()
}
fn null_or<'a>(value: Option<&'a Value>) -> &'a Value {
    value.filter(|value| !value.is_null()).unwrap_or(&Value::Null)
}
fn str_of<'a>(value: Option<&'a Value>) -> Option<&'a str> {
    value.filter(|value| !value.is_null()).and_then(Value::as_str)
}
fn bool_of(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool) == Some(true)
}
fn array_of<'a>(value: Option<&'a Value>) -> &'a [Value] {
    value.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

pub fn is_mod_on(module: &Value) -> bool {
    bool_of(module.get("enabled")) && !bool_of(module.get("sourcesOff"))
}

fn version_parts(version: Option<&str>) -> Option<(u64, u64, u64)> {
    let version = version?;
    let mut rest = version;
    let mut take_number = |require_dot: bool| -> Option<(u64, bool)> {
        let digits = rest.chars().take_while(|char| char.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        let byte_digits = rest.chars().take(digits).map(char::len_utf8).sum::<usize>();
        let number = rest[..byte_digits].parse::<u64>().ok()?;
        rest = &rest[byte_digits..];
        let dot = rest.starts_with('.');
        if dot {
            rest = &rest[1..]
        }
        if require_dot && !dot {
            return None;
        }
        Some((number, dot))
    };
    let (major, _) = take_number(true)?;
    let (minor, _) = take_number(true)?;
    let (patch, _) = take_number(false)?;
    Some((major, minor, patch))
}

/// Orders two `x.y.z` versions; one that does not parse sorts below any that does.
pub fn compare_mod_versions(left: Option<&str>, right: Option<&str>) -> i64 {
    match (version_parts(left), version_parts(right)) {
        (None, None) => 0,
        (None, Some(_)) => -1,
        (Some(_), None) => 1,
        (Some(a), Some(b)) => {
            for index in 0..3 {
                let av = [a.0, a.1, a.2][index];
                let bv = [b.0, b.1, b.2][index];
                if av != bv {
                    return av as i64 - bv as i64;
                }
            }
            0
        }
    }
}

fn tier(module: &Value) -> &str {
    module.get("tier").and_then(Value::as_str).unwrap_or("user")
}
fn signature_status(module: &Value) -> &str {
    module.pointer("/signature/status").and_then(Value::as_str).unwrap_or("")
}
fn release_can_replace(module: &Value) -> bool {
    tier(module) == "user" && matches!(signature_status(module), "unsigned" | "invalid")
}

pub fn available_update_of(module: &Value, catalog: Option<&Value>) -> Value {
    let Some(catalog) = catalog.filter(|catalog| !catalog.is_null()) else { return Value::Null };
    let id = str_of(module.get("id")).unwrap_or("");
    if let Some(market) = array_of(catalog.get("mods")).iter().find(|entry| str_of(entry.get("id")) == Some(id)) {
        let newer = compare_mod_versions(str_of(market.get("version")), str_of(module.get("version"))) > 0;
        let host_range = str_of(market.get("hostRange"));
        if matches!(tier(module), "user" | "override")
            && newer
            && host_range != Some("too-old")
            && host_range != Some("invalid")
        {
            return market.get("version").cloned().unwrap_or(Value::Null);
        }
        return Value::Null;
    }
    let entry = array_of(catalog.get("awesome")).iter().find(|entry| str_of(entry.get("id")) == Some(id));
    let release = entry
        .filter(|entry| release_can_replace(module) && !bool_of(entry.get("communityBlocked")))
        .and_then(|entry| null_or(entry.get("download")).as_object().map(|_| entry.get("download").unwrap()));
    if let Some(release) = release {
        if compare_mod_versions(str_of(release.get("version")), str_of(module.get("version"))) > 0 {
            return release.get("version").cloned().unwrap_or(Value::Null);
        }
    }
    Value::Null
}

fn join_words(parts: &[String]) -> String {
    parts.iter().filter(|part| !part.is_empty()).cloned().collect::<Vec<_>>().join(" ").to_lowercase()
}
fn strings(value: Option<&Value>) -> Vec<String> {
    array_of(value).iter().filter_map(Value::as_str).map(str::to_owned).collect()
}
fn owners_logins(value: Option<&Value>) -> Vec<String> {
    array_of(value).iter().filter_map(|owner| str_of(owner.get("login")).map(str::to_owned)).collect()
}

pub fn build_mod_view_items(
    installed: &[Value],
    catalog: Option<&Value>,
    category_label: &dyn Fn(&str) -> String,
) -> Vec<Value> {
    let markets = array_of(catalog.and_then(|catalog| catalog.get("mods")));
    let awesome_entries = array_of(catalog.and_then(|catalog| catalog.get("awesome")));
    let mut items = Vec::new();
    let mut seen = Vec::<String>::new();
    for module in installed {
        let id = str_of(module.get("id")).unwrap_or("");
        let market = markets.iter().find(|entry| str_of(entry.get("id")) == Some(id));
        let awesome_release = if market.is_some() || !release_can_replace(module) {
            None
        } else {
            awesome_entries
                .iter()
                .find(|entry| !null_or(entry.get("download")).is_null() && str_of(entry.get("id")) == Some(id))
        };
        let update = available_update_of(module, catalog);
        let market_category = market.and_then(|market| null_or(market.get("category")).as_str());
        let category = market_category.or_else(|| awesome_release.and_then(|entry| str_of(entry.get("category"))));
        let tags = market.map(|market| array_of(market.get("tags")).to_vec()).unwrap_or_default();
        seen.push(id.into());
        let mut search_parts = vec![
            str_of(module.get("name")).unwrap_or("").into(),
            id.into(),
            str_of(module.get("author")).unwrap_or("").into(),
            str_of(module.get("description")).unwrap_or("").into(),
            market.and_then(|market| str_of(market.get("description"))).unwrap_or("").into(),
            market_category.unwrap_or("").into(),
            market_category.map(category_label).unwrap_or_default(),
        ];
        search_parts.extend(strings(market.map(|market| market.get("tags")).flatten()));
        items.push(object(vec![
            ("key", json!(format!("mod:{id}"))),
            ("id", json!(id)),
            ("kind", json!("mod")),
            ("name", module.get("name").cloned().unwrap_or(Value::Null)),
            (
                "description",
                if null_or(module.get("description")).is_null() {
                    market.and_then(|market| market.get("description")).cloned().unwrap_or(Value::Null)
                } else {
                    module.get("description").cloned().unwrap_or(Value::Null)
                },
            ),
            (
                "author",
                if null_or(module.get("author")).is_null() {
                    market.and_then(|market| market.get("author")).cloned().unwrap_or(Value::Null)
                } else {
                    module.get("author").cloned().unwrap_or(Value::Null)
                },
            ),
            ("version", null_or(module.get("version")).clone()),
            ("installed", module.clone()),
            ("market", market.cloned().unwrap_or(Value::Null)),
            ("awesome", Value::Null),
            ("awesomeRelease", awesome_release.cloned().unwrap_or(Value::Null)),
            ("category", category.map_or(Value::Null, |value| json!(value))),
            ("tags", Value::Array(tags)),
            ("hasUpdate", json!(!update.is_null())),
            ("updateVersion", update),
            ("rangeExpired", json!(str_of(module.get("error")) == Some("host-range-expired"))),
            (
                "beta",
                json!(
                    signature_status(module) == "beta"
                        || market.and_then(|market| str_of(market.get("channel"))) == Some("beta")
                ),
            ),
            ("builtin", json!(tier(module) == "builtin" || signature_status(module) == "builtin")),
            ("source", json!(str_of(module.get("kind")) == Some("source"))),
            ("updatedAt", market.and_then(|market| market.get("updatedAt")).cloned().unwrap_or(Value::Null)),
            ("searchText", json!(join_words(&search_parts))),
        ]));
    }
    for market in markets {
        let id = str_of(market.get("id")).unwrap_or("");
        if seen.iter().any(|seen| seen == id) {
            continue;
        }
        let category = str_of(market.get("category"));
        let mut search_parts = vec![
            str_of(market.get("name")).unwrap_or("").into(),
            id.into(),
            str_of(market.get("author")).unwrap_or("").into(),
            str_of(market.get("description")).unwrap_or("").into(),
            category.unwrap_or("").into(),
            category.map(category_label).unwrap_or_default(),
        ];
        search_parts.extend(strings(market.get("tags").into()));
        search_parts.extend(owners_logins(market.get("owners").into()));
        items.push(object(vec![
            ("key", json!(format!("mod:{id}"))),
            ("id", json!(id)),
            ("kind", json!("mod")),
            ("name", market.get("name").cloned().unwrap_or(Value::Null)),
            ("description", null_or(market.get("description")).clone()),
            ("author", null_or(market.get("author")).clone()),
            ("version", null_or(market.get("version")).clone()),
            ("installed", Value::Null),
            ("market", market.clone()),
            ("awesome", Value::Null),
            ("awesomeRelease", Value::Null),
            ("category", null_or(market.get("category")).clone()),
            ("tags", market.get("tags").cloned().unwrap_or_else(|| json!([]))),
            ("hasUpdate", json!(false)),
            ("updateVersion", Value::Null),
            ("rangeExpired", json!(false)),
            ("beta", json!(str_of(market.get("channel")) == Some("beta"))),
            ("builtin", json!(false)),
            ("source", json!(str_of(market.get("kind")) == Some("source"))),
            ("updatedAt", null_or(market.get("updatedAt")).clone()),
            ("searchText", json!(join_words(&search_parts))),
        ]));
    }
    for awesome in awesome_entries {
        let id = str_of(awesome.get("id")).unwrap_or("");
        let has_download = !null_or(awesome.get("download")).is_null();
        if has_download
            && items.iter().any(|item| {
                !item.get("installed").is_none_or(Value::is_null)
                    && item.get("awesomeRelease").and_then(|release| str_of(release.get("id"))) == Some(id)
            })
        {
            continue;
        }
        let author = owners_logins(awesome.get("owners").into()).join(", ");
        let category = str_of(awesome.get("category"));
        let mut search_parts = vec![
            str_of(awesome.get("name")).unwrap_or("").into(),
            id.into(),
            str_of(awesome.get("description")).unwrap_or("").into(),
            str_of(awesome.get("kind")).unwrap_or("").into(),
            category.unwrap_or("").into(),
            category.map(category_label).unwrap_or_default(),
        ];
        search_parts.extend(strings(awesome.get("tags").into()));
        search_parts.extend(owners_logins(awesome.get("owners").into()));
        items.push(object(vec![
            ("key", json!(format!("awesome:{id}"))),
            ("id", json!(id)),
            ("kind", json!("awesome")),
            ("name", awesome.get("name").cloned().unwrap_or(Value::Null)),
            ("description", null_or(awesome.get("description")).clone()),
            ("author", if author.is_empty() { Value::Null } else { json!(author) }),
            ("version", awesome.pointer("/download/version").cloned().unwrap_or(Value::Null)),
            ("installed", Value::Null),
            ("market", Value::Null),
            ("awesome", awesome.clone()),
            ("awesomeRelease", if has_download { awesome.clone() } else { Value::Null }),
            ("category", null_or(awesome.get("category")).clone()),
            ("tags", awesome.get("tags").cloned().unwrap_or_else(|| json!([]))),
            ("hasUpdate", json!(false)),
            ("updateVersion", Value::Null),
            ("rangeExpired", json!(false)),
            ("beta", json!(false)),
            ("builtin", json!(false)),
            ("source", json!(str_of(awesome.get("kind")) == Some("source"))),
            ("updatedAt", null_or(awesome.get("updatedAt")).clone()),
            ("searchText", json!(join_words(&search_parts))),
        ]));
    }
    items
}

pub fn matches_mods_query(item: &Value, query: &Value) -> bool {
    for filter in array_of(query.get("filters")) {
        let pass = match filter.as_str().unwrap_or("") {
            "installed" => !null_or(item.get("installed")).is_null(),
            "updates" => bool_of(item.get("hasUpdate")),
            "enabled" => !null_or(item.get("installed")).is_null() && is_mod_on(item.get("installed").unwrap()),
            "disabled" => !null_or(item.get("installed")).is_null() && !is_mod_on(item.get("installed").unwrap()),
            "builtin" => bool_of(item.get("builtin")),
            "source" => bool_of(item.get("source")),
            "beta" => bool_of(item.get("beta")),
            "awesome" => str_of(item.get("kind")) == Some("awesome"),
            "expired" => bool_of(item.get("rangeExpired")),
            _ => true,
        };
        if !pass {
            return false;
        }
    }
    if let Some(category) = str_of(query.get("category")) {
        if str_of(item.get("category")).unwrap_or("other") != category {
            return false;
        }
    }
    let search = str_of(item.get("searchText")).unwrap_or("");
    array_of(query.get("words")).iter().filter_map(Value::as_str).all(|word| search.contains(word))
}

fn by_name(a: &Value, b: &Value) -> Ordering {
    str_of(a.get("name")).unwrap_or("").cmp(str_of(b.get("name")).unwrap_or(""))
}
fn by_updated(a: &Value, b: &Value) -> Ordering {
    str_of(b.get("updatedAt")).unwrap_or("").cmp(str_of(a.get("updatedAt")).unwrap_or("")).then_with(|| by_name(a, b))
}
pub fn sort_mod_view_items(items: &[Value], sort: &str) -> Vec<Value> {
    let mut out = items.to_vec();
    out.sort_by(|a, b| if sort == "name" { by_name(a, b) } else { by_updated(a, b) });
    out
}

pub fn search_mod_view_items(items: &[Value], query: &Value, sort: &str) -> Vec<Value> {
    let mut matched = items.iter().filter(|item| matches_mods_query(item, query)).cloned().collect::<Vec<_>>();
    let first = array_of(query.get("words")).first().and_then(Value::as_str).unwrap_or("");
    let rank = |item: &Value| {
        (if null_or(item.get("installed")).is_null() { 2 } else { 0 })
            + (if !first.is_empty() && str_of(item.get("name")).unwrap_or("").to_lowercase().starts_with(first) {
                0
            } else {
                1
            })
    };
    matched.sort_by(|a, b| {
        rank(a).cmp(&rank(b)).then_with(|| if sort == "name" { by_name(a, b) } else { by_updated(a, b) })
    });
    matched
}

pub fn section_mod_view_items(items: &[Value], categories: &[Value], sort: &str) -> Vec<Value> {
    let mut sections = Vec::new();
    let mods = items.iter().filter(|item| str_of(item.get("kind")) == Some("mod")).cloned().collect::<Vec<_>>();
    let installed = mods.iter().filter(|item| !null_or(item.get("installed")).is_null()).cloned().collect::<Vec<_>>();
    let updates = installed.iter().filter(|item| bool_of(item.get("hasUpdate"))).cloned().collect::<Vec<_>>();
    let expired = installed.iter().filter(|item| bool_of(item.get("rangeExpired"))).cloned().collect::<Vec<_>>();
    if !updates.is_empty() {
        sections.push(object(vec![("id", json!("updates")), ("items", json!(sort_mod_view_items(&updates, "name")))]))
    }
    if !expired.is_empty() {
        sections.push(object(vec![("id", json!("expired")), ("items", json!(sort_mod_view_items(&expired, "name")))]))
    }
    if !installed.is_empty() {
        sections
            .push(object(vec![("id", json!("installed")), ("items", json!(sort_mod_view_items(&installed, "name")))]))
    }
    let known = categories.iter().filter_map(|category| str_of(category.get("id"))).collect::<Vec<_>>();
    let mut ordered_ids = known.iter().filter(|id| **id != "other").map(|id| id.to_string()).collect::<Vec<_>>();
    ordered_ids.push("other".into());
    for id in ordered_ids {
        let list = mods
            .iter()
            .filter(|item| null_or(item.get("installed")).is_null())
            .filter(|item| {
                let category = str_of(item.get("category"));
                let assigned = category.filter(|category| known.contains(category)).unwrap_or("other");
                assigned == id
            })
            .cloned()
            .collect::<Vec<_>>();
        if list.is_empty() {
            continue;
        }
        let category = categories
            .iter()
            .find(|category| str_of(category.get("id")) == Some(id.as_str()))
            .cloned()
            .unwrap_or(Value::Null);
        sections.push(object(vec![
            ("id", json!(format!("category:{id}"))),
            ("category", category),
            ("items", json!(sort_mod_view_items(&list, sort))),
        ]));
    }
    let awesome = items.iter().filter(|item| str_of(item.get("kind")) == Some("awesome")).cloned().collect::<Vec<_>>();
    if !awesome.is_empty() {
        sections.push(object(vec![("id", json!("awesome")), ("items", json!(sort_mod_view_items(&awesome, sort)))]))
    }
    sections
}
