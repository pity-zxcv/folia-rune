//! Stored embedded-page background entries, matching folia-major's `url_background_list` and
//! `url_background_selected_id` keys. Rendering arbitrary webpages requires a host webview; this
//! module owns the shared validation and persistence shape independently of that host integration.

use std::collections::HashSet;

pub const LIST_KEY: &str = "url_background_list";
pub const SELECTED_KEY: &str = "url_background_selected_id";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlBackgroundItem {
    pub id: String,
    pub url: String,
    pub note: String,
}

/// `normalizeUrlBackgroundUrl`: trim, default to https, and accept only http/https URLs.
pub fn normalize_url(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if trimmed.contains("://") { trimmed.to_owned() } else { format!("https://{trimmed}") };
    let parsed = url::Url::parse(&candidate).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| parsed.to_string())
}

/// `sanitizeUrlBackgroundItem` exactly as upstream: user/imported input is strict http/https.
pub fn sanitize_item(value: &toml::Value) -> Option<UrlBackgroundItem> {
    sanitize_item_with(value, false)
}

/// Stored-list sanitation with the Rust host's local-image extension. Native file entries are
/// never accepted from typed/imported input, but once written by the host they must survive a
/// settings reload instead of being dropped by the upstream web-only sanitizer.
pub fn sanitize_stored_item(value: &toml::Value) -> Option<UrlBackgroundItem> {
    sanitize_item_with(value, true)
}

fn sanitize_item_with(value: &toml::Value, allow_file: bool) -> Option<UrlBackgroundItem> {
    let table = value.as_table()?;
    let id = table.get("id")?.as_str()?.trim().to_owned();
    let raw_url = table.get("url")?.as_str()?;
    let url = normalize_url(raw_url).or_else(|| allow_file.then(|| normalize_file_image_url(raw_url)).flatten())?;
    if id.is_empty() {
        return None;
    }
    let note = table
        .get("note")
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|note| !note.is_empty())
        .unwrap_or(&url)
        .to_owned();
    Some(UrlBackgroundItem { id, url, note })
}

pub fn sanitize_list(items: Vec<UrlBackgroundItem>) -> Vec<UrlBackgroundItem> {
    let mut seen = HashSet::new();
    items.into_iter().filter(|item| seen.insert(item.id.clone())).collect()
}

pub fn read_list(value: Option<&toml::Value>) -> Vec<UrlBackgroundItem> {
    let Some(toml::Value::Array(items)) = value else { return Vec::new() };
    sanitize_list(items.iter().filter_map(sanitize_stored_item).collect())
}

pub fn write_list(items: &[UrlBackgroundItem]) -> toml::Value {
    toml::Value::Array(
        sanitize_list(items.to_vec())
            .into_iter()
            .map(|item| {
                let mut table = toml::map::Map::new();
                table.insert("id".into(), toml::Value::String(item.id));
                table.insert("url".into(), toml::Value::String(item.url));
                table.insert("note".into(), toml::Value::String(item.note));
                toml::Value::Table(table)
            })
            .collect(),
    )
}

/// `mergeUrlBackgroundList`: merge imported items by id. Existing entries keep their position and
/// id while the imported url/note overwrite them; new ids append in incoming order.
pub fn merge_url_background_list(current: &[UrlBackgroundItem], incoming: Option<&toml::Value>) -> Vec<UrlBackgroundItem> {
    let mut merged = current.to_vec();
    let mut positions = std::collections::HashMap::new();
    for (index, item) in merged.iter().enumerate() {
        positions.insert(item.id.clone(), index);
    }
    if let Some(toml::Value::Array(items)) = incoming {
        for raw in items {
            let Some(sanitized) = sanitize_item(raw) else { continue };
            if let Some(index) = positions.get(&sanitized.id).copied() {
                merged[index].url = sanitized.url;
                merged[index].note = sanitized.note;
            } else {
                positions.insert(sanitized.id.clone(), merged.len());
                merged.push(sanitized);
            }
        }
    }
    merged
}

pub fn read_selected(value: Option<&toml::Value>) -> Option<String> {
    value.and_then(toml::Value::as_str).map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned)
}

pub fn selected_item<'a>(items: &'a [UrlBackgroundItem], selected: Option<&str>) -> Option<&'a UrlBackgroundItem> {
    selected.and_then(|id| items.iter().find(|item| item.id == id))
}

/// The managed local-image form stored in the same `url` field. The original's browser iframe
/// cannot be embedded in iced, so the native host gives local artwork the same list/selection
/// behaviour instead of inventing a second settings key.
pub fn file_url(path: &std::path::Path) -> Option<String> {
    url::Url::from_file_path(path).ok().map(|url| url.to_string())
}

fn image_extension(path: &str) -> bool {
    [".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".avif", ".bmp", ".ico"].iter().any(|extension| path.ends_with(extension))
}

fn normalize_file_image_url(value: &str) -> Option<String> {
    let parsed = url::Url::parse(value.trim()).ok()?;
    if parsed.scheme() != "file" {
        return None;
    }
    let path = parsed.to_file_path().ok()?;
    let extension = path.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase)?;
    matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "avif" | "bmp" | "ico").then(|| parsed.to_string())
}

/// A direct image URL can be rendered by Folia's native textured background path. Ordinary pages
/// still need the browser/webview host the original iframe provided.
pub fn direct_image_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else { return false };
    match parsed.scheme() {
        "http" | "https" => image_extension(&parsed.path().to_ascii_lowercase()),
        "file" => normalize_file_image_url(url).is_some(),
        _ => false,
    }
}

/// The local file behind a stored `file:` image URL.
pub fn local_image_path(url: &str) -> Option<std::path::PathBuf> {
    let parsed = url::Url::parse(url).ok()?;
    (parsed.scheme() == "file" && direct_image_url(url)).then(|| parsed.to_file_path().ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_matches_original_scheme_rules() {
        assert_eq!(normalize_url("example.com"), Some("https://example.com/".into()));
        assert_eq!(normalize_url("http://example.com/a"), Some("http://example.com/a".into()));
        assert_eq!(normalize_url("file:///C:/x.png"), None);
        assert_eq!(normalize_url(""), None);
    }

    #[test]
    fn list_round_trip_deduplicates_ids() {
        let item = UrlBackgroundItem { id: "a".into(), url: "https://example.com/".into(), note: "Example".into() };
        let value = write_list(&[item.clone(), item.clone()]);
        let read = read_list(Some(&value));
        assert_eq!(read, vec![item]);
    }

    #[test]
    fn stored_file_image_urls_survive_but_typed_input_stays_web_only() {
        assert_eq!(normalize_url("file:///C:/art/a.png"), None);
        let item = toml::Value::Table(
            [
                ("id".into(), toml::Value::String("local".into())),
                ("url".into(), toml::Value::String("file:///C:/art/a.png".into())),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(sanitize_item(&item), None);
        assert_eq!(sanitize_stored_item(&item).map(|item| item.url), Some("file:///C:/art/a.png".into()));
        assert!(direct_image_url("file:///C:/art/a.png"));
        assert!(local_image_path("file:///C:/art/a.png").is_some());
    }
}
