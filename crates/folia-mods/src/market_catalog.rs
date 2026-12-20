// Normalization of the folium-compound market catalog, matching electron/modSystem/market.cjs.

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use url::Url;

pub const CATALOG_FORMAT: &str = "folium-market-catalog";
pub const INSTALL_MAX_ARCHIVE_BYTES: u64 = 96 * 1024 * 1024;

const TEXT_NAME: usize = 120;
const TEXT_AUTHOR: usize = 120;
const TEXT_DESCRIPTION: usize = 2000;
const TEXT_SHORT: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketOwner {
    pub login: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketDownload {
    pub url: String,
    pub sha256: String,
    pub size: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketPreview {
    pub url: String,
    pub width: Option<Number>,
    pub height: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketModEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub origin: String,
    pub channel: String,
    pub kind: String,
    pub category: Option<String>,
    pub tags: Vec<String>,
    pub permissions: Vec<String>,
    pub experimental: Vec<String>,
    pub embed_origins: Vec<String>,
    pub depends: Vec<String>,
    pub folia: Option<String>,
    pub has_main: bool,
    pub owners: Vec<MarketOwner>,
    pub source: Option<String>,
    pub repository: Option<String>,
    pub bugs: Option<String>,
    pub readme_url: Option<String>,
    pub key_label: Option<String>,
    pub key_id: Option<String>,
    pub signed_at: Option<String>,
    pub added_at: Option<String>,
    pub updated_at: Option<String>,
    pub digest: String,
    pub download: MarketDownload,
    pub preview: Option<MarketPreview>,
    pub page: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AwesomeDownload {
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub version: String,
    pub tag: String,
    pub published_at: Option<String>,
    pub release_page: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AwesomeEntry {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub category: Option<String>,
    pub description: Option<String>,
    pub url: String,
    pub homepage: Option<String>,
    pub bugs: Option<String>,
    pub owners: Vec<MarketOwner>,
    pub tags: Vec<String>,
    pub added_at: Option<String>,
    pub updated_at: Option<String>,
    pub download: Option<AwesomeDownload>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketCategoryLabel {
    #[serde(rename = "zh-CN")]
    pub zh_cn: String,
    pub en: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketCategory {
    pub id: String,
    pub label: MarketCategoryLabel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketCatalog {
    pub version: Option<Number>,
    pub commit: Option<String>,
    pub origin: String,
    pub categories: Vec<MarketCategory>,
    pub mods: Vec<MarketModEntry>,
    pub awesome: Vec<AwesomeEntry>,
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn is_js_whitespace(char: char) -> bool {
    matches!(
        char,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}'
            | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// JavaScript's trim plus UTF-16-code-unit slice. Rust strings cannot carry
/// the unpaired surrogate JS would produce when a slice cuts a pair, so the
/// cut stays on a Unicode scalar boundary; catalog text is valid Unicode.
fn text(value: &Value, limit: usize) -> Option<String> {
    let text = value.as_str()?.trim_matches(is_js_whitespace);
    if text.is_empty() {
        return None;
    }
    let mut units = 0;
    let mut end = text.len();
    for (index, char) in text.char_indices() {
        let width = char.len_utf16();
        if units + width > limit {
            end = index;
            break;
        }
        units += width;
    }
    if units <= limit && end == text.len() {
        Some(text.to_owned())
    } else {
        Some(text[..end].to_owned())
    }
}

fn text_at(value: &Value, key: &str, limit: usize) -> Option<String> {
    value.get(key).and_then(|value| text(value, limit))
}

fn string_list(value: Option<&Value>, limit: usize) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|item| !item.is_empty() && utf16_len(item) <= TEXT_SHORT)
                .take(limit)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn same_origin(left: &Url, right: &Url) -> bool {
    left.scheme() == right.scheme()
        && left.host_str() == right.host_str()
        && left.port_or_known_default() == right.port_or_known_default()
}

fn normalized_url(value: &str) -> Option<Url> {
    if value.len() > 512 {
        return None;
    }
    Url::parse(value).ok()
}

fn href(url: Url) -> String {
    url.into()
}

/// An https link without credentials, or null.
pub fn https_link(value: &str) -> Option<String> {
    let url = normalized_url(value)?;
    (url.scheme() == "https" && url.username().is_empty() && url.password().is_none()).then(|| href(url))
}

fn https_link_value(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).and_then(https_link)
}

fn market_link(value: Option<&Value>, origin: &str, prefix: &str) -> Option<String> {
    let raw = value.and_then(Value::as_str)?;
    if raw.len() > 512 {
        return None;
    }
    let base = Url::parse(origin).ok()?;
    let url = base.join(raw).ok()?;
    (same_origin(&url, &base) && url.path().starts_with(prefix) && !url.path().contains("..")).then(|| href(url))
}

/// Where a source repository takes its issues for the forges that have one
/// place for them; null otherwise.
pub fn issues_url_of(repository: Option<&str>) -> Option<String> {
    let link = repository.and_then(https_link)?;
    let url = Url::parse(&link).ok()?;
    let suffix = match url.host_str()?.to_ascii_lowercase().as_str() {
        "github.com" => "/issues",
        "codeberg.org" => "/issues",
        "gitlab.com" => "/-/issues",
        _ => return None,
    };
    let parts: Vec<&str> = url.path().split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() < 2 {
        return None;
    }
    let repo = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
    let repo = repo.strip_suffix(".GIT").unwrap_or(repo);
    Some(format!("{}://{}/{}/{}{}", url.scheme(), url.host_str()?, parts[0], repo, suffix))
}

/// Where to take a mod's problems by its manifest-like object.
pub fn feedback_url_of(manifest: &Value) -> Option<String> {
    https_link_value(manifest.get("bugs"))
        .or_else(|| issues_url_of(manifest.get("repository").and_then(Value::as_str)))
        .or_else(|| https_link_value(manifest.get("repository")))
}

fn valid_github_login(owner: &str) -> bool {
    let mut chars = owner.chars();
    let Some(first) = chars.next() else { return false };
    first.is_ascii_alphanumeric()
        && owner.len() <= 39
        && owner.chars().all(|char| char.is_ascii_alphanumeric() || char == '-')
}

fn valid_github_repo(repo: &str) -> bool {
    !repo.is_empty()
        && repo.len() <= 100
        && repo != "."
        && repo != ".."
        && repo.chars().all(|char| char.is_ascii_alphanumeric() || matches!(char, '.' | '_' | '-'))
}

/// `owner/repo` of a shallow GitHub repository link, nothing deeper.
pub fn github_repository_of(value: &str) -> Option<String> {
    let link = https_link(value)?;
    let url = Url::parse(&link).ok()?;
    if !url.host_str()?.eq_ignore_ascii_case("github.com") || !url.query().is_none() || url.fragment().is_some() {
        return None;
    }
    let path = url.path().trim_end_matches('/');
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() != 2 {
        return None;
    }
    let owner = parts[0];
    let repo = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
    let repo = repo.strip_suffix(".GIT").unwrap_or(repo);
    (valid_github_login(owner) && valid_github_repo(repo)).then(|| format!("{owner}/{repo}"))
}

fn valid_mod_id(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else { return false };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && chars.all(|char| char.is_ascii_lowercase() || char.is_ascii_digit() || char == '-')
}

fn valid_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3 && parts.iter().all(|part| !part.is_empty() && part.chars().all(|char| char.is_ascii_digit()))
}

fn valid_sha256(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|char| char.is_ascii_digit() || ('a'..='f').contains(&char))
}

fn valid_digest(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(valid_sha256)
}

fn valid_category_id(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else { return false };
    first.is_ascii_lowercase()
        && id.len() <= 40
        && chars.all(|char| char.is_ascii_lowercase() || char.is_ascii_digit() || char == '-')
}

fn js_number(value: Option<&Value>) -> Option<Number> {
    let number = match value? {
        Value::Number(number) => return Some(number.clone()),
        Value::Bool(value) => i64::from(*value) as f64,
        Value::String(text) => {
            let trimmed = text.trim_matches(is_js_whitespace);
            if trimmed.is_empty() {
                0.0
            } else {
                trimmed.parse::<f64>().ok()?
            }
        }
        Value::Null => 0.0,
        Value::Array(items) if items.is_empty() => 0.0,
        Value::Array(items) if items.len() == 1 => return js_number(items.first()),
        _ => return None,
    };
    number_to_json(number)
}

fn number_to_json(number: f64) -> Option<Number> {
    if !number.is_finite() {
        return None;
    }
    if number.fract() == 0.0 && number >= i64::MIN as f64 && number <= i64::MAX as f64 {
        Some(Number::from(number as i64))
    } else {
        Number::from_f64(number)
    }
}

fn positive_number(value: Option<&Value>) -> Option<Number> {
    let number = js_number(value)?;
    let as_float = number.as_f64()?;
    (as_float > 0.0).then_some(number)
}

fn positive_integer(value: Option<&Value>) -> Option<u64> {
    let number = js_number(value)?.as_f64()?;
    (number.fract() == 0.0 && number > 0.0 && number <= INSTALL_MAX_ARCHIVE_BYTES as f64).then_some(number as u64)
}

fn owner_of(value: &Value) -> Option<MarketOwner> {
    if let Some(login) = value.as_str() {
        return text(value, TEXT_SHORT).map(|_| MarketOwner { login: login.trim_matches(is_js_whitespace).to_owned(), url: None });
    }
    let login = text_at(value, "login", TEXT_SHORT)?;
    Some(MarketOwner { login, url: https_link_value(value.get("url")) })
}

fn owners_of(value: Option<&Value>) -> Vec<MarketOwner> {
    value
        .and_then(Value::as_array)
        .map(|owners| owners.iter().filter_map(owner_of).take(16).collect())
        .unwrap_or_default()
}

fn decode_component(component: &str) -> Option<String> {
    let input = component.as_bytes();
    let mut bytes = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' {
            if index + 2 >= input.len() {
                return None;
            }
            let high = hex_value(input[index + 1])?;
            let low = hex_value(input[index + 2])?;
            bytes.push((high << 4) | low);
            index += 3;
        } else {
            bytes.push(input[index]);
            index += 1;
        }
    }
    String::from_utf8(bytes).ok()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn encode_uri_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.as_bytes() {
        let char = *byte as char;
        if char.is_ascii_alphanumeric() || matches!(char, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')') {
            out.push(char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn normalize_awesome_download(download: Option<&Value>, id: &str, repository_url: &str) -> Option<AwesomeDownload> {
    let download = download?;
    if !download.is_object() {
        return None;
    }
    let repository = github_repository_of(repository_url)?;
    let link = https_link_value(download.get("url"))?;
    let version = download.get("version").and_then(Value::as_str).filter(|version| valid_version(version))?;
    let sha256 = download.get("sha256").and_then(Value::as_str).filter(|sha| valid_sha256(sha))?;
    let size = positive_integer(download.get("size"))?;
    let url = Url::parse(&link).ok()?;
    if url.scheme() != "https"
        || !url.host_str()?.eq_ignore_ascii_case("github.com")
        || url.port_or_known_default().is_some_and(|port| port != 443)
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let file_name = format!("{id}-{version}.zip");
    let prefix = format!("/{}/releases/download/", repository.to_lowercase());
    let pathname = url.path().to_lowercase();
    if !pathname.starts_with(&prefix) {
        return None;
    }
    let rest = &url.path()[prefix.len()..];
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() != 2 {
        return None;
    }
    let tag_segment = decode_component(parts[0])?;
    let file_segment = decode_component(parts[1])?;
    if tag_segment.is_empty() || file_segment != file_name {
        return None;
    }
    let tag = text_at(download, "tag", TEXT_SHORT).unwrap_or(tag_segment);
    Some(AwesomeDownload {
        url: href(url),
        sha256: sha256.to_owned(),
        size,
        version: version.to_owned(),
        release_page: format!("https://github.com/{repository}/releases/tag/{}", encode_uri_component(&tag)),
        tag,
        published_at: text_at(download, "publishedAt", 40),
    })
}

fn normalize_mod_entry(entry: &Value, origin: &str) -> Option<MarketModEntry> {
    let id = entry.get("id").and_then(Value::as_str).filter(|id| valid_mod_id(id))?;
    let version = entry.get("version").and_then(Value::as_str).filter(|version| valid_version(version))?;
    let download = entry.get("download")?;
    let download_url = market_link(download.get("url"), origin, "/downloads/")?;
    let sha256 = download.get("sha256").and_then(Value::as_str).filter(|sha| valid_sha256(sha))?;
    let digest = entry.get("digest").and_then(Value::as_str).filter(|digest| valid_digest(digest))?;
    let size = positive_number(download.get("size"));
    let source = https_link_value(entry.get("source"));
    let repository = https_link_value(entry.get("repository")).or_else(|| source.clone());
    let preview_url = market_link(entry.get("preview").and_then(|preview| preview.get("url")), origin, "/previews/");
    Some(MarketModEntry {
        id: id.to_owned(),
        name: text_at(entry, "name", TEXT_NAME).unwrap_or_else(|| id.to_owned()),
        version: version.to_owned(),
        author: text_at(entry, "author", TEXT_AUTHOR),
        description: text_at(entry, "description", TEXT_DESCRIPTION),
        origin: if entry.get("origin").and_then(Value::as_str) == Some("official") { "official" } else { "community" }.to_owned(),
        channel: if entry.get("channel").and_then(Value::as_str) == Some("beta") { "beta" } else { "release" }.to_owned(),
        kind: if entry.get("kind").and_then(Value::as_str) == Some("source") { "source" } else { "standard" }.to_owned(),
        category: text_at(entry, "category", 40),
        tags: string_list(entry.get("tags"), 24),
        permissions: string_list(entry.get("permissions"), 64),
        experimental: string_list(entry.get("experimental"), 64),
        embed_origins: string_list(entry.get("embedOrigins"), 64),
        depends: string_list(entry.get("depends"), 64),
        folia: text_at(entry, "folia", 80),
        has_main: entry.get("hasMain").and_then(Value::as_bool) == Some(true),
        owners: owners_of(entry.get("owners")),
        source,
        repository: repository.clone(),
        bugs: https_link_value(entry.get("bugs")).or_else(|| issues_url_of(repository.as_deref())),
        readme_url: market_link(entry.get("readme"), origin, "/readmes/"),
        key_label: text_at(entry, "keyLabel", TEXT_SHORT),
        key_id: text_at(entry, "keyId", TEXT_SHORT),
        signed_at: text_at(entry, "signedAt", 40),
        added_at: text_at(entry, "addedAt", 40),
        updated_at: text_at(entry, "updatedAt", 40).or_else(|| text_at(entry, "signedAt", 40)),
        digest: digest.to_owned(),
        download: MarketDownload { url: download_url, sha256: sha256.to_owned(), size },
        preview: preview_url.map(|url| MarketPreview {
            url,
            width: js_number(entry.get("preview").and_then(|preview| preview.get("width"))),
            height: js_number(entry.get("preview").and_then(|preview| preview.get("height"))),
        }),
        page: format!("{origin}/#mod-{id}"),
    })
}

fn normalize_awesome_entry(entry: &Value) -> Option<AwesomeEntry> {
    let id = entry.get("id").and_then(Value::as_str).filter(|id| valid_mod_id(id))?;
    let url = https_link_value(entry.get("url"))?;
    let kind = entry.get("kind").and_then(Value::as_str).filter(|kind| matches!(*kind, "source" | "plugin" | "app" | "tool" | "other")).unwrap_or("other");
    let added_at = text_at(entry, "addedAt", 40);
    Some(AwesomeEntry {
        id: id.to_owned(),
        name: text_at(entry, "name", TEXT_NAME).unwrap_or_else(|| id.to_owned()),
        kind: kind.to_owned(),
        category: text_at(entry, "category", 40),
        description: text_at(entry, "description", TEXT_DESCRIPTION),
        bugs: https_link_value(entry.get("bugs")).or_else(|| issues_url_of(Some(&url))),
        homepage: https_link_value(entry.get("homepage")),
        owners: owners_of(entry.get("owners")),
        tags: string_list(entry.get("tags"), 24),
        updated_at: text_at(entry, "updatedAt", 40).or_else(|| added_at.clone()),
        added_at,
        download: (kind == "source").then(|| normalize_awesome_download(entry.get("download"), id, &url)).flatten(),
        url,
    })
}

fn normalize_category(entry: &Value) -> Option<MarketCategory> {
    let id = entry.get("id").and_then(Value::as_str).filter(|id| valid_category_id(id))?;
    let label = entry.get("label").cloned().unwrap_or(Value::Null);
    let zh = text_at(&label, "zh-CN", 40).or_else(|| text_at(&label, "zh", 40)).unwrap_or_else(|| id.to_owned());
    let en = text_at(&label, "en", 40).unwrap_or_else(|| id.to_owned());
    Some(MarketCategory { id: id.to_owned(), label: MarketCategoryLabel { zh_cn: zh, en } })
}

/// A catalog as the window gets it. Invalid entries are dropped individually;
/// duplicate ids keep the first valid entry, exactly as upstream.
pub fn normalize_catalog(raw: &Value, origin: &str) -> Option<MarketCatalog> {
    if raw.get("format").and_then(Value::as_str) != Some(CATALOG_FORMAT) || !raw.get("mods").is_some_and(Value::is_array) {
        return None;
    }
    let mut seen = Vec::<String>::new();
    let mods = raw
        .get("mods")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|entry| normalize_mod_entry(entry, origin))
        .filter(|entry| {
            if seen.contains(&entry.id) {
                false
            } else {
                seen.push(entry.id.clone());
                true
            }
        })
        .collect();
    let mut awesome_seen = Vec::<String>::new();
    let awesome = raw
        .get("awesome")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(normalize_awesome_entry)
                .filter(|entry| {
                    if awesome_seen.contains(&entry.id) {
                        false
                    } else {
                        awesome_seen.push(entry.id.clone());
                        true
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Some(MarketCatalog {
        version: js_number(raw.get("version")).filter(|number| number.as_f64().is_some_and(|number| number != 0.0)),
        commit: text_at(raw, "commit", 64),
        origin: origin.to_owned(),
        categories: raw
            .get("categories")
            .and_then(Value::as_array)
            .map(|entries| entries.iter().filter_map(normalize_category).collect())
            .unwrap_or_default(),
        mods,
        awesome,
    })
}
