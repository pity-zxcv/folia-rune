//! Decryption of Electron `safeStorage`-sealed provider sessions on Windows.
//!
//! Electron on Windows uses Chromium's `os_crypt` v10 format: the 32-byte AES-256-GCM key sits in
//! the profile's `Local State` file as base64(`DPAPI` + CryptProtectData(key)) for the current
//! Windows user, and each `safeStorage.encryptString` result is base64(`v10` + 12-byte nonce +
//! ciphertext + 16-byte GCM tag) with no additional authenticated data. Decrypted values are
//! handed directly to the existing session validator/keyring sink and are never logged, printed
//! or written to disk in plaintext.
//!
//! Other operating systems skip sealed sessions: Electron there uses platform keychains or an
//! unencrypted basic_text fallback, which this Windows-only importer path deliberately does not
//! emulate.

use std::path::Path;

use serde_json::Value;

pub(crate) struct SafeStorage {
    #[cfg(windows)]
    key: Option<[u8; 32]>,
    #[cfg(windows)]
    load_error: Option<&'static str>,
}

impl SafeStorage {
    pub(crate) fn load(profile_dir: &Path) -> Self {
        #[cfg(windows)]
        {
            match load_windows_key(profile_dir) {
                Ok(key) => Self { key: Some(key), load_error: None },
                Err(reason) => Self { key: None, load_error: Some(reason) },
            }
        }
        #[cfg(not(windows))]
        {
            let _ = profile_dir;
            Self {}
        }
    }

    /// Return `Ok(None)` when the value is ordinary plaintext JSON (a JSON string that parses, or a
    /// JSON object); return the decrypted JSON value for a `safeStorage` sealed value; return a
    /// fixed, value-free error reason when a sealed value cannot be opened on this OS/user/profile.
    pub(crate) fn decrypt_if_sealed(&self, raw: &Value) -> Result<Option<Value>, &'static str> {
        let Some(text) = raw.as_str() else {
            return Ok(None);
        };
        if serde_json::from_str::<Value>(text).is_ok() {
            return Ok(None);
        }
        #[cfg(not(windows))]
        {
            let _ = text;
            Err("safeStorage-sealed session skipped: decryption is only implemented on Windows")
        }
        #[cfg(windows)]
        {
            decrypt_sealed(self, text).map(Some)
        }
    }
}

#[cfg(windows)]
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    STANDARD.decode(text.trim()).ok()
}

#[cfg(windows)]
fn load_windows_key(profile_dir: &Path) -> Result<[u8; 32], &'static str> {
    let raw = std::fs::read_to_string(profile_dir.join("Local State"))
        .map_err(|_| "Electron Local State is unavailable; cannot unlock the safeStorage key")?;
    let value: Value = serde_json::from_str(&raw)
        .map_err(|_| "Electron Local State is not valid JSON; cannot unlock the safeStorage key")?;
    let encoded = value
        .get("os_crypt")
        .and_then(|os_crypt| os_crypt.get("encrypted_key"))
        .and_then(Value::as_str)
        .filter(|encoded| !encoded.trim().is_empty())
        .ok_or("Electron Local State has no os_crypt.encrypted_key")?;
    let bytes = decode_base64(encoded).ok_or("Electron os_crypt key is not valid base64")?;
    let payload = bytes.strip_prefix(b"DPAPI").ok_or("Electron os_crypt key does not carry the DPAPI prefix")?;
    let key = folia_os_seal::OsSeal
        .open(payload)
        .map_err(|_| "DPAPI could not unwrap the Electron os_crypt key for this Windows user")?;
    if key.len() != 32 {
        return Err("unwrapped Electron os_crypt key is not a 32-byte AES-256 key");
    }
    let mut output = [0u8; 32];
    output.copy_from_slice(&key);
    Ok(output)
}

#[cfg(windows)]
fn decrypt_sealed(storage: &SafeStorage, text: &str) -> Result<Value, &'static str> {
    use aes_gcm::{Aes256Gcm, Nonce, aead::{Aead, KeyInit}};

    let bytes = decode_base64(text)
        .ok_or("safeStorage-sealed session value is not valid base64 and not plaintext JSON")?;
    if !bytes.starts_with(b"v10") {
        return Err("sealed session value does not carry the v10 safeStorage prefix");
    }
    if bytes.len() < 3 + 12 + 16 {
        return Err("sealed session value is too short to be a v10 safeStorage blob");
    }
    let key = storage.key.ok_or_else(|| {
        storage.load_error.unwrap_or("Electron safeStorage key is unavailable from this profile's Local State")
    })?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "Electron safeStorage key is not a valid AES-256 key")?;
    let nonce = Nonce::from_slice(&bytes[3..15]);
    let plaintext = cipher
        .decrypt(nonce, &bytes[15..])
        .map_err(|_| "sealed session value could not be decrypted for this Windows user (wrong profile key or damaged blob)")?;
    let value: Value = serde_json::from_slice(&plaintext)
        .map_err(|_| "decrypted safeStorage session is not JSON")?;
    if !value.is_object() {
        return Err("decrypted safeStorage session is not a JSON object");
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plaintext_json_is_not_treated_as_sealed() {
        let storage = SafeStorage::load(Path::new("does-not-exist"));
        let object = serde_json::json!({"tokens": {"access_token": "x"}});
        assert_eq!(storage.decrypt_if_sealed(&object).unwrap(), None);
        let text = Value::String(object.to_string());
        assert_eq!(storage.decrypt_if_sealed(&text).unwrap(), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn sealed_values_are_skipped_off_windows() {
        let storage = SafeStorage::load(Path::new("does-not-exist"));
        let sealed = Value::String("djEwYWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXo=".to_owned());
        assert!(storage.decrypt_if_sealed(&sealed).unwrap_err().contains("Windows"));
    }
}
