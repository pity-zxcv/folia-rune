// LX HTTP requests use the facade client and return bounded callback payloads without exposing local files.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Client, Method};
use serde_json::{Value, json};

use super::{SourceError, crypto};

const MAX_REDIRECTS: usize = 10;
const LX_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

type BoxError = Box<dyn Error + Send + Sync>;

static LOOPBACK_TEST_PORTS: OnceLock<RwLock<BTreeSet<u16>>> = OnceLock::new();

fn loopback_test_ports() -> &'static RwLock<BTreeSet<u16>> {
    LOOPBACK_TEST_PORTS.get_or_init(|| RwLock::new(BTreeSet::new()))
}

#[doc(hidden)]
pub fn permit_loopback_port_for_test(port: u16) {
    if port != 0
        && let Ok(mut ports) = loopback_test_ports().write()
    {
        ports.insert(port);
    }
}

fn loopback_port_permitted_for_test(port: u16) -> bool {
    loopback_test_ports().read().is_ok_and(|ports| ports.contains(&port))
}

fn forbidden_endpoint(address: IpAddr, port: u16) -> bool {
    forbidden_ip(address) && !(address.is_loopback() && loopback_port_permitted_for_test(port))
}

pub(super) fn client() -> Result<Client, SourceError> {
    Client::builder()
        .user_agent(LX_USER_AGENT)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > MAX_REDIRECTS {
                return attempt.error(SsrfError::TooManyRedirects);
            }
            if validate_url(attempt.url().as_str()).is_err() {
                return attempt.error(SsrfError::RedirectTarget);
            }
            attempt.follow()
        }))
        .dns_resolver(PublicResolver)
        .no_proxy()
        .build()
        .map_err(SourceError::Http)
}

#[derive(Debug)]
enum SsrfError {
    TooManyRedirects,
    RedirectTarget,
    ForbiddenAddress(IpAddr),
    NoAddresses,
}

impl fmt::Display for SsrfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyRedirects => f.write_str("too many redirects"),
            Self::RedirectTarget => f.write_str("redirect target is not a public HTTP address"),
            Self::ForbiddenAddress(address) => write!(f, "local and non-public addresses are blocked: {address}"),
            Self::NoAddresses => f.write_str("the host resolved to no addresses"),
        }
    }
}

impl Error for SsrfError {}

struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let resolved = tokio::task::spawn_blocking(move || {
                (host.as_str(), 0).to_socket_addrs().map(|addresses| addresses.collect::<Vec<_>>())
            })
            .await;
            let addresses = match resolved {
                Err(error) => return Err(Box::new(error) as BoxError),
                Ok(Err(error)) => return Err(Box::new(error) as BoxError),
                Ok(Ok(addresses)) => addresses,
            };
            if addresses.is_empty() {
                return Err(Box::new(SsrfError::NoAddresses) as BoxError);
            }
            if let Some(address) = addresses.iter().map(|address| address.ip()).find(|address| forbidden_ip(*address)) {
                return Err(Box::new(SsrfError::ForbiddenAddress(address)) as BoxError);
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

fn forbidden_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => forbidden_ipv4(address),
        IpAddr::V6(address) => forbidden_ipv6(address),
    }
}

fn forbidden_ipv4(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_documentation()
        || address.is_unspecified()
        || address.is_multicast()
        || address.is_broadcast()
        || octets[0] == 0
        || octets[0] >= 240
        || is_cgnat(address)
        || is_benchmarking(address)
}

fn forbidden_ipv6(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return forbidden_ipv4(mapped);
    }
    address.is_loopback()
        || address.is_unspecified()
        || address.is_multicast()
        || address.is_unique_local()
        || address.is_unicast_link_local()
        || is_ipv6_documentation(address)
}

fn is_cgnat(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    octets[0] == 100 && (octets[1] & 0b1100_0000) == 64
}

fn is_benchmarking(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    octets[0] == 198 && (octets[1] & 0b1111_1110) == 18
}

fn is_ipv6_documentation(address: Ipv6Addr) -> bool {
    let segments = address.segments();
    segments[0] == 0x2001 && segments[1] == 0x0db8
}

pub(super) async fn request(client: Client, url: &str, options: &Value) -> Result<Value, SourceError> {
    validate_url(url)?;
    let method = options["method"].as_str().unwrap_or("get").to_ascii_uppercase();
    let method = Method::from_bytes(method.as_bytes()).map_err(|_| SourceError::Protocol)?;
    let timeout = options["timeout"].as_f64().filter(|n| *n > 0.0).unwrap_or(60_000.0).min(60_000.0);
    let mut url = reqwest::Url::parse(url).map_err(|_| SourceError::Protocol)?;
    let headers = options["headers"].as_object();
    let content_type =
        headers.and_then(|h| h.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type"))).map(|(_, v)| v);
    let body = options.get("body").filter(|v| truthy(v));
    let json = body.is_some() && content_type.and_then(Value::as_str) == Some("application/json");
    let data = body
        .or_else(|| options.get("form").filter(|v| truthy(v)))
        .or_else(|| options.get("formData").filter(|v| truthy(v)));
    let bytes = match data {
        Some(data) if options["__raw"] == true => Some(crypto::bytes(data)?),
        Some(_) if method == Method::GET && !json => {
            url.set_query(Some(options["__data"].as_str().ok_or(SourceError::Protocol)?));
            None
        }
        Some(_) => Some(options["__data"].as_str().ok_or(SourceError::Protocol)?.as_bytes().to_vec()),
        None => None,
    };
    let mut request = client.request(method, url).timeout(Duration::from_secs_f64(timeout / 1000.0));
    if let Some(headers) = options["headers"].as_object() {
        for (name, value) in headers {
            if let Some(values) = value.as_array() {
                for value in values {
                    request = request.header(name, text(value));
                }
            } else {
                request = request.header(name, text(value));
            }
        }
    }
    if let Some(bytes) = bytes {
        if content_type.is_none() {
            request = request.header("content-type", "application/x-www-form-urlencoded");
        }
        request = request.body(bytes);
    }
    let mut response = request.send().await.map_err(SourceError::Http)?;
    let status = response.status();
    let headers: serde_json::Map<String, Value> =
        response.headers().iter().map(|(k, v)| (k.to_string(), json!(String::from_utf8_lossy(v.as_bytes())))).collect();
    if response.content_length().is_some_and(|n| n > crypto::BUFFER_LIMIT as u64) {
        return Err(SourceError::Limit);
    }
    let mut raw = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(SourceError::Http)? {
        if raw.len() + chunk.len() > crypto::BUFFER_LIMIT {
            return Err(SourceError::Limit);
        }
        raw.extend_from_slice(&chunk);
    }
    let body = String::from_utf8_lossy(&raw);
    let body = serde_json::from_str::<Value>(&body).unwrap_or_else(|_| json!(body));
    Ok(json!({"statusCode":status.as_u16(),"statusMessage":status.canonical_reason().unwrap_or(""),
        "headers":headers,"bytes":raw.len(),"raw":raw,"body":body}))
}

fn text(value: &Value) -> String {
    value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string())
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        _ => true,
    }
}

pub(super) fn validate_url(url: &str) -> Result<(), SourceError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| SourceError::Protocol)?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(SourceError::Protocol);
    }
    let port = parsed.port_or_known_default().unwrap_or_default();
    if parsed
        .host_str()
        .map(|host| host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(host))
        .and_then(|host| host.parse::<IpAddr>().ok())
        .is_some_and(|address| forbidden_endpoint(address, port))
    {
        return Err(SourceError::Protocol);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_public_literal_addresses_are_rejected() {
        for url in [
            "http://127.0.0.1/",
            "http://10.0.0.1/",
            "http://172.16.0.1/",
            "http://192.168.1.1/",
            "http://169.254.1.1/",
            "http://100.64.0.1/",
            "http://100.127.255.254/",
            "http://0.0.0.0/",
            "http://192.0.2.1/",
            "http://198.51.100.1/",
            "http://203.0.113.1/",
            "http://198.18.0.1/",
            "http://198.19.255.255/",
            "http://224.0.0.1/",
            "http://240.0.0.1/",
            "http://255.255.255.255/",
            "http://[::1]/",
            "http://[::]/",
            "http://[fc00::1]/",
            "http://[fd00::1]/",
            "http://[fe80::1]/",
            "http://[2001:db8::1]/",
            "http://[::ffff:7f00:1]/",
        ] {
            assert!(validate_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn public_literals_and_domain_names_are_not_rejected_by_static_validation() {
        for url in [
            "http://8.8.8.8/",
            "https://1.1.1.1/",
            "http://100.128.0.1/",
            "https://example.invalid/",
            "https://example.com:443/path",
        ] {
            assert!(validate_url(url).is_ok(), "{url}");
        }
    }

    #[test]
    fn loopback_test_permit_is_port_specific() {
        let port = 41987;
        let permitted = format!("http://127.0.0.1:{port}/");
        assert!(validate_url(&permitted).is_err());
        permit_loopback_port_for_test(port);
        assert!(validate_url(&permitted).is_ok());
        assert!(validate_url("http://127.0.0.1/").is_err());
        assert!(validate_url(&format!("http://10.0.0.1:{port}/")).is_err());
    }

    #[tokio::test]
    async fn resolver_rejects_names_that_resolve_to_loopback() {
        let name = match "localhost".parse() {
            Ok(name) => name,
            Err(error) => {
                assert!(false, "localhost fixture did not parse: {error}");
                return;
            }
        };
        assert!(PublicResolver.resolve(name).await.is_err());
    }
}
