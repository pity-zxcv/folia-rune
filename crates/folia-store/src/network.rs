// Application-wide proxy preferences and the process-wide network client policy.

use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::Domain;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    /// Use the operating system's proxy configuration (Windows Internet Settings on Windows).
    #[default]
    System,
    /// Bypass every proxy, including the operating system's.
    Off,
    /// Use one explicit HTTP, HTTPS or SOCKS5 proxy URL.
    Custom,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSettings {
    pub proxy_mode: ProxyMode,
    pub custom_proxy_url: String,
}

impl Domain for NetworkSettings {
    const FILE: &'static str = "network.toml";
    const SCHEMA_VERSION: u32 = 1;
}

/// A proxy URL must be complete and routable. Credentials are intentionally unsupported here so
/// the settings file never becomes a secret store.
pub fn valid_proxy_url(input: &str) -> Result<(), &'static str> {
    let url = reqwest::Url::parse(input.trim()).map_err(|_| "invalid URL")?;
    if !matches!(url.scheme(), "http" | "https" | "socks5" | "socks5h") {
        return Err("scheme must be http, https, socks5 or socks5h");
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err("missing host");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("proxy credentials are not supported");
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("proxy URL cannot have a query or fragment");
    }
    Ok(())
}

impl NetworkSettings {
    pub fn proxy_valid(&self) -> bool {
        self.proxy_mode != ProxyMode::Custom || valid_proxy_url(&self.custom_proxy_url).is_ok()
    }
}

/// The proxy session read from the operating system at the moment a client is
/// built. On Windows this is HKCU Internet Settings (`ProxyEnable`,
/// `ProxyServer`, `ProxyOverride`, `AutoConfigURL`); elsewhere the conventional
/// environment proxy variables are read. Kept serializable for diagnostics/E2E.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemProxyConfig {
    pub source: String,
    pub readable: bool,
    pub enabled: bool,
    pub server: String,
    pub bypass: String,
    pub http_url: Option<String>,
    pub https_url: Option<String>,
    pub pac_url: Option<String>,
    pub error: Option<String>,
}

impl SystemProxyConfig {
    pub fn is_active(&self) -> bool {
        self.enabled && (self.http_url.is_some() || self.https_url.is_some())
    }
}

fn normalize_proxy_endpoint(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if value.contains("://") {
        valid_proxy_url(value).ok().map(|()| value.to_owned())
    } else {
        let candidate = format!("http://{value}");
        valid_proxy_url(&candidate).ok().map(|()| candidate)
    }
}

fn normalize_windows_bypass(raw: &str) -> String {
    let mut entries: Vec<String> = raw
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty() && *entry != "<local>")
        .map(|entry| {
            if let Some(rest) = entry.strip_prefix("*.") {
                format!(".{rest}")
            } else {
                entry.to_owned()
            }
        })
        .collect();
    for loopback in ["localhost", "127.0.0.1", "::1"] {
        if !entries.iter().any(|entry| entry == loopback) {
            entries.push(loopback.to_owned());
        }
    }
    entries.join(",")
}

/// Pure parser for Windows Internet Settings values; exposed for offline unit
/// tests and for E2E diagnostics of the values the host actually read.
pub fn parse_windows_proxy(
    enabled: bool,
    raw_server: &str,
    raw_bypass: &str,
    pac_url: Option<String>,
) -> SystemProxyConfig {
    let server = raw_server.trim().to_owned();
    let bypass_raw = raw_bypass.trim().to_owned();
    let pac_url = pac_url.filter(|url| !url.trim().is_empty());
    let mut http_url = None;
    let mut https_url = None;
    if enabled && !server.is_empty() {
        if server.contains('=') {
            for part in server.split(';') {
                let Some((scheme, endpoint)) = part.split_once('=') else { continue };
                let parsed = normalize_proxy_endpoint(endpoint);
                match scheme.trim().to_ascii_lowercase().as_str() {
                    "http" => http_url = parsed,
                    "https" => https_url = parsed,
                    "socks" => {
                        if parsed.is_some() {
                            let raw = endpoint.trim();
                            let socks = if raw.contains("://") {
                                raw.to_owned()
                            } else {
                                format!("socks5://{raw}")
                            };
                            if valid_proxy_url(&socks).is_ok() {
                                http_url = http_url.or_else(|| Some(socks.clone()));
                                https_url = https_url.or_else(|| Some(socks));
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else if let Some(url) = normalize_proxy_endpoint(&server) {
            http_url = Some(url.clone());
            https_url = Some(url);
        }
    }
    SystemProxyConfig {
        source: "windows-registry".to_owned(),
        readable: true,
        enabled,
        server,
        bypass: if enabled { normalize_windows_bypass(&bypass_raw) } else { String::new() },
        http_url,
        https_url,
        pac_url,
        error: None,
    }
}

#[cfg(windows)]
fn read_platform_proxy() -> SystemProxyConfig {
    let key = match windows_registry::CURRENT_USER.open("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings") {
        Ok(key) => key,
        Err(error) => {
            return SystemProxyConfig {
                source: "windows-registry".to_owned(),
                readable: false,
                error: Some(error.to_string()),
                ..Default::default()
            };
        }
    };
    let enabled = key.get_u32("ProxyEnable").unwrap_or(0) != 0;
    let server = key.get_string("ProxyServer").unwrap_or_default();
    let bypass = key.get_string("ProxyOverride").unwrap_or_default();
    let pac_url = key.get_string("AutoConfigURL").ok().filter(|url| !url.trim().is_empty());
    parse_windows_proxy(enabled, &server, &bypass, pac_url)
}

#[cfg(not(windows))]
fn read_platform_proxy() -> SystemProxyConfig {
    let read = |names: &[&str]| -> Option<String> {
        names.iter().find_map(|name| std::env::var(name).ok().filter(|value| !value.trim().is_empty()))
    };
    let http = read(&["HTTP_PROXY", "http_proxy"]).and_then(|value| normalize_proxy_endpoint(&value));
    let https = read(&["HTTPS_PROXY", "https_proxy"]).and_then(|value| normalize_proxy_endpoint(&value));
    let all = read(&["ALL_PROXY", "all_proxy"]).and_then(|value| normalize_proxy_endpoint(&value));
    let http_url = http.or_else(|| all.clone());
    let https_url = https.or(all);
    let bypass = normalize_windows_bypass(&read(&["NO_PROXY", "no_proxy"]).unwrap_or_default());
    let enabled = http_url.is_some() || https_url.is_some();
    SystemProxyConfig {
        source: "environment".to_owned(),
        readable: true,
        enabled,
        server: String::new(),
        bypass: if enabled { bypass } else { String::new() },
        http_url,
        https_url,
        pac_url: None,
        error: None,
    }
}

/// Reads the current system proxy session (Windows Internet Settings on
/// Windows). A failed registry read is reported as `readable=false` and fails
/// safe to direct traffic rather than blocking outbound requests.
pub fn system_proxy_settings() -> SystemProxyConfig {
    read_platform_proxy()
}

static ACTIVE: RwLock<Option<NetworkSettings>> = RwLock::new(None);

/// Called once by the executable after loading settings and whenever the proxy
/// preference changes. Library users keep the safe system default otherwise.
pub fn install_active_network(settings: NetworkSettings) {
    if let Ok(mut active) = ACTIVE.write() {
        *active = Some(settings);
    }
}

pub fn active_network() -> NetworkSettings {
    ACTIVE.read().ok().and_then(|active| active.clone()).unwrap_or_default()
}

fn with_bypass(proxy: reqwest::Proxy, bypass: &str) -> reqwest::Proxy {
    proxy.no_proxy(reqwest::NoProxy::from_string(bypass))
}

fn apply_system_proxy(builder: reqwest::ClientBuilder, system: &SystemProxyConfig) -> reqwest::ClientBuilder {
    if system.error.is_some() || !system.is_active() {
        return builder.no_proxy();
    }
    let bypass = if system.bypass.is_empty() {
        normalize_windows_bypass("")
    } else {
        system.bypass.clone()
    };
    match (&system.http_url, &system.https_url) {
        (Some(http), Some(https)) if http != https => {
            let mut builder = builder;
            if let Ok(proxy) = reqwest::Proxy::http(http) {
                builder = builder.proxy(with_bypass(proxy, &bypass));
            }
            if let Ok(proxy) = reqwest::Proxy::https(https) {
                builder = builder.proxy(with_bypass(proxy, &bypass));
            }
            builder
        }
        (Some(http), _) if system.https_url.is_none() => match reqwest::Proxy::http(http) {
            Ok(proxy) => builder.proxy(with_bypass(proxy, &bypass)),
            Err(_) => builder.no_proxy(),
        },
        (_, Some(https)) if system.http_url.is_none() => match reqwest::Proxy::https(https) {
            Ok(proxy) => builder.proxy(with_bypass(proxy, &bypass)),
            Err(_) => builder.no_proxy(),
        },
        _ => match SystemProxyConfig::is_active(system) {
            true => {
                let url = system.https_url.as_deref().or(system.http_url.as_deref()).unwrap_or_default();
                match reqwest::Proxy::all(url) {
                    Ok(proxy) => builder.proxy(with_bypass(proxy, &bypass)),
                    Err(_) => builder.no_proxy(),
                }
            }
            false => builder.no_proxy(),
        },
    }
}

/// Applies the process-wide proxy choice to a reqwest builder. System mode
/// reads the Windows Internet Settings / environment proxy session; custom
/// invalid settings fail safe to no proxy.
pub fn apply_active_proxy(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let settings = active_network();
    match settings.proxy_mode {
        ProxyMode::System => apply_system_proxy(builder, &system_proxy_settings()),
        ProxyMode::Off => builder.no_proxy(),
        ProxyMode::Custom => match reqwest::Proxy::all(settings.custom_proxy_url.trim()) {
            Ok(proxy) if valid_proxy_url(&settings.custom_proxy_url).is_ok() => {
                // Custom proxies still leave loopback traffic direct, as browsers do.
                builder.proxy(with_bypass(proxy, &normalize_windows_bypass("")))
            }
            _ => builder.no_proxy(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_supported_proxy_schemes() {
        for url in ["http://localhost:8080", "https://proxy.example:8443", "socks5://127.0.0.1:1080", "socks5h://proxy"]
        {
            assert_eq!(valid_proxy_url(url), Ok(()));
        }
    }

    #[test]
    fn rejects_unsupported_or_secret_urls() {
        for url in ["ftp://proxy", "http://user:pass@proxy:8080", "http://proxy?x=1", "not a url"] {
            assert!(valid_proxy_url(url).is_err());
        }
    }

    #[test]
    fn parses_windows_registry_proxy_values() {
        let plain = parse_windows_proxy(true, "proxy.example:8080", "localhost;<local>;*.internal.test", None);
        assert_eq!(plain.source, "windows-registry");
        assert!(plain.readable && plain.enabled && plain.is_active());
        assert_eq!(plain.http_url.as_deref(), Some("http://proxy.example:8080"));
        assert_eq!(plain.https_url.as_deref(), Some("http://proxy.example:8080"));
        assert!(plain.bypass.contains(".internal.test"));
        assert!(plain.bypass.contains("127.0.0.1"));

        let per_scheme = parse_windows_proxy(true, "http=http://p1:8080;https=https://p2:8443", "", None);
        assert_eq!(per_scheme.http_url.as_deref(), Some("http://p1:8080"));
        assert_eq!(per_scheme.https_url.as_deref(), Some("https://p2:8443"));

        let disabled = parse_windows_proxy(false, "proxy.example:8080", "x", None);
        assert!(!disabled.enabled && !disabled.is_active());
        assert!(disabled.http_url.is_none());
    }

    #[test]
    fn current_system_session_is_readable_and_reversible() {
        let first = system_proxy_settings();
        let second = system_proxy_settings();
        assert!(first.readable);
        assert_eq!(first, second);
        assert!(matches!(first.source.as_str(), "windows-registry" | "environment"));
        if first.enabled {
            assert!(first.is_active() || first.http_url.is_none());
        }
    }

    #[test]
    fn active_network_round_trips_and_client_builds() {
        install_active_network(NetworkSettings { proxy_mode: ProxyMode::Off, custom_proxy_url: String::new() });
        assert_eq!(active_network().proxy_mode, ProxyMode::Off);
        let _ = apply_active_proxy(reqwest::Client::builder());
        install_active_network(NetworkSettings {
            proxy_mode: ProxyMode::Custom,
            custom_proxy_url: "http://127.0.0.1:9".to_owned(),
        });
        let _ = apply_active_proxy(reqwest::Client::builder());
        install_active_network(NetworkSettings::default());
    }
}
