// Production host services that are safe to implement without access to the UI thread.
// Storage is mod-scoped JSON on disk, secrets are OS keyring entries, and fetch is permission-gated
// before it reaches this host by the runtime whitelist.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::{HostCall, HostError, RuntimeHost};

const MAX_STORAGE_BYTES: usize = 1024 * 1024;
const SOURCE_MAX_STORAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 5 * 1024 * 1024;

/// Production host for trusted mods. Services that need UI or playback state deliberately remain
/// unavailable here; the runtime still enforces their permissions before this host is asked.
pub struct ProductionHost {
    storage_dir: PathBuf,
    params_path: PathBuf,
    page_path: PathBuf,
    storage: Mutex<BTreeMap<String, BTreeMap<String, Value>>>,
    page_entries: Mutex<Option<Vec<(String, String)>>>,
    params: Mutex<Option<folia_mods::FoliumParamStore>>,
    secret_declarations: Mutex<BTreeMap<String, std::collections::BTreeSet<String>>>,
    keyring_service: String,
    http: reqwest::Client,
}

impl ProductionHost {
    pub fn new(data_dir: PathBuf, keyring_service: String) -> Result<Arc<Self>, HostError> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let storage_dir = data_dir.join("mod-storage");
        std::fs::create_dir_all(&storage_dir).map_err(|_| HostError::unavailable("storage"))?;
        let params_path = data_dir.join("folium-params.json");
        let page_path = data_dir.join("folium-page-storage.json");
        let http = reqwest::Client::builder()
            .user_agent(concat!("Folia-mods/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| HostError::unavailable("net"))?;
        Ok(Arc::new(Self {
            storage_dir,
            params_path,
            page_path,
            storage: Mutex::new(BTreeMap::new()),
            page_entries: Mutex::new(None),
            params: Mutex::new(None),
            secret_declarations: Mutex::new(BTreeMap::new()),
            keyring_service,
            http,
        }))
    }

    fn storage_path(&self, mod_id: &str) -> PathBuf {
        let safe: String = mod_id
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') { ch } else { '_' })
            .collect();
        self.storage_dir.join(format!("{safe}.json"))
    }

    fn load_storage(&self, mod_id: &str) -> BTreeMap<String, Value> {
        if let Some(values) = self.storage.lock().unwrap_or_else(|error| error.into_inner()).get(mod_id) {
            return values.clone();
        }
        let values = std::fs::read_to_string(self.storage_path(mod_id))
            .ok()
            .and_then(|text| serde_json::from_str::<BTreeMap<String, Value>>(&text).ok())
            .unwrap_or_default();
        self.storage.lock().unwrap_or_else(|error| error.into_inner()).insert(mod_id.to_owned(), values.clone());
        values
    }

    fn save_storage(&self, mod_id: &str, values: &BTreeMap<String, Value>, source_exempt: bool) -> Result<(), HostError> {
        let text = serde_json::to_string(values).map_err(|_| HostError::unavailable("storage"))?;
        let max_bytes = if source_exempt { SOURCE_MAX_STORAGE_BYTES } else { MAX_STORAGE_BYTES };
        if values.len() > 4096 || text.len() > max_bytes {
            return Err(HostError::unavailable("storage quota"));
        }
        self.storage.lock().unwrap_or_else(|error| error.into_inner()).insert(mod_id.to_owned(), values.clone());
        let path = self.storage_path(mod_id);
        let partial = path.with_extension("part");
        std::fs::write(&partial, text)
            .and_then(|()| std::fs::rename(partial, path))
            .map_err(|_| HostError::unavailable("storage"))
    }

    fn storage_call(&self, call: &HostCall) -> Result<Value, HostError> {
        let mut values = self.load_storage(&call.mod_id);
        let key = call.payload.get("key").and_then(Value::as_str).unwrap_or_default();
        match call.action.as_str() {
            "get" if !key.is_empty() => Ok(values.get(key).cloned().unwrap_or(Value::Null)),
            "has" if !key.is_empty() => Ok(json!(values.contains_key(key))),
            "set" if !key.is_empty() => {
                values.insert(key.to_owned(), call.payload.get("value").cloned().unwrap_or(Value::Null));
                self.save_storage(&call.mod_id, &values, call.payload.get("_sourceExempt").and_then(Value::as_bool).unwrap_or(false))?;
                Ok(Value::Null)
            }
            "delete" if !key.is_empty() => {
                values.remove(key);
                self.save_storage(&call.mod_id, &values, call.payload.get("_sourceExempt").and_then(Value::as_bool).unwrap_or(false))?;
                Ok(Value::Null)
            }
            "keys" => Ok(json!(values.keys().collect::<Vec<_>>())),
            "clear" => {
                values.clear();
                self.save_storage(&call.mod_id, &values, call.payload.get("_sourceExempt").and_then(Value::as_bool).unwrap_or(false))?;
                Ok(Value::Null)
            }
            _ => Err(HostError::unavailable("storage")),
        }
    }

    fn with_param_store<R>(&self, f: impl FnOnce(&mut folia_mods::FoliumParamStore) -> (R, bool)) -> Result<R, HostError> {
        let mut guard = self.params.lock().unwrap_or_else(|error| error.into_inner());
        if guard.is_none() {
            let mut store = folia_mods::FoliumParamStore::new();
            if let Ok(text) = std::fs::read_to_string(&self.params_path)
                && let Ok(raw) = serde_json::from_str::<Value>(&text)
            {
                store.replace_all(&raw);
            }
            *guard = Some(store);
        }
        let store = guard.as_mut().expect("initialized above");
        let (result, write) = f(store);
        if write {
            let text = serde_json::to_string(store.snapshot()).map_err(|_| HostError::unavailable("folium params"))?;
            let partial = self.params_path.with_extension("part");
            std::fs::write(&partial, text)
                .and_then(|()| std::fs::rename(partial, &self.params_path))
                .map_err(|_| HostError::unavailable("folium params"))?;
        }
        Ok(result)
    }

    fn params_call(&self, call: &HostCall) -> Result<Value, HostError> {
        let scope = call.payload.get("scope").and_then(Value::as_str).unwrap_or_default();
        if scope.is_empty() {
            return Err(HostError::unavailable("folium params"));
        }
        let schema = call.payload.get("schema").and_then(Value::as_array).cloned().unwrap_or_default();
        match call.action.as_str() {
            "get" => self.with_param_store(|store| {
                let before = store.snapshot().clone();
                let values = store.access_get(scope, &schema);
                (values, store.snapshot() != &before)
            }),
            "set" => self.with_param_store(|store| {
                store.access_set(scope, &schema, call.payload.get("patch").unwrap_or(&Value::Null));
                (store.access_get(scope, &schema), true)
            }),
            "reset" => self.with_param_store(|store| {
                store.reset_scope(scope);
                (store.access_get(scope, &schema), true)
            }),
            _ => Err(HostError::unavailable("folium params")),
        }
    }

    fn valid_page_key(key: &str) -> bool {
        let mut chars = key.chars();
        let Some(first) = chars.next() else { return false };
        first.is_ascii_alphanumeric()
            && key.len() <= 128
            && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
    }

    fn load_page_entries(&self) -> Vec<(String, String)> {
        let mut guard = self.page_entries.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(entries) = guard.as_ref() {
            return entries.clone();
        }
        let entries = std::fs::read_to_string(&self.page_path)
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<(String, String)>>(&text).ok())
            .unwrap_or_default();
        *guard = Some(entries.clone());
        entries
    }

    fn save_page_entries(&self, entries: Vec<(String, String)>) -> Result<(), HostError> {
        *self.page_entries.lock().unwrap_or_else(|error| error.into_inner()) = Some(entries.clone());
        let text = serde_json::to_string(&entries).map_err(|_| HostError::unavailable("pageStore"))?;
        let partial = self.page_path.with_extension("part");
        std::fs::write(&partial, text)
            .and_then(|()| std::fs::rename(partial, &self.page_path))
            .map_err(|_| HostError::unavailable("pageStore"))
    }

    fn page_read(entries: &[(String, String)], key: &str) -> Option<String> {
        entries.iter().find(|(name, _)| name == key).map(|(_, value)| value.clone())
    }

    fn page_write(entries: &mut Vec<(String, String)>, key: &str, value: Option<&str>) {
        match value {
            None => entries.retain(|(name, _)| name != key),
            Some(value) => {
                if let Some((_, existing)) = entries.iter_mut().find(|(name, _)| name == key) {
                    *existing = value.to_owned();
                } else {
                    entries.push((key.to_owned(), value.to_owned()));
                }
            }
        }
    }

    fn page_store_call(&self, call: &HostCall) -> Result<Value, HostError> {
        let source_id = call.payload.get("sourceId").and_then(Value::as_str).unwrap_or_default();
        if source_id.is_empty() {
            return Err(HostError::unavailable("pageStore"));
        }
        let prefix = format!("online_provider:{source_id}:");
        let mut entries = self.load_page_entries();
        match call.action.as_str() {
            "create" => {
                let moved: &[(&str, &str)] = match source_id {
                    "ytm" => &[("account", "folia_ytm_account")],
                    "netease" => &[("cookie", "netease_cookie"), ("anonymous_cookie", "netease_anonymous_cookie")],
                    _ => &[],
                };
                let mut changed = false;
                for (key, old_key) in moved {
                    if let Some(old) = Self::page_read(&entries, old_key) {
                        let at = format!("{prefix}{key}");
                        if Self::page_read(&entries, &at).is_none() {
                            Self::page_write(&mut entries, &at, Some(&old));
                        }
                        Self::page_write(&mut entries, old_key, None);
                        changed = true;
                    }
                }
                if changed {
                    self.save_page_entries(entries)?;
                }
                Ok(Value::Null)
            }
            "get" | "set" => {
                let key = call.payload.get("key").and_then(Value::as_str).unwrap_or_default();
                if !Self::valid_page_key(key) {
                    return Err(HostError::unavailable("pageStore key"));
                }
                let at = format!("{prefix}{key}");
                if call.action == "get" {
                    return Ok(Self::page_read(&entries, &at).map(Value::String).unwrap_or(Value::Null));
                }
                match call.payload.get("value") {
                    None | Some(Value::Null) => Self::page_write(&mut entries, &at, None),
                    Some(Value::String(value)) => Self::page_write(&mut entries, &at, Some(value)),
                    _ => return Err(HostError::unavailable("pageStore value")),
                }
                self.save_page_entries(entries)?;
                Ok(Value::Null)
            }
            "keys" => Ok(json!(entries
                .iter()
                .filter_map(|(name, _)| name.strip_prefix(&prefix).map(str::to_owned))
                .collect::<Vec<_>>())),
            _ => Err(HostError::unavailable("pageStore")),
        }
    }

    fn secret_key<'a>(&self, call: &'a HostCall) -> Result<&'a str, HostError> {
        let key = call.payload.get("key").and_then(Value::as_str).unwrap_or_default();
        if key.is_empty() || key.len() > 128 {
            return Err(HostError::unavailable("secrets"));
        }
        Ok(key)
    }

    fn secret_entry(&self, call: &HostCall) -> Result<(String, keyring::Entry), HostError> {
        let key = self.secret_key(call)?;
        let entry = keyring::Entry::new(&self.keyring_service, &format!("mod-{}-{key}", call.mod_id))
            .map_err(|_| HostError::unavailable("secrets"))?;
        Ok((key.to_owned(), entry))
    }

    fn secret_declared(&self, call: &HostCall, key: &str) -> (bool, bool) {
        let slots_declared = call.payload.get("slots").and_then(Value::as_array).is_some_and(|slots| slots.iter().any(|slot| slot.as_str() == Some(key)));
        let declarations = self.secret_declarations.lock().unwrap_or_else(|error| error.into_inner());
        let mod_declarations = declarations.get(&call.mod_id);
        (slots_declared || mod_declarations.is_some_and(|keys| keys.contains(key)), mod_declarations.is_some())
    }

    fn secrets_call(&self, call: &HostCall) -> Result<Value, HostError> {
        if call.action == "declare" {
            let keys = call.payload.get("keys").and_then(Value::as_array).cloned().unwrap_or_default();
            if keys.len() > 64 {
                return Err(HostError::unavailable("secrets"));
            }
            let mut declarations = self.secret_declarations.lock().unwrap_or_else(|error| error.into_inner());
            let entry = declarations.entry(call.mod_id.clone()).or_default();
            for key in keys.iter().filter_map(Value::as_str) {
                if key.is_empty() || key.len() > 128 || entry.len() >= 64 {
                    return Err(HostError::unavailable("secrets"));
                }
                entry.insert(key.to_owned());
            }
            return Ok(Value::Null);
        }
        if call.action == "state" {
            let keys = call.payload.get("keys").and_then(Value::as_array).cloned().unwrap_or_default();
            let mut stored = Vec::new();
            for key in keys.iter().filter_map(Value::as_str) {
                let probe = HostCall {
                    mod_id: call.mod_id.clone(),
                    service: call.service.clone(),
                    action: "has".to_owned(),
                    payload: serde_json::json!({"key":key,"slots":call.payload.get("slots").cloned().unwrap_or(Value::Null)}),
                };
                if let Ok((_, entry)) = self.secret_entry(&probe)
                    && entry.get_password().is_ok()
                {
                    stored.push(json!(key));
                }
            }
            return Ok(json!({"stored":stored,"persistent":true}));
        }

        let (key, entry) = self.secret_entry(call)?;
        let exists = entry.get_password().is_ok();
        let (declared, any_declaration) = self.secret_declared(call, &key);
        if !declared && !exists {
            match call.action.as_str() {
                "get" | "has" if !any_declaration => return Ok(if call.action == "has" { json!(false) } else { Value::Null }),
                _ => return Err(HostError::unavailable("secret-undeclared")),
            }
        }
        match call.action.as_str() {
            "get" => Ok(entry.get_password().map(Value::String).unwrap_or(Value::Null)),
            "set" => {
                match call.payload.get("value") {
                    None | Some(Value::Null) | Some(Value::String(_)) if call.payload.get("value").and_then(Value::as_str).is_none_or(str::is_empty) => {
                        let _ = entry.delete_credential();
                    }
                    Some(Value::String(value)) => {
                        entry.set_password(value).map_err(|_| HostError::unavailable("secrets"))?;
                    }
                    _ => return Err(HostError::unavailable("secrets")),
                }
                Ok(Value::Null)
            }
            "delete" => {
                let _ = entry.delete_credential();
                Ok(Value::Null)
            }
            "has" => Ok(json!(exists)),
            _ => Err(HostError::unavailable("secrets")),
        }
    }

    fn fetch_call(&self, call: &HostCall) -> Result<Value, HostError> {
        let url = call.payload.get("url").and_then(Value::as_str).ok_or_else(|| HostError::unavailable("net.fetch"))?;
        let parsed = url::Url::parse(url).map_err(|_| HostError::unavailable("net.fetch"))?;
        let method = call.payload.get("method").and_then(Value::as_str).unwrap_or("GET").to_ascii_uppercase();
        let source_exempt = call.payload.get("_sourceExempt").and_then(Value::as_bool).unwrap_or(false);
        let asked_timeout_ms = call
            .payload
            .get("timeoutMs")
            .and_then(Value::as_u64)
            .unwrap_or(15_000)
            .max(1_000);
        let timeout_ms = if source_exempt { asked_timeout_ms } else { asked_timeout_ms.min(60_000) };
        let max_body_bytes = if source_exempt { None } else { Some(MAX_RESPONSE_BYTES) };
        // Same verification observability as the main-entry round_trip: host + presence markers
        // + status only, never the URL — query strings carry session artifacts.
        let probe_host = parsed.host_str().unwrap_or_default().to_owned();
        let probe_pot = parsed.query_pairs().any(|(key, _)| key == "pot");
        let probe_range = call
            .payload
            .get("headers")
            .and_then(Value::as_object)
            .is_some_and(|object| object.keys().any(|name| name.eq_ignore_ascii_case("range")));
        let probe_mod = call.mod_id.clone();
        let probe_method = method.clone();
        // Build the fetch executor only when a mod actually fetches. It is then dropped on the
        // QuickJS worker thread, never inside the UI's async teardown context.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| HostError::unavailable("net"))?;
        runtime.block_on(async move {
            let method_name = method.clone();
            let method = method.parse().map_err(|_| HostError::unavailable("net.fetch method"))?;
            let mut request = self.http.request(method, parsed.clone());
            if let Some(headers) = call.payload.get("headers").and_then(Value::as_object) {
                for (name, value) in headers {
                    if let (Ok(name), Ok(value)) = (
                        name.parse::<reqwest::header::HeaderName>(),
                        value.as_str().unwrap_or_default().parse::<reqwest::header::HeaderValue>(),
                    ) {
                        request = request.header(name, value);
                    }
                }
            }
            if !matches!(method_name.as_str(), "GET" | "HEAD")
                && let Some(body) = call.payload.get("body").and_then(Value::as_str)
            {
                request = request.body(body.to_owned());
            }
            request = request.timeout(std::time::Duration::from_millis(timeout_ms));
            let response = request
                .send()
                .await
                .map_err(|error| {
                    tracing::info!(
                        target: "folia-mod-net",
                        mod_id = %probe_mod,
                        method = %probe_method,
                        host = %probe_host,
                        pot = probe_pot,
                        ranged = probe_range,
                        error = %error.without_url(),
                        "mod net fetch failed"
                    );
                    HostError::unavailable("net.fetch")
                })?;
            let status = response.status();
            tracing::info!(
                target: "folia-mod-net",
                mod_id = %probe_mod,
                method = %probe_method,
                host = %probe_host,
                pot = probe_pot,
                ranged = probe_range,
                status = status.as_u16(),
                "mod net fetch"
            );
            let mut headers = serde_json::Map::new();
            for (name, value) in response.headers() {
                if let Ok(value) = value.to_str() {
                    headers.insert(name.as_str().to_owned(), Value::String(value.to_owned()));
                }
            }
            let bytes = response.bytes().await.map_err(|_| HostError::unavailable("net.fetch"))?;
            if max_body_bytes.is_some_and(|limit| bytes.len() > limit) {
                return Err(HostError::unavailable("net-body-too-large"));
            }
            let binary = source_exempt && call.payload.get("responseType").and_then(Value::as_str) == Some("base64");
            let mut result = serde_json::Map::new();
            result.insert("status".to_owned(), json!(status.as_u16()));
            result.insert("statusText".to_owned(), json!(status.canonical_reason().unwrap_or("")));
            result.insert("headers".to_owned(), Value::Object(headers));
            let body_text = String::from_utf8_lossy(&bytes).into_owned();
            result.insert("body".to_owned(), json!(if binary { "" } else { body_text.as_str() }));
            if binary {
                result.insert(
                    "bodyBase64".to_owned(),
                    json!(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)),
                );
            }
            Ok(Value::Object(result))
        })
    }
}

impl RuntimeHost for ProductionHost {
    fn invoke(&self, call: HostCall) -> Result<Value, HostError> {
        match call.service.as_str() {
            "storage" => self.storage_call(&call),
            "folium.params" => self.params_call(&call),
            "pageStore" => self.page_store_call(&call),
            "secrets" | "folium.secrets" => self.secrets_call(&call),
            "net" if call.action == "fetch" => self.fetch_call(&call),
            "i18n" if call.action == "text" => Ok(call.payload.get("key").cloned().unwrap_or(Value::Null)),
            "events" => Ok(Value::Null),
            _ => Err(HostError::unavailable(&call.service)),
        }
    }
}

