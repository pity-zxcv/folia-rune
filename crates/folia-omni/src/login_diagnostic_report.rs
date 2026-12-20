use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;
use std::sync::OnceLock;

pub const LOGIN_TIMELINE_LIMIT: usize = 60;
const FOLIA_NEW_ISSUE_URL: &str = "https://github.com/chthollyphile/folia-major/issues/new";
const MAX_ISSUE_URL_LENGTH: usize = 7000;

#[derive(Clone, Debug, PartialEq)]
pub struct LoginDiagnosticLine {
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DiagnosticValue {
    Text(String),
    Number(f64),
    Bool(bool),
    Null,
    Undefined,
    Line(LoginDiagnosticLine),
    Other(Value),
}

fn whitespace_newline_regex() -> &'static regex::Regex {
    static REGEX: OnceLock<regex::Regex> = OnceLock::new();
    REGEX.get_or_init(|| regex::Regex::new(r"\s*\n\s*").unwrap())
}

fn on_one_line(text: Option<&str>) -> String {
    whitespace_newline_regex().replace_all(text.unwrap_or(""), " / ").into_owned()
}

fn js_number(number: f64) -> String {
    if number.fract() == 0.0 && number.is_finite() { format!("{number:.0}") } else { number.to_string() }
}

fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::Bool(value)) => value.to_string(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::String(value)) => value.clone(),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| if value.is_null() { String::new() } else { js_string(Some(value)) })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

fn diagnostic_value(value: Option<&DiagnosticValue>) -> String {
    match value {
        Some(DiagnosticValue::Number(number)) => js_number(*number),
        Some(DiagnosticValue::Bool(boolean)) => boolean.to_string(),
        None | Some(DiagnosticValue::Undefined) | Some(DiagnosticValue::Null) => "-".to_owned(),
        Some(DiagnosticValue::Line(line)) => line.text.clone(),
        Some(DiagnosticValue::Other(value)) => on_one_line(Some(&js_string(Some(value)))),
        Some(DiagnosticValue::Text(text)) => on_one_line(Some(text)),
    }
}

/// Builds one immutable provider diagnostic line. `template` distinguishes upstream tagged-template use from ordinary calls.
pub fn diagnostic_line(fixed: &[&str], values: &[DiagnosticValue], template: bool) -> LoginDiagnosticLine {
    let text = if template {
        let mut text = fixed.first().copied().unwrap_or("").to_owned();
        for (index, part) in fixed.iter().enumerate().skip(1) {
            text.push_str(&diagnostic_value(values.get(index - 1)));
            text.push_str(part);
        }
        text
    } else {
        let joined = fixed
            .iter()
            .enumerate()
            .map(|(index, part)| {
                let mut text = String::new();
                if index > 0 {
                    text.push_str(&match values.get(index - 1) {
                        Some(DiagnosticValue::Text(value)) => value.clone(),
                        Some(DiagnosticValue::Number(value)) => js_number(*value),
                        Some(DiagnosticValue::Bool(value)) => value.to_string(),
                        Some(DiagnosticValue::Null) => "null".to_owned(),
                        Some(DiagnosticValue::Line(line)) => line.text.clone(),
                        Some(DiagnosticValue::Other(value)) => js_string(Some(value)),
                        None | Some(DiagnosticValue::Undefined) => "undefined".to_owned(),
                    });
                }
                text.push_str(part);
                text
            })
            .collect::<Vec<_>>()
            .join("");
        on_one_line(Some(&joined))
    };
    LoginDiagnosticLine { text }
}

fn format_provider_line(line: &Value) -> String {
    if let Some(text) = line.get("$diagnosticLine").and_then(Value::as_str) {
        return text.to_owned();
    }
    on_one_line(Some(&js_string(Some(line))))
}

pub fn format_diagnostic_clock(at: f64) -> String {
    DateTime::<Utc>::from_timestamp_millis(at as i64)
        .map(|time| time.format("%H:%M:%S%.3f").to_string())
        .unwrap_or_else(|| "Invalid Date".to_owned())
}

fn format_detail_value(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => {
            if text.is_empty() || text.chars().any(char::is_whitespace) {
                serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned())
            } else {
                text.clone()
            }
        }
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(boolean)) => boolean.to_string(),
        Some(Value::Null) => "null".to_owned(),
        None => "undefined".to_owned(),
        Some(other) => serde_json::to_string(other).unwrap_or_else(|_| js_string(Some(other))),
    }
}

fn object_entries<'a>(value: Option<&'a Value>) -> Vec<(&'a String, &'a Value)> {
    value.and_then(Value::as_object).map(|object| object.iter().collect()).unwrap_or_default()
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn json_print(value: Option<&Value>) -> String {
    js_string(value)
}

fn format_timeline_event(event: &Value) -> String {
    let fields = object_entries(event.get("detail"))
        .into_iter()
        .map(|(key, value)| format!("{key}={}", format_detail_value(Some(value))))
        .collect::<Vec<_>>();
    let mut line = format!(
        "  {} {}",
        format_diagnostic_clock(event.get("at").and_then(Value::as_f64).unwrap_or(f64::NAN)),
        event.get("event").and_then(Value::as_str).unwrap_or("")
    );
    for field in fields {
        line.push(' ');
        line.push_str(&field);
    }
    line
}

fn format_login_failure(failure: &Value) -> Vec<String> {
    let case = failure.get("case").cloned().unwrap_or(Value::Null);
    let facts = object_entries(failure.get("facts"))
        .into_iter()
        .filter(|(key, _)| key.as_str() != "case")
        .map(|(key, value)| format!("{key}={}", format_detail_value(Some(value))))
        .collect::<Vec<_>>()
        .join(" ");
    vec![
        format!(
            "case: {} (kind {}) at {}",
            case.get("id").and_then(Value::as_str).unwrap_or("undefined"),
            case.get("kind").and_then(Value::as_str).unwrap_or("undefined"),
            format_diagnostic_clock(failure.get("at").and_then(Value::as_f64).unwrap_or(f64::NAN))
        ),
        format!("facts: {facts}"),
    ]
}

fn said(value: Option<&Value>) -> String {
    on_one_line(value.and_then(Value::as_str))
}

fn without_proxy_password(text: &str) -> String {
    static REGEX: OnceLock<regex::Regex> = OnceLock::new();
    REGEX.get_or_init(|| regex::Regex::new(r"(//)[^\s/@]+@").unwrap()).replace_all(text, "${1}***@").into_owned()
}

fn format_self_check_error(error: &Value) -> String {
    let code = error.get("code").filter(|code| !code.is_null()).and_then(Value::as_str).unwrap_or("error");
    let phase = error.get("phase").and_then(Value::as_str).filter(|phase| !phase.is_empty());
    format!("{}{}: {}", code, phase.map(|phase| format!(" at {phase}")).unwrap_or_default(), said(error.get("message")))
}

fn format_self_check_host(host: &Value) -> Vec<String> {
    let mut lines = vec![format!("  {}", host.get("host").and_then(Value::as_str).unwrap_or(""))];
    let dns = host.get("dns").cloned().unwrap_or(Value::Null);
    let dns_line = if truthy(dns.get("error")) {
        format!("dns: {} ({}ms)", format_self_check_error(dns.get("error").unwrap()), json_print(dns.get("durationMs")))
    } else {
        let addresses = dns
            .get("addresses")
            .and_then(Value::as_array)
            .map(|addresses| {
                addresses
                    .iter()
                    .map(|item| {
                        format!(
                            "{} (v{})",
                            item.get("address").and_then(Value::as_str).unwrap_or(""),
                            item.get("family").cloned().unwrap_or(Value::Null)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|addresses| !addresses.is_empty())
            .unwrap_or_else(|| "no address".to_owned());
        format!(
            "dns: {}ms → {}{}",
            json_print(dns.get("durationMs")),
            addresses,
            if truthy(dns.get("fakeIp")) { " [fake-ip]" } else { "" }
        )
    };
    let mut body = vec![dns_line];
    if let Some(connections) = host.get("connections").and_then(Value::as_array) {
        for connection in connections {
            let tcp = connection
                .get("tcpMs")
                .filter(|tcp| !tcp.is_null())
                .map(|tcp| json_print(Some(tcp)))
                .unwrap_or_else(|| "-".to_owned());
            let tls = connection
                .get("tlsMs")
                .filter(|tls| !tls.is_null())
                .filter(|tls| tls.is_number())
                .map(|tls| {
                    format!(
                        ", tls {}ms{}",
                        json_print(Some(tls)),
                        connection
                            .get("protocol")
                            .and_then(Value::as_str)
                            .filter(|protocol| !protocol.is_empty())
                            .map(|protocol| format!(" {protocol}"))
                            .unwrap_or_default()
                    )
                })
                .unwrap_or_default();
            let error = connection
                .get("error")
                .filter(|error| truthy(Some(error)))
                .map(|error| format!(" → {}", format_self_check_error(error)))
                .unwrap_or_default();
            body.push(format!(
                "v{} {}: tcp {}ms{}{}",
                connection.get("family").cloned().unwrap_or(Value::Null),
                connection.get("address").and_then(Value::as_str).unwrap_or(""),
                tcp,
                tls,
                error
            ));
        }
    }
    let https_line = host
        .get("https")
        .filter(|https| !https.is_null())
        .map(|https| {
            if truthy(https.get("error")) {
                format!(
                    "https: {} ({}ms)",
                    format_self_check_error(https.get("error").unwrap()),
                    json_print(https.get("durationMs"))
                )
            } else {
                format!(
                    "https: HTTP {} in {}ms{}{}",
                    https
                        .get("httpStatus")
                        .filter(|status| !status.is_null())
                        .map(|status| js_string(Some(status)))
                        .unwrap_or_else(|| "?".to_owned()),
                    json_print(https.get("durationMs")),
                    https
                        .get("remote")
                        .filter(|remote| truthy(Some(remote)))
                        .map(|remote| format!(
                            " via {} (v{})",
                            remote.get("address").and_then(Value::as_str).unwrap_or(""),
                            remote.get("family").cloned().unwrap_or(Value::Null)
                        ))
                        .unwrap_or_default(),
                    https
                        .get("clockSkewMs")
                        .filter(|skew| !skew.is_null())
                        .and_then(Value::as_f64)
                        .map(|skew| format!(", clock skew {:.1}s", skew / 1000.0))
                        .unwrap_or_default()
                )
            }
        })
        .unwrap_or_default();
    if !https_line.is_empty() {
        body.push(https_line);
    }
    lines.extend(body.into_iter().filter(|line| !line.is_empty()).map(|line| format!("    {line}")));
    lines
}

/// Formats the proactive login self-check section.
pub fn format_login_self_check(self_check: Option<&Value>) -> Vec<String> {
    let Some(self_check) = self_check.filter(|check| !check.is_null()) else {
        return vec!["self-check: not run".to_owned()];
    };
    match self_check.get("status").and_then(Value::as_str) {
        Some("running") => return vec!["self-check: still running when the report was generated".to_owned()],
        Some("failed") => return vec![format!("self-check: failed ({})", said(self_check.get("message")))],
        _ => {}
    }
    let result = self_check.get("result").cloned().unwrap_or(Value::Null);
    let verdict = self_check.get("verdict").cloned().unwrap_or(Value::Null);
    let mut lines = vec![
        format!(
            "self-check: {}, {}ms",
            result.get("runtime").and_then(Value::as_str).unwrap_or(""),
            json_print(result.get("durationMs"))
        ),
        format!(
            "  verdict: {}{}{}",
            verdict.get("kind").and_then(Value::as_str).unwrap_or(""),
            verdict
                .get("detail")
                .and_then(Value::as_str)
                .filter(|detail| !detail.is_empty())
                .map(|detail| format!(" ({})", on_one_line(Some(detail))))
                .unwrap_or_default(),
            verdict
                .get("proxy")
                .and_then(Value::as_str)
                .filter(|proxy| !proxy.is_empty())
                .map(|proxy| format!("; proxy: {proxy}"))
                .unwrap_or_default()
        ),
    ];
    if let Some(backend) = result.get("backend").filter(|backend| truthy(Some(backend))) {
        let probe = backend.get("probe").filter(|probe| truthy(Some(probe)));
        let probe_text = probe
            .map(|probe| {
                if truthy(probe.get("ok")) {
                    format!(
                        "; GET / → HTTP {} in {}ms",
                        probe
                            .get("httpStatus")
                            .filter(|status| !status.is_null())
                            .map(|status| js_string(Some(status)))
                            .unwrap_or_else(|| "?".to_owned()),
                        json_print(probe.get("durationMs"))
                    )
                } else {
                    format!(
                        "; GET / → {}",
                        probe
                            .get("error")
                            .filter(|error| truthy(Some(error)))
                            .map(|error| format_self_check_error(error))
                            .unwrap_or_else(|| "failed".to_owned())
                    )
                }
            })
            .unwrap_or_default();
        lines.push(format!(
            "  backend: {}{}{}{}",
            backend.get("status").and_then(Value::as_str).unwrap_or(""),
            backend
                .get("url")
                .and_then(Value::as_str)
                .filter(|url| !url.is_empty())
                .map(|url| format!(" {}", on_one_line(Some(url))))
                .or_else(|| {
                    backend
                        .get("port")
                        .filter(|port| truthy(Some(port)))
                        .map(|port| format!(" 127.0.0.1:{}", js_string(Some(port))))
                })
                .unwrap_or_default(),
            backend
                .get("error")
                .and_then(Value::as_str)
                .filter(|error| !error.is_empty())
                .map(|error| format!(" error={}", serde_json::to_string(&on_one_line(Some(error))).unwrap()))
                .unwrap_or_default(),
            probe_text
        ));
    }
    if let Some(store) = result.get("credentialStore").filter(|store| truthy(Some(store))) {
        lines.push(if truthy(store.get("error")) {
            format!("  credential store: error {}", serde_json::to_string(&said(store.get("error"))).unwrap())
        } else {
            format!(
                "  credential store: encryption={}{}",
                if truthy(store.get("encryptionAvailable")) { "yes" } else { "no" },
                store
                    .get("backend")
                    .and_then(Value::as_str)
                    .filter(|backend| !backend.is_empty())
                    .map(|backend| format!(" backend={backend}"))
                    .unwrap_or_default()
            )
        });
    }
    if let Some(proxy) = result.get("proxy").filter(|proxy| truthy(Some(proxy))) {
        let env = object_entries(proxy.get("env"))
            .into_iter()
            .map(|(name, value)| format!("{name}={}", without_proxy_password(&said(Some(value)))))
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(format!(
            "  proxy: env {}; system {}",
            if env.is_empty() { "none" } else { &env },
            proxy
                .get("system")
                .filter(|system| truthy(Some(system)))
                .map(|system| without_proxy_password(&said(Some(system))))
                .unwrap_or_else(|| "unknown".to_owned())
        ));
    }
    if let Some(hosts) = result.get("hosts").and_then(Value::as_array) {
        for host in hosts {
            lines.extend(format_self_check_host(host));
        }
    }
    lines
}

fn iso_timestamp(at: f64) -> String {
    DateTime::<Utc>::from_timestamp_millis(at as i64)
        .map(|time| time.to_rfc3339_opts(SecondsFormat::Millis, true))
        .unwrap_or_else(|| "Invalid Date".to_owned())
}

/// Formats one QR-login diagnostic report as paste-ready Markdown.
pub fn format_login_diagnostic_report(input: &Value) -> String {
    let mut lines = vec![
        "### Folia QR login diagnostics".to_owned(),
        String::new(),
        "```text".to_owned(),
        format!("generated: {}", iso_timestamp(input.get("generatedAt").and_then(Value::as_f64).unwrap_or(f64::NAN))),
        format!("app: {}", input.get("appVersion").and_then(Value::as_str).unwrap_or("unknown")),
    ];
    if let Some(build) = input.get("build").and_then(Value::as_str).filter(|build| !build.is_empty()) {
        lines.push(format!("build: {build}"));
    }
    if let Some(origin) = input.get("origin").and_then(Value::as_str).filter(|origin| !origin.is_empty()) {
        lines.push(format!("origin: {origin}"));
    }
    let provider_id = input.get("providerId").and_then(Value::as_str).unwrap_or("");
    lines.push(format!(
        "user agent: {}",
        input.get("userAgent").and_then(Value::as_str).filter(|agent| !agent.is_empty()).unwrap_or("unknown")
    ));
    lines.push(format!(
        "provider: {provider_id}{}",
        input
            .get("methodId")
            .and_then(Value::as_str)
            .filter(|method| !method.is_empty())
            .map(|method| format!(" (method {method})"))
            .unwrap_or_default()
    ));
    lines.push(format!("failure: {}", input.get("failure").and_then(Value::as_str).unwrap_or("none")));
    if let Some(login_failure) = input.get("loginFailure").filter(|failure| truthy(Some(failure))) {
        lines.extend(format_login_failure(login_failure));
    }
    let timeline = input.get("timeline").and_then(Value::as_array).cloned().unwrap_or_default();
    lines.push(format!("QR session timeline ({}, UTC):", timeline.len()));
    if timeline.is_empty() {
        lines.push("  (none)".to_owned());
    } else {
        lines.extend(timeline.iter().map(format_timeline_event));
    }
    lines.extend(format_login_self_check(input.get("selfCheck")));
    lines.push(format!("{provider_id} details:"));
    let provider_lines = input.get("providerLines").and_then(Value::as_array).cloned().unwrap_or_default();
    if provider_lines.is_empty() {
        lines.push("  (none)".to_owned());
    } else {
        lines.extend(provider_lines.iter().map(|line| format!("  {}", format_provider_line(line))));
    }
    lines.push("```".to_owned());
    lines.join("\n")
}

fn form_urlencoded(pairs: &[(&str, &str)]) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in pairs {
        serializer.append_pair(key, value);
    }
    serializer.finish()
}

/// Builds the pre-filled GitHub new-issue URL, falling back to the paste hint for empty or overlong reports.
pub fn build_login_issue_url(provider_id: &str, report: &str, paste_hint: &str) -> String {
    let title = format!("[QR login] {provider_id} login failed");
    let build = |body: &str| format!("{FOLIA_NEW_ISSUE_URL}?{}", form_urlencoded(&[("title", &title), ("body", body)]));
    let with_report = if report.is_empty() { String::new() } else { build(report) };
    if !with_report.is_empty() && with_report.len() <= MAX_ISSUE_URL_LENGTH { with_report } else { build(paste_hint) }
}
