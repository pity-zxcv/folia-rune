//! Central external-URL policy: only ordinary web URLs may be handed to the OS
//! browser. `file:`, `javascript:`, shell schemes and credentials-in-URL are refused.

use url::Url;

pub fn is_allowed_external_url(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url.trim()) else { return false };
    matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some_and(|host| !host.is_empty())
        && parsed.username().is_empty()
        && parsed.password().is_none()
}

/// Open an allowed external URL with the desktop's default browser.
pub fn open_external_url(url: &str) -> Result<(), String> {
    if !is_allowed_external_url(url) {
        return Err("only http(s) URLs without credentials may be opened externally".to_owned());
    }
    open::that_detached(url.trim()).map(|_| ()).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_allows_web_and_refuses_other_schemes() {
        assert!(is_allowed_external_url("https://github.com/pity-zxcv/folia-rune/releases/tag/v1.0.0"));
        assert!(is_allowed_external_url("http://localhost:8080/help"));
        assert!(!is_allowed_external_url("file:///C:/Windows/System32/calc.exe"));
        assert!(!is_allowed_external_url("javascript:alert(1)"));
        assert!(!is_allowed_external_url("mailto:user@example.com"));
        assert!(!is_allowed_external_url("https://user:secret@example.com/"));
        assert!(!is_allowed_external_url("not a url"));
    }
}
