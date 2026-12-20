use serde_json::Value;
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ExternalWebSourceEntry {
    pub module: String,
    #[serde(rename = "apiBase")]
    pub api_base: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct ExternalWebSourceConfig {
    pub entries: Vec<ExternalWebSourceEntry>,
    /// Exact first arguments of upstream's console.warn calls.
    pub warnings: Vec<String>,
}

fn is_http_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

fn module_url_of(value: &str, base_url: Option<&str>) -> Option<String> {
    let url = if let Some(base_url) = base_url {
        Url::parse(base_url).ok()?.join(value).ok()?
    } else {
        Url::parse(value).ok()?
    };
    is_http_url(&url).then(|| url.to_string())
}

fn api_base_of(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.starts_with('/') && !trimmed.starts_with("//") {
        return Some(trimmed.trim_end_matches('/').to_owned());
    }
    if Url::parse(trimmed).ok().is_some_and(|url| is_http_url(&url)) {
        Some(trimmed.trim_end_matches('/').to_owned())
    } else {
        None
    }
}

fn entry_of(value: &Value, base_url: Option<&str>) -> Result<ExternalWebSourceEntry, String> {
    let Some(object) = value.as_object() else {
        return Err("an entry must be an object { module, apiBase }".to_owned());
    };
    let module = object.get("module").and_then(Value::as_str);
    if module.is_none_or(|module| module.trim().is_empty()) {
        return Err("module must be a non-empty string".to_owned());
    }
    let module = module.unwrap().trim();
    let Some(api_base) = object.get("apiBase").and_then(Value::as_str) else {
        return Err("apiBase must be a string".to_owned());
    };
    let Some(module_url) = module_url_of(module, base_url) else {
        return Err(format!("module {} is not an http(s) address", serde_json::to_string(module).unwrap()));
    };
    let Some(api_base) = api_base_of(api_base) else {
        return Err(format!(
            "apiBase {} is neither a path on this origin nor an http(s) address",
            serde_json::to_string(api_base).unwrap()
        ));
    };
    Ok(ExternalWebSourceEntry { module: module_url, api_base })
}

fn parse_build_list(value: Option<&str>, warnings: &mut Vec<String>) -> Vec<Value> {
    let Some(text) = value.map(str::trim).filter(|text| !text.is_empty()) else { return Vec::new() };
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(entries)) => entries,
        Ok(_) => {
            warnings.push("[ExternalWebSources] VITE_FOLIA_WEB_SOURCES is not a JSON array: ignored".to_owned());
            Vec::new()
        }
        Err(_) => {
            warnings.push("[ExternalWebSources] VITE_FOLIA_WEB_SOURCES is not valid JSON: ignored".to_owned());
            Vec::new()
        }
    }
}

/// Reads deployer-configured external web source entries, runtime entries before build entries.
pub fn read_external_web_source_config(
    runtime: &Value,
    build: Option<&str>,
    base_url: Option<&str>,
) -> ExternalWebSourceConfig {
    let mut warnings = Vec::new();
    let mut lists: Vec<(&'static str, Vec<Value>)> = Vec::new();
    match runtime {
        Value::Array(entries) => lists.push(("runtime", entries.clone())),
        Value::Null => {}
        _ => warnings.push("[ExternalWebSources] runtime-config webSources is not an array: ignored".to_owned()),
    }
    lists.push(("build", parse_build_list(build, &mut warnings)));

    let mut entries: Vec<ExternalWebSourceEntry> = Vec::new();
    for (origin, list) in lists {
        for (index, value) in list.iter().enumerate() {
            let entry = match entry_of(value, base_url) {
                Ok(entry) => entry,
                Err(reason) => {
                    warnings.push(format!("[ExternalWebSources] {origin} entry {index} refused: {reason}"));
                    continue;
                }
            };
            if entries.iter().any(|known| known.module == entry.module) {
                warnings
                    .push(format!("[ExternalWebSources] {origin} entry {index} lists {} again: ignored", entry.module));
                continue;
            }
            entries.push(entry);
        }
    }
    ExternalWebSourceConfig { entries, warnings }
}
