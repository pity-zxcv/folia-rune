use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::LazyLock;

pub const EXTERNAL_WEB_SOURCE_VERSION: u64 = 1;
pub const IMPORT_TIMEOUT_MS: u64 = 15_000;

static MOD_ID_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]*$").unwrap());
static SOURCE_ID_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$").unwrap());

fn is_record(value: &Value) -> bool {
    value.is_object()
}

fn is_string_list(value: &Value) -> bool {
    value.as_array().is_some_and(|items| items.iter().all(|item| item.as_str().is_some_and(|text| !text.is_empty())))
}

fn manifest_problem(manifest: &Value) -> Option<String> {
    let Some(object) = manifest.as_object() else { return Some("manifest is not an object".to_owned()) };
    let id = object.get("id").and_then(Value::as_str);
    if id.is_none_or(|id| !MOD_ID_PATTERN.is_match(id)) {
        return Some("manifest.id must match /^[a-z0-9][a-z0-9-]*$/".to_owned());
    }
    if object.get("name").and_then(Value::as_str).is_none_or(str::is_empty) {
        return Some("manifest.name must be a non-empty string".to_owned());
    }
    if object.get("version").and_then(Value::as_str).is_none_or(str::is_empty) {
        return Some("manifest.version must be a non-empty string".to_owned());
    }
    let Some(sources) = object.get("sources").and_then(Value::as_array).filter(|sources| !sources.is_empty()) else {
        return Some("manifest.sources must list at least one source".to_owned());
    };
    for (index, source) in sources.iter().enumerate() {
        let where_ = format!("manifest.sources[{index}]");
        let Some(source_object) = source.as_object() else { return Some(format!("{where_} is not an object")) };
        let source_id = source_object.get("id").and_then(Value::as_str);
        if source_id.is_none_or(|id| !SOURCE_ID_PATTERN.is_match(id)) {
            return Some(format!("{where_}.id must match /^[A-Za-z0-9][A-Za-z0-9_-]{{0,63}}$/"));
        }
        let name_valid = source_object.get("name").is_some_and(|name| name.is_string() || is_record(name));
        if !name_valid {
            return Some(format!("{where_}.name must be a string or an object by language"));
        }
        if let Some(requires) = source_object.get("requires") {
            if !is_string_list(requires) {
                return Some(format!("{where_}.requires must be a list of strings"));
            }
        }
        if let Some(keep) = source_object.get("keepForMatching") {
            if !keep.is_boolean() {
                return Some(format!("{where_}.keepForMatching must be a boolean"));
            }
        }
    }
    let ids = sources.iter().filter_map(|source| source.get("id").and_then(Value::as_str)).collect::<Vec<_>>();
    if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
        return Some("manifest.sources lists a source id twice".to_owned());
    }
    None
}

fn js_display(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::Bool(value)) => value.to_string(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::String(value)) => value.clone(),
        Some(Value::Array(_)) => "".to_owned(),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

pub enum ExternalWebModuleCheck {
    Accepted(Value),
    Refused(String),
}

pub fn check_external_web_source_module(
    value: &Value,
    taken: &HashSet<String>,
    provider_exists: impl Fn(&str) -> bool,
    create_source_is_function: bool,
) -> ExternalWebModuleCheck {
    if !is_record(value) {
        return ExternalWebModuleCheck::Refused("not a module".to_owned());
    }
    let version = value.get("foliaWebSource");
    if version.and_then(Value::as_u64) != Some(EXTERNAL_WEB_SOURCE_VERSION) {
        return ExternalWebModuleCheck::Refused(format!("foliaWebSource must be 1 (got {})", js_display(version)));
    }
    let manifest = value.get("manifest").cloned().unwrap_or(Value::Null);
    if let Some(problem) = manifest_problem(&manifest) {
        return ExternalWebModuleCheck::Refused(problem);
    }
    let locales_valid = value
        .get("locales")
        .is_some_and(|locales| is_record(locales) && locales.as_object().unwrap().values().all(is_record));
    if !locales_valid {
        return ExternalWebModuleCheck::Refused("locales must be an object of objects by language".to_owned());
    }
    if !create_source_is_function {
        return ExternalWebModuleCheck::Refused("createSource is not a function".to_owned());
    }
    let manifest_object = manifest.as_object().unwrap();
    let manifest_id = manifest_object.get("id").and_then(Value::as_str).unwrap();
    let source_ids = manifest_object
        .get("sources")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(|source| source.get("id").and_then(Value::as_str));
    let clash = std::iter::once(manifest_id).chain(source_ids).find(|id| taken.contains(*id) || provider_exists(id));
    if let Some(clash) = clash {
        return ExternalWebModuleCheck::Refused(format!("the id \"{clash}\" is one of a source this page has already"));
    }
    ExternalWebModuleCheck::Accepted(value.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalWebLoadOutcome {
    pub registered: Vec<String>,
    pub registrations: Vec<Value>,
    pub warnings: Vec<String>,
}

pub fn resolve_external_web_source_load(
    entries: &[crate::ExternalWebSourceEntry],
    imported: &[Result<Value, String>],
    bundled_ids: &[&str],
    provider_exists: impl Fn(&str) -> bool,
    create_source_is_function: bool,
    mut register: impl FnMut(&Value, &str) -> Result<Vec<String>, String>,
) -> ExternalWebLoadOutcome {
    let mut taken = bundled_ids.iter().map(|id| (*id).to_owned()).collect::<HashSet<_>>();
    let mut registered = Vec::new();
    let mut registrations = Vec::new();
    let mut warnings = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let Some(result) = imported.get(index) else { continue };
        let module = match result {
            Ok(module) => module,
            Err(error) => {
                warnings.push(format!("[ExternalWebSources] {} could not be loaded: {error}", entry.module));
                continue;
            }
        };
        let accepted =
            match check_external_web_source_module(module, &taken, &provider_exists, create_source_is_function) {
                ExternalWebModuleCheck::Accepted(module) => module,
                ExternalWebModuleCheck::Refused(reason) => {
                    warnings.push(format!("[ExternalWebSources] {} refused: {reason}", entry.module));
                    continue;
                }
            };
        let manifest = accepted.get("manifest").cloned().unwrap_or(Value::Null);
        let manifest_id = manifest.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        taken.insert(manifest_id.clone());
        if let Some(sources) = manifest.get("sources").and_then(Value::as_array) {
            for source in sources {
                if let Some(id) = source.get("id").and_then(Value::as_str) {
                    taken.insert(id.to_owned());
                }
            }
        }
        registrations.push(manifest.clone());
        match register(&manifest, &entry.api_base) {
            Ok(ids) => {
                registered.extend(ids);
            }
            Err(error) => {
                warnings.push(format!(
                    "[ExternalWebSources] {manifest_id} from {} could not be registered: {error}",
                    entry.module
                ));
            }
        }
    }
    ExternalWebLoadOutcome { registered, registrations, warnings }
}
