use url::form_urlencoded;

fn without_leading(mut value: &str, prefix: char) -> &str {
    if value.starts_with(prefix) {
        value = &value[prefix.len_utf8()..];
    }
    value
}

fn first_param(input: &str, wanted: &str) -> Option<String> {
    let input = without_leading(input, '?');
    for (key, value) in form_urlencoded::parse(input.as_bytes()) {
        if key == wanted {
            return Some(value.into_owned());
        }
    }
    None
}

/// `readCfgParam`: fragment cfg wins when truthy, otherwise the query cfg is the fallback.
pub fn read_cfg_param(search: &str, hash: &str) -> Option<String> {
    let hash_value = first_param(without_leading(hash, '#'), "cfg").filter(|value| !value.is_empty());
    hash_value.or_else(|| first_param(search, "cfg"))
}

/// `extractCfgFromInput`: a full URL contributes its cfg, while non-URLs remain bare shortcode/JSON.
pub fn extract_cfg_from_input(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(url) = url::Url::parse(trimmed) {
        if let Some(cfg) = read_cfg_param(url.query().unwrap_or_default(), url.fragment().unwrap_or_default()) {
            return cfg;
        }
    }
    trimmed.to_owned()
}

fn push_param(serializer: &mut form_urlencoded::Serializer<'_, String>, key: &str, value: &str) {
    serializer.append_pair(key, value);
}

/// `buildObsSourceUrl` with the browser origin/path supplied explicitly.
///
/// In the upstream browser build `origin` is `window.location.origin` and `pathname` is
/// `window.location.pathname`; tests use the non-browser empty origin and `/` exactly as Node does.
pub fn build_obs_source_url(
    origin: &str,
    pathname: &str,
    obs_source: &str,
    cfg: &str,
    host: &str,
    extra: &[(String, String)],
) -> String {
    let mut params = form_urlencoded::Serializer::new(String::new());
    push_param(&mut params, "obs", "1");
    push_param(&mut params, "obsSource", obs_source);
    if !host.is_empty() {
        push_param(&mut params, "host", host);
    }
    for (key, value) in extra {
        push_param(&mut params, key, value);
    }
    let query = params.finish();
    let cfg_fragment = if cfg.is_empty() {
        String::new()
    } else {
        let mut fragment = form_urlencoded::Serializer::new(String::new());
        fragment.append_pair("cfg", cfg);
        format!("#{}", fragment.finish())
    };
    format!("{origin}{pathname}?{query}{cfg_fragment}")
}
