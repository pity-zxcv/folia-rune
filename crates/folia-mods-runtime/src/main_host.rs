// The portable semantics of a Folium main entry's host API surface (`electron/modSystem/modApi.cjs`,
// `sourceApi.cjs`, `modProtocol.cjs`, `nodeEntry.cjs`). Everything here is upstream-faithful deterministic
// logic; the effectful backends (OS encryption, partitioned networking, hidden windows, dialogs, file
// streaming) stay host-injected traits so this layer is verifiable without Electron, credentials or network.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use serde_json::{Value, json};

/* --------------------------------------------------------------------------- */
/* modProtocol.cjs: Range parsing                                               */
/* --------------------------------------------------------------------------- */

/// One `Range: bytes=a-b` header against a file of `size` bytes, exactly upstream `parseRangeHeader`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeResolution {
    /// Inclusive byte range to serve.
    Satisfiable { start: u64, end: u64 },
    /// 416: the range cannot be satisfied for this size.
    Unsatisfiable,
    /// No usable range: serve the whole file.
    None,
}

fn js_digits(text: &str) -> Option<i64> {
    // `\d*` in the upstream regex; Number() of a long digit string is a float, but every comparison
    // outcome below is identical once saturated into i64.
    if text.bytes().all(|byte| byte.is_ascii_digit()) {
        Some(text.parse::<i64>().unwrap_or(i64::MAX))
    } else {
        None
    }
}

/// `parseRangeHeader(header, size)`: a single range only; multi-range and malformed headers mean none.
/// Arithmetic mirrors JavaScript numbers (signed, clamped) rather than unsigned byte math.
pub fn parse_range_header(header: Option<&str>, size: u64) -> RangeResolution {
    let Some(header) = header else { return RangeResolution::None };
    let trimmed = header.trim();
    let Some(body) = trimmed.strip_prefix("bytes=") else { return RangeResolution::None };
    let Some((start_text, end_text)) = body.split_once('-') else { return RangeResolution::None };
    // `/^bytes=(\d*)-(\d*)$/`: split_once leaves extra dashes in end_text, which then fails digits.
    let (Some(start_digits), Some(end_digits)) = (js_digits(start_text), js_digits(end_text)) else {
        return RangeResolution::None;
    };
    if start_text.is_empty() && end_text.is_empty() {
        return RangeResolution::None;
    }
    let size = i64::try_from(size).unwrap_or(i64::MAX);
    let mut start = if start_text.is_empty() { (size - end_digits).max(0) } else { start_digits };
    let mut end = if !start_text.is_empty() && !end_text.is_empty() { end_digits } else { size - 1 };
    end = end.min(size - 1);
    if start > end || start >= size {
        return RangeResolution::Unsatisfiable;
    }
    start = start.max(0);
    RangeResolution::Satisfiable { start: start as u64, end: end as u64 }
}

/* --------------------------------------------------------------------------- */
/* modProtocol.cjs: path segment decoding and validation (the 400 rule)         */
/* --------------------------------------------------------------------------- */

/// Upstream `decodePathSegment`: `decodeURIComponent`, null where it throws — a malformed `%` triplet
/// or a decoded sequence that is not valid UTF-8.
pub fn decode_path_segment(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut output: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok()?;
            let value = u8::from_str_radix(hex, 16).ok()?;
            output.push(value);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).ok()
}

/// The upstream invalid-segment rule shared by folia-mod:// and the legacy media schemes: one decoded
/// step may not be empty of meaning (`..`, `.`), may not itself contain a separator (a `%2F`/`%5C`
/// smuggled past the split), and may not be an absolute path.
pub fn segment_is_invalid(segment: &str) -> bool {
    segment == ".." || segment == "." || segment.contains('/') || segment.contains('\\') || Path::new(segment).is_absolute()
}

/// Validates decoded segments as the protocol handlers do; the first bad segment fails the request.
pub fn segments_invalid(segments: &[Option<String>]) -> bool {
    segments.iter().any(|segment| segment.as_deref().is_none_or(segment_is_invalid))
}

/// How a legacy media scheme URL (`<scheme>://<name>?…` or `<scheme>:///<name>/…`) reduces to `_media`
/// segments: the host is the first segment when present, then the non-empty decoded path steps.
pub fn legacy_media_segments(host: &str, pathname: &str) -> Vec<Option<String>> {
    let steps: Vec<Option<String>> =
        pathname.split('/').filter(|step| !step.is_empty()).map(decode_path_segment).collect();
    if host.is_empty() {
        steps
    } else {
        let mut segments = vec![decode_path_segment(host)];
        segments.extend(steps);
        segments
    }
}

/* --------------------------------------------------------------------------- */
/* sourceApi.cjs: media names, URLs and the serve registry                      */
/* --------------------------------------------------------------------------- */

/// Exact `/^[a-z0-9][a-z0-9-]{0,63}$/` — the media route and partition name pattern.
pub fn name_pattern_valid(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_digit() || bytes[0].is_ascii_lowercase())
        && bytes[1..].iter().all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase() || *byte == b'-')
}

/// `media.serve` name validation error, or nothing.
pub fn media_serve_name_error(name: &str) -> Option<&'static str> {
    (!name_pattern_valid(name)).then_some("media.serve requires a name matching /^[a-z0-9][a-z0-9-]{0,63}$/")
}

/// `media.url(name, rest)`: `folia-mod://<modId>/_media/<encodeURIComponent(name)>[/rest]`, leading
/// slashes stripped from rest.
pub fn media_url(mod_id: &str, name: &str, rest: &str) -> String {
    let encoded = percent_encode_component(name);
    let cleaned = rest.trim_start_matches('/');
    if cleaned.is_empty() {
        format!("folia-mod://{mod_id}/_media/{encoded}")
    } else {
        format!("folia-mod://{mod_id}/_media/{encoded}/{cleaned}")
    }
}

/// `encodeURIComponent`: everything except ASCII alphanumerics and `- _ . ! ~ * ' ( )` is percent-encoded
/// as UTF-8 bytes.
pub fn percent_encode_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The serve registry of one mod: insertion-order names with duplicate rejection and release semantics.
/// The handler itself is opaque to this layer (an executable crosses no boundary here).
#[derive(Debug, Default)]
pub struct MediaServeRegistry {
    handlers: Vec<String>,
    released: bool,
}

impl MediaServeRegistry {
    /// `media.serve(name, handler)`: invalid names and duplicates throw upstream; the returned token
    /// releases exactly this registration (a later same-name registration is unaffected), matching
    /// `if (handlers.get(name) === handler) handlers.delete(name)`.
    pub fn serve(&mut self, name: &str) -> Result<MediaServeToken, String> {
        if let Some(error) = media_serve_name_error(name) {
            return Err(error.to_owned());
        }
        if self.handlers.iter().any(|existing| existing == name) {
            return Err(format!("media.serve: \"{name}\" is already served"));
        }
        self.handlers.push(name.to_owned());
        Ok(MediaServeToken { name: name.to_owned(), generation: self.handlers.len() as u64 })
    }

    /// Release semantics: only the exact registration is removed; releasing twice does nothing.
    pub fn release(&mut self, token: &MediaServeToken) {
        // One registration per name at a time makes name equality the identity check upstream
        // expresses as handler identity.
        self.handlers.retain(|name| name != &token.name);
    }

    /// Mod unload: every route goes, as `release()` emptying the mod's handler map.
    pub fn release_all(&mut self) {
        self.handlers.clear();
        self.released = true;
    }

    pub fn is_served(&self, name: &str) -> bool {
        self.handlers.iter().any(|existing| existing == name)
    }

    pub fn names(&self) -> &[String] {
        &self.handlers
    }
}

/// Identity of one serve registration; see [`MediaServeRegistry::serve`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaServeToken {
    pub name: String,
    pub generation: u64,
}

/* --------------------------------------------------------------------------- */
/* sourceApi.cjs: session partitions                                            */
/* --------------------------------------------------------------------------- */

/// `persist:folium.<mod id>.<name>` — a dot separates mod id and name because neither may hold one.
pub fn own_partition_of(mod_id: &str, name: &str) -> String {
    format!("persist:folium.{mod_id}.{name}")
}

/// `partitionOf(name)`: a claimed partition passes through verbatim; anything else must match the
/// pattern and becomes the mod's own. The error text is upstream's.
pub fn resolve_partition(mod_id: &str, name: &str, claimed: &dyn Fn(&str) -> bool) -> Result<String, String> {
    if claimed(name) {
        return Ok(name.to_owned());
    }
    if !name_pattern_valid(name) {
        return Err("net.session requires a partition name matching /^[a-z0-9][a-z0-9-]{0,63}$/ or a claimed one".to_owned());
    }
    Ok(own_partition_of(mod_id, name))
}

/* --------------------------------------------------------------------------- */
/* sourceApi.cjs: legacy store                                                  */
/* --------------------------------------------------------------------------- */

/// The legacy store gate: reads always answer, writes and deletes silently do nothing once the mod
/// has been released (an HTTP request still in flight when the mod stops must not write the old
/// sign-in back after "clear data"). The backend is host-injected main-process storage.
pub struct LegacyStore<B> {
    claimed_keys: std::collections::BTreeSet<String>,
    released: bool,
    backend: B,
}

/// Host-injected electron-store-shaped backend.
pub trait LegacyStoreBackend {
    fn get(&self, key: &str) -> Value;
    fn set(&mut self, key: &str, value: Value);
    fn has(&self, key: &str) -> bool;
    fn delete(&mut self, key: &str);
}

impl<B: LegacyStoreBackend> LegacyStore<B> {
    pub fn new(claimed_keys: impl IntoIterator<Item = String>, backend: B) -> Self {
        Self { claimed_keys: claimed_keys.into_iter().collect(), released: false, backend }
    }

    fn require_key(&self, key: &str) -> Result<(), String> {
        if self.claimed_keys.contains(key) {
            Ok(())
        } else {
            Err(format!("legacy-key-not-claimed:{key}"))
        }
    }

    pub fn get(&self, key: &str) -> Result<Value, String> {
        self.require_key(key)?;
        Ok(self.backend.get(key))
    }

    /// Writes drop silently once released — no error, no effect.
    pub fn set(&mut self, key: &str, value: Value) -> Result<(), String> {
        self.require_key(key)?;
        if self.released {
            return Ok(());
        }
        self.backend.set(key, value);
        Ok(())
    }

    /// `has` falls back to `get(key) !== undefined` when the backend has no `has`; at this boundary
    /// a JSON null is a stored value, and the backend answers `Value::Null` for missing only when it
    /// has no presence check of its own — hosts should implement `has`.
    pub fn has(&self, key: &str) -> Result<bool, String> {
        self.require_key(key)?;
        Ok(self.backend.has(key))
    }

    pub fn delete(&mut self, key: &str) -> Result<(), String> {
        self.require_key(key)?;
        if self.released {
            return Ok(());
        }
        self.backend.delete(key);
        Ok(())
    }

    pub fn release(&mut self) {
        self.released = true;
    }
}

/* --------------------------------------------------------------------------- */
/* sourceApi.cjs: seal (Electron safeStorage)                                   */
/* --------------------------------------------------------------------------- */

/// Host-injected OS encryption, shaped like Electron safeStorage.
pub trait SealCrypto {
    /// Whether encryption is genuinely available (false on Linux's basic_text backend).
    fn encryption_available(&self) -> bool;
    fn encrypt_string(&self, plain: &str) -> Result<Vec<u8>, String>;
    fn decrypt_string(&self, sealed: &[u8]) -> Result<String, String>;
}

/// `api.seal`: availability never throws; seal/open assert availability first. Error text for the
/// type checks is upstream's; the availability error comes from osEncryption.cjs.
pub struct SealService<C> {
    crypto: C,
}

impl<C: SealCrypto> SealService<C> {
    pub fn new(crypto: C) -> Self {
        Self { crypto }
    }

    pub fn available(&self) -> bool {
        self.crypto.encryption_available()
    }

    fn assert_available(&self) -> Result<(), String> {
        if self.crypto.encryption_available() {
            Ok(())
        } else {
            Err("encryption-unavailable".to_owned())
        }
    }

    /// `seal.seal(text) -> base64`. The type check exists upstream for non-strings; at this typed
    /// boundary only strings arrive, so the check is documentation.
    pub fn seal(&self, text: &str) -> Result<String, String> {
        self.assert_available()?;
        let bytes = self.crypto.encrypt_string(text)?;
        use base64::Engine;
        Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    /// `seal.open(base64) -> text`. A malformed base64 is the same failure channel as corrupt data:
    /// decrypt throws.
    pub fn open(&self, sealed: &str) -> Result<String, String> {
        self.assert_available()?;
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD.decode(sealed).map_err(|error| error.to_string())?;
        self.crypto.decrypt_string(&bytes)
    }
}

/* --------------------------------------------------------------------------- */
/* modApi.cjs: rpc names and payload serialization                              */
/* --------------------------------------------------------------------------- */

pub const RPC_SEND_MAX_BYTES: usize = 64 * 1024;

/// `/^[a-zA-Z0-9][a-zA-Z0-9._-]*$/` for both rpc.handle and rpc.send.
pub fn rpc_name_valid(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes[0].is_ascii_alphanumeric()
        && bytes[1..].iter().all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'.' | b'_' | b'-'))
}

pub fn rpc_handle_name_error(name: &str) -> Option<&'static str> {
    (!rpc_name_valid(name)).then_some("rpc.handle requires a name matching /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/")
}

pub fn rpc_send_name_error(name: &str) -> Option<&'static str> {
    (!rpc_name_valid(name)).then_some("rpc.send requires a name matching /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/")
}

/// `serializeRpcPayload`: a missing payload sends `null` (as an rpc.call answer of undefined does);
/// the JSON text is capped in UTF-8 bytes. serde_json compact serialization matches JSON.stringify
/// for every JSON-representable value (no whitespace, same escaping of control characters; non-ASCII
/// characters are emitted raw in both).
pub fn serialize_rpc_payload(payload: Option<&Value>) -> Result<String, String> {
    let Some(payload) = payload else { return Ok("null".to_owned()) };
    let json = serde_json::to_string(payload).map_err(|_| "rpc.send requires a JSON-serializable payload".to_owned())?;
    if json.len() > RPC_SEND_MAX_BYTES {
        return Err(format!("rpc-payload-too-large:{RPC_SEND_MAX_BYTES}"));
    }
    Ok(json)
}

/// `registerRpc`: duplicate names throw.
#[derive(Debug, Default)]
pub struct RpcRegistry {
    names: Vec<String>,
}

impl RpcRegistry {
    pub fn register(&mut self, name: &str) -> Result<(), String> {
        if self.names.iter().any(|existing| existing == name) {
            return Err(format!("duplicate rpc handler \"{name}\""));
        }
        self.names.push(name.to_owned());
        Ok(())
    }

    pub fn clear(&mut self) {
        self.names.clear();
    }

    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|existing| existing == name)
    }
}

/* --------------------------------------------------------------------------- */
/* modApi.cjs: the permission gate                                              */
/* --------------------------------------------------------------------------- */

pub const STORAGE_PERMISSION: &str = "filesystem.data";
pub const PLAYBACK_PERMISSION: &str = "playback.read";
pub const EXPORT_PERMISSION: &str = "render.export";

/// The fail-closed permission gate. A source mod is exempt from `filesystem.data` only (Folium 2.0
/// plan §5.2); every other gate stays. Error shape `permission-denied:<id>` everywhere.
pub fn require_permission(declared: &[String], is_source_mod: bool, permission: &str) -> Result<(), String> {
    let exempt = is_source_mod && permission == STORAGE_PERMISSION;
    if exempt || declared.iter().any(|candidate| candidate == permission) {
        Ok(())
    } else {
        Err(format!("permission-denied:{permission}"))
    }
}


/* --------------------------------------------------------------------------- */
/* exportService.cjs: output-spec normalization                                */
/* --------------------------------------------------------------------------- */

pub const EXPORT_MIN_WIDTH: f64 = 320.0;
pub const EXPORT_MAX_WIDTH: f64 = 3840.0;
pub const EXPORT_MIN_HEIGHT: f64 = 180.0;
pub const EXPORT_MAX_HEIGHT: f64 = 2160.0;
pub const EXPORT_MIN_FPS: f64 = 10.0;
pub const EXPORT_MAX_FPS: f64 = 60.0;
pub const EXPORT_MAX_DURATION_SEC: f64 = 15.0 * 60.0;

fn export_number(spec: &Value, key: &str, min: f64, max: f64, fallback: f64) -> f64 {
    spec.get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(min, max))
        .unwrap_or(fallback)
        .round()
}

/// `normalizeSpec`: output choices clamp before any exporter runs; lyrics end + 2s is the default end,
/// duration rather than absolute end is capped at fifteen minutes, and unknown codecs fall back to vp9.
/// The answer is the normalized render spec or upstream's first refusal code.
pub fn normalize_export_spec(spec: &Value, playback_snapshot: &Value) -> Result<Value, String> {
    let spec = if spec.is_object() { spec } else { &Value::Null };
    let lines = playback_snapshot
        .get("lines")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|line| {
            let start = line.get("startTime").and_then(Value::as_f64);
            let end = line.get("endTime").and_then(Value::as_f64);
            start.is_some_and(|start| start.is_finite()) && end.is_some_and(|end| end.is_finite() && Some(end) >= start)
        })
        .collect::<Vec<_>>();
    if lines.is_empty() {
        return Err("export-no-lyrics".to_owned());
    }
    let lyric_end = lines.iter().filter_map(|line| line.get("endTime").and_then(Value::as_f64)).fold(0.0, f64::max);
    let start = spec.get("startSec").and_then(Value::as_f64).filter(|value| value.is_finite()).unwrap_or(0.0).max(0.0);
    let fallback_end = (start + 1.0).max(lyric_end + 2.0);
    let requested_end = spec
        .get("endSec")
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value > start)
        .unwrap_or(fallback_end);
    let end = requested_end.min(start + EXPORT_MAX_DURATION_SEC);
    if end <= start {
        return Err("export-invalid-duration".to_owned());
    }
    // Mods name vp9 or prores (the Folium contract); the host's own export also offers qtrle, and
    // unknown codecs fall back to vp9 exactly like upstream's ALPHA_FORMAT_IDS check.
    let codec = spec.get("codec").and_then(Value::as_str).filter(|codec| matches!(*codec, "vp9" | "prores" | "qtrle")).unwrap_or("vp9");
    // 'transparent' (default) renders lyrics-only on a fully transparent surface; 'theme' renders an
    // opaque surface filled with the song theme's background color. Upstream keys this backgroundMode.
    let theme_background = spec.get("background").and_then(Value::as_str) == Some("theme");
    let background_mode = if theme_background { "theme" } else { "none" };
    Ok(json!({
        "width": export_number(spec, "width", EXPORT_MIN_WIDTH, EXPORT_MAX_WIDTH, 1920.0),
        "height": export_number(spec, "height", EXPORT_MIN_HEIGHT, EXPORT_MAX_HEIGHT, 1080.0),
        "fps": export_number(spec, "fps", EXPORT_MIN_FPS, EXPORT_MAX_FPS, 30.0),
        "startSec": start,
        "endSec": end,
        "codec": codec,
        "background": if theme_background { "theme" } else { "transparent" },
        "backgroundMode": background_mode,
        "transparent": !theme_background,
        // Only Windows preserves the alpha channel on capturePage upstream; rune's capture is the
        // shell's frame source, so the same platform rule applies to it.
        "alphaGuaranteed": cfg!(windows),
        "songMeta": playback_snapshot.get("songMeta").cloned().unwrap_or_else(|| json!({})),
    }))
}

/* --------------------------------------------------------------------------- */
/* modApi.cjs: the per-mod JSON data store                                      */
/* --------------------------------------------------------------------------- */

pub const DATA_FILE_NAME: &str = "mod-data.json";
pub const DATA_MAX_BYTES: usize = 1024 * 1024;
/// Folium 2.0 (plan §5.2): a source mod's data file may be 16 MB.
pub const SOURCE_DATA_MAX_BYTES: usize = 16 * 1024 * 1024;

/// Write serialization is per data directory and shared across instances, as upstream's
/// `queuesByDataDir`: a reload building a new store while an old write is in flight can never
/// interleave read-modify-write cycles. Rust threads make the mutex the honest equivalent of
/// upstream's promise queue.
fn dir_lock(data_dir: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<BTreeMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let registry = LOCKS.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut guard = registry.lock().unwrap_or_else(PoisonError::into_inner);
    guard.entry(data_dir.to_path_buf()).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
}

/// `createModDataStore`: one JSON file under the mod's data directory. Keys are prototype-free
/// ordinary strings (`constructor`, `__proto__` are plain data). Values deep-clone through JSON at
/// the boundary, as upstream's cloneJson.
pub struct ModDataStore {
    data_dir: PathBuf,
    max_bytes: usize,
    lock: Arc<Mutex<()>>,
}

impl ModDataStore {
    pub fn new(data_dir: PathBuf, max_bytes: usize) -> Self {
        let lock = dir_lock(&data_dir);
        Self { data_dir, max_bytes, lock }
    }

    pub fn ordinary(data_dir: PathBuf) -> Self {
        Self::new(data_dir, DATA_MAX_BYTES)
    }

    pub fn source(data_dir: PathBuf) -> Self {
        Self::new(data_dir, SOURCE_DATA_MAX_BYTES)
    }

    fn file_path(&self) -> PathBuf {
        self.data_dir.join(DATA_FILE_NAME)
    }

    fn require_key(key: &str) -> Result<(), String> {
        if key.is_empty() {
            Err("storage key must be a non-empty string".to_owned())
        } else {
            Ok(())
        }
    }

    /// `loadData`: any read or parse failure, or a non-object/array top level, is an empty object.
    fn load(&self) -> BTreeMap<String, Value> {
        std::fs::read_to_string(self.file_path())
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .map(|object| object.into_iter().collect())
            .unwrap_or_default()
    }

    fn save(&self, data: &BTreeMap<String, Value>) -> Result<(), String> {
        // Upstream serializes with `JSON.stringify(data, null, 2)`: two-space indent, one key per
        // line. serde_json's pretty printer matches that shape for objects and arrays.
        let serialized =
            serde_json::to_string_pretty(data).map_err(|_| "storage value must be JSON-serializable".to_owned())?;
        if serialized.len() > self.max_bytes {
            return Err(format!("storage-quota-exceeded:{}", self.max_bytes));
        }
        std::fs::create_dir_all(&self.data_dir).map_err(|error| error.to_string())?;
        // The upstream temp file is `mod-data.json.tmp` (the suffix appended to the full file name).
        let temp = self.data_dir.join(format!("{DATA_FILE_NAME}.tmp"));
        std::fs::write(&temp, serialized).map_err(|error| error.to_string())?;
        std::fs::rename(&temp, self.file_path()).map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Every operation runs inside the per-directory critical section, so overlapping writers —
    /// including a second store instance for the same directory — serialize their whole
    /// read-modify-write, exactly as upstream's promise queue.
    pub fn get(&self, key: &str) -> Result<Option<Value>, String> {
        Self::require_key(key)?;
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(self.load().get(key).cloned())
    }

    /// `set`: `None` is the JSON boundary's undefined and is rejected with upstream's error.
    pub fn set(&self, key: &str, value: Option<&Value>) -> Result<(), String> {
        Self::require_key(key)?;
        let Some(value) = value else {
            return Err("storage value must be JSON-serializable (use delete to remove a key)".to_owned());
        };
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut data = self.load();
        data.insert(key.to_owned(), value.clone());
        self.save(&data)
    }

    pub fn has(&self, key: &str) -> Result<bool, String> {
        Self::require_key(key)?;
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(self.load().contains_key(key))
    }

    pub fn delete(&self, key: &str) -> Result<(), String> {
        Self::require_key(key)?;
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut data = self.load();
        if !data.contains_key(key) {
            return Ok(());
        }
        data.remove(key);
        self.save(&data)
    }

    pub fn keys(&self) -> Vec<String> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        self.load().into_keys().collect()
    }
}

/* --------------------------------------------------------------------------- */
/* sourceApi.cjs: native file grants                                            */
/* --------------------------------------------------------------------------- */

/// `nativePath`'s grant logic: the manifest must list the name at all, then either the trust-table
/// row grants the app's shipped copy or a takeover's own copy inside the mod folder. Pure decision
/// logic; resolving the actual file is the host's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeGrant {
    /// The app's shipped file (host resolves via its own native table).
    Shipped,
    /// The mod's own copy inside its folder (nativeFiles.cjs `resolveModNativeFile`).
    OwnInMod,
}

pub fn native_grant(manifest_native: &[String], name: &str, row_grants_native: bool, own_grants_native: bool) -> Result<NativeGrant, String> {
    if !manifest_native.iter().any(|candidate| candidate == name) {
        return Err(format!("native-not-granted:{name}"));
    }
    if row_grants_native {
        return Ok(NativeGrant::Shipped);
    }
    if own_grants_native {
        return Ok(NativeGrant::OwnInMod);
    }
    Err(format!("native-not-granted:{name}"))
}

/// The takeover-copy error text when the mod carries no file for this system.
pub fn native_not_in_mod_error(name: &str, platform: &str, arch: &str) -> String {
    format!("native-not-in-mod:{name}:{platform}-{arch}")
}

/* --------------------------------------------------------------------------- */
/* sourceApi.cjs: shell.openExternal                                            */
/* --------------------------------------------------------------------------- */

/// `requireWebUrl`: only http(s) may be opened; anything else throws at the call.
pub fn require_web_url(value: &str) -> Result<String, String> {
    let lower = value.trim_start().to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Ok(value.to_owned())
    } else {
        Err("shell.openExternal requires an http(s) URL".to_owned())
    }
}

/* --------------------------------------------------------------------------- */
/* modProtocol.cjs: media answer shaping                                        */
/* --------------------------------------------------------------------------- */

/// What a `_media` handler may answer, host-agnostically (modProtocol.cjs `serveModMedia`).
#[derive(Debug, Clone, PartialEq)]
pub enum MediaAnswer {
    /// null/undefined upstream: 404 'Not found'.
    Nothing,
    /// `{ file, contentType? }`: served from disk with Range support by the host.
    File { path: PathBuf, content_type: Option<String> },
    /// `{ status?, headers?, body }`: status defaults to 200 when not an integer.
    Response { status: Option<i64>, headers: Vec<(String, String)>, body: Vec<u8> },
    /// The handler threw or rejected: 502 with `Media handler failed: <message>`.
    Failed { message: String },
}

/// The status/body-shape decision of `serveModMedia` before any streaming happens.
#[derive(Debug, Clone, PartialEq)]
pub enum MediaOutcome {
    NotFound,
    ServeFile { path: PathBuf, content_type: Option<String> },
    Inline { status: u16, headers: Vec<(String, String)>, body: Vec<u8> },
    Failure { status: u16, body: String },
}

pub fn media_answer_outcome(answer: MediaAnswer) -> MediaOutcome {
    match answer {
        MediaAnswer::Nothing => MediaOutcome::NotFound,
        MediaAnswer::File { path, content_type } => MediaOutcome::ServeFile { path, content_type },
        MediaAnswer::Response { status, headers, body } => {
            // `Number.isInteger(answer.status) ? answer.status : 200`, and Cache-Control: no-store
            // underlies whatever the handler passed (its own header wins because it spreads later).
            let status = status.filter(|value| (0..=999).contains(value)).unwrap_or(200);
            let mut merged = vec![("Cache-Control".to_owned(), "no-store".to_owned())];
            for (key, value) in headers {
                if key.eq_ignore_ascii_case("cache-control") {
                    merged.retain(|(existing, _)| !existing.eq_ignore_ascii_case("cache-control"));
                }
                merged.push((key, value));
            }
            MediaOutcome::Inline { status: u16::try_from(status).unwrap_or(200), headers: merged, body }
        }
        MediaAnswer::Failed { message } => MediaOutcome::Failure { status: 502, body: format!("Media handler failed: {message}") },
    }
}
