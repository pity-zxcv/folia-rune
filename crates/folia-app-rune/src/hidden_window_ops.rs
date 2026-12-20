//! The mod runtime's `HiddenWindowOps` backed by the shell's hidden WebView2
//! host — `api.windows.hidden` ends here. One webview per id, spawned lazily on
//! the first `create` for a partition; the upstream one-window-at-a-time and
//! replace-on-timeout policies live in the mod's own JS (sandbox.cjs), so the
//! host only needs the primitives.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use folia_mods_runtime::HiddenWindowOps;
use folia_shell_rune::hidden_webview::{HiddenWebview, SandboxConfig};

pub struct WebviewWindowOps {
    user_data: PathBuf,
    windows: Mutex<HashMap<u64, HiddenWebview>>,
    next: AtomicU64,
}

impl WebviewWindowOps {
    pub fn new(user_data: PathBuf) -> Self {
        Self { user_data, windows: Mutex::new(HashMap::new()), next: AtomicU64::new(1) }
    }
}

/// A partition name as its storage folder name — the same flattening the transport layer's
/// `partition_file_name` applies (production_main_host.rs): verbatim input like the claimed
/// `persist:folium.<mod>.<name>` names carries `:` and `.`, and `:` is invalid in a Windows
/// path component, so anything outside the safe set flattens to `_`.
fn partition_folder_name(partition: &str) -> String {
    partition.chars().map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') { ch } else { '_' }).collect()
}

/// Where one partition's hidden windows keep their storage, upstream's split ported onto
/// WebView2's isolation unit (the user-data folder — WebView2 has no per-partition storage
/// inside one folder as Electron has inside one profile):
///
/// - `persist:` partitions are upstream's persistent sessions: a stable folder under
///   `hidden-windows/`, so a source's sign-in survives restarts exactly as the transport
///   layer's persistent cookie jars do.
/// - any other partition is upstream's in-memory session: storage lives for one boot and is
///   shared by every window of the partition within it, never across restarts. The folder
///   therefore keys on the process id — a throwaway under temp the OS reclaims.
pub fn hidden_window_folder(user_data: &std::path::Path, partition: &str) -> PathBuf {
    let name = partition_folder_name(if partition.is_empty() { "default" } else { partition });
    if partition.starts_with("persist:") || partition.is_empty() {
        user_data.join("hidden-windows").join(name)
    } else {
        std::env::temp_dir().join(format!("folia-wv2-mem-{}-{name}", std::process::id()))
    }
}

impl HiddenWindowOps for WebviewWindowOps {
    fn create(&self, partition: &str) -> Result<u64, String> {
        // The partition names its own WebView2 user-data folder: isolation between partitions
        // is the security-relevant half, and the persist/in-memory split is upstream's storage
        // lifetime semantics (sandbox partitions are in-memory upstream — a guaranteed clean
        // slate every boot).
        let folder = hidden_window_folder(&self.user_data, partition);
        let config = SandboxConfig { user_data_folder: Some(folder), ..SandboxConfig::default() };
        let webview = HiddenWebview::spawn(config).map_err(|e| format!("hidden-window-spawn: {e}"))?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.windows.lock().unwrap().insert(id, webview);
        Ok(id)
    }

    fn evaluate(&self, id: u64, code: &str, timeout: Duration) -> Result<String, String> {
        let windows = self.windows.lock().unwrap();
        let Some(webview) = windows.get(&id) else { return Err("hidden-window-destroyed".to_owned()) };
        webview.evaluate(code, timeout).map_err(|e| format!("hidden-window-evaluate: {e}"))
    }

    fn navigate(&self, id: u64, url: &str) -> Result<(), String> {
        let windows = self.windows.lock().unwrap();
        let Some(webview) = windows.get(&id) else { return Err("hidden-window-destroyed".to_owned()) };
        webview.navigate(url).map_err(|e| format!("hidden-window-navigate: {e}"))
    }

    fn destroy(&self, id: u64) {
        self.windows.lock().unwrap().remove(&id);
    }

    fn is_destroyed(&self, id: u64) -> bool {
        !self.windows.lock().unwrap().contains_key(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colon_carrying_partition_names_flatten_to_valid_path_components() {
        // persist:folium.ytm.folia-ytm — the mod-scoped resolution shape — must produce a single
        // valid Windows path component (no raw colons).
        let folder = hidden_window_folder(std::path::Path::new("root"), "persist:folium.ytm.folia-ytm");
        let component = folder.file_name().unwrap().to_string_lossy().to_owned();
        assert!(!component.contains(':'), "component: {component}");
        assert_eq!(component, "persist_folium.ytm.folia-ytm");
    }

    #[test]
    fn persist_partitions_get_stable_storage_inside_user_data() {
        let folder = hidden_window_folder(std::path::Path::new("root"), "persist:folium.ytm.x");
        assert!(folder.starts_with("root"), "persistent storage must be stable under user-data: {folder:?}");
    }

    #[test]
    fn in_memory_partitions_live_under_temp_and_never_inside_user_data() {
        // Upstream's claimed memory partitions (folia-ytm-sandbox) carry no persist: prefix:
        // storage is per-boot throwaway, guaranteed clean across restarts.
        let folder = hidden_window_folder(std::path::Path::new("root"), "folia-ytm-sandbox");
        assert!(!folder.starts_with("root"), "in-memory storage must not persist under user-data: {folder:?}");
        assert!(folder.to_string_lossy().contains("folia-wv2-mem-"), "{folder:?}");
    }

    #[test]
    fn one_boot_shares_one_memory_folder_per_partition() {
        // Same partition, same process: same folder — upstream's in-memory session shares storage
        // across the partition's windows within the run.
        assert_eq!(
            hidden_window_folder(std::path::Path::new("root"), "folia-ytm-sandbox"),
            hidden_window_folder(std::path::Path::new("root"), "folia-ytm-sandbox")
        );
    }

    #[test]
    fn distinct_partitions_never_share_a_folder() {
        assert_ne!(
            hidden_window_folder(std::path::Path::new("root"), "folia-ytm-sandbox"),
            hidden_window_folder(std::path::Path::new("root"), "folia-ytm")
        );
        assert_ne!(
            hidden_window_folder(std::path::Path::new("root"), ""),
            hidden_window_folder(std::path::Path::new("root"), "persist:folium.ytm.x")
        );
    }
}
