//! Port of the portable semantics of `electron/modSystem/modSecrets.cjs` and `fileGrants.cjs`.
//! OS credential sealing and id generation are host-injected; the declaration, validation, persistence
//! shape, eviction, and notice rules are upstream-faithful.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde_json::Value;

/* === modSecrets === */

pub const SECRETS_FILE_NAME: &str = "secrets.json";
pub const SECRET_MAX_BYTES: usize = 8 * 1024;
pub const SOURCE_SECRET_MAX_BYTES: usize = 64 * 1024;
pub const SECRET_KEY_MAX_LENGTH: usize = 128;
pub const SECRET_KEYS_PER_MOD: usize = 64;

/// `isUsableKey`: a non-empty string of at most SECRET_KEY_MAX_LENGTH characters.
pub fn secret_key_usable(key: &str) -> bool {
    !key.is_empty() && key.chars().count() <= SECRET_KEY_MAX_LENGTH
}

/// OS sealing, host-injected (DPAPI/Keychain/libsecret; `available` false keeps values memory-only).
pub trait SecretSealer {
    fn available(&self) -> bool;
    fn seal(&self, value: &str) -> Result<Vec<u8>, String>;
    fn open(&self, sealed: &[u8]) -> Result<String, String>;
}

/// One mod's secrets store, backed by `secrets.json` beside mod-data.json. Upstream serializes one mod's
/// operations on a promise chain; the Rust host holds the store behind a mutex, the same exclusion.
pub struct ModSecrets<S: SecretSealer> {
    dir: PathBuf,
    sealer: S,
    /// Keys the window declared this run, plus manifest slots for a source mod (counted as declared from
    /// the start). `window_declared` tracks whether any declaration has landed this run, for the
    /// read-before-declaration allowance.
    window_declared: bool,
    declared: BTreeSet<String>,
    slots: Vec<String>,
    /// Values that cannot be sealed live here, for this run only.
    memory: HashMap<String, String>,
    /// Decrypted cache of the file.
    opened: HashMap<String, String>,
    max_bytes: usize,
    /// Change notices, key only — the value never travels with one. Host-drained.
    notices: Vec<String>,
}

fn read_sealed_file(path: &Path) -> BTreeMap<String, String> {
    let mut sealed = BTreeMap::new();
    if let Ok(text) = std::fs::read_to_string(path) {
        if let Ok(Value::Object(entries)) = serde_json::from_str::<Value>(&text) {
            for (key, value) in entries {
                if let Some(ciphertext) = value.as_str() {
                    sealed.insert(key, ciphertext.to_owned());
                }
            }
        }
    }
    sealed
}

fn write_sealed_file(path: &Path, sealed: &BTreeMap<String, String>) -> std::io::Result<()> {
    if sealed.is_empty() {
        // An empty map removes the file.
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // The upstream temp path is `${file}.tmp`; write atomically then rename.
    let temp = path.parent().map(|p| p.join(format!("{}.tmp", path.file_name().unwrap().to_string_lossy()))).unwrap_or_else(|| path.to_path_buf());
    let text = serde_json::to_string_pretty(sealed).unwrap_or_else(|_| "{}".to_owned());
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path)?;
    Ok(())
}

impl<S: SecretSealer> ModSecrets<S> {
    /// `slots` are the source mod's manifest secret keys; `max_bytes` its class cap (64 KB source, 8 KB
    /// otherwise).
    pub fn new(dir: PathBuf, sealer: S, slots: Vec<String>, max_bytes: usize) -> Self {
        ModSecrets {
            dir,
            sealer,
            window_declared: false,
            declared: BTreeSet::new(),
            slots,
            memory: HashMap::new(),
            opened: HashMap::new(),
            max_bytes,
            notices: Vec::new(),
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.join(SECRETS_FILE_NAME)
    }

    fn can_seal(&self) -> bool {
        // Asked at every use, as upstream: a keyring can come and go.
        self.sealer.available()
    }

    /// `requireKey`: accepted — declared, memory-held, a manifest slot, on disk, or a read before the
    /// window's first declaration of the run. Else `secret-undeclared:<key>`.
    fn require_key(&self, key: &str, write: bool) -> Result<(), String> {
        if key.is_empty() {
            return Err("secret key must be a non-empty string".to_owned());
        }
        if self.declared.contains(key) || self.memory.contains_key(key) || self.slots.iter().any(|slot| slot == key) {
            return Ok(());
        }
        if read_sealed_file(&self.file()).contains_key(key) {
            return Ok(());
        }
        if !write && !self.window_declared {
            return Ok(());
        }
        Err(format!("secret-undeclared:{key}"))
    }

    /// `requireValue`: null/empty clears; UTF-8 bytes capped at the class maximum.
    fn require_value(&self, value: Option<&str>) -> Result<Option<String>, String> {
        let Some(value) = value else { return Ok(None) };
        if value.is_empty() {
            return Ok(None);
        }
        if value.len() > self.max_bytes {
            return Err(format!("secret-too-large:{}", self.max_bytes));
        }
        Ok(Some(value.to_owned()))
    }

    /// `readValue`: memory first, then the decrypted cache, then the file. A sealed value that cannot be
    /// opened right now reads as unset and stays on disk.
    fn read_value(&mut self, key: &str) -> Option<String> {
        if let Some(value) = self.memory.get(key) {
            return Some(value.clone());
        }
        if let Some(value) = self.opened.get(key) {
            return Some(value.clone());
        }
        let sealed = read_sealed_file(&self.file());
        let ciphertext = sealed.get(key)?;
        if !self.can_seal() {
            return None;
        }
        let bytes = base64_decode(ciphertext)?;
        let value = self.sealer.open(&bytes).ok()?;
        self.opened.insert(key.to_owned(), value.clone());
        Some(value)
    }

    pub fn get(&mut self, key: &str) -> Result<Option<String>, String> {
        self.require_key(key, false)?;
        Ok(self.read_value(key))
    }

    pub fn has(&mut self, key: &str) -> Result<bool, String> {
        self.require_key(key, false)?;
        Ok(self.read_value(key).is_some())
    }

    /// `set`: sealed when possible, memory-only otherwise (and a stale sealed copy is removed so an older
    /// value cannot come back on the next start). Only an actual change is announced.
    pub fn set(&mut self, key: &str, value: Option<&str>) -> Result<(), String> {
        self.require_key(key, true)?;
        let value = self.require_value(value)?;
        let previous = self.read_value(key);
        let mut sealed = read_sealed_file(&self.file());
        match value.clone() {
            None => {
                self.memory.remove(key);
                self.opened.remove(key);
                if sealed.remove(key).is_some() {
                    let _ = write_sealed_file(&self.file(), &sealed);
                }
            }
            Some(value) => {
                let ciphertext = if self.can_seal() {
                    self.sealer.seal(&value).ok().map(base64_encode)
                } else {
                    None
                };
                match ciphertext {
                    Some(ciphertext) => {
                        sealed.insert(key.to_owned(), ciphertext);
                        let _ = write_sealed_file(&self.file(), &sealed);
                        self.memory.remove(key);
                        self.opened.insert(key.to_owned(), value.clone());
                    }
                    None => {
                        self.memory.insert(key.to_owned(), value.clone());
                        self.opened.remove(key);
                        if sealed.remove(key).is_some() {
                            let _ = write_sealed_file(&self.file(), &sealed);
                        }
                    }
                }
            }
        }
        if previous != value {
            self.notices.push(key.to_owned());
        }
        Ok(())
    }

    /// `declare`: the window registered a settings section with these secret keys. Returns the count.
    pub fn declare(&mut self, keys: &[String]) -> Result<usize, String> {
        if !keys.iter().all(|key| secret_key_usable(key)) {
            return Err(format!("secret keys must be non-empty strings of at most {SECRET_KEY_MAX_LENGTH} characters"));
        }
        self.window_declared = true;
        for key in keys {
            self.declared.insert(key.clone());
        }
        if self.declared.len() > SECRET_KEYS_PER_MOD {
            return Err(format!("secret-too-many-keys:{SECRET_KEYS_PER_MOD}"));
        }
        Ok(self.declared.len())
    }

    /// `state`: whether values outlive this run, and which keys hold a usable value, sorted.
    pub fn state(&mut self) -> (bool, Vec<String>) {
        let mut keys: BTreeSet<String> = self.declared.clone();
        keys.extend(self.slots.iter().cloned());
        keys.extend(self.memory.keys().cloned());
        keys.extend(read_sealed_file(&self.file()).keys().cloned());
        let stored: Vec<String> = keys.into_iter().filter(|key| self.read_value(key).is_some()).collect();
        (self.can_seal(), stored)
    }

    /// `forget`: drops what this run holds (decrypted copies, memory-only values); declarations stay.
    pub fn forget(&mut self) {
        self.memory.clear();
        self.opened.clear();
    }

    /// Drains pending change notices (keys only).
    pub fn drain_notices(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notices)
    }
}

fn base64_encode(bytes: Vec<u8>) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

/* === fileGrants === */

pub const MAX_GRANTS_PER_MOD: usize = 32;

/// `/^[0-9a-f]{32}$/` — the opaque id a mod holds.
pub fn grant_id_valid(grant_id: &str) -> bool {
    grant_id.len() == 32 && grant_id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileGrant {
    pub path: String,
    pub granted_at: f64,
}

/// One mod's grant record behind `folium.ui.pickFile({ persist: true })` / `restoreFile`. Persistence is
/// host-injected through `grants` (read in, written out on change); file existence and id generation are
/// host effects passed per call. Every method never throws on a bad record, as upstream.
pub struct FileGrants {
    pub grants: BTreeMap<String, FileGrant>,
    pub max_per_mod: usize,
}

impl FileGrants {
    pub fn new(grants: BTreeMap<String, FileGrant>) -> Self {
        FileGrants { grants, max_per_mod: MAX_GRANTS_PER_MOD }
    }

    /// `add`: a fresh id, the cap evicting oldest-first by `grantedAt`. Returns whether the record changed
    /// plus the new id.
    pub fn add(&mut self, grant_id: String, path: String, granted_at: f64) -> String {
        self.grants.insert(grant_id.clone(), FileGrant { path, granted_at });
        // `ids.sort((a, b) => grants[a].grantedAt - grants[b].grantedAt)`, oldest first; overflow drops the front.
        let mut ids: Vec<String> = self.grants.keys().cloned().collect();
        ids.sort_by(|left, right| {
            let a = self.grants.get(left).map(|grant| grant.granted_at).unwrap_or(0.0);
            let b = self.grants.get(right).map(|grant| grant.granted_at).unwrap_or(0.0);
            a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
        });
        let overflow = ids.len().saturating_sub(self.max_per_mod);
        for id in ids.into_iter().take(overflow) {
            self.grants.remove(&id);
        }
        grant_id
    }

    /// `resolve`: the granted path when the id belongs to the mod and still names a regular file. A grant
    /// whose file is gone is dropped. `file_exists` is the host's stat.
    pub fn resolve(&mut self, grant_id: &str, file_exists: impl Fn(&str) -> bool) -> Option<String> {
        if !grant_id_valid(grant_id) {
            return None;
        }
        let grant = self.grants.get(grant_id)?;
        let path = grant.path.clone();
        if !file_exists(&path) {
            self.grants.remove(grant_id);
            return None;
        }
        Some(path)
    }

    /// `release`: true when the grant existed.
    pub fn release(&mut self, grant_id: &str) -> bool {
        self.grants.remove(grant_id).is_some()
    }
}
