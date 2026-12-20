// Replay fixtures for modSecrets.cjs and fileGrants.cjs portable semantics.

use std::collections::BTreeMap;

use folia_mods_runtime::secrets_grants::*;

struct FakeSealer {
    available: bool,
}

impl SecretSealer for FakeSealer {
    fn available(&self) -> bool {
        self.available
    }
    fn seal(&self, value: &str) -> Result<Vec<u8>, String> {
        Ok(value.bytes().rev().collect())
    }
    fn open(&self, sealed: &[u8]) -> Result<String, String> {
        String::from_utf8(sealed.iter().rev().copied().collect()).map_err(|error| error.to_string())
    }
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("folia-secrets-{tag}-{unique}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn store(dir: &std::path::Path, available: bool) -> ModSecrets<FakeSealer> {
    ModSecrets::new(dir.to_path_buf(), FakeSealer { available }, vec![], SECRET_MAX_BYTES)
}

#[test]
fn key_declaration_rules_match_upstream() {
    let dir = temp_dir("keys");
    let mut secrets = store(&dir, true);
    // Write before any declaration: secret-undeclared.
    assert_eq!(secrets.set("apiKey", Some("x")).unwrap_err(), "secret-undeclared:apiKey");
    // A read before the first declaration of the run answers null instead of throwing.
    assert_eq!(secrets.get("apiKey").unwrap(), None);
    assert!(!secrets.has("apiKey").unwrap());
    // Empty key always throws.
    assert_eq!(secrets.get("").unwrap_err(), "secret key must be a non-empty string");
    // After declaration the write passes.
    assert_eq!(secrets.declare(&["apiKey".to_owned()]).unwrap(), 1);
    secrets.set("apiKey", Some("sk-live")).unwrap();
    assert_eq!(secrets.get("apiKey").unwrap().as_deref(), Some("sk-live"));
    assert!(secrets.has("apiKey").unwrap());
    // The declaration validation message.
    assert!(secrets.declare(&[String::new()]).is_err());
    assert!(secrets.declare(&["x".repeat(129)]).is_err());
    assert!(secret_key_usable(&"x".repeat(128)));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn value_validation_matches_upstream() {
    let dir = temp_dir("values");
    let mut secrets = store(&dir, true);
    secrets.declare(&["k".to_owned()]).unwrap();
    // UTF-8 bytes are counted: 8 KB of ASCII fits, plus one does not.
    secrets.set("k", Some(&"a".repeat(SECRET_MAX_BYTES))).unwrap();
    assert_eq!(
        secrets.set("k", Some(&"a".repeat(SECRET_MAX_BYTES + 1))).unwrap_err(),
        format!("secret-too-large:{SECRET_MAX_BYTES}"),
    );
    // Wide chars count multi-byte.
    assert!(secrets.set("k", Some(&"歌".repeat(SECRET_MAX_BYTES / 3 + 1))).is_err());
    // Empty string clears, as null does.
    secrets.set("k", Some("")).unwrap();
    assert_eq!(secrets.get("k").unwrap(), None);
    // A source mod's cap is 64 KB.
    let mut source = ModSecrets::new(dir.clone(), FakeSealer { available: true }, vec!["k".to_owned()], SOURCE_SECRET_MAX_BYTES);
    source.set("k", Some(&"a".repeat(SOURCE_SECRET_MAX_BYTES))).unwrap();
    assert!(source.set("k", Some(&"a".repeat(SOURCE_SECRET_MAX_BYTES + 1))).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn persistence_and_notices_match_upstream() {
    let dir = temp_dir("persistence");
    let mut secrets = store(&dir, true);
    secrets.declare(&["k".to_owned()]).unwrap();
    secrets.set("k", Some("v1")).unwrap();
    // Only ciphertext reaches disk.
    let text = std::fs::read_to_string(dir.join(SECRETS_FILE_NAME)).unwrap();
    assert!(!text.contains("v1"), "plaintext must never sit in the file: {text}");
    // A fresh instance reads the value back through the sealer.
    let mut reloaded = store(&dir, true);
    assert_eq!(reloaded.get("k").unwrap().as_deref(), Some("v1"));
    // Change notices fire only on actual change, keys only.
    let mut noticed = store(&dir, true);
    noticed.declare(&["n".to_owned()]).unwrap();
    noticed.set("n", Some("v1")).unwrap();
    assert_eq!(noticed.drain_notices().len(), 1, "set from unset announces");
    noticed.set("n", Some("v1")).unwrap();
    assert!(noticed.drain_notices().is_empty(), "same value does not announce");
    noticed.set("n", None).unwrap();
    assert_eq!(noticed.drain_notices().len(), 1, "clearing a set value announces");
    noticed.set("n", None).unwrap();
    assert!(noticed.drain_notices().is_empty(), "clearing an unset key does not announce");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn memory_only_when_sealing_unavailable() {
    let dir = temp_dir("memory");
    let mut secrets = store(&dir, false);
    secrets.declare(&["k".to_owned()]).unwrap();
    secrets.set("k", Some("v")).unwrap();
    assert!(!dir.join(SECRETS_FILE_NAME).exists(), "no ciphertext file is written when sealing is unavailable");
    assert_eq!(secrets.get("k").unwrap().as_deref(), Some("v"));
    // A new instance reads nothing: memory did not outlive it.
    let mut fresh = store(&dir, false);
    fresh.declare(&["k".to_owned()]).unwrap();
    assert_eq!(fresh.get("k").unwrap(), None);
    // state() reports non-persistent.
    assert!(!secrets.state().0);
    assert_eq!(secrets.state().1, vec!["k".to_owned()]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn manifest_slots_count_as_declared() {
    let dir = temp_dir("slots");
    let mut secrets = ModSecrets::new(dir.clone(), FakeSealer { available: true }, vec!["session".to_owned()], SOURCE_SECRET_MAX_BYTES);
    // A slot is declared from the start: writes do not wait for the window.
    secrets.set("session", Some("tok")).unwrap();
    assert!(secrets.has("session").unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn forget_drops_run_state() {
    let dir = temp_dir("forget");
    let mut secrets = store(&dir, false);
    secrets.declare(&["k".to_owned()]).unwrap();
    secrets.set("k", Some("v")).unwrap();
    secrets.forget();
    assert_eq!(secrets.get("k").unwrap(), None, "memory-only values are dropped");
    // Declarations stay.
    assert!(secrets.set("k", Some("v2")).is_ok());
    let _ = std::fs::remove_dir_all(dir);
}

/* --- file grants --- */

fn grant(id: u64, at: f64) -> (String, FileGrant) {
    (format!("{:032x}", id), FileGrant { path: format!("C:/music/{id}.flac"), granted_at: at })
}

#[test]
fn grant_id_pattern_matches_upstream() {
    assert!(grant_id_valid(&"a".repeat(32)));
    assert!(grant_id_valid(&"0".repeat(32)));
    assert!(!grant_id_valid(&"g".repeat(32)));
    assert!(!grant_id_valid(&"a".repeat(31)));
    assert!(!grant_id_valid(&"A".repeat(32)));
    assert!(!grant_id_valid(""));
}

#[test]
fn grant_add_caps_oldest_first() {
    let mut grants = FileGrants::new(BTreeMap::new());
    grants.max_per_mod = 3;
    for index in 0..5u64 {
        let (id, grant) = grant(index, index as f64);
        grants.add(id, grant.path, grant.granted_at);
    }
    assert_eq!(grants.grants.len(), 3);
    // The two oldest are gone.
    assert!(!grants.grants.contains_key(&format!("{:032x}", 0)));
    assert!(!grants.grants.contains_key(&format!("{:032x}", 1)));
    assert!(grants.grants.contains_key(&format!("{:032x}", 4)));
}

#[test]
fn grant_resolve_and_release_match_upstream() {
    let mut grants = FileGrants::new(BTreeMap::new());
    let (id, g) = grant(7, 100.0);
    grants.add(id.clone(), g.path.clone(), g.granted_at);
    // Malformed ids resolve null without touching the record.
    assert_eq!(grants.resolve("nope", |_| true), None);
    assert_eq!(grants.resolve(&"a".repeat(32), |_| true), None); // unknown id
    // A live file resolves.
    assert_eq!(grants.resolve(&id, |_| true).as_deref(), Some(g.path.as_str()));
    // A vanished file drops the grant and resolves null.
    assert_eq!(grants.resolve(&id, |_| false), None);
    assert!(!grants.grants.contains_key(&id));
    // release reports existence.
    let (id2, g2) = grant(8, 200.0);
    grants.add(id2.clone(), g2.path, g2.granted_at);
    assert!(grants.release(&id2));
    assert!(!grants.release(&id2));
}
