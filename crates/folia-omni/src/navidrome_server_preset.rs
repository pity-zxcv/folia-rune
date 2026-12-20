// Navidrome server-preset decisions; storage, HTTP, runtime deployment, and timers are injected.

use serde_json::{Value, json};
use std::future::Future;
use url::Url;

pub const NAVIDROME_PRESET_BOOT_TIMEOUT_MS: u64 = 1500;
pub const NAVIDROME_PRESET_REQUEST_TIMEOUT_MS: u64 = 5000;
pub const PRESET_ENDPOINT: &str = "/api/navidrome-preset";

pub fn can_use_navidrome_server_preset(deployment: Option<&str>) -> bool {
    deployment == Some("docker")
}

pub fn normalize_navidrome_server_url(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    let Ok(parsed) = Url::parse(trimmed) else { return trimmed.to_owned() };
    let mut origin = format!("{}://{}", parsed.scheme(), parsed.host_str().unwrap_or(""));
    if let Some(port) = parsed.port() {
        origin.push(':');
        origin.push_str(&port.to_string());
    }
    format!("{}{}", origin, parsed.path().trim_end_matches('/'))
}

pub fn hash_navidrome_password(password: &str) -> String {
    password.to_owned()
}

pub fn to_navidrome_preset_config(preset: &Value) -> Value {
    json!({
        "serverUrl": preset.get("serverUrl").and_then(Value::as_str).unwrap_or("").trim_end_matches('/'),
        "username": preset.get("username").and_then(Value::as_str).unwrap_or(""),
        "passwordHash": hash_navidrome_password(preset.get("password").and_then(Value::as_str).unwrap_or("")),
    })
}

pub fn is_same_navidrome_credentials(first: &Value, second: &Value) -> bool {
    normalize_navidrome_server_url(first.get("serverUrl").and_then(Value::as_str).unwrap_or(""))
        == normalize_navidrome_server_url(second.get("serverUrl").and_then(Value::as_str).unwrap_or(""))
        && first.get("username") == second.get("username")
        && first.get("passwordHash") == second.get("passwordHash")
}

pub trait NavidromePresetStore {
    fn get_config(&mut self) -> Option<Value>;
    fn config_origin(&mut self) -> String;
    fn preset_dismissed(&mut self) -> bool;
    fn clear_server_profile(&mut self);
    fn save_config(&mut self, config: &Value, origin: &str);
    fn has_enabled_preference(&mut self) -> bool;
    fn set_enabled(&mut self, enabled: bool);
}

fn write_preset(store: &mut dyn NavidromePresetStore, preset: &Value, current: Option<&Value>) {
    let next = to_navidrome_preset_config(preset);
    if current.and_then(|config| config.get("serverUrl")) != next.get("serverUrl")
        || current.and_then(|config| config.get("username")) != next.get("username")
    {
        store.clear_server_profile();
    }
    store.save_config(&next, "server");
}

pub async fn apply_navidrome_server_preset_with<F, Fut>(
    store: &mut dyn NavidromePresetStore,
    wait_ms: Option<u64>,
    fetch_preset: F,
) -> &'static str
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Option<Value>> + Send + 'static,
{
    let before = store.get_config();
    if if before.is_some() { store.config_origin() != "server" } else { store.preset_dismissed() } {
        return "skipped";
    }
    let preset = if let Some(wait_ms) = wait_ms {
        let mut task = tokio::spawn(fetch_preset());
        match tokio::time::timeout(std::time::Duration::from_millis(wait_ms), &mut task).await {
            Ok(Ok(preset)) => preset,
            Ok(Err(_)) | Err(_) => None,
        }
    } else {
        fetch_preset().await
    };
    let Some(preset) = preset else { return "skipped" };
    let current = store.get_config();
    if let Some(current) = current {
        if store.config_origin() != "server" {
            return "skipped";
        }
        if is_same_navidrome_credentials(&current, &to_navidrome_preset_config(&preset)) {
            return "skipped";
        }
        write_preset(store, &preset, Some(&current));
        return "updated";
    }
    if store.preset_dismissed() {
        return "skipped";
    }
    write_preset(store, &preset, None);
    "applied"
}

pub async fn boot_navidrome_server_preset_with<F, Fut>(
    store: &mut dyn NavidromePresetStore,
    fetch_preset: F,
) -> &'static str
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Option<Value>> + Send + 'static,
{
    let result = apply_navidrome_server_preset_with(store, Some(NAVIDROME_PRESET_BOOT_TIMEOUT_MS), fetch_preset).await;
    if result == "applied" && !store.has_enabled_preference() {
        store.set_enabled(true);
    }
    result
}

pub async fn mark_navidrome_config_as_preset_if_matching_with<F, Fut>(
    store: &mut dyn NavidromePresetStore,
    config: &Value,
    fetch_preset: F,
) -> bool
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Option<Value>> + Send + 'static,
{
    let Some(preset) = fetch_preset().await else { return false };
    if !is_same_navidrome_credentials(config, &to_navidrome_preset_config(&preset)) {
        return false;
    }
    let Some(stored) = store.get_config() else { return false };
    if store.config_origin() != "manual" || !is_same_navidrome_credentials(&stored, config) {
        return false;
    }
    store.save_config(&stored, "server");
    true
}

pub async fn restore_navidrome_server_preset_with<F, Fut>(
    store: &mut dyn NavidromePresetStore,
    fetch_preset: F,
) -> Option<Value>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Option<Value>> + Send + 'static,
{
    let preset = fetch_preset().await?;
    let current = store.get_config();
    write_preset(store, &preset, current.as_ref());
    store.get_config()
}
