use serde_json::{Map, Value, json};
use url::Url;

pub const WEB_RELAY_WAIT_MS: u64 = 6_000;

pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn lyric_fallback_relay_web_url(url: &str) -> String {
    format!("/api/lyric-proxy?url={}&use=fallback", encode_uri_component(url))
}

pub fn lyric_fallback_host_of(url: &str) -> String {
    match Url::parse(url) {
        Ok(url) => {
            let host = url.host_str().unwrap_or_default();
            match url.port() {
                Some(port) => format!("{host}:{port}"),
                None => host.to_owned(),
            }
        }
        Err(_) => "an unreadable address".to_owned(),
    }
}

pub fn relay_reason_of(text: &str) -> String {
    text.split('\n').next().unwrap_or_default().trim().chars().take(160).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricFallbackRequestError {
    pub kind: &'static str,
    pub message: String,
    pub http_status: Option<u64>,
}

pub fn settle_lyric_fallback_response(
    host: &str,
    status: u64,
    relay: Option<&str>,
    text: &str,
) -> Result<Value, LyricFallbackRequestError> {
    if relay == Some("refused") {
        return Err(LyricFallbackRequestError {
            kind: "refused",
            message: format!("{host}: the relay refused the request ({})", relay_reason_of(text)),
            http_status: None,
        });
    }
    if relay == Some("failed") {
        return Err(LyricFallbackRequestError {
            kind: "network",
            message: format!("{host}: not reached ({status}, {})", relay_reason_of(text)),
            http_status: None,
        });
    }
    if status == 429 || status == 403 {
        return Err(LyricFallbackRequestError {
            kind: "rate-limited",
            message: format!("{host}: answered {status}"),
            http_status: Some(status),
        });
    }
    if status >= 500 || (300..400).contains(&status) {
        return Err(LyricFallbackRequestError {
            kind: "network",
            message: format!("{host}: answered {status}"),
            http_status: Some(status),
        });
    }
    if !(200..300).contains(&status) {
        return Err(LyricFallbackRequestError {
            kind: "http",
            message: format!("{host}: answered {status}"),
            http_status: Some(status),
        });
    }
    Ok(json!({"status":status,"text":text}))
}

pub fn lyric_fallback_request_init(method: Option<&str>, headers: Option<&Value>, body: Option<&str>) -> Value {
    let mut init = Map::new();
    init.insert("method".to_owned(), json!(method.unwrap_or("GET")));
    init.insert("headers".to_owned(), headers.cloned().unwrap_or_else(|| json!({})));
    if let Some(body) = body {
        init.insert("body".to_owned(), json!(body));
    }
    init.insert("use".to_owned(), json!("fallback"));
    Value::Object(init)
}

pub fn lyric_fallback_network_error(host: &str) -> LyricFallbackRequestError {
    LyricFallbackRequestError {
        kind: "network",
        message: format!("{host}: the relay was not reached"),
        http_status: None,
    }
}
