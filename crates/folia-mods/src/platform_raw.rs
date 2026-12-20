use regex::Regex;
use serde_json::{Value,json};
use std::sync::LazyLock;

pub const MAX_PARAMS_LENGTH:usize=16*1024;

static PARAM_NAME:LazyLock<Regex>=LazyLock::new(||Regex::new(r"^[A-Za-z][A-Za-z0-9_]*$").unwrap());

pub fn platform_error(code:&str)->Value{json!({"name":"Error","message":code,"code":code})}
fn type_error(message:String)->Value{json!({"name":"TypeError","message":message,"code":Value::Null})}

fn is_json_value(value:&Value,depth:usize)->bool{
    if depth>16{return false}
    match value{
        Value::Array(items)=>items.iter().all(|item|is_json_value(item,depth+1)),
        Value::Object(object)=>object.values().all(|item|is_json_value(item,depth+1)),
        _=>true,
    }
}

/// `platform.raw`'s params gate. serde_json has already excluded functions/class instances; JSON numbers
/// are finite in Rust, matching the portable portion of upstream `isJsonValue`.
pub fn check_platform_raw_params(params:Option<&Value>,reserved:&[String])->Result<(),Value>{
    let Some(params)=params else{return Ok(())};
    if !params.is_object(){return Err(type_error("invalid-params: params must be a plain object".into()))}
    for (name,value) in params.as_object().unwrap(){
        if !PARAM_NAME.is_match(name){return Err(type_error(format!("invalid-params: \"{name}\" is no parameter name (letters, digits and _)")))}
        if reserved.iter().any(|reserved|reserved==name){return Err(type_error(format!("invalid-params: \"{name}\" is set by the host")))}
        if !is_json_value(value,0){return Err(type_error(format!("invalid-params: \"{name}\" is not a JSON value")))}
    }
    if serde_json::to_string(params).unwrap_or_default().len()>MAX_PARAMS_LENGTH{return Err(type_error("invalid-params: params are over 16 KB as JSON".into()))}
    Ok(())
}

pub fn validate_platform_raw_arguments(provider_string:bool,endpoint_string:bool)->Result<(),Value>{
    if provider_string&&endpoint_string{Ok(())}else{Err(type_error("invalid-arguments: providerId and endpoint must be strings".into()))}
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum RawAccess{Read,Write,Denied}

/// Endpoint and permission gate, evaluated before params in upstream `platform.raw`.
pub fn check_platform_raw_access(supported:bool,access:Option<RawAccess>,provider_id:&str,permissions:&[String])->Result<(),Value>{
    if !supported{return Err(platform_error("unsupported"))}
    let Some(access)=access else{return Err(platform_error("endpoint-denied"))};
    if access==RawAccess::Denied{return Err(platform_error("endpoint-denied"))}
    let read=format!("platform.{provider_id}.read");
    if !permissions.iter().any(|permission|permission==&read){return Err(platform_error(&format!("permission-denied:{read}")))}
    if access==RawAccess::Write{
        let write=format!("platform.{provider_id}.write");
        if !permissions.iter().any(|permission|permission==&write){return Err(platform_error(&format!("permission-denied:{write}")))}
    }
    Ok(())
}

pub fn describe_platform_raw(supported:bool,backend_name:Option<&str>,backend_version:Option<&str>)->Value{
    if supported{json!({"supported":true,"backend":{"name":backend_name.unwrap_or_default(),"version":backend_version.unwrap_or_default()}})}else{json!({"supported":false})}
}

pub fn platform_failure_code(provider_code:Option<&str>,http_status:Option<u64>,retry_after_present:bool,signed_in:bool)->&'static str{
    match provider_code{
        Some("auth-required")=>if signed_in{"session-expired"}else{"not-signed-in"},
        Some("subscription-required")=>"vip-required",
        Some("unsupported")=>"unsupported",
        _ if http_status==Some(429)||retry_after_present=>"rate-limited",
        _=>"network",
    }
}

pub fn platform_answer(account_key:Option<&str>,body:Value)->Value{
    json!({"body":body,"accountKey":account_key.map(Value::from).unwrap_or(Value::Null)})
}

// ---- rawResponse.ts: credential stripping of platform answers --------------------

/// Deeper than this is no answer a platform gives; what lies below is dropped rather than walked.
pub const RAW_STRIP_MAX_DEPTH: usize = 64;

/// A field whose name says it holds a credential, exactly upstream's shared case-insensitive set.
static CREDENTIAL_FIELD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)cookie|token|passw(?:or)?d|secret|csrf|credential").unwrap());

fn strip_credential_value(value: &Value, depth: usize, own: &[String]) -> Option<Value> {
    match value {
        Value::Null | Value::Bool(_) | Value::String(_) => Some(value.clone()),
        // serde_json numbers are finite, so the upstream non-finite-to-null branch never fires here.
        Value::Number(_) => Some(value.clone()),
        _ if depth >= RAW_STRIP_MAX_DEPTH => None,
        Value::Array(items) => Some(Value::Array(
            items.iter().map(|item| strip_credential_value(item, depth + 1, own).unwrap_or(Value::Null)).collect(),
        )),
        Value::Object(map) => {
            let mut result = serde_json::Map::new();
            for (key, field) in map {
                if CREDENTIAL_FIELD.is_match(key) || own.iter().any(|name| name.eq_ignore_ascii_case(key)) {
                    continue;
                }
                if let Some(kept) = strip_credential_value(field, depth + 1, own) {
                    result.insert(key.clone(), kept);
                }
            }
            Some(Value::Object(result))
        }
    }
}

/// `withoutCredentials`: a copy of a raw answer without its credential fields — the shared names
/// (cookie, token, password, secret, csrf, credential, case-insensitive, at any depth) plus the
/// platform's own `credentialFields`, also compared without case.
pub fn strip_raw_credentials(answer: &Value, platform_fields: &[String]) -> Value {
    strip_credential_value(answer, 0, platform_fields).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strip_removes_shared_credential_names_at_any_depth_without_case() {
        let answer = json!({
            "cookie": "MUSIC_U=secret",
            "data": {
                "token": "t",
                "list": [{ "name": "kept", "csrf_token": "x", "MUSIC_U": "u", "nested": { "refreshToken": "r", "ok": 1 } }],
                "Cookie": "c",
                "password": "p",
                "Passwd": "p2",
                "secretKey": "s",
                "userCredential": "uc"
            }
        });
        let stripped = strip_raw_credentials(&answer, &[]);
        assert_eq!(stripped.get("cookie"), None);
        let data = stripped.get("data").unwrap();
        assert_eq!(data.get("token"), None);
        assert_eq!(data.get("Cookie"), None);
        assert_eq!(data.get("password"), None);
        assert_eq!(data.get("Passwd"), None);
        assert_eq!(data.get("secretKey"), None);
        assert_eq!(data.get("userCredential"), None);
        let row = &data.get("list").unwrap()[0];
        assert_eq!(row.get("name").and_then(Value::as_str), Some("kept"));
        assert_eq!(row.get("csrf_token"), None);
        // MUSIC_U is no shared credential name: it survives without platform fields.
        assert_eq!(row.get("MUSIC_U").and_then(Value::as_str), Some("u"));
        assert_eq!(row.pointer("/nested/refreshToken"), None);
        assert_eq!(row.pointer("/nested/ok").and_then(Value::as_u64), Some(1));
    }

    #[test]
    fn strip_compares_platform_fields_without_case() {
        let answer = json!({ "MUSIC_U": "u", "music_a": "a", "kept": 1 });
        assert_eq!(strip_raw_credentials(&answer, &["MUSIC_U".to_owned(), "MUSIC_A".to_owned()]), json!({ "kept": 1 }));
    }

    #[test]
    fn strip_keeps_scalars_and_nulls_dropped_array_items() {
        assert_eq!(strip_raw_credentials(&json!("plain"), &[]), json!("plain"));
        assert_eq!(strip_raw_credentials(&json!(3), &[]), json!(3));
        assert_eq!(strip_raw_credentials(&json!(null), &[]), json!(null));
        assert_eq!(strip_raw_credentials(&json!(["x", { "token": "t", "v": 2 }]), &[]), json!(["x", { "v": 2 }]));
    }

    #[test]
    fn strip_drops_containers_deeper_than_the_cap() {
        // Build a chain deeper than 64: the object at the cap disappears from its parent,
        // exactly like upstream's undefined-drop in objects.
        let mut deep = json!({ "end": true });
        for _ in 0..80 {
            deep = json!({ "next": deep });
        }
        let stripped = strip_raw_credentials(&deep, &[]);
        let mut depth = 0usize;
        let mut cursor = &stripped;
        while let Some(next) = cursor.get("next") {
            depth += 1;
            cursor = next;
        }
        assert!(depth < 80, "chain survived the depth cap");
        assert!(depth <= RAW_STRIP_MAX_DEPTH, "{depth}");
    }

    #[test]
    fn quota_submit_counts_platform_raw_shape() {
        // The exact allowance shape platform.raw uses upstream: per-mod minute/at-once only.
        let mut quota = crate::FoliumRequestQuota::default();
        let mut starts = Vec::new();
        for _ in 0..crate::PER_MOD_AT_ONCE {
            let (_id, start) = quota.submit("mod-a", "ytm", crate::FoliumSourceOrigin::Host, false, 1000, false);
            starts.push(start);
        }
        assert!(starts.iter().all(|start| *start == crate::QuotaStart::Started));
        // The ninth concurrent request waits for a place rather than failing.
        let (_id, start) = quota.submit("mod-a", "ytm", crate::FoliumSourceOrigin::Host, false, 1000, false);
        assert_eq!(start, crate::QuotaStart::Queued);
        // With per_source false, the source allowance never fills: another mod starts right away.
        let (_id, start) = quota.submit("mod-b", "ytm", crate::FoliumSourceOrigin::Host, false, 1000, false);
        assert_eq!(start, crate::QuotaStart::Started);
    }
}
