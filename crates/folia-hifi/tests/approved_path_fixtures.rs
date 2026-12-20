//! approvedMpvPath.cjs fixtures: the file shape, atomic write, corrupt-read error direction,
//! null-delete, and the reserved-key rule.
#![allow(clippy::unwrap_used)]

use folia_hifi::{ApprovedMpvPathStore, is_reserved_hifi_setting_key, LEGACY_MANUAL_PATH_SETTING_KEY};

fn root(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("folia-hifi-approved-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn unset_reads_null_and_set_round_trips() {
    let store = ApprovedMpvPathStore::new(root("roundtrip"));
    assert_eq!(store.get().unwrap(), None, "never stored reads as null");
    store.set(Some("C:/tools/mpv.exe")).unwrap();
    assert_eq!(store.get().unwrap().as_deref(), Some("C:/tools/mpv.exe"));
    // The file shape is upstream's exact JSON: { "path": ... } plus trailing newline.
    let text = std::fs::read_to_string(store.file_path()).unwrap();
    assert!(text.starts_with("{\"path\":\"C:/tools/mpv.exe\"}"), "shape: {text}");
    assert!(text.ends_with('\n'));
}

#[test]
fn set_null_deletes_the_file() {
    let store = ApprovedMpvPathStore::new(root("delete"));
    store.set(Some("x")).unwrap();
    assert!(store.file_path().exists());
    store.set(None).unwrap();
    assert!(!store.file_path().exists());
    // Deleting again is not an error (upstream rm force:true).
    store.set(None).unwrap();
}

#[test]
fn corrupt_file_errors_and_caller_treats_as_unapproved() {
    let store = ApprovedMpvPathStore::new(root("corrupt"));
    store.set(Some("x")).unwrap();
    std::fs::write(store.file_path(), "not json{").unwrap();
    assert!(store.get().is_err(), "a corrupt file throws; the caller logs and treats as unapproved");
}

#[test]
fn legacy_key_is_reserved_and_never_migrated() {
    assert!(is_reserved_hifi_setting_key(LEGACY_MANUAL_PATH_SETTING_KEY));
    assert_eq!(LEGACY_MANUAL_PATH_SETTING_KEY, "hifi_mpv_manual_path");
    assert!(!is_reserved_hifi_setting_key("hifi_other_setting"));
}

#[test]
fn file_lives_under_hifi_runtime_not_the_shared_store() {
    let root = root("layout");
    let store = ApprovedMpvPathStore::new(root.clone());
    assert_eq!(store.file_path(), root.join("hifi-runtime").join("approved-mpv-path.json"));
}
