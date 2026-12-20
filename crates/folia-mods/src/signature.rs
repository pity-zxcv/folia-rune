// Official Folium mod signatures: Ed25519 over a fixed text message and the signed tree digest.

use std::fs;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::Deserialize;

use crate::digest::{SIGNATURE_FILE, compute_signed_digest};
use crate::manifest::Manifest;

const SIGNATURE_FORMAT: &str = "folium-signature";
const SIGNATURE_VERSION: u32 = 1;
const SIGNATURE_FILE_MAX_BYTES: u64 = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyChannel {
    Release,
    Beta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrustedKey {
    pub key_id: &'static str,
    pub label: &'static str,
    pub channel: KeyChannel,
    /// Base64url-encoded raw Ed25519 public key, the `x` member of the original JWK.
    pub public_key_x: &'static str,
    pub revoked: bool,
}

pub fn builtin_trusted_keys() -> &'static [TrustedKey] {
    &[
        TrustedKey {
            key_id: "folium-2026-1",
            label: "Folium official",
            channel: KeyChannel::Release,
            public_key_x: "dDmFP2b-M1A-k9FBfXIBnvR6oLigIcdnzrT7f3y3qG8",
            revoked: false,
        },
        TrustedKey {
            key_id: "folium-ci-2026-1",
            label: "Folium CI",
            channel: KeyChannel::Release,
            public_key_x: "GPmeaeLIYT85HunWM2xF1z62NeqmOh4BNpe4A2Xq5QI",
            revoked: false,
        },
        TrustedKey {
            key_id: "folium-beta-2026-1",
            label: "Folium beta",
            channel: KeyChannel::Beta,
            public_key_x: "c3GMZYbzgEutSSRqB5EPPVtvCvrC-Q8xdcjwmZPEc34",
            revoked: false,
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureStatus {
    Verified,
    Beta,
    Unsigned,
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verification {
    pub status: SignatureStatus,
    pub reason: Option<&'static str>,
    pub key_id: Option<String>,
    pub key_label: Option<String>,
    pub signed_at: Option<String>,
}

impl Verification {
    fn unsigned() -> Self {
        Self { status: SignatureStatus::Unsigned, reason: None, key_id: None, key_label: None, signed_at: None }
    }

    fn invalid(reason: &'static str, record: Option<&SignatureRecord>, key: Option<&TrustedKey>) -> Self {
        Self {
            status: SignatureStatus::Invalid,
            reason: Some(reason),
            key_id: record.map(|record| record.key_id.clone()),
            key_label: key.map(|key| key.label.to_owned()),
            signed_at: record.map(|record| record.signed_at.clone()),
        }
    }

    fn valid(status: SignatureStatus, record: &SignatureRecord, key: &TrustedKey) -> Self {
        Self {
            status,
            reason: None,
            key_id: Some(record.key_id.clone()),
            key_label: Some(key.label.to_owned()),
            signed_at: Some(record.signed_at.clone()),
        }
    }
}

#[derive(Debug, Deserialize)]
struct SignatureRecord {
    format: String,
    version: u32,
    #[serde(rename = "modId")]
    mod_id: String,
    #[serde(rename = "modVersion")]
    mod_version: String,
    digest: String,
    #[serde(rename = "keyId")]
    key_id: String,
    #[serde(rename = "signedAt")]
    signed_at: String,
    signature: String,
}

pub fn signed_message(record_digest: &str, mod_id: &str, mod_version: &str, key_id: &str, signed_at: &str) -> String {
    format!(
        "{SIGNATURE_FORMAT}/{SIGNATURE_VERSION}\nmodId={mod_id}\nmodVersion={mod_version}\ndigest={record_digest}\nkeyId={key_id}\nsignedAt={signed_at}\n"
    )
}

/// Verifies a mod directory exactly in the original order: key, channel, revocation,
/// manifest identity, Ed25519 signature, then the digest of the files on disk.
pub fn verify_signature(
    dir: &Path,
    manifest: &Manifest,
    keys: &[TrustedKey],
    revoked_digests: &[String],
) -> Verification {
    let signature_path = dir.join(SIGNATURE_FILE);
    let metadata = match fs::metadata(&signature_path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Verification::unsigned(),
        Err(_) => return Verification::invalid("malformed", None, None),
    };
    if !metadata.is_file() || metadata.len() > SIGNATURE_FILE_MAX_BYTES {
        return Verification::invalid("malformed", None, None);
    }
    let text = match fs::read_to_string(&signature_path) {
        Ok(text) => text,
        Err(_) => return Verification::invalid("malformed", None, None),
    };
    let record = match serde_json::from_str::<SignatureRecord>(&text).ok().filter(valid_record) {
        Some(record) => record,
        None => return Verification::invalid("malformed", None, None),
    };
    let Some(key) = keys.iter().find(|key| key.key_id == record.key_id) else {
        return Verification::invalid("unknown-key", Some(&record), None);
    };
    if key.revoked {
        return Verification::invalid("revoked-key", Some(&record), Some(key));
    }
    if record.mod_id != manifest.id || record.mod_version != manifest.version {
        return Verification::invalid("mod-mismatch", Some(&record), Some(key));
    }

    let valid_signature = verify_ed25519(key, &record);
    if !valid_signature {
        return Verification::invalid("bad-signature", Some(&record), Some(key));
    }
    let actual = match compute_signed_digest(dir) {
        Ok(actual) => actual,
        Err(_) => return Verification::invalid("unverifiable", Some(&record), Some(key)),
    };
    if actual != record.digest {
        return Verification::invalid("digest-mismatch", Some(&record), Some(key));
    }
    if revoked_digests.iter().any(|revoked| revoked == &actual) {
        return Verification::invalid("revoked-mod", Some(&record), Some(key));
    }
    let status = match key.channel {
        KeyChannel::Release => SignatureStatus::Verified,
        KeyChannel::Beta => SignatureStatus::Beta,
    };
    Verification::valid(status, &record, key)
}

fn valid_record(record: &SignatureRecord) -> bool {
    record.format == SIGNATURE_FORMAT
        && record.version == SIGNATURE_VERSION
        && valid_mod_id(&record.mod_id)
        && single_line(&record.mod_version, 64)
        && valid_digest(&record.digest)
        && valid_key_id(&record.key_id)
        && single_line(&record.signed_at, 64)
        && record.signed_at.contains('T')
        && single_line(&record.signature, 200)
}

fn verify_ed25519(key: &TrustedKey, record: &SignatureRecord) -> bool {
    let public_key = match URL_SAFE_NO_PAD.decode(key.public_key_x) {
        Ok(public_key) if public_key.len() == 32 => public_key,
        _ => return false,
    };
    let signature = match STANDARD.decode(&record.signature) {
        Ok(signature) if signature.len() == 64 => signature,
        _ => return false,
    };
    let message =
        signed_message(&record.digest, &record.mod_id, &record.mod_version, &record.key_id, &record.signed_at);
    UnparsedPublicKey::new(&ED25519, public_key).verify(message.as_bytes(), &signature).is_ok()
}

fn single_line(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max && !value.contains(['\r', '\n'])
}

fn valid_mod_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .enumerate()
            .all(|(index, byte)| byte.is_ascii_lowercase() || byte.is_ascii_digit() || (index > 0 && byte == b'-'))
}

fn valid_key_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || (index > 0 && matches!(byte, b'.' | b'-'))
        })
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 71
        && digest.starts_with("sha256:")
        && digest.as_bytes().iter().skip(7).all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use walkdir::WalkDir;

    use super::*;
    use crate::manifest::parse_manifest;

    type TestResult = Result<(), Box<dyn Error>>;

    fn fixture() -> PathBuf {
        fixture_named("sample-beta-hello")
    }

    fn fixture_named(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)
    }

    fn fixture_manifest() -> Result<Manifest, Box<dyn Error>> {
        fixture_manifest_named("sample-beta-hello")
    }

    fn fixture_manifest_named(name: &str) -> Result<Manifest, Box<dyn Error>> {
        let text = fs::read_to_string(fixture_named(name).join("mod.json"))?;
        Ok(parse_manifest(&text)?)
    }

    fn copy_fixture() -> Result<PathBuf, Box<dyn Error>> {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let target = std::env::temp_dir().join(format!("folia-mods-test-{}-{unique}", std::process::id()));
        for entry in WalkDir::new(fixture()) {
            let entry = entry?;
            let relative = entry.path().strip_prefix(fixture())?;
            let destination = target.join(relative);
            if entry.file_type().is_dir() {
                fs::create_dir_all(&destination)?;
            } else if entry.file_type().is_file() {
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(entry.path(), &destination)?;
            }
        }
        Ok(target)
    }

    #[test]
    fn sample_beta_mod_verifies_as_beta() -> TestResult {
        let verification = verify_signature(&fixture(), &fixture_manifest()?, builtin_trusted_keys(), &[]);
        assert_eq!(verification.status, SignatureStatus::Beta);
        assert_eq!(verification.key_id.as_deref(), Some("folium-beta-2026-1"));
        assert_eq!(verification.key_label.as_deref(), Some("Folium beta"));
        Ok(())
    }

    #[test]
    fn release_signed_mod_verifies_as_verified() -> TestResult {
        let name = "more-progress-buttons";
        let verification =
            verify_signature(&fixture_named(name), &fixture_manifest_named(name)?, builtin_trusted_keys(), &[]);
        assert_eq!(verification.status, SignatureStatus::Verified);
        assert_eq!(verification.key_id.as_deref(), Some("folium-2026-1"));
        assert_eq!(verification.key_label.as_deref(), Some("Folium official"));
        Ok(())
    }

    #[test]
    fn changed_content_invalidates_the_signature() -> TestResult {
        let copy = copy_fixture()?;
        let changed = fs::read_to_string(copy.join("client.mjs"))? + "\n// changed\n";
        fs::write(copy.join("client.mjs"), changed)?;
        let verification = verify_signature(&copy, &fixture_manifest()?, builtin_trusted_keys(), &[]);
        assert_eq!(verification.status, SignatureStatus::Invalid);
        assert_eq!(verification.reason, Some("digest-mismatch"));
        let _ = fs::remove_dir_all(copy);
        Ok(())
    }

    #[test]
    fn missing_signature_is_unsigned_not_invalid() -> TestResult {
        let copy = copy_fixture()?;
        fs::remove_file(copy.join(SIGNATURE_FILE))?;
        let verification = verify_signature(&copy, &fixture_manifest()?, builtin_trusted_keys(), &[]);
        assert_eq!(verification.status, SignatureStatus::Unsigned);
        let _ = fs::remove_dir_all(copy);
        Ok(())
    }
}
