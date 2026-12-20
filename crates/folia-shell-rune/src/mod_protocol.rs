// crates/folia-shell-rune/src/mod_protocol.rs
// Verbatim port of upstream electron/modSystem/modProtocol.cjs: the folia-mod://
// protocol resolver — a strictly read-only, whitelisted file server. Three kinds
// of URL:
//   - folia-mod://<modId>/<path>: browser-side ESM of a validated mod (plus a
//     folium: 2 mod's own .svg/.png/.webp/.json);
//   - folia-mod://<modId>/_media/<name>/<rest>: dispatched to the handler the
//     mod's main entry registered with api.media.serve(name, handler);
//   - folia-mod://_files/<token>/<name>: a file the user picked through
//     folium.ui.pickFile this session, served with Range support.
// Plus the legacy media schemes of built-in sources: <scheme>://<name>?… or
// <scheme>:///<name>/… routes to that mod's _media/<name>.
//
// There is no webview in the shell yet (webview-bridge-reevaluation.md: WebView2
// is the planned vehicle), so this module is a pure resolver core: it answers a
// request with a ProtocolResponse without touching any browser API. The embedding
// layer (the future WebView2 custom-scheme callback) must call `resolve` from a
// worker thread, never the UI or QuickJS runtime threads — a _media answer can
// re-enter the mod runtime, and upstream threads the runtime serve off the
// browser callback for the same reason.
//
// Privileged-scheme registration (upstream MOD_PROTOCOL_PRIVILEGED_SCHEME:
// standard/secure/supportFetchAPI/corsEnabled/stream, registered in main.cjs's
// single registerSchemesAsPrivileged call) has no meaning until the webview
// exists; the constants are reproduced here so the registration slice is a
// lookup, not a re-derivation.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SCHEME: &str = "folia-mod";
pub const MEDIA_ROUTE: &str = "_media";
pub const PICKED_FILES_HOST: &str = "_files";

/// Scheme privileges of folia-mod (and of each legacy media scheme), upstream
/// MOD_PROTOCOL_PRIVILEGED_SCHEME verbatim. Applies when the webview layer lands.
pub struct PrivilegedScheme {
    pub scheme: &'static str,
    pub standard: bool,
    pub secure: bool,
    pub support_fetch_api: bool,
    pub cors_enabled: bool,
    pub stream: bool,
}

pub const MOD_PROTOCOL_PRIVILEGED_SCHEME: PrivilegedScheme = PrivilegedScheme {
    scheme: SCHEME,
    standard: true,
    secure: true,
    support_fetch_api: true,
    cors_enabled: true,
    stream: true,
};

pub fn legacy_media_privileged_schemes(schemes: &[&'static str]) -> Vec<PrivilegedScheme> {
    schemes
        .iter()
        .map(|scheme| PrivilegedScheme { scheme, ..MOD_PROTOCOL_PRIVILEGED_SCHEME })
        .collect()
}

// Upstream SERVABLE_EXTENSIONS: only scripts for folium: 1.
const SERVABLE_EXTENSIONS: [&str; 2] = [".js", ".mjs"];
// Folium 2.0 (plan §4.6): a folium: 2 mod's own icons, images and language tables.
const FOLIUM_2_STATIC_EXTENSIONS: [&str; 4] = [".svg", ".png", ".webp", ".json"];

fn content_type(extension: &str) -> Option<&'static str> {
    match extension {
        ".js" => Some("text/javascript; charset=utf-8"),
        ".mjs" => Some("text/javascript; charset=utf-8"),
        ".svg" => Some("image/svg+xml"),
        ".png" => Some("image/png"),
        ".webp" => Some("image/webp"),
        ".json" => Some("application/json; charset=utf-8"),
        _ => None,
    }
}

fn media_content_type(extension: &str) -> Option<&'static str> {
    match extension {
        ".mp4" | ".m4v" => Some("video/mp4"),
        ".webm" => Some("video/webm"),
        ".mov" => Some("video/quicktime"),
        ".mkv" => Some("video/x-matroska"),
        ".mp3" => Some("audio/mpeg"),
        ".m4a" => Some("audio/mp4"),
        ".flac" => Some("audio/flac"),
        ".ogg" => Some("audio/ogg"),
        ".wav" => Some("audio/wav"),
        ".png" => Some("image/png"),
        ".jpg" | ".jpeg" => Some("image/jpeg"),
        ".gif" => Some("image/gif"),
        ".webp" => Some("image/webp"),
        ".avif" => Some("image/avif"),
        _ => None,
    }
}

fn extension_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy().to_lowercase()))
        .unwrap_or_default()
}

/// Upstream parseRangeHeader verbatim: one `Range: bytes=a-b` header against a
/// file of `size` bytes — inclusive {start, end}, Unsatisfiable, or None for no
/// (usable) range, which serves the whole file. Only a single range is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeParse {
    Range { start: u64, end: u64 },
    Unsatisfiable,
    None,
}

pub fn parse_range_header(header: Option<&str>, size: u64) -> RangeParse {
    let header = header.unwrap_or("").trim();
    let spec = match header.strip_prefix("bytes=") {
        Some(spec) => spec,
        None => return RangeParse::None,
    };
    let (a, b) = match spec.split_once('-') {
        Some(pair) => pair,
        None => return RangeParse::None,
    };
    if a.contains('-') || b.contains('-') || (!a.chars().all(|c| c.is_ascii_digit()) && !a.is_empty())
        || (!b.chars().all(|c| c.is_ascii_digit()) && !b.is_empty())
    {
        return RangeParse::None;
    }
    if a.is_empty() && b.is_empty() {
        return RangeParse::None;
    }
    let parse = |s: &str| s.parse::<u64>().unwrap_or(0);
    let mut start: u64 = if !a.is_empty() {
        parse(a)
    } else {
        size.saturating_sub(parse(b))
    };
    let mut end: u64 = if !a.is_empty() && !b.is_empty() { parse(b) } else { size.saturating_sub(1) };
    end = end.min(size.saturating_sub(1));
    if start > end || start >= size {
        return RangeParse::Unsatisfiable;
    }
    start = start.max(0);
    RangeParse::Range { start, end }
}

#[derive(Debug)]
pub enum ResponseBody {
    None,
    Text(String),
    Bytes(Vec<u8>),
    /// A file served with Range support: the embedding layer streams
    /// [start, end] inclusive. Streaming instead of buffering is upstream's
    /// choice — media files do not fit the read-whole-file model.
    File { path: PathBuf, start: u64, end: u64 },
}

#[derive(Debug)]
pub struct ProtocolResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: ResponseBody,
}

impl ProtocolResponse {
    fn text(status: u16, body: impl Into<String>) -> Self {
        ProtocolResponse {
            status,
            headers: BTreeMap::new(),
            body: ResponseBody::Text(body.into()),
        }
    }
}

/// What the mod's registered media handler answered — the Rust reading of
/// upstream's answer kinds: { file, contentType? }, a body with optional
/// status/headers, or null. A handler error maps to 502 upstream.
#[derive(Debug)]
pub enum MediaAnswer {
    NotFound,
    File { path: PathBuf, content_type: Option<String> },
    Body { status: Option<u16>, headers: BTreeMap<String, String>, body: Vec<u8> },
    Error(String),
}

/// The request handed to a mod's media handler — upstream's
/// { url, path, query, headers, range } verbatim.
#[derive(Debug)]
pub struct MediaRequest {
    pub url: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
    pub range: Option<String>,
}

/// The resolvers the host provides. Every one mirrors upstream's attach
/// parameters: resolveModDirectory must return the absolute directory of a
/// validated mod or None (every request is confined to that directory);
/// resolvePickedFile gives the absolute path of a session token or None;
/// resolve_mod_folium says the mod's folium version (2 opens the static
/// extensions); media_handler is the mod runtime's serve_media dispatch.
pub struct ProtocolResolvers<'a> {
    pub resolve_mod_directory: &'a dyn Fn(&str) -> Option<PathBuf>,
    pub resolve_picked_file: &'a dyn Fn(&str) -> Option<PathBuf>,
    pub resolve_mod_folium: &'a dyn Fn(&str) -> u32,
    /// Upstream resolveMediaHandler — registration lookup only, never a call:
    /// a name the mod did not register answers 404 before any dispatch.
    pub has_media_handler: &'a dyn Fn(&str, &str) -> bool,
    pub media_handler: &'a dyn Fn(&str, &str, MediaRequest) -> MediaAnswer,
    /// Upstream legacyMediaSchemes: [(scheme, modId)] — a built-in source's
    /// pre-mod media scheme answered through its mod's _media route.
    pub legacy_media_schemes: &'a [(&'static str, &'static str)],
}

fn serve_file_with_range(range_header: Option<&str>, file_path: &Path, content_type: Option<String>) -> ProtocolResponse {
    let stat = match std::fs::metadata(file_path) {
        Ok(stat) => stat,
        Err(error) => return ProtocolResponse::text(404, format!("File unreadable: {error}")),
    };
    let size = stat.len();
    let mut base_headers = BTreeMap::new();
    base_headers.insert(
        "content-type".to_owned(),
        content_type
            .or_else(|| media_content_type(&extension_of(&file_path.to_string_lossy())).map(str::to_owned))
            .unwrap_or_else(|| "application/octet-stream".to_owned()),
    );
    base_headers.insert("accept-ranges".to_owned(), "bytes".to_owned());
    base_headers.insert("cache-control".to_owned(), "no-store".to_owned());
    match parse_range_header(range_header, size) {
        RangeParse::Unsatisfiable => {
            let mut headers = base_headers.clone();
            headers.insert("content-range".to_owned(), format!("bytes */{size}"));
            ProtocolResponse { status: 416, headers, body: ResponseBody::None }
        }
        RangeParse::Range { start, end } => {
            let mut headers = base_headers;
            headers.insert("content-length".to_owned(), format!("{}", end - start + 1));
            headers.insert("content-range".to_owned(), format!("bytes {start}-{end}/{size}"));
            ProtocolResponse {
                status: 206,
                headers,
                body: ResponseBody::File { path: file_path.to_path_buf(), start, end },
            }
        }
        RangeParse::None => {
            let mut headers = base_headers;
            headers.insert("content-length".to_owned(), format!("{size}"));
            ProtocolResponse {
                status: 200,
                headers,
                body: ResponseBody::File { path: file_path.to_path_buf(), start: 0, end: size.saturating_sub(1) },
            }
        }
    }
}

fn decode_segment(segment: &str) -> Option<String> {
    // decodeURIComponent of one path segment: '%' hex pairs plus '+' left as-is
    // (upstream does not translate '+' in paths either).
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            let value = u8::from_str_radix(hex, 16).ok()?;
            out.push(value);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn invalid_segment(segment: &Option<String>) -> bool {
    match segment {
        None => true,
        Some(segment) => {
            segment == ".."
                || segment == "."
                || segment.contains('/')
                || segment.contains('\\')
                || Path::new(segment).is_absolute()
        }
    }
}

fn serve_mod_media(
    url: &str,
    range_header: Option<&str>,
    segments: &[Option<String>],
    resolvers: &ProtocolResolvers,
    mod_id: &str,
    query: BTreeMap<String, String>,
) -> ProtocolResponse {
    let name = segments.first().and_then(|s| s.clone());
    let handler_present = name
        .as_deref()
        .map(|name| (resolvers.has_media_handler)(mod_id, name))
        .unwrap_or(false);
    if !handler_present {
        return ProtocolResponse::text(404, "Unknown media");
    }
    let name = name.unwrap();
    let rest: Vec<String> = segments[1..].iter().filter_map(|s| s.clone()).collect();
    let mut headers = BTreeMap::new();
    if let Some(range) = range_header {
        headers.insert("range".to_owned(), range.to_owned());
    }
    let answer = (resolvers.media_handler)(
        mod_id,
        &name,
        MediaRequest {
            url: url.to_owned(),
            path: rest.join("/"),
            query,
            headers,
            range: range_header.map(str::to_owned),
        },
    );
    match answer {
        MediaAnswer::NotFound => ProtocolResponse::text(404, "Not found"),
        MediaAnswer::File { path, content_type } => serve_file_with_range(range_header, &path, content_type),
        MediaAnswer::Body { status, headers, body } => {
            let mut all_headers = BTreeMap::new();
            all_headers.insert("cache-control".to_owned(), "no-store".to_owned());
            for (key, value) in headers {
                all_headers.insert(key, value);
            }
            ProtocolResponse {
                status: status.unwrap_or(200),
                headers: all_headers,
                body: ResponseBody::Bytes(body),
            }
        }
        MediaAnswer::Error(message) => ProtocolResponse::text(502, format!("Media handler failed: {message}")),
    }
}

/// One parsed request: method, full URL and the single Range header (the only
/// header upstream's serving reads besides the media handler passthrough).
pub struct ProtocolRequest<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub range_header: Option<&'a str>,
}

/// Resolve one folia-mod:// (or legacy media scheme) request. Verbatim port of
/// upstream attachModProtocolHandler's two closures.
pub fn resolve(request: &ProtocolRequest, resolvers: &ProtocolResolvers) -> ProtocolResponse {
    let url = match Url::parse(request.url) {
        Ok(url) => url,
        Err(_) => return ProtocolResponse::text(400, "Bad request"),
    };
    let query: BTreeMap<String, String> = url.query_pairs().into_iter().collect();

    // Legacy media schemes: the route as the host (`cover?…`) or as the first step.
    if let Some((_, mod_id)) = resolvers.legacy_media_schemes.iter().find(|(scheme, _)| *scheme == url.scheme()) {
        if request.method != "GET" {
            return ProtocolResponse::text(400, "Bad request");
        }
        let steps: Vec<Option<String>> = url
            .path()
            .split('/')
            .filter(|s| !s.is_empty())
            .map(decode_segment)
            .collect();
        let mut segments: Vec<Option<String>> = Vec::new();
        if let Some(host) = url.host_str().filter(|host| !host.is_empty()) {
            segments.push(decode_segment(host));
        }
        segments.extend(steps);
        if segments.is_empty() || segments.iter().any(invalid_segment) {
            return ProtocolResponse::text(400, "Invalid path");
        }
        return serve_mod_media(request.url, request.range_header, &segments, resolvers, mod_id, query);
    }

    if url.scheme() != SCHEME {
        return ProtocolResponse::text(400, "Bad request");
    }
    if request.method != "GET" || url.host_str().unwrap_or("").is_empty() {
        return ProtocolResponse::text(400, "Bad request");
    }
    let host = url.host_str().unwrap_or("");
    if host == PICKED_FILES_HOST {
        let token = url
            .path()
            .split('/')
            .find(|s| !s.is_empty())
            .map(decode_segment)
            .unwrap_or(None);
        let file_path = token.as_deref().and_then(|token| (resolvers.resolve_picked_file)(token));
        return match file_path {
            Some(file_path) => serve_file_with_range(request.range_header, &file_path, None),
            None => ProtocolResponse::text(404, "Unknown file"),
        };
    }
    let mod_id = match decode_segment(host) {
        Some(mod_id) => mod_id,
        None => return ProtocolResponse::text(400, "Bad request"),
    };
    let mod_directory = match (resolvers.resolve_mod_directory)(&mod_id) {
        Some(directory) => directory,
        None => return ProtocolResponse::text(404, "Unknown mod"),
    };

    let segments: Vec<Option<String>> = url
        .path()
        .split('/')
        .filter(|s| !s.is_empty())
        .map(decode_segment)
        .collect();
    // A segment is one path step after decoding: `%2F` inside it (`a%2F..%2Fx`)
    // would smuggle `..` past this check into the _media handler's path, which
    // has no folder of its own to stay inside of.
    if segments.iter().any(invalid_segment) {
        return ProtocolResponse::text(400, "Invalid path");
    }
    if segments.first().and_then(|s| s.as_deref()) == Some(MEDIA_ROUTE) {
        return serve_mod_media(request.url, request.range_header, &segments[1..], resolvers, &mod_id, query);
    }
    let relative_path: Vec<String> = segments.iter().filter_map(|s| s.clone()).collect();
    let relative_path = relative_path.join("/");
    let extension = extension_of(&relative_path);
    let servable = SERVABLE_EXTENSIONS.contains(&extension.as_str())
        || (FOLIUM_2_STATIC_EXTENSIONS.contains(&extension.as_str()) && (resolvers.resolve_mod_folium)(&mod_id) == 2);
    if relative_path.is_empty() || !servable {
        return ProtocolResponse::text(403, "Forbidden file type");
    }

    // Upstream confines by string prefix on the joined path; the segment
    // validation above already rejects '.'/'..'/separator smuggling (including
    // `%2F`-encoded ones), so the join cannot escape the mod directory.
    let absolute_path = mod_directory.join(&relative_path);
    match std::fs::read(&absolute_path) {
        Ok(data) => {
            let mut headers = BTreeMap::new();
            if let Some(content_type) = content_type(&extension) {
                headers.insert("content-type".to_owned(), content_type.to_owned());
            }
            // Contributions are dev-local files; never cache a stale mod
            // version across reloads. The type above is the only reading of
            // the file: an image never runs as a script.
            headers.insert("cache-control".to_owned(), "no-store".to_owned());
            headers.insert("x-content-type-options".to_owned(), "nosniff".to_owned());
            ProtocolResponse { status: 200, headers, body: ResponseBody::Bytes(data) }
        }
        Err(error) => ProtocolResponse::text(500, format!("Mod protocol error: {error}")),
    }
}

// Minimal URL parsing — enough for scheme://host/path?query without pulling a
// dependency into the shell crate: folia-mod URLs are ASCII host + percent-coded
// path, and the legacy schemes are ASCII.
struct Url {
    scheme: String,
    host: Option<String>,
    path: String,
    query: Option<String>,
}

impl Url {
    fn parse(raw: &str) -> Result<Url, ()> {
        let (scheme, rest) = raw.split_once("://").ok_or(())?;
        if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '+' || c == '.') {
            return Err(());
        }
        let (authority_and_path, query) = match rest.split_once('?') {
            Some((a, q)) => (a, Some(q.to_owned())),
            None => (rest, None),
        };
        let (authority, path) = match authority_and_path.find('/') {
            Some(index) => (&authority_and_path[..index], authority_and_path[index..].to_owned()),
            None => (authority_and_path, String::new()),
        };
        let host = authority.split('@').last().unwrap_or("").split(':').next().unwrap_or("").to_owned();
        Ok(Url {
            scheme: scheme.to_ascii_lowercase(),
            host: if host.is_empty() { None } else { Some(host) },
            path,
            query,
        })
    }

    fn scheme(&self) -> &str {
        &self.scheme
    }

    fn host_str(&self) -> Option<&str> {
        self.host.as_deref()
    }

    fn path(&self) -> &str {
        &self.path
    }

    fn query_pairs(&self) -> Vec<(String, String)> {
        let mut pairs = Vec::new();
        if let Some(query) = &self.query {
            for pair in query.split('&') {
                if pair.is_empty() {
                    continue;
                }
                let (key, value) = match pair.split_once('=') {
                    Some((k, v)) => (k, v),
                    None => (pair, ""),
                };
                let decode = |s: &str| decode_segment(&s.replace('+', " ")).unwrap_or_else(|| s.to_owned());
                pairs.push((decode(key), decode(value)));
            }
        }
        pairs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_header_whole_file() {
        assert_eq!(parse_range_header(None, 100), RangeParse::None);
        assert_eq!(parse_range_header(Some(""), 100), RangeParse::None);
        assert_eq!(parse_range_header(Some("items=0-9"), 100), RangeParse::None);
    }

    #[test]
    fn range_header_verbatim_upstream() {
        // bytes=a-b, both present
        assert_eq!(parse_range_header(Some("bytes=10-19"), 100), RangeParse::Range { start: 10, end: 19 });
        // end clamped to size - 1
        assert_eq!(parse_range_header(Some("bytes=90-999"), 100), RangeParse::Range { start: 90, end: 99 });
        // open end: bytes=a-
        assert_eq!(parse_range_header(Some("bytes=50-"), 100), RangeParse::Range { start: 50, end: 99 });
        // suffix: bytes=-N means the last N bytes
        assert_eq!(parse_range_header(Some("bytes=-20"), 100), RangeParse::Range { start: 80, end: 99 });
        // suffix larger than the file clamps to 0
        assert_eq!(parse_range_header(Some("bytes=-200"), 100), RangeParse::Range { start: 0, end: 99 });
        // start beyond the end is unsatisfiable
        assert_eq!(parse_range_header(Some("bytes=100-"), 100), RangeParse::Unsatisfiable);
        assert_eq!(parse_range_header(Some("bytes=50-40"), 100), RangeParse::Unsatisfiable);
        // bare '-' is no range at all
        assert_eq!(parse_range_header(Some("bytes=-"), 100), RangeParse::None);
    }

    #[test]
    fn segment_decoding_and_validation() {
        assert_eq!(decode_segment("plain"), Some("plain".to_owned()));
        assert_eq!(decode_segment("a%20b"), Some("a b".to_owned()));
        assert_eq!(decode_segment("%zz"), None);
        assert!(invalid_segment(&Some("..".to_owned())));
        assert!(invalid_segment(&Some(".".to_owned())));
        assert!(invalid_segment(&Some("a/b".to_owned())));
        assert!(invalid_segment(&Some("a\\b".to_owned())));
        assert!(invalid_segment(&None));
        assert!(!invalid_segment(&Some("entry.js".to_owned())));
    }

    #[test]
    fn url_parsing() {
        let url = Url::parse("folia-mod://mymod/entry.js?x=1&y=a%20b").unwrap();
        assert_eq!(url.scheme(), "folia-mod");
        assert_eq!(url.host_str(), Some("mymod"));
        assert_eq!(url.path(), "/entry.js");
        assert_eq!(url.query_pairs(), vec![
            ("x".to_owned(), "1".to_owned()),
            ("y".to_owned(), "a b".to_owned()),
        ]);
    }
}
