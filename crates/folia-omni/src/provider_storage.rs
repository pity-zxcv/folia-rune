use serde_json::Value;

pub fn get_provider_cache_key(provider_id: &str, key: &str) -> String {
    format!("online_provider_{provider_id}_{key}")
}

pub fn get_provider_session_key(provider_id: &str, key: &str) -> String {
    format!("online_provider:{provider_id}:{key}")
}

pub async fn get_provider_cache_with_legacy_migration<R, RFut, W, WFut>(
    provider_id: &str,
    key: &str,
    legacy_keys: &[&str],
    read: R,
    write: W,
) -> Option<Value>
where
    R: Fn(&str) -> RFut,
    RFut: std::future::Future<Output = Option<Value>>,
    W: Fn(&str, &Value) -> WFut,
    WFut: std::future::Future<Output = ()>,
{
    let namespaced_key = get_provider_cache_key(provider_id, key);
    if let Some(current) = read(&namespaced_key).await {
        return Some(current);
    }
    for legacy_key in legacy_keys {
        let Some(legacy) = read(legacy_key).await else { continue };
        write(&namespaced_key, &legacy).await;
        return Some(legacy);
    }
    None
}

pub fn read_provider_session_value<R, W>(
    provider_id: &str,
    key: &str,
    legacy_keys: &[&str],
    read: R,
    write: W,
) -> Option<String>
where
    R: Fn(&str) -> Option<String>,
    W: Fn(&str, &str),
{
    let namespaced_key = get_provider_session_key(provider_id, key);
    if let Some(current) = read(&namespaced_key) {
        return Some(current);
    }
    for legacy_key in legacy_keys {
        let Some(legacy) = read(legacy_key) else { continue };
        write(&namespaced_key, &legacy);
        return Some(legacy);
    }
    None
}

pub fn write_provider_session_value<W: Fn(&str, &str)>(provider_id: &str, key: &str, value: &str, write: W) {
    write(&get_provider_session_key(provider_id, key), value);
}

pub fn remove_provider_session_value<R: Fn(&str)>(provider_id: &str, key: &str, legacy_keys: &[&str], remove: R) {
    remove(&get_provider_session_key(provider_id, key));
    for legacy_key in legacy_keys {
        remove(legacy_key);
    }
}
