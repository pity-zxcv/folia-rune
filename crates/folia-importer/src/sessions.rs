//! Validated provider sessions and the write-only side of their migration.
//!
//! Electron keeps provider sign-in JSON in its main-process store. The Rust port keeps the same
//! provider session shapes in the operating-system keyring (`<provider>-session`, or the macOS
//! accounts vault). Payloads are validated against the exact Rust schema before they are offered
//! to the sink, are never written into a TOML file, and never appear in a report.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;

use serde::Deserialize;

use crate::report::ImportReport;

#[derive(Clone, PartialEq, Eq)]
pub struct ImportedSession {
    pub(crate) provider: String,
    pub(crate) source_key: String,
    pub(crate) payload: String,
}

impl ImportedSession {
    pub(crate) fn new(provider: &str, source_key: &str, payload: String) -> Self {
        Self { provider: provider.to_owned(), source_key: source_key.to_owned(), payload }
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn source_key(&self) -> &str {
        &self.source_key
    }

}

impl fmt::Debug for ImportedSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ImportedSession")
            .field("provider", &self.provider)
            .field("source_key", &self.source_key)
            .field("payload", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStoreOutcome {
    Stored,
    KeptExisting,
    Disabled,
}

pub trait SessionSink {
    fn store(&self, provider: &str, payload: &str) -> Result<SessionStoreOutcome, String>;
}

/// A sink for tests or `--dry-run` style callers: writes nothing.
#[derive(Debug, Default)]
pub struct NoopSessionSink;

impl SessionSink for NoopSessionSink {
    fn store(&self, _provider: &str, _payload: &str) -> Result<SessionStoreOutcome, String> {
        Ok(SessionStoreOutcome::Disabled)
    }
}

/// An in-memory sink for tests; it keeps existing values just like the real keyring sink.
#[derive(Debug, Default)]
pub struct MemorySessionSink {
    entries: Mutex<BTreeMap<String, String>>,
}

impl MemorySessionSink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn entries(&self) -> BTreeMap<String, String> {
        self.entries.lock().map(|entries| entries.clone()).unwrap_or_default()
    }
}

impl SessionSink for MemorySessionSink {
    fn store(&self, provider: &str, payload: &str) -> Result<SessionStoreOutcome, String> {
        let mut entries = self.entries.lock().map_err(|_| "session sink lock poisoned".to_owned())?;
        if entries.contains_key(provider) {
            return Ok(SessionStoreOutcome::KeptExisting);
        }
        entries.insert(provider.to_owned(), payload.to_owned());
        Ok(SessionStoreOutcome::Stored)
    }
}

/// The real sink: the OS keyring entries the Rust providers read.
#[derive(Debug, Clone)]
pub struct KeyringSessionSink {
    service: String,
}

impl KeyringSessionSink {
    pub fn new(service: impl Into<String>) -> Self {
        Self { service: service.into() }
    }

    fn store_direct(&self, provider: &str, payload: &str) -> Result<SessionStoreOutcome, String> {
        let account = format!("{provider}-session");
        let entry = keyring::Entry::new(&self.service, &account).map_err(|error| format!("keyring unavailable: {error}"))?;
        match entry.get_password() {
            Ok(_) => Ok(SessionStoreOutcome::KeptExisting),
            Err(keyring::Error::NoEntry) => {
                entry.set_password(payload).map_err(|error| format!("keyring write failed: {error}"))?;
                Ok(SessionStoreOutcome::Stored)
            }
            Err(error) => Err(format!("keyring read failed: {error}")),
        }
    }

    #[cfg(target_os = "macos")]
    fn store_vault(&self, provider: &str, payload: &str) -> Result<SessionStoreOutcome, String> {
        #[derive(Default, serde::Deserialize, serde::Serialize)]
        struct Vault {
            #[serde(default)]
            entries: BTreeMap<String, String>,
        }
        let vault_entry =
            keyring::Entry::new(&self.service, "accounts-vault").map_err(|error| format!("keyring unavailable: {error}"))?;
        let mut vault = match vault_entry.get_password() {
            Ok(raw) => serde_json::from_str::<Vault>(&raw)
                .map_err(|_| "existing macOS session vault is unreadable; left untouched".to_owned())?,
            Err(keyring::Error::NoEntry) => Vault::default(),
            Err(error) => return Err(format!("keyring read failed: {error}")),
        };
        if vault.entries.contains_key(provider) {
            return Ok(SessionStoreOutcome::KeptExisting);
        }
        vault.entries.insert(provider.to_owned(), payload.to_owned());
        let raw = serde_json::to_string(&vault).map_err(|_| "cannot encode macOS session vault".to_owned())?;
        vault_entry.set_password(&raw).map_err(|error| format!("keyring write failed: {error}"))?;
        Ok(SessionStoreOutcome::Stored)
    }
}

impl SessionSink for KeyringSessionSink {
    fn store(&self, provider: &str, payload: &str) -> Result<SessionStoreOutcome, String> {
        #[cfg(target_os = "macos")]
        {
            self.store_vault(provider, payload)
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.store_direct(provider, payload)
        }
    }
}

// --- Exact Rust provider session schemas (mirrors folia-omni's provider structs) ---------------

#[allow(dead_code)]
#[derive(Deserialize)]
struct BodianSession {
    device_id: String,
    #[serde(default)]
    uid: Option<String>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    nickname: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct KugouSession {
    guid: String,
    mid: String,
    #[serde(default)]
    dfid: Option<String>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    userid: Option<String>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct NeteaseSession {
    device_id: String,
    #[serde(default)]
    music_u: Option<String>,
    #[serde(default)]
    csrf: Option<String>,
    #[serde(default)]
    vip: Option<bool>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct QishuiCredential {
    ticket: String,
    guard_key: String,
    guard_cert: String,
    guard_ts_sign: String,
    access_code: String,
    open_id: String,
    expires_at: u64,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    nickname: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct QishuiSession {
    device_id: String,
    #[serde(default)]
    credential: Option<QishuiCredential>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct QqDevice {
    display: String,
    fingerprint: String,
    proc_version: String,
    imei: String,
    android_id: String,
    open_udid: String,
    #[serde(default)]
    qimei: Option<String>,
    #[serde(default)]
    qimei36: Option<String>,
    #[serde(default)]
    qimei_saved_at: Option<u64>,
    #[serde(default)]
    session_uid: Option<String>,
    #[serde(default)]
    session_sid: Option<String>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct QqCredential {
    musicid: String,
    musickey: String,
    login_type: i64,
    #[serde(default)]
    encrypt_uin: Option<String>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct QqSession {
    device: QqDevice,
    #[serde(default)]
    credential: Option<QqCredential>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct SpotifyTokens {
    access_token: String,
    refresh_token: String,
    expires_at: u64,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct SpotifyUser {
    id: String,
    nickname: String,
    #[serde(default)]
    avatar_url: Option<String>,
    #[serde(default)]
    premium: Option<bool>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct SpotifySession {
    tokens: SpotifyTokens,
    user: SpotifyUser,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct YtmWebSession {
    version: u32,
    cookie: String,
    sapisid: String,
    user_agent: String,
    #[serde(default)]
    user: Option<serde_json::Value>,
    #[serde(default)]
    stored_at: u64,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct NavidromeConnection {
    #[serde(rename = "serverUrl")]
    server_url: String,
    username: String,
    #[serde(rename = "passwordHash")]
    password_hash: String,
    #[serde(default)]
    origin: String,
}

/// Whether a payload deserializes into the Rust provider's session shape and passes the same
/// semantic checks `restore_session` applies.
pub(crate) fn validate_session(provider: &str, payload: &str) -> bool {
    match provider {
        "bodian" => serde_json::from_str::<BodianSession>(payload).is_ok(),
        "kugou" => serde_json::from_str::<KugouSession>(payload).is_ok(),
        "netease" => serde_json::from_str::<NeteaseSession>(payload).is_ok(),
        "qishui" => serde_json::from_str::<QishuiSession>(payload).is_ok(),
        "qq" => serde_json::from_str::<QqSession>(payload).is_ok(),
        "spotify" => serde_json::from_str::<SpotifySession>(payload).is_ok(),
        "ytm" => match serde_json::from_str::<YtmWebSession>(payload) {
            Ok(session) => session.version == 1 && !session.cookie.is_empty() && !session.sapisid.is_empty(),
            Err(_) => false,
        },
        "navidrome" => match serde_json::from_str::<NavidromeConnection>(payload) {
            Ok(connection) => {
                !connection.server_url.trim().is_empty()
                    && !connection.username.trim().is_empty()
                    && !connection.password_hash.is_empty()
            }
            Err(_) => false,
        },
        _ => false,
    }
}

fn json_string_or_number(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_owned()),
        serde_json::Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn sapisid_from_cookie(cookie: &str) -> Option<String> {
    let mut secure_fallback = None;
    for part in cookie.split(';') {
        let Some((name, value)) = part.split_once('=') else { continue };
        let name = name.trim();
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match name {
            "SAPISID" => return Some(value.to_owned()),
            "__Secure-3PAPISID" => secure_fallback = Some(value.to_owned()),
            _ => {}
        }
    }
    secure_fallback
}

fn transform_spotify(object: &serde_json::Map<String, serde_json::Value>) -> Option<serde_json::Value> {
    let credentials = object.get("credentials").or_else(|| object.get("tokens"))?.as_object()?;
    let user = object.get("user")?.as_object()?;
    let tokens = serde_json::json!({
        "access_token": credentials.get("access_token")?.as_str()?,
        "refresh_token": credentials.get("refresh_token")?.as_str()?,
        "expires_at": credentials.get("expires_at")?.clone(),
    });
    let user = serde_json::json!({
        "id": user.get("id")?.as_str()?,
        "nickname": user.get("nickname")?.as_str()?,
        "avatar_url": user.get("avatar_url").cloned().unwrap_or(serde_json::Value::Null),
        "premium": user.get("premium").cloned().unwrap_or(serde_json::Value::Null),
    });
    Some(serde_json::json!({ "tokens": tokens, "user": user }))
}

fn transform_bodian(object: &serde_json::Map<String, serde_json::Value>, standalone_device_id: Option<&str>) -> Option<serde_json::Value> {
    let device_id = object
        .get("device_id")
        .and_then(json_string_or_number)
        .or_else(|| standalone_device_id.map(str::to_owned))?;
    let user = object.get("user").and_then(serde_json::Value::as_object);
    let uid = object
        .get("uid")
        .and_then(json_string_or_number)
        .or_else(|| user.and_then(|user| user.get("id")).and_then(json_string_or_number))?;
    let token = object.get("token").and_then(serde_json::Value::as_str).filter(|token| !token.is_empty())?;
    let mut transformed = serde_json::Map::new();
    transformed.insert("device_id".to_owned(), serde_json::Value::String(device_id));
    transformed.insert("uid".to_owned(), serde_json::Value::String(uid));
    transformed.insert("token".to_owned(), serde_json::Value::String(token.to_owned()));
    if let Some(user) = user {
        if let Some(nickname) = user.get("nickname").and_then(serde_json::Value::as_str) {
            transformed.insert("nickname".to_owned(), serde_json::Value::String(nickname.to_owned()));
        }
        if let Some(avatar) = user.get("avatar_url").and_then(serde_json::Value::as_str) {
            transformed.insert("avatar_url".to_owned(), serde_json::Value::String(avatar.to_owned()));
        }
    }
    Some(serde_json::Value::Object(transformed))
}

fn transform_ytm(object: &serde_json::Map<String, serde_json::Value>) -> Option<serde_json::Value> {
    let version = object.get("version").and_then(|value| value.as_u64().or_else(|| value.as_i64().map(|n| n as u64)))?;
    let cookie = object.get("cookie")?.as_str().filter(|cookie| !cookie.is_empty())?;
    let sapisid = object
        .get("sapisid")
        .and_then(serde_json::Value::as_str)
        .filter(|sapisid| !sapisid.is_empty())
        .map(str::to_owned)
        .or_else(|| sapisid_from_cookie(cookie))?;
    let user_agent = object
        .get("userAgent")
        .or_else(|| object.get("user_agent"))
        .and_then(serde_json::Value::as_str)
        .filter(|agent| !agent.is_empty())?;
    let stored_at = object
        .get("storedAt")
        .or_else(|| object.get("stored_at"))
        .and_then(|value| value.as_u64().or_else(|| value.as_i64().map(|n| n.max(0) as u64)))
        .unwrap_or(0);
    Some(serde_json::json!({
        "version": version,
        "cookie": cookie,
        "sapisid": sapisid,
        "user_agent": user_agent,
        "user": object.get("user").cloned().unwrap_or(serde_json::Value::Null),
        "stored_at": stored_at,
    }))
}

fn transform_kugou(object: &serde_json::Map<String, serde_json::Value>) -> Option<serde_json::Value> {
    let cookies = object
        .get("cookies")
        .and_then(serde_json::Value::as_object)
        .unwrap_or(object);
    let guid = cookies
        .get("guid")
        .or_else(|| cookies.get("KUGOU_API_GUID"))
        .and_then(json_string_or_number)?;
    let mid = cookies
        .get("mid")
        .or_else(|| cookies.get("KUGOU_API_MID"))
        .and_then(json_string_or_number)?;
    let mut transformed = serde_json::Map::new();
    transformed.insert("guid".to_owned(), serde_json::Value::String(guid));
    transformed.insert("mid".to_owned(), serde_json::Value::String(mid));
    for (destination, sources) in [
        ("dfid", &["dfid", "KUGOU_API_DFID", "dfid_cookie"][..]),
        ("token", &["token", "KUGOU_API_TOKEN", "t"][..]),
        ("userid", &["userid", "user_id", "KUGOU_API_USERID"][..]),
    ] {
        if let Some(value) = sources.iter().find_map(|key| cookies.get(*key).and_then(json_string_or_number)) {
            transformed.insert(destination.to_owned(), serde_json::Value::String(value));
        }
    }
    Some(serde_json::Value::Object(transformed))
}

/// Turn an electron-store value (a JSON string or value) into a compact payload in the exact Rust
/// provider schema. Electron source repositories currently seal most sessions with `safeStorage`
/// (base64 text, not JSON); those return `None` and stay untouched. Unsealed/legacy plaintext
/// shapes are transformed (Spotify `credentials` → `tokens`, Bodian `user` + `BODIAN_DEVICE_ID` →
/// flat fields, YTM camelCase + cookie-derived SAPISID → snake_case, KuGou cookie maps → session
/// fields) and then validated by [`validate_session`].
pub(crate) fn prepared_session_payload(
    provider: &str,
    value: &serde_json::Value,
    bodian_device_id: Option<&str>,
) -> Option<String> {
    let object = match value {
        serde_json::Value::String(text) => serde_json::from_str::<serde_json::Value>(text).ok()?,
        other => other.clone(),
    };
    let map = object.as_object()?;
    let canonical = serde_json::to_string(&object).ok()?;
    if validate_session(provider, &canonical) {
        return Some(canonical);
    }
    let transformed = match provider {
        "spotify" => transform_spotify(map)?,
        "bodian" => transform_bodian(map, bodian_device_id)?,
        "ytm" => transform_ytm(map)?,
        "kugou" => transform_kugou(map)?,
        _ => return None,
    };
    let text = serde_json::to_string(&transformed).ok()?;
    validate_session(provider, &text).then_some(text)
}

pub(crate) fn apply_sessions(sessions: &[ImportedSession], sink: &dyn SessionSink, report: &mut ImportReport) {
    for session in sessions {
        let target = format!("keyring:{}-session", session.provider);
        match sink.store(&session.provider, &session.payload) {
            Ok(SessionStoreOutcome::Stored) => {
                report.imported("keyring", session.source_key.clone(), target);
            }
            Ok(SessionStoreOutcome::KeptExisting) => {
                report.skipped(
                    "keyring",
                    session.source_key.clone(),
                    "existing Rust session kept for this provider",
                );
            }
            Ok(SessionStoreOutcome::Disabled) => {
                report.skipped("keyring", session.source_key.clone(), "session persistence disabled");
            }
            Err(error) => {
                report.skipped("keyring", session.source_key.clone(), error);
            }
        }
    }
}

/// Validate a Navidrome localStorage config object and build the Rust connection payload.
pub(crate) fn navidrome_session_payload(config: &serde_json::Value, origin: &str) -> Option<String> {
    let object = config.as_object()?;
    let server_url = object.get("serverUrl")?.as_str()?.trim();
    let username = object.get("username")?.as_str()?.trim();
    let password = object.get("passwordHash")?.as_str()?;
    if server_url.is_empty() || username.is_empty() || password.is_empty() {
        return None;
    }
    let payload = serde_json::json!({
        "serverUrl": server_url,
        "username": username,
        "passwordHash": password,
        "origin": if origin == "server" { "server" } else { "manual" },
    });
    let text = serde_json::to_string(&payload).ok()?;
    validate_session("navidrome", &text).then_some(text)
}
