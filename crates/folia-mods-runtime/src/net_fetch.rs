//! Port of the validation/planning layer of `electron/modSystem/netFetch.cjs`: everything about a
//! `folium.net.fetch` request that is decided before any byte moves — permission, URL, method, timeout
//! clamping, header filtering, body rules, response typing, and the size-limit enforcement contract. The
//! actual transport (Electron `net` upstream; reqwest here) is a host effect behind `NetFetcher`.

use url::Url;

/// `permissionGuarding('folium.net.fetch')` — the permission id itself, per manifest.cjs.
pub const NET_FETCH_PERMISSION: &str = "net.fetch";

pub const NET_FETCH_METHODS: [&str; 6] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"];

/// Limits of an ordinary mod, from `foliumShared.json` `limits.standard.netFetch`.
pub mod standard_limits {
    pub const DEFAULT_TIMEOUT_MS: f64 = 15_000.0;
    pub const MAX_TIMEOUT_MS: Option<f64> = Some(60_000.0);
    pub const MAX_BODY_BYTES: Option<u64> = Some(5 * 1024 * 1024);
    pub const REQUIRES_PERMISSION: bool = true;
}

/// Limits of a source mod, from `limits.source.netFetch`: no permission, no cap, no ceiling.
pub mod source_limits {
    pub const DEFAULT_TIMEOUT_MS: f64 = 15_000.0;
    pub const MAX_TIMEOUT_MS: Option<f64> = None;
    pub const MAX_BODY_BYTES: Option<u64> = None;
    pub const REQUIRES_PERMISSION: bool = false;
}

/// The validated plan of one `net.fetch` call, or upstream's exact failure tag.
#[derive(Clone, Debug, PartialEq)]
pub struct NetFetchPlan {
    pub url: String,
    pub method: String,
    pub timeout_ms: f64,
    pub max_body_bytes: Option<u64>,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    /// `responseType: 'base64'` is honored only for a source mod; the answer then carries `bodyBase64`.
    pub binary_response: bool,
    /// The session partition name a source mod asked for (`options.session` when a string).
    pub session: Option<String>,
    /// Source mods go through the app's network stack (system proxy, certificates); ordinary mods through
    /// the plain fetch path. Upstream: `isSource && sourceFetch`.
    pub through_source_stack: bool,
}

/// `Math.max(1000, Number(options.timeoutMs) || defaultTimeoutMs)`, then the class ceiling. The caller
/// passes the timeout pre-coerced with JS `Number()` semantics (`None` for absent or NaN, which the `||`
/// collapses to the default; note `0` is also falsy and collapses).
pub fn resolve_timeout_ms(asked: Option<f64>, default_ms: f64, max_ms: Option<f64>) -> f64 {
    let asked = asked.filter(|value| *value != 0.0).unwrap_or(default_ms);
    let raised = asked.max(1000.0);
    match max_ms {
        None => raised,
        Some(max) => raised.min(max),
    }
}

/// The pure validation sequence of `invokeModNetFetch`, in upstream's exact order. `is_source` is
/// `hasSourceExemptions(runtime)` — a source mod that registered none of its sources loses the exemptions.
/// `timeout_asked` is `Number(options.timeoutMs)` pre-coerced (None = absent/NaN). `headers` are the mod's
/// entries verbatim; only string values survive, as upstream.
#[allow(clippy::too_many_arguments)]
pub fn plan_net_fetch(
    is_source: bool,
    permissions: &[String],
    url: &str,
    method: Option<&str>,
    timeout_asked: Option<f64>,
    headers: &[(String, String)],
    body: Option<&str>,
    response_type_base64: bool,
    session: Option<&str>,
) -> Result<NetFetchPlan, String> {
    let (default_timeout, max_timeout, max_body) = if is_source {
        (source_limits::DEFAULT_TIMEOUT_MS, source_limits::MAX_TIMEOUT_MS, source_limits::MAX_BODY_BYTES)
    } else {
        (standard_limits::DEFAULT_TIMEOUT_MS, standard_limits::MAX_TIMEOUT_MS, standard_limits::MAX_BODY_BYTES)
    };
    if !is_source && !permissions.iter().any(|permission| permission == NET_FETCH_PERMISSION) {
        return Err(format!("permission-denied:{NET_FETCH_PERMISSION}"));
    }
    let target = Url::parse(url).map_err(|_| "net-invalid-url".to_owned())?;
    if !matches!(target.scheme(), "http" | "https") {
        return Err("net-unsupported-protocol".to_owned());
    }
    let method = method.unwrap_or("GET").to_uppercase();
    if !NET_FETCH_METHODS.contains(&method.as_str()) {
        return Err(format!("net-unsupported-method:{method}"));
    }
    let timeout_ms = resolve_timeout_ms(timeout_asked, default_timeout, max_timeout);
    // `body: method === 'GET' || method === 'HEAD' || typeof options.body !== 'string' ? undefined : options.body`
    // — the caller passes `body` only when it was a string, so the method rule alone decides here.
    let body = if method == "GET" || method == "HEAD" { None } else { body.map(str::to_owned) };
    Ok(NetFetchPlan {
        url: target.as_str().to_owned(),
        method,
        timeout_ms,
        max_body_bytes: max_body,
        // Upstream keeps only string-valued entries; non-string values never reach this interface.
        headers: headers.to_vec(),
        body,
        binary_response: is_source && response_type_base64,
        session: if is_source { session.map(str::to_owned) } else { None },
        through_source_stack: is_source,
    })
}

/// `net-body-too-large` enforcement while reading: the declared Content-Length check first, then the
/// running total. `None` max means a source mod — never too large.
pub fn body_within_limit(max_body_bytes: Option<u64>, received: u64) -> bool {
    max_body_bytes.is_none_or(|max| received <= max)
}

pub const NET_BODY_TOO_LARGE: &str = "net-body-too-large";
pub const NET_TIMEOUT: &str = "net-timeout";
