use serde_json::{Value,json};

pub fn unsupported_auth(provider_id:&str,capability:&str)->Value{
    json!({"name":"OnlineProviderError","message":format!("{capability} is not supported by {provider_id}"),"code":"unsupported","providerId":provider_id})
}

/// `resolveLoginMethods`: a dynamic resolver replaces the static declaration entirely.
pub fn resolve_login_methods(static_methods:Option<Vec<Value>>,resolved_methods:Option<Vec<Value>>)->Vec<Value>{
    resolved_methods.or(static_methods).unwrap_or_default()
}

pub fn confirms_login_in_browser(open_login_page:bool,create_qr:bool)->bool{open_login_page&&!create_qr}

/// Presence plus a strict `=== true` answer: any absent or non-true answer is false.
pub fn opens_login_page_itself(answer:Option<bool>)->bool{answer==Some(true)}

/// `startLogin` support gate: a starter is not enough unless either QR creation or browser opening exists.
pub fn validate_start_login(provider_id:&str,start_login:bool,create_qr:bool,open_login_page:bool)->Result<(),Value>{
    if start_login&&(create_qr||open_login_page){Ok(())}else{Err(unsupported_auth(provider_id,"qr-login"))}
}

pub fn validate_submit_login_form(provider_id:&str,submit_login_form:bool)->Result<(),Value>{
    if submit_login_form{Ok(())}else{Err(unsupported_auth(provider_id,"form-login"))}
}

pub fn qr_start_result(key:&str,image_url:Option<String>)->Value{json!({"key":key,"imageUrl":image_url.unwrap_or_default()})}

pub fn diagnostics_or_unavailable(result:Result<Vec<Value>,String>)->Vec<Value>{
    result.unwrap_or_else(|message|vec![json!({"text":format!("provider diagnostics unavailable: {message}")})])
}
