//! The manually approved mpv path store, verbatim from upstream `electron/hifi/approvedMpvPath.cjs`.
//!
//! The manual path the main process gets out of the system file picker lives in its own little JSON
//! under `userData/hifi-runtime/`: the generic save-settings path only writes the shared settings
//! store and cannot reach this, so a script injected into the main window cannot approve a program
//! for the main process to run.
//!
//! The legacy settings key `hifi_mpv_manual_path` is deliberately NOT read or migrated: save-settings
//! can write it, so a value there is not known to have come from the file picker. It is a reserved
//! key instead — save-settings must refuse it.

use std::path::PathBuf;

pub const APPROVED_PATH_SEGMENTS: [&str; 2] = ["hifi-runtime", "approved-mpv-path.json"];
pub const LEGACY_MANUAL_PATH_SETTING_KEY: &str = "hifi_mpv_manual_path";

/// The one key save-settings is not allowed to write (HiFi state the main process owns).
pub fn is_reserved_hifi_setting_key(key: &str) -> bool {
    key == LEGACY_MANUAL_PATH_SETTING_KEY
}

pub struct ApprovedMpvPathStore {
    user_data: PathBuf,
}

impl ApprovedMpvPathStore {
    pub fn new(user_data: PathBuf) -> Self {
        Self { user_data }
    }

    pub fn file_path(&self) -> PathBuf {
        APPROVED_PATH_SEGMENTS.iter().fold(self.user_data.clone(), |path, segment| path.join(segment))
    }

    /// The stored path, or None when never stored. A corrupt file is an error upstream — the caller
    /// logs a line and treats it as unapproved; here the Err carries that signal.
    pub fn get(&self) -> Result<Option<String>, std::io::Error> {
        let text = match std::fs::read_to_string(self.file_path()) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let parsed: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))?;
        Ok(parsed.get("path").and_then(serde_json::Value::as_str).map(str::to_owned))
    }

    /// set(None) deletes the file. Writes go through a temp file renamed into place, so a crash
    /// mid-write never leaves half a JSON.
    pub fn set(&self, value: Option<&str>) -> Result<(), std::io::Error> {
        let target = self.file_path();
        let Some(value) = value else {
            match std::fs::remove_file(&target) {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            }
        };
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let staging = target.with_extension("json.tmp");
        let body = format!("{}\n", serde_json::json!({ "path": value }));
        std::fs::write(&staging, body)?;
        std::fs::rename(&staging, &target)?;
        Ok(())
    }
}
